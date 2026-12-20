//! Ler e gravar arquivos sem perder o que já existia.
//!
//! - Só conta como "não existe" o arquivo que não existe mesmo. Qualquer outro
//!   erro vira erro, em vez de ser confundido com a primeira vez.
//! - Outro programa (antivírus, backup) pode segurar o arquivo por um instante.
//!   Ler e gravar insistem um pouco antes de desistir.
//! - Arquivo com conteúdo estragado é guardado com outro nome antes de o app
//!   criar outro no lugar.
//! - Gravar escreve num arquivo temporário e depois renomeia, pra nunca
//!   deixar o arquivo pela metade.

use std::{
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use crate::error::{CoreError, Result};

/// Quantas vezes tentar antes de desistir, e a pausa entre elas.
const TRIES: u32 = 5;
const PAUSE: Duration = Duration::from_millis(200);

/// Repete enquanto der erro, menos o de arquivo que não existe. Pode segurar a
/// thread por quase um segundo: não chame com o estado do app travado.
fn insist<T>(path: &Path, mut action: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let mut tries = 1;
    loop {
        match action() {
            Err(err) if err.kind() != io::ErrorKind::NotFound && tries < TRIES => {
                tracing::warn!("{} está preso, tentando de novo: {err}", path.display());
                tries += 1;
                std::thread::sleep(PAUSE);
            }
            result => return result,
        }
    }
}

/// Lê um arquivo inteiro. `None` só quando ele não existe.
pub(crate) fn read(path: &Path) -> Result<Option<Vec<u8>>> {
    match insist(path, || fs::read(path)) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(CoreError::Unreadable {
            file: file_name(path).to_string_lossy().into_owned(),
            source,
        }),
    }
}

/// Grava num arquivo temporário ao lado e troca pelo definitivo. Não protege
/// de duas gravações ao mesmo tempo no mesmo arquivo: quem chama cuida disso.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = beside(path, ".tmp");
    insist(&tmp, || {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        // Sem isto, faltar luz logo depois podia deixar o arquivo novo vazio.
        file.sync_all()
    })?;
    insist(path, || fs::rename(&tmp, path))?;
    Ok(())
}

/// Tira do caminho um arquivo estragado, guardando com outro nome. Devolve o
/// nome novo.
pub(crate) fn set_aside(path: &Path) -> Result<PathBuf> {
    let mut stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let mut backup = beside(path, &format!(".estragado-{stamp}"));
    while backup.exists() {
        stamp += 1;
        backup = beside(path, &format!(".estragado-{stamp}"));
    }
    insist(path, || fs::rename(path, &backup))?;
    Ok(backup)
}

fn file_name(path: &Path) -> OsString {
    path.file_name().unwrap_or_default().to_os_string()
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = file_name(path);
    name.push(suffix);
    path.with_file_name(name)
}

/// Os arquivos de uma pasta que guardam cópias estragadas, pros testes.
#[cfg(test)]
pub(crate) fn backups(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains(".estragado-"))
        .collect()
}

/// Deixa os outros lerem e gravarem, mas não trocarem o arquivo.
#[cfg(all(test, windows))]
pub(crate) const SHARE_READ_WRITE: u32 = 3;

/// Segura um arquivo aberto por um tempo, como um antivírus faria.
#[cfg(all(test, windows))]
pub(crate) fn hold(path: &Path, share: u32, time: Duration) -> std::thread::JoinHandle<()> {
    use std::os::windows::fs::OpenOptionsExt;

    let mut options = fs::OpenOptions::new();
    let file = options.read(true).share_mode(share).open(path).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(time);
        drop(file);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_arquivo_que_nao_existe_conta_como_vazio() {
        let dir = tempfile::tempdir().unwrap();
        assert!(read(&dir.path().join("nada")).unwrap().is_none());
        assert!(read(&dir.path().join("sem/pasta")).unwrap().is_none());
        // Uma pasta no lugar do arquivo não abre nunca: tem que dar erro.
        let err = read(dir.path()).unwrap_err().to_string();
        assert!(err.contains("não consegui ler"), "{err}");
    }

    #[test]
    fn gravar_troca_o_conteudo_e_nao_deixa_sobra() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pasta/a.json");
        write(&path, b"1").unwrap();
        write(&path, b"2").unwrap();
        assert_eq!(read(&path).unwrap().unwrap(), b"2");
        assert_eq!(
            fs::read_dir(path.parent().unwrap()).unwrap().count(),
            1,
            "sobrou arquivo temporário"
        );
    }

    #[test]
    fn duas_copias_estragadas_nao_se_atropelam() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        for content in ["um", "dois"] {
            fs::write(&path, content).unwrap();
            let backup = set_aside(&path).unwrap();
            assert_eq!(fs::read_to_string(backup).unwrap(), content);
        }
        assert_eq!(backups(dir.path()).len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn arquivo_preso_por_um_instante_e_lido_e_gravado_depois() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.json");
        fs::write(&path, "velho").unwrap();
        let release = hold(&path, 0, PAUSE);
        assert_eq!(read(&path).unwrap().unwrap(), b"velho");
        release.join().unwrap();
        // O antivírus deixa ler, mas não trocar o arquivo.
        let release = hold(&path, SHARE_READ_WRITE, PAUSE);
        write(&path, b"novo").unwrap();
        release.join().unwrap();
        assert_eq!(read(&path).unwrap().unwrap(), b"novo");
        // Preso de vez: dá erro, e o que existia continua inteiro.
        let release = hold(&path, SHARE_READ_WRITE, PAUSE * TRIES * 2);
        assert!(write(&path, b"perdido").is_err());
        assert_eq!(read(&path).unwrap().unwrap(), b"novo");
        release.join().unwrap();
    }
}
