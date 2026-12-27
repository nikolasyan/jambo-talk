//! O que o programa pede do Windows em volta: área de transferência, escolha de arquivo,
//! pastas, tecla de falar. Atrás de um trait, pra teste nenhum mexer no PC de ninguém.

use std::{
    ffi::OsString,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
    time::{Duration, SystemTime},
};

use base64::{prelude::BASE64_STANDARD, Engine as _};
use jambo_app::{net::WindowsPage, KeyError};
use jambo_core::{config::MAX_BANNER_BYTES, motion, sounds, Blob};
use jambo_media::clip::{self, ClipError};
use jambo_pc::{
    adapters, diagnostics,
    keys::{self, Keys},
    photo::{self, Files, PhotoError},
    shell::{self, Page},
};
use jambo_ui::{Moving, Photo, PhotoTrouble, SoundTrouble};
use windows::{
    core::GUID,
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{
            FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_RoamingAppData,
            SHGetKnownFolderPath, KF_FLAG_DEFAULT,
        },
    },
};

use crate::metrics::utc;

/// O maior lado de uma foto nas telas.
const PHOTO: u32 = 256;
/// O de um banner. Só um fica aberto por vez.
const BANNER: u32 = 1024;

/// A tecla de falar. Uma por vez, e pode demorar.
pub trait Board: Send {
    fn hold(&self, key: &str) -> Result<(), KeyError>;
    fn release(&self) -> Result<(), String>;
    /// A resposta vem por quem ouve a tecla.
    fn check(&self);
}

pub type OnKey = Box<dyn Fn(bool) + Send>;

/// Tudo aqui pode demorar: chame fora da thread das telas.
pub trait Pc: Send + Sync {
    fn copy(&self, text: &str) -> Result<(), String>;
    /// `None` se a pessoa desistiu. O último são os quadros, se a foto se mexe.
    fn pick_photo(&self) -> Result<Option<(String, Photo, Option<Blob>)>, PhotoTrouble>;
    /// O mesmo, pro banner do perfil.
    fn pick_banner(&self) -> Result<Option<(String, Photo)>, PhotoTrouble>;
    /// Um som pro grupo, já cortado e compactado.
    fn pick_sound(&self) -> Result<Option<Blob>, SoundTrouble>;
    fn open_logs(&self, logs: &Path) -> Result<(), String>;
    fn open_page(&self, page: WindowsPage) -> Result<(), String>;
    /// Grava o diagnóstico e mostra onde ficou. Devolve o nome do arquivo.
    fn export(&self, logs: &Path, summary: &str, secrets: &[&str]) -> Result<String, String>;
    fn board(&self, on_key: OnKey) -> Result<Box<dyn Board>, KeyError>;
}

/// O de verdade.
#[derive(Default)]
pub struct Windows {
    /// A janela do app, dona das que ele abre.
    pub window: AtomicIsize,
}

impl Windows {
    fn choose(&self, title: &str, files: Files) -> Result<Option<PathBuf>, String> {
        let owner = Some(self.window.load(Relaxed)).filter(|window| *window != 0);
        photo::choose(owner, title, files)
    }

    fn pick(
        &self,
        title: &str,
        make: impl Fn(&Path) -> Result<(String, Option<Blob>), PhotoError>,
        open: fn(&str) -> Option<Photo>,
    ) -> Result<Option<(String, Photo, Option<Blob>)>, PhotoTrouble> {
        let chosen = self.choose(title, Files::Images).map_err(|err| {
            tracing::warn!("a janela de escolher a imagem não abriu: {err}");
            PhotoTrouble::Window
        })?;
        let Some(path) = chosen else {
            return Ok(None);
        };
        let (url, motion) = make(&path).map_err(|err| {
            tracing::warn!("a imagem escolhida não serviu: {err}");
            match err {
                PhotoError::NotAnImage => PhotoTrouble::NotAnImage,
                PhotoError::TooBig => PhotoTrouble::TooBig,
                PhotoError::Unreadable(_) => PhotoTrouble::Unreadable,
            }
        })?;
        // O motivo já foi pro log.
        let photo = open(&url).ok_or(PhotoTrouble::Unreadable)?;
        Ok(Some((url, photo, motion)))
    }
}

/// Os tamanhos tentados pra um som de entrada ou saída, em bits por segundo, até caber.
const BITRATES: [u32; 3] = [64_000, 48_000, 32_000];

/// Do arquivo ao que vai pros amigos. O só deste PC sai no mesmo formato.
fn group_sound(file: &Path) -> Result<Blob, SoundTrouble> {
    let trouble = |err: ClipError| {
        tracing::warn!("o som escolhido não serviu: {err}");
        match err {
            ClipError::NotASound => SoundTrouble::NotASound,
            ClipError::Silent => SoundTrouble::Silent,
            ClipError::Unreadable(_) => SoundTrouble::Unreadable,
            ClipError::Codec(_) => SoundTrouble::Failed,
        }
    };
    let samples = clip::read(file).and_then(|all| clip::trim(&all));
    let samples = samples.map_err(trouble)?;
    for bitrate in BITRATES {
        let packets = clip::encode(&samples, bitrate).map_err(|e| trouble(e.into()))?;
        if let Some(pack) = sounds::pack(packets.iter().map(Vec::as_slice)) {
            return Ok(pack);
        }
    }
    tracing::warn!("o som escolhido não coube nem no menor tamanho");
    Err(SoundTrouble::Failed)
}

impl Pc for Windows {
    fn copy(&self, text: &str) -> Result<(), String> {
        clipboard_win::set_clipboard_string(text).map_err(|e| e.to_string())
    }

    fn pick_photo(&self) -> Result<Option<(String, Photo, Option<Blob>)>, PhotoTrouble> {
        self.pick("Escolha a sua foto", photo::avatar, open_photo)
    }

    fn pick_banner(&self) -> Result<Option<(String, Photo)>, PhotoTrouble> {
        let make = |file: &Path| Ok((photo::banner(file, MAX_BANNER_BYTES)?, None));
        let picked = self.pick("Escolha o seu banner", make, open_banner)?;
        Ok(picked.map(|(url, photo, _)| (url, photo)))
    }

    fn pick_sound(&self) -> Result<Option<Blob>, SoundTrouble> {
        let chosen = self.choose("Escolha o som", Files::Sounds);
        let chosen = chosen.map_err(|err| {
            tracing::warn!("a janela de escolher o som não abriu: {err}");
            SoundTrouble::Window
        })?;
        chosen.map(|file| group_sound(&file)).transpose()
    }

    fn open_logs(&self, logs: &Path) -> Result<(), String> {
        // Quem apagou a pasta vê uma vazia, e não um erro.
        std::fs::create_dir_all(logs).map_err(|e| e.to_string())?;
        shell::open_folder(logs).map_err(|e| e.to_string())
    }

    fn open_page(&self, page: WindowsPage) -> Result<(), String> {
        let page = match page {
            WindowsPage::Clock => Page::Clock,
            WindowsPage::MicPrivacy => Page::Microphone,
        };
        shell::open_page(page).map_err(|e| e.to_string())
    }

    fn export(&self, logs: &Path, summary: &str, secrets: &[&str]) -> Result<String, String> {
        let downloads = folder(&FOLDERID_Downloads).ok_or("não achei a pasta Downloads")?;
        let path = diagnostics::export(logs, &downloads, summary, secrets);
        let path = path.map_err(|e| e.to_string())?;
        if let Err(err) = shell::reveal(&path) {
            // O arquivo está lá, e a tela diz o nome dele.
            tracing::warn!("não abri a pasta do diagnóstico: {err}");
        }
        let name = path.file_name().unwrap_or(path.as_os_str());
        Ok(name.to_string_lossy().into_owned())
    }

    fn board(&self, on_key: OnKey) -> Result<Box<dyn Board>, KeyError> {
        Ok(Box::new(Keys::start(on_key).map_err(key_error)?))
    }
}

fn key_error(error: keys::KeyError) -> KeyError {
    use keys::KeyError as Theirs;
    match error {
        Theirs::Taken => KeyError::Taken,
        Theirs::Unknown => KeyError::Unknown,
        Theirs::NoAnswer => KeyError::NoAnswer,
        Theirs::Other(text) => KeyError::Other(text),
    }
}

impl Board for Keys {
    fn hold(&self, key: &str) -> Result<(), KeyError> {
        Keys::hold(self, key).map_err(key_error)
    }

    fn release(&self) -> Result<(), String> {
        Keys::release(self).map_err(|e| e.to_string())
    }

    fn check(&self) {
        Keys::check(self);
    }
}

/// O começo do diagnóstico: o que as regras não sabem deste PC.
pub fn describe(version: &str, card: &str, rest: &str) -> String {
    let cores = std::thread::available_parallelism().map_or(0, |n| n.get());
    format!(
        "Jambo Talk {version}\nWindows {}\nPlaca de vídeo: {card}\nProcessador: {cores} núcleos\nPlacas de rede ligadas:\n{}\nGravado em {}\n\n{rest}\n",
        shell::windows_version(),
        adapters::describe(),
        utc(SystemTime::now()),
    )
}

/// 16 bytes sorteados pelo Windows.
pub fn random() -> Option<[u8; 16]> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes)
        .map_err(|err| tracing::error!("o Windows não sorteou o código: {err}"))
        .ok()?;
    Some(bytes)
}

/// Abre a foto de um perfil (`data:image/jpeg;base64,...`), reduzida pro tamanho das telas.
pub fn open_photo(url: &str) -> Option<Photo> {
    open_up_to(url, PHOTO)
}

/// O mesmo, pro banner.
pub fn open_banner(url: &str) -> Option<Photo> {
    open_up_to(url, BANNER)
}

/// Os quadros de uma foto que se mexe. Com um quebrado, ela fica parada.
pub fn open_motion(pack: &Blob) -> Option<Moving> {
    let frames = motion::frames(pack)?.into_iter();
    let frames = frames.map(|(ms, jpeg)| {
        let time = Duration::from_millis(ms.into());
        Some((time, open_image(jpeg, motion::SIDE)?))
    });
    Moving::new(frames.collect::<Option<_>>()?)
}

fn open_up_to(url: &str, side: u32) -> Option<Photo> {
    let (_, text) = url.split_once(";base64,")?;
    open_image(&BASE64_STANDARD.decode(text).ok()?, side)
}

fn open_image(bytes: &[u8], side: u32) -> Option<Photo> {
    let picture = photo::open(bytes)
        .map_err(|err| tracing::warn!("uma foto não abriu: {err}"))
        .ok()?;
    let (width, height, rgba) = shrink(picture.width, picture.height, picture.rgba, side);
    Photo::new(width, height, rgba)
}

/// Pula pontos até caber. As do app já vêm com 128 pontos: isto é pra quem mandar outra coisa.
fn shrink(width: u32, height: u32, rgba: Vec<u8>, side: u32) -> (u32, u32, Vec<u8>) {
    let step = width.max(height).div_ceil(side).max(1);
    if step == 1 {
        return (width, height, rgba);
    }
    let (w, h) = (width.div_ceil(step), height.div_ceil(step));
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let at = (y * width as usize + x) * step as usize * 4;
            out.extend_from_slice(&rgba[at..at + 4]);
        }
    }
    (w, h, out)
}

fn folder(id: &GUID) -> Option<PathBuf> {
    // SAFETY: o Windows aloca o texto, e ele é solto aqui depois de copiado.
    unsafe {
        let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let text = path.to_string();
        CoTaskMemFree(Some(path.0.cast()));
        Some(PathBuf::from(text.ok()?))
    }
}

/// O nome desta versão de teste, que `testes/primeira-chamada/montar.sh` grava no programa ao
/// compilar. No app de verdade, `None`.
pub const TEST: Option<&str> = option_env!("JAMBO_TESTE");

/// A versão que o app mostra em Ajustes, no registro e no diagnóstico.
pub const VERSION: &str = match TEST {
    Some(test) => test,
    None => env!("CARGO_PKG_VERSION"),
};

/// A pasta que o programa deve usar no lugar da de verdade: a de `JAMBO_DATA_DIR` ou, no app de
/// teste, `dados`, ao lado do executável. `Ok(None)` é a de verdade. No app de teste ela nunca
/// serve: sem saber onde o executável está, ele não abre.
fn apart(
    asked: Option<OsString>,
    test: bool,
    exe: impl FnOnce() -> Option<PathBuf>,
) -> Result<Option<PathBuf>, ()> {
    if let Some(dir) = asked {
        return Ok(Some(dir.into()));
    }
    if !test {
        return Ok(None);
    }
    let dir = exe().and_then(|exe| Some(exe.parent()?.join("dados")));
    dir.map(Some).ok_or(())
}

/// A pasta que pediram, nos testes com dois apps no mesmo PC.
pub fn asked_dir() -> Option<OsString> {
    std::env::var_os("JAMBO_DATA_DIR").filter(|dir| !dir.is_empty())
}

fn apart_here() -> Result<Option<PathBuf>, ()> {
    apart(asked_dir(), TEST.is_some(), || std::env::current_exe().ok())
}

/// A trava de um app só. A do app de teste é de cada pasta: abrir um novo não mostra a janela de um
/// antigo que ficou na bandeja, nem a do instalado.
pub fn lock(id: &str, data_dir: &Path) -> String {
    lock_of(id, TEST.is_some(), data_dir)
}

fn lock_of(id: &str, test: bool, data_dir: &Path) -> String {
    if !test {
        return id.to_owned();
    }
    // A mesma pasta pode vir em maiúsculas ou minúsculas. O nome da trava não aceita barras.
    let mut hash = DefaultHasher::new();
    data_dir.to_string_lossy().to_lowercase().hash(&mut hash);
    format!("{id}.teste.{:016x}", hash.finish())
}

/// A pasta onde ficam os ajustes, a chave e os logs: a mesma da v0.1.3.
pub fn data_dir(id: &str) -> Option<PathBuf> {
    match apart_here().ok()? {
        Some(dir) => Some(dir),
        None => folder(&FOLDERID_RoamingAppData).map(|dir| dir.join(id)),
    }
}

/// Onde a v0.1.3 guardava os ajustes. Fora da pasta de verdade, uma que não existe: um teste
/// não pode ler os de verdade.
pub fn old_settings(id: &str) -> PathBuf {
    let base = match apart_here() {
        Ok(None) => folder(&FOLDERID_LocalAppData).map(|dir| dir.join(id)),
        Ok(dir) => dir,
        Err(()) => None,
    };
    base.unwrap_or_default().join("EBWebView").join("Default")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foto_grande_cabe_nas_telas() {
        let (width, height) = (600, 300);
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|i| [(i % width / 100) as u8, (i / width / 100) as u8, 0, 255])
            .collect();
        let (w, h, small) = shrink(width, height, rgba, PHOTO);
        assert_eq!((w, h), (200, 100));
        assert_eq!(small.len(), 200 * 100 * 4);
        // O ponto do canto de baixo, à direita.
        assert_eq!(small[small.len() - 4..], [5, 2, 0, 255]);
        assert_eq!(shrink(1, 1, vec![9; 4], PHOTO), (1, 1, vec![9; 4]));
    }

    #[test]
    fn um_gif_vira_foto_que_se_mexe_e_abre_nas_telas() {
        // Um ponto vermelho e um verde, 100 ms cada.
        let frame = |pixel: u8| {
            let mut out = vec![0x21, 0xf9, 4, 0, 10, 0, 0, 0];
            out.extend([0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, pixel, 1, 0]);
            out
        };
        let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0\xff\0\0\0\xff\0".to_vec();
        gif.extend([frame(0x44), frame(0x4c)].concat());
        gif.push(0x3b);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("foto.gif");
        std::fs::write(&file, gif).unwrap();
        let (url, motion) = photo::avatar(&file).unwrap();
        assert!(open_photo(&url).is_some());
        assert!(open_motion(&motion.expect("dois quadros")).is_some());
        assert!(open_motion(&Blob::from(vec![1, 2, 3])).is_none());
    }

    #[test]
    fn um_arquivo_vira_som_do_grupo_ou_diz_o_motivo() {
        let dir = tempfile::tempdir().unwrap();
        let wav = |name: &str, volume: f32| {
            let samples = (0..48_000 * 5).map(|n| (n as f32 * 0.06).sin() * volume);
            let pcm: Vec<u8> = samples
                .flat_map(|s| ((s * 32_000.0) as i16).to_le_bytes())
                .collect();
            let mut out = b"RIFF".to_vec();
            out.extend((36 + pcm.len() as u32).to_le_bytes());
            out.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            out.extend(48_000_u32.to_le_bytes());
            out.extend(96_000_u32.to_le_bytes());
            out.extend(b"\x02\0\x10\0data");
            out.extend((pcm.len() as u32).to_le_bytes());
            out.extend(pcm);
            let file = dir.path().join(name);
            std::fs::write(&file, out).unwrap();
            file
        };
        let sound = group_sound(&wav("som.wav", 0.5)).unwrap();
        let packets = sounds::packets(&sound).expect("os amigos aceitam");
        assert_eq!(packets.len(), sounds::MAX_PACKETS, "cortado em 3 s");
        let silent = group_sound(&wav("quieto.wav", 0.0));
        assert_eq!(silent, Err(SoundTrouble::Silent));
        let text = dir.path().join("texto.mp3");
        std::fs::write(&text, "isto não é um som").unwrap();
        assert_eq!(group_sound(&text), Err(SoundTrouble::NotASound));
        let gone = group_sound(&dir.path().join("sumiu.mp3"));
        assert_eq!(gone, Err(SoundTrouble::Unreadable));
    }

    #[test]
    fn o_que_nao_e_foto_nao_abre() {
        assert!(open_photo("oi").is_none());
        assert!(open_photo("data:image/jpeg;base64,!!!").is_none());
        assert!(open_photo("data:image/jpeg;base64,AAAA").is_none());
    }

    #[test]
    fn o_app_de_teste_aberto_direto_usa_a_pasta_ao_lado_dele() {
        let exe = || Some(PathBuf::from(r"D:\teste\jambo-teste.exe"));
        let beside = Some(PathBuf::from(r"D:\teste\dados"));
        assert_eq!(apart(None, true, exe), Ok(beside));
        assert_eq!(apart(None, true, || None), Err(()), "melhor não abrir");
        let asked = Some(OsString::from(r"E:\outra"));
        let there = Ok(Some(PathBuf::from(r"E:\outra")));
        assert_eq!(apart(asked.clone(), true, exe), there);
        // O instalado não muda: a pasta de verdade, ou a que pedirem.
        assert_eq!(apart(None, false, exe), Ok(None));
        assert_eq!(apart(asked, false, exe), there);
    }

    #[test]
    fn a_trava_do_app_de_teste_e_de_cada_pasta() {
        let id = "com.exemplo.app";
        let lock = |test, dir: &str| lock_of(id, test, Path::new(dir));
        let old = lock(true, r"D:\antiga\dados");
        assert_ne!(old, lock(true, r"D:\nova\dados"));
        assert_eq!(old, lock(true, r"d:\Antiga\dados"));
        assert!(old.starts_with(id) && old != id && !old.contains('\\'));
        // O instalado não muda: um só por PC.
        assert_eq!(lock(false, r"D:\antiga\dados"), id);
        assert_eq!(lock(false, r"D:\nova\dados"), id);
    }

    #[test]
    fn sem_ser_de_teste_a_versao_e_a_do_projeto() {
        assert_eq!(VERSION, TEST.unwrap_or(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn o_resumo_diz_o_windows_e_a_placa() {
        let text = describe("9.9.9", "Placa X", "o resto");
        for part in ["9.9.9", "Windows 10.0.", "Placa X", "o resto"] {
            assert!(text.contains(part), "{text}");
        }
    }
}
