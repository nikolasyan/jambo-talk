//! O arquivo de ajustes (`settings.json`, ao lado do `profile.json`) e a primeira abertura
//! depois da troca, que traz os da versão com navegador.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use crate::{
    legacy::{read_items, read_salts, Items, OldDevices},
    problems::ProblemId,
    settings::Saved,
};

const FILE: &str = "settings.json";
const NEW: &str = "settings.json.novo";
/// Pra onde vai um arquivo que não abriu, pra dar pra olhar depois.
const BROKEN: &str = "settings.json.estragado";
/// A cópia de um que estava ocupado na abertura, ou que só abriu em parte, feita antes de gravar
/// por cima.
const UNREAD: &str = "settings.json.nao-lido";

/// Um antivírus ou um backup pode segurar o arquivo por um instante: tenta por 1 segundo.
const TRIES: u32 = 10;
const PAUSE: Duration = Duration::from_millis(100);

/// O que se achou no disco ao abrir.
#[derive(Debug, Default)]
pub struct Loaded {
    pub saved: Saved,
    /// Ainda não estão no `settings.json`: vieram da versão antiga, ou o arquivo estragou.
    pub(crate) unsaved: bool,
    pub(crate) problem: Option<ProblemId>,
}

/// O `settings.json`. Um por programa, enquanto ele estiver aberto.
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    /// Há um arquivo no disco que não deu pra ler inteiro: não pode sumir debaixo do novo.
    unread: bool,
}

impl Store {
    /// Lê os ajustes. `data_dir` é a pasta do app; `webview` é a pasta do perfil do WebView2:
    /// `%LOCALAPPDATA%\com.nikolasyan.jambotalk\EBWebView\Default` (supor). Nada é apagado
    /// lá: voltar pra versão antiga acha tudo como estava. Pode levar uns 2 segundos se os
    /// arquivos estiverem ocupados.
    pub fn open(data_dir: &Path, webview: &Path) -> (Self, Loaded) {
        let mut store = Self {
            dir: data_dir.to_owned(),
            unread: false,
        };
        let loaded = store.load(webview);
        (store, loaded)
    }

    fn load(&mut self, webview: &Path) -> Loaded {
        let lost = |unsaved| Loaded {
            unsaved,
            problem: Some(ProblemId::SettingsLost),
            ..Loaded::default()
        };
        let path = self.dir.join(FILE);
        let read = insist(|| match fs::read(&path) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            read => read.map(Some),
        });
        match read {
            Ok(Some(data)) => {
                let read = std::str::from_utf8(&data).ok().and_then(Saved::parse);
                if let Some((saved, whole)) = read {
                    self.unread = !whole;
                    let problem = (!whole).then_some(ProblemId::SettingsPart);
                    return finish_old(
                        Loaded {
                            saved,
                            unsaved: !whole,
                            problem,
                        },
                        webview,
                    );
                }
                tracing::warn!("{FILE} não abriu: guardado como {BROKEN}");
                if let Err(err) = fs::rename(&path, free(&self.dir, BROKEN)) {
                    tracing::warn!("guardar o {FILE} estragado: {err}");
                    self.unread = true;
                }
                lost(true)
            }
            Ok(None) => match insist(|| read_items(webview)) {
                Ok((items, false)) if items.is_empty() => Loaded::default(),
                Ok((items, damaged)) => from_items(&items, damaged, webview).unwrap_or(lost(true)),
                Err(err) => {
                    tracing::warn!("ajustes da versão antiga: {err}");
                    let mut loaded = Loaded {
                        problem: Some(ProblemId::SettingsBusy),
                        ..Loaded::default()
                    };
                    loaded.saved.old_unread = true;
                    loaded
                }
            },
            Err(err) => {
                tracing::warn!("ler {FILE}: {err}");
                self.unread = true;
                lost(false)
            }
        }
    }

    /// Grava sem nunca deixar o arquivo pela metade: escreve ao lado e troca.
    pub fn save(&mut self, saved: &Saved) -> io::Result<()> {
        let text = serde_json::to_vec_pretty(saved)?;
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(FILE);
        if self.unread {
            match fs::copy(&path, free(&self.dir, UNREAD)) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
                _ => self.unread = false,
            }
        }
        let new = self.dir.join(NEW);
        let mut file = fs::File::create(&new)?;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        fs::rename(new, path)
    }
}

/// Termina o que ficou pendente da versão antiga numa abertura anterior.
fn finish_old(mut loaded: Loaded, webview: &Path) -> Loaded {
    if loaded.saved.old_unread {
        match insist(|| read_items(webview)) {
            Ok((items, damaged)) => {
                loaded.saved.old_unread = false;
                loaded.unsaved = true;
                if let Some(old) = from_items(&items, damaged, webview) {
                    loaded.saved = loaded.saved.over(old.saved);
                    loaded.problem = loaded.problem.or(old.problem);
                }
            }
            Err(err) => {
                tracing::warn!("ajustes da versão antiga, de novo: {err}");
                loaded.problem = Some(ProblemId::SettingsBusy);
            }
        }
    }
    if let Some(old) = &mut loaded.saved.old_devices {
        old.salts = read_salts(webview);
    }
    loaded
}

fn insist<T>(mut read: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    for _ in 1..TRIES {
        if let Ok(done) = read() {
            return Ok(done);
        }
        std::thread::sleep(PAUSE);
    }
    read()
}

/// Um nome que ainda não existe, pra não gravar por cima de outra cópia. Depois de muitas,
/// a última é trocada.
fn free(dir: &Path, name: &str) -> PathBuf {
    let numbered = (2..10).map(|n| dir.join(format!("{name}-{n}")));
    let mut names = std::iter::once(dir.join(name)).chain(numbered);
    let found = names.find(|path| !path.exists());
    found.unwrap_or_else(|| dir.join(format!("{name}-9")))
}

fn from_items(items: &Items, damaged: bool, webview: &Path) -> Option<Loaded> {
    let (mut saved, whole) = match items.get("jambo.settings") {
        Some(text) => Saved::parse(text)?,
        None => (Saved::default(), true),
    };
    let is = |key: &str, value: &str| items.get(key).is_some_and(|v| v == value);
    saved.members_open = !is("jambo.membros", "fechada");
    saved.strip_open = !is("jambo.faixa", "fechada");
    saved.only_sharing = is("jambo.soQuemCompartilha", "sim");
    let before = items.get("jambo.volumeAntesDoSilencio");
    saved.live_before_mute = before
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default();
    saved.fit();
    let prefs = &mut saved.prefs;
    saved.old_devices = OldDevices::new(
        webview,
        prefs.mic_id.take(),
        prefs.cam_id.take(),
        prefs.speaker_id.take(),
    );
    Some(Loaded {
        saved,
        unsaved: true,
        problem: (damaged || !whole).then_some(ProblemId::SettingsPart),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{legacy::tests::old_profile, settings::Quality};

    #[test]
    fn primeira_abertura_traz_tudo_o_que_a_versao_antiga_salvou() {
        let data = tempfile::tempdir().unwrap();
        let webview = old_profile(&[
            (
                "jambo.settings",
                r#"{"micId":"abc","camQuality":"leve","pttKey":"Mouse4","volumes":{"ana":2.5}}"#,
            ),
            ("jambo.membros", "fechada"),
            ("jambo.faixa", "fechada"),
            ("jambo.soQuemCompartilha", "sim"),
            ("jambo.volumeAntesDoSilencio", r#"{"bia":3}"#),
        ]);
        let (mut store, loaded) = Store::open(data.path(), webview.path());
        let saved = &loaded.saved;
        assert_eq!(saved.prefs.cam_quality, Quality::Leve);
        assert_eq!(saved.prefs.ptt_key, "Mouse4");
        assert_eq!(saved.volume_of("ana"), 2.5);
        assert_eq!(saved.live_before_mute["bia"], 3.0);
        assert_eq!(
            [saved.members_open, saved.strip_open, saved.only_sharing],
            [false, false, true]
        );
        // O id do navegador não serve fora dele.
        assert_eq!(saved.prefs.mic_id, None);
        assert!(loaded.unsaved && saved.old_devices.is_some());

        // Daí em diante vale só o arquivo novo.
        store.save(saved).unwrap();
        let (_, again) = Store::open(data.path(), webview.path());
        assert_eq!(&again.saved, saved);
        assert!(!again.unsaved);
    }

    #[test]
    fn pc_novo_comeca_do_padrao_sem_aviso() {
        let dir = tempfile::tempdir().unwrap();
        let (_, loaded) = Store::open(dir.path(), dir.path());
        assert_eq!(loaded.saved, Saved::default());
        assert!(loaded.problem.is_none() && !loaded.unsaved);
    }

    #[test]
    fn arquivo_estragado_avisa_e_fica_guardado() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(FILE), [0xff, 0, 1]).unwrap();
        let (_, loaded) = Store::open(dir.path(), dir.path());
        assert_eq!(loaded.problem, Some(ProblemId::SettingsLost));
        assert!(dir.path().join(BROKEN).exists());
        let webview = old_profile(&[("jambo.settings", "{cortado")]);
        let other = tempfile::tempdir().unwrap();
        let (_, loaded) = Store::open(other.path(), webview.path());
        assert_eq!(loaded.problem, Some(ProblemId::SettingsLost));
    }

    #[test]
    fn byte_estragado_na_versao_antiga_avisa_e_traz_o_resto() {
        let settings = ("jambo.settings", r#"{"pttKey":"Mouse4"}"#);
        let webview = old_profile(&[settings]);
        let db = webview.path().join("Local Storage").join("leveldb");
        let other = old_profile(&[("jambo.faixa", "fechada")]);
        let from = other.path().join("Local Storage").join("leveldb");
        let mut bytes = fs::read(from.join("000003.log")).unwrap();
        bytes[30] ^= 1;
        fs::write(db.join("000004.log"), &bytes).unwrap();
        let data = tempfile::tempdir().unwrap();
        let (_, loaded) = Store::open(data.path(), webview.path());
        assert_eq!(loaded.problem, Some(ProblemId::SettingsPart));
        assert_eq!(loaded.saved.prefs.ptt_key, "Mouse4");
        assert!(loaded.saved.strip_open);
        assert_eq!(
            fs::read(db.join("000004.log")).unwrap(),
            bytes,
            "lá nada muda"
        );
    }

    #[test]
    fn de_uma_versao_mais_nova_o_desconhecido_fica_e_o_que_nao_deu_tem_copia() {
        let dir = tempfile::tempdir().unwrap();
        let text = r#"{"camQuality":"ultra","novoAjuste":7,"pttKey":"F9"}"#;
        fs::write(dir.path().join(FILE), text).unwrap();
        let (mut store, loaded) = Store::open(dir.path(), dir.path());
        assert_eq!(loaded.problem, Some(ProblemId::SettingsPart));
        assert!(loaded.unsaved);
        store.save(&loaded.saved).unwrap();
        let now = fs::read_to_string(dir.path().join(FILE)).unwrap();
        assert!(now.contains("novoAjuste") && now.contains("F9"));
        let kept = fs::read_to_string(dir.path().join(UNREAD)).unwrap();
        assert_eq!(kept, text);
        let (_, again) = Store::open(dir.path(), dir.path());
        assert!(again.problem.is_none() && !again.unsaved);
    }

    #[test]
    fn gravar_antes_da_lista_de_aparelhos_nao_perde_a_escolha_antiga() {
        let webview = old_profile(&[("jambo.settings", r#"{"micId":"abc"}"#)]);
        let data = tempfile::tempdir().unwrap();
        let (mut store, loaded) = Store::open(data.path(), webview.path());
        store.save(&loaded.saved).unwrap();
        let (_, again) = Store::open(data.path(), webview.path());
        assert_eq!(again.saved, loaded.saved, "com os mesmos sais");
        let old = again.saved.old_devices.unwrap();
        assert_eq!(old.mic.as_deref(), Some("abc"));
    }

    #[cfg(windows)]
    #[test]
    fn versao_antiga_ocupada_na_primeira_abertura_e_lida_na_seguinte() {
        use std::os::windows::fs::OpenOptionsExt;
        let webview = old_profile(&[(
            "jambo.settings",
            r#"{"pttKey":"Mouse4","micVolume":0.5,"micId":"abc"}"#,
        )]);
        let db = webview.path().join("Local Storage").join("leveldb");
        let mut options = fs::OpenOptions::new();
        let held = options.read(true).share_mode(0);
        let held = held.open(db.join("000003.log")).unwrap();
        let data = tempfile::tempdir().unwrap();
        let (mut store, mut loaded) = Store::open(data.path(), webview.path());
        assert_eq!(loaded.problem, Some(ProblemId::SettingsBusy));
        loaded.saved.prefs.mic_volume = 1.5;
        store.save(&loaded.saved).unwrap();
        drop(held);
        let (mut store, again) = Store::open(data.path(), webview.path());
        assert!(again.problem.is_none() && again.unsaved);
        assert_eq!(again.saved.prefs.ptt_key, "Mouse4");
        assert_eq!(again.saved.prefs.mic_volume, 1.5, "o que já mudou fica");
        assert!(again.saved.old_devices.is_some());
        store.save(&again.saved).unwrap();
        let (_, last) = Store::open(data.path(), webview.path());
        assert!(!last.saved.old_unread && !last.unsaved);
    }

    #[cfg(windows)]
    #[test]
    fn arquivo_ocupado_espera_e_nunca_e_perdido() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut good = Saved::default();
        good.volumes.insert("ana".into(), 2.5);
        Store::open(dir.path(), dir.path()).0.save(&good).unwrap();
        let path = dir.path().join(FILE);
        let hold = || {
            let mut options = fs::OpenOptions::new();
            options.read(true).share_mode(0).open(&path).unwrap()
        };

        // Solto a tempo: abre normalmente.
        let held = hold();
        let free = std::thread::spawn(move || {
            std::thread::sleep(PAUSE * 3);
            drop(held);
        });
        let (_, loaded) = Store::open(dir.path(), dir.path());
        free.join().unwrap();
        assert_eq!((&loaded.saved, loaded.problem), (&good, None));

        // Preso o tempo todo: avisa, e nada é gravado por cima sem cópia.
        let held = hold();
        let (mut store, loaded) = Store::open(dir.path(), dir.path());
        assert_eq!(loaded.problem, Some(ProblemId::SettingsLost));
        assert!(!loaded.unsaved);
        assert!(store.save(&loaded.saved).is_err());
        drop(held);
        store.save(&loaded.saved).unwrap();
        let kept = fs::read_to_string(dir.path().join(UNREAD)).unwrap();
        assert_eq!(Saved::parse(&kept).unwrap(), (good, true));
        let (_, again) = Store::open(dir.path(), dir.path());
        assert_eq!(again.saved, Saved::default());
    }
}
