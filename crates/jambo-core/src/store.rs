//! Arquivos do app no disco.
//!
//! Fica tudo na pasta de dados do app (no Windows, em `%APPDATA%`):
//!
//! - `profile.json`: o próprio nome e foto.
//! - `members.json`: membros já vistos, pra mostrar quem está offline.
//! - `group.json`: nome do grupo e canais, como a galera deixou.
//! - `groups.json`: os grupos em que a pessoa já esteve, pra voltar sem digitar o código.
//! - `sounds.json`: os sons de entrada e saída de cada grupo.
//!
//! Arquivo ilegível não é jogado fora: fica guardado com outro nome ao lado e
//! o app segue com o padrão. Os cuidados de leitura e gravação estão em
//! `files`.
//!
//! Pra gravar, é preciso pegar a vez ([`Store::turn`]). Quem grava tira o
//! retrato do estado depois de pegar a vez: assim o último a chegar no disco é
//! sempre o mais novo, sem segurar o estado do app enquanto o disco demora.

use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Mutex, MutexGuard},
};

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{
    blob::Blob, channels::GroupState, error::Result, files, sounds::GroupSounds, views::Problem,
};

/// O próprio perfil salvo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedProfile {
    pub name: Option<String>,
    pub avatar: Option<String>,
    /// A imagem larga atrás da foto. Não existe até a v0.1.3.
    #[serde(default)]
    pub banner: Option<String>,
    /// Os quadros da foto que se mexe ([`crate::motion`]). A foto parada continua em `avatar`.
    #[serde(default)]
    pub motion: Option<Blob>,
    /// Código do grupo que a pessoa digitou. Fica só neste PC.
    #[serde(default)]
    pub group_code: Option<String>,
}

/// Um membro que já apareceu alguma vez.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnownMember {
    pub name: String,
    pub avatar: Option<String>,
    #[serde(default)]
    pub banner: Option<String>,
    #[serde(default)]
    pub motion: Option<Blob>,
    pub last_seen_ms: u64,
}

/// Os sons de cada grupo, pelo código. Um arquivo à parte: são pesados, e o resto dos grupos
/// é gravado a toda hora.
pub type SavedSounds = BTreeMap<String, GroupSounds>;

/// Membros conhecidos, pelo id.
pub type KnownMembers = BTreeMap<String, KnownMember>;

/// Um grupo em que a pessoa já esteve, como estava quando ela saiu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedGroup {
    /// Fica só neste PC.
    pub code: String,
    pub group: GroupState,
    #[serde(default)]
    pub members: KnownMembers,
}

#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    writing: Mutex<()>,
    /// O que estava estragado e ainda não foi contado.
    problems: Mutex<Vec<Problem>>,
}

/// A vez de gravar. Só uma pessoa por vez.
pub struct Turn<'a> {
    store: &'a Store,
    _mine: MutexGuard<'a, ()>,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self {
            dir: dir.into(),
            writing: Mutex::default(),
            problems: Mutex::default(),
        }
    }

    /// O que estava estragado nos arquivos lidos até aqui. Cada um sai uma vez só.
    pub fn take_problems(&self) -> Vec<Problem> {
        std::mem::take(&mut self.problems.lock().unwrap())
    }

    /// Espera a vez de gravar. Nunca chame com o estado do app travado: quem
    /// está gravando pode precisar dele.
    pub fn turn(&self) -> Turn<'_> {
        Turn {
            store: self,
            _mine: self.writing.lock().unwrap(),
        }
    }

    pub fn load_profile(&self) -> Result<SavedProfile> {
        self.read("profile.json")
    }

    /// Nunca dá erro: são só nomes e fotos de quem está offline, e voltam
    /// quando cada um aparece.
    pub fn load_members(&self) -> KnownMembers {
        self.read("members.json").unwrap_or_else(|err| {
            tracing::warn!("seguindo sem os membros conhecidos: {err}");
            KnownMembers::new()
        })
    }

    /// Sai já limpo: versões antigas salvavam nomes sem conferir.
    pub fn load_group(&self) -> Result<GroupState> {
        Ok(self.read::<GroupState>("group.json")?.clean())
    }

    /// Os grupos guardados, do mais recente pro mais antigo.
    pub fn load_groups(&self) -> Result<Vec<SavedGroup>> {
        let mut groups: Vec<SavedGroup> = self.read("groups.json")?;
        for saved in &mut groups {
            saved.group = std::mem::take(&mut saved.group).clean();
        }
        Ok(groups)
    }

    pub fn load_sounds(&self) -> Result<SavedSounds> {
        let saved: SavedSounds = self.read("sounds.json")?;
        let clean = |(code, sounds): (String, GroupSounds)| (code, sounds.clean());
        Ok(saved.into_iter().map(clean).collect())
    }

    /// Lê um arquivo, ou o padrão se ele não existe ou está estragado.
    fn read<T: DeserializeOwned + Default>(&self, file: &str) -> Result<T> {
        let path = self.dir.join(file);
        let Some(bytes) = files::read(&path)? else {
            return Ok(T::default());
        };
        match serde_json::from_slice(&bytes) {
            Ok(value) => Ok(value),
            Err(err) => {
                let backup = files::set_aside(&path)?;
                tracing::error!(
                    guardado = %backup.display(),
                    "{file} ilegível, seguindo com o padrão: {err}"
                );
                // Os membros conhecidos e os sons voltam dos amigos: não há o que avisar.
                match file {
                    "profile.json" => self.problems.lock().unwrap().push(Problem::ProfileReset),
                    "group.json" => self.problems.lock().unwrap().push(Problem::GroupReset),
                    "groups.json" => self.problems.lock().unwrap().push(Problem::GroupsUnread),
                    _ => {}
                }
                Ok(T::default())
            }
        }
    }
}

impl Turn<'_> {
    pub fn save_profile(&self, profile: &SavedProfile) -> Result<()> {
        self.write("profile.json", profile)
    }

    pub fn save_members(&self, members: &KnownMembers) -> Result<()> {
        self.write("members.json", members)
    }

    pub fn save_group(&self, group: &GroupState) -> Result<()> {
        self.write("group.json", group)
    }

    pub fn save_groups(&self, groups: &[SavedGroup]) -> Result<()> {
        self.write("groups.json", &groups)
    }

    pub fn save_sounds(&self, sounds: &SavedSounds) -> Result<()> {
        self.write("sounds.json", sounds)
    }

    fn write<T: Serialize>(&self, file: &str, value: &T) -> Result<()> {
        let bytes = serde_json::to_vec_pretty(value)?;
        files::write(&self.store.dir.join(file), &bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perfil_e_membros_sobrevivem_a_um_reinicio() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        assert_eq!(store.load_profile().unwrap(), SavedProfile::default());

        let profile = SavedProfile {
            name: Some("Níkolas".into()),
            avatar: None,
            banner: Some("data:image/jpeg;base64,YQ==".into()),
            motion: None,
            group_code: Some("codigo-de-teste-123".into()),
        };
        store.turn().save_profile(&profile).unwrap();

        let mut members = KnownMembers::new();
        members.insert(
            "abc".into(),
            KnownMember {
                name: "Bia".into(),
                avatar: None,
                banner: None,
                motion: None,
                last_seen_ms: 1,
            },
        );
        store.turn().save_members(&members).unwrap();

        let again = Store::new(dir.path());
        assert_eq!(again.load_profile().unwrap(), profile);
        assert_eq!(again.load_members(), members);
    }

    #[test]
    fn gravacoes_ao_mesmo_tempo_nao_se_atrapalham() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        std::thread::scope(|scope| {
            for n in 0..8 {
                let store = &store;
                scope.spawn(move || {
                    for _ in 0..20 {
                        let profile = SavedProfile {
                            name: Some(format!("Pessoa {n}").repeat(200)),
                            ..SavedProfile::default()
                        };
                        store.turn().save_profile(&profile).unwrap();
                    }
                });
            }
        });
        assert!(store.load_profile().unwrap().name.is_some());
        assert!(files::backups(dir.path()).is_empty());
    }

    #[test]
    fn json_ilegivel_fica_guardado() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path());
        // Pela metade, e com bytes que nem texto são.
        let bad: [&[u8]; 2] = [br#"{"name":"Bia","group_code":"codi"#, &[0xff, 0xfe, 0]];
        for (n, content) in bad.iter().enumerate() {
            std::fs::write(dir.path().join("profile.json"), content).unwrap();
            assert_eq!(store.load_profile().unwrap(), SavedProfile::default());
            let backups = files::backups(dir.path());
            assert_eq!(backups.len(), n + 1);
            assert!(backups
                .iter()
                .any(|b| std::fs::read(b).unwrap() == *content));
        }
        // Gravar por cima do padrão não mexe nas cópias.
        store.turn().save_profile(&SavedProfile::default()).unwrap();
        assert_eq!(files::backups(dir.path()).len(), 2);
    }

    #[test]
    fn so_o_que_faz_falta_da_erro_quando_nao_abre() {
        let dir = tempfile::tempdir().unwrap();
        // Uma pasta no lugar do arquivo: existe, mas a leitura falha sempre.
        for file in ["profile.json", "group.json", "members.json"] {
            std::fs::create_dir(dir.path().join(file)).unwrap();
        }
        let store = Store::new(dir.path());
        assert!(store.load_profile().is_err());
        assert!(store.load_group().is_err());
        assert!(store.load_members().is_empty());
    }
}
