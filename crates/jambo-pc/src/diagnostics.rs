//! "Exportar diagnóstico": junta tudo o que ajuda a achar um defeito num `.zip`
//! que a pessoa manda pros amigos.
//!
//! Vão os logs, o registro de desempenho e um resumo do app e do PC. IPs, nome do
//! usuário do Windows e código do grupo são escondidos antes
//! ([`jambo_core::privacy`]). O arquivo fica em Downloads: quem manda é a pessoa.

use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};

use jambo_core::privacy::redact;
use zip::{write::SimpleFileOptions, ZipWriter};

const NAME: &str = "jambo-talk-diagnostico";

/// Monta o arquivo em `dest` e devolve o caminho dele.
pub fn export(logs: &Path, dest: &Path, summary: &str, secrets: &[&str]) -> io::Result<PathBuf> {
    fs::create_dir_all(dest)?;
    let (path, file) = create(dest)?;
    let written = fill(file, logs, summary, secrets);
    if written.is_err() {
        let _ = fs::remove_file(&path); // Pela metade não serve.
    }
    written.map(|()| path)
}

/// Um nome que ainda não existe: nunca grava por cima do anterior.
fn create(dest: &Path) -> io::Result<(PathBuf, File)> {
    let mut n = 1;
    loop {
        let suffix = if n == 1 {
            String::new()
        } else {
            format!("-{n}")
        };
        let path = dest.join(format!("{NAME}{suffix}.zip"));
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists && n < 1000 => n += 1,
            Err(err) => return Err(err),
        }
    }
}

fn fill(file: File, logs: &Path, summary: &str, secrets: &[&str]) -> io::Result<()> {
    let mut zip = ZipWriter::new(file);
    let mut add = |name: &str, text: &str| -> io::Result<()> {
        zip.start_file(name, SimpleFileOptions::default())?;
        zip.write_all(redact(text, secrets).as_bytes())
    };
    add("resumo.txt", summary)?;
    // Sem pasta de logs, vai só o resumo.
    let mut paths: Vec<PathBuf> = fs::read_dir(logs)
        .map(|dir| dir.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default();
    paths.sort();
    for path in paths {
        let ours = path
            .extension()
            .is_some_and(|ext| ext == "log" || ext == "jsonl");
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !ours {
            continue;
        }
        match fs::read(&path) {
            Ok(bytes) => add(name, &String::from_utf8_lossy(&bytes))?,
            Err(err) => tracing::warn!("{name} ficou fora do diagnóstico: {err}"),
        }
    }
    zip.finish()?.flush()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    #[test]
    fn junta_os_logs_limpos_e_nao_grava_por_cima() {
        let dir = std::env::temp_dir().join(format!("jambo-diagnostico-pc-{}", std::process::id()));
        let (logs, dest) = (dir.join("logs"), dir.join("baixados"));
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("a.log"), "de 10.0.0.1 no grupo segredo").unwrap();
        fs::write(logs.join("b.jsonl"), "{\"rtt\":1}\n").unwrap();
        fs::write(logs.join("identity.key"), "nunca").unwrap();

        let first = export(&logs, &dest, "versão 1", &["segredo"]).unwrap();
        let second = export(&logs, &dest, "versão 1", &[]).unwrap();
        assert_ne!(first, second);

        let mut zip = zip::ZipArchive::new(File::open(&first).unwrap()).unwrap();
        let mut names: Vec<_> = zip
            .file_names()
            .map(|name| name.unwrap().into_owned())
            .collect();
        names.sort();
        assert_eq!(names, ["a.log", "b.jsonl", "resumo.txt"]);
        let mut text = String::new();
        zip.by_name("a.log")
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        assert_eq!(text, "de ••• no grupo •••");
        fs::remove_dir_all(&dir).unwrap();
    }
}
