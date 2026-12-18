//! Arquivos do app no disco.
//!
//! Fica tudo na pasta de dados do app (no Windows, em `%APPDATA%`):
//!
//! - `profile.json`: o próprio nome e foto.
//! - `members.json`: membros já vistos, pra mostrar quem está offline.
//! - `group.json`: nome do grupo e canais, como a galera deixou.
//!
//! Cada gravação escreve num arquivo temporário e depois renomeia, pra não
//! deixar um JSON pela metade se o PC desligar no meio.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{channels::GroupState, error::Result};

/// O próprio perfil salvo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedProfile {
    pub name: Option<String>,
    pub avatar: Option<String>,
    /// Código do grupo que a pessoa digitou. Fica só neste PC.
    #[serde(default)]
    pub group_code: Option<String>,
}

/// Um membro que já apareceu alguma vez.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnownMember {
    pub name: String,
    pub avatar: Option<String>,
    pub last_seen_ms: u64,
}

/// Membros conhecidos, pelo id.
pub type KnownMembers = BTreeMap<String, KnownMember>;

#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn load_profile(&self) -> SavedProfile {
        self.read("profile.json").unwrap_or_default()
    }

    pub fn save_profile(&self, profile: &SavedProfile) -> Result<()> {
        self.write("profile.json", profile)
    }

    pub fn load_members(&self) -> KnownMembers {
        self.read("members.json").unwrap_or_default()
    }

    pub fn save_members(&self, members: &KnownMembers) -> Result<()> {
        self.write("members.json", members)
    }

    pub fn load_group(&self) -> GroupState {
        self.read("group.json").unwrap_or_default()
    }

    pub fn save_group(&self, group: &GroupState) -> Result<()> {
        self.write("group.json", group)
    }

    fn read<T: DeserializeOwned>(&self, file: &str) -> Option<T> {
        let text = std::fs::read_to_string(self.dir.join(file)).ok()?;
        match serde_json::from_str(&text) {
            Ok(value) => Some(value),
            Err(err) => {
                tracing::warn!("{file} ilegível, ignorando: {err}");
                None
            }
        }
    }

    fn write<T: Serialize>(&self, file: &str, value: &T) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(file);
        let tmp = tmp_path(&path);
        std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
}

fn tmp_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".tmp");
    path.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfil_e_membros_sobrevivem_a_um_reinicio() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert_eq!(store.load_profile(), SavedProfile::default());

        let profile = SavedProfile {
            name: Some("Níkolas".into()),
            avatar: None,
            group_code: Some("codigo-de-teste-123".into()),
        };
        store.save_profile(&profile).unwrap();

        let mut members = KnownMembers::new();
        members.insert(
            "abc".into(),
            KnownMember {
                name: "Bia".into(),
                avatar: None,
                last_seen_ms: 1,
            },
        );
        store.save_members(&members).unwrap();

        let again = Store::new(dir.path());
        assert_eq!(again.load_profile(), profile);
        assert_eq!(again.load_members(), members);
    }
}
