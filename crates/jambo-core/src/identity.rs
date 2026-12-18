//! Identidade do PC.
//!
//! Cada instalação gera, na primeira vez, uma chave secreta do iroh e guarda
//! em `identity.key`. A parte pública dessa chave é o id do membro: é com ela
//! que os outros reconhecem quem mandou cada mensagem.

use std::path::Path;

use iroh::SecretKey;

use crate::error::Result;

const FILE: &str = "identity.key";

/// Lê a chave salva ou cria uma nova.
pub fn load_or_create(data_dir: &Path) -> Result<SecretKey> {
    let path = data_dir.join(FILE);
    if let Ok(bytes) = std::fs::read(&path) {
        if let Ok(bytes) = <[u8; 32]>::try_from(bytes.as_slice()) {
            return Ok(SecretKey::from_bytes(&bytes));
        }
        tracing::warn!("identity.key inválido, gerando uma chave nova");
    }
    std::fs::create_dir_all(data_dir)?;
    let key = SecretKey::generate();
    std::fs::write(&path, key.to_bytes())?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chave_sobrevive_a_um_reinicio() {
        let dir = tempfile::tempdir().unwrap();
        let a = load_or_create(dir.path()).unwrap();
        let b = load_or_create(dir.path()).unwrap();
        assert_eq!(a.public(), b.public());
    }
}
