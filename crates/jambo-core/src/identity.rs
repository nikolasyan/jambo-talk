//! Identidade do PC.
//!
//! Cada instalação gera, na primeira vez, uma chave secreta do iroh e guarda
//! em `identity.key`. A parte pública dessa chave é o id do membro: é com ela
//! que os outros reconhecem quem mandou cada mensagem.
//!
//! Trocar de chave é virar outra pessoa pro grupo. Por isso só nasce uma nova
//! quando o arquivo não existe ou está estragado, e o estragado fica guardado.
//! Se ele existe e não abre, é erro: tentar depois resolve, criar outra não.

use std::path::Path;

use iroh::SecretKey;

use crate::{error::Result, files};

const FILE: &str = "identity.key";

/// Lê a chave salva ou cria uma nova. Devolve também se a salva estava estragada.
pub fn load_or_create(data_dir: &Path) -> Result<(SecretKey, bool)> {
    let mut broken = false;
    let path = data_dir.join(FILE);
    if let Some(bytes) = files::read(&path)? {
        if let Ok(bytes) = <[u8; 32]>::try_from(bytes.as_slice()) {
            return Ok((SecretKey::from_bytes(&bytes), false));
        }
        broken = true;
        let backup = files::set_aside(&path)?;
        tracing::error!(
            guardado = %backup.display(),
            "identity.key estragado, gerando uma chave nova"
        );
    }
    let key = SecretKey::generate();
    files::write(&path, &key.to_bytes())?;
    Ok((key, broken))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chave_sobrevive_a_um_reinicio() {
        let dir = tempfile::tempdir().unwrap();
        let a = load_or_create(dir.path()).unwrap().0;
        let b = load_or_create(dir.path()).unwrap().0;
        assert_eq!(a.public(), b.public());
        assert!(files::backups(dir.path()).is_empty());
    }

    #[test]
    fn chave_estragada_fica_guardada() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE), b"pela metade").unwrap();
        let a = load_or_create(dir.path()).unwrap().0;
        let backups = files::backups(dir.path());
        assert_eq!(backups.len(), 1);
        assert_eq!(std::fs::read(&backups[0]).unwrap(), b"pela metade");
        // E a nova vale daqui pra frente.
        assert_eq!(load_or_create(dir.path()).unwrap().0.public(), a.public());
    }

    #[test]
    fn chave_que_nao_abre_e_erro_e_nao_outra_identidade() {
        let dir = tempfile::tempdir().unwrap();
        // Uma pasta no lugar do arquivo: existe, mas a leitura falha sempre.
        std::fs::create_dir(dir.path().join(FILE)).unwrap();
        let err = load_or_create(dir.path()).unwrap_err().to_string();
        assert!(err.contains(FILE), "{err}");
        assert!(dir.path().join(FILE).is_dir());
        assert!(files::backups(dir.path()).is_empty());
    }
}
