//! O que o programa pede do Windows em volta: área de transferência, escolha de arquivo,
//! pastas, tecla de falar. Atrás de um trait, pra teste nenhum mexer no PC de ninguém.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicIsize, Ordering::Relaxed},
    time::SystemTime,
};

use base64::{prelude::BASE64_STANDARD, Engine as _};
use jambo_app::{net::WindowsPage, KeyError};
use jambo_pc::{
    diagnostics,
    keys::{self, Keys},
    photo::{self, PhotoError},
    shell::{self, Page},
};
use jambo_ui::{Photo, PhotoTrouble};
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
    /// `None` se a pessoa desistiu.
    fn pick_photo(&self) -> Result<Option<(String, Photo)>, PhotoTrouble>;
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

impl Pc for Windows {
    fn copy(&self, text: &str) -> Result<(), String> {
        clipboard_win::set_clipboard_string(text).map_err(|e| e.to_string())
    }

    fn pick_photo(&self) -> Result<Option<(String, Photo)>, PhotoTrouble> {
        let owner = Some(self.window.load(Relaxed)).filter(|window| *window != 0);
        let chosen = photo::choose(owner).map_err(|err| {
            tracing::warn!("a janela de escolher a foto não abriu: {err}");
            PhotoTrouble::Window
        })?;
        let Some(path) = chosen else {
            return Ok(None);
        };
        let url = photo::avatar(&path).map_err(|err| {
            tracing::warn!("a foto escolhida não serviu: {err}");
            match err {
                PhotoError::NotAnImage => PhotoTrouble::NotAnImage,
                PhotoError::TooBig => PhotoTrouble::TooBig,
                PhotoError::Unreadable(_) => PhotoTrouble::Unreadable,
            }
        })?;
        // O motivo já foi pro log.
        let photo = open_photo(&url).ok_or(PhotoTrouble::Unreadable)?;
        Ok(Some((url, photo)))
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
        "Jambo Talk {version}\nWindows {}\nPlaca de vídeo: {card}\nProcessador: {cores} núcleos\nGravado em {}\n\n{rest}\n",
        shell::windows_version(),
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
    let (_, text) = url.split_once(";base64,")?;
    let bytes = BASE64_STANDARD.decode(text).ok()?;
    let picture = photo::open(&bytes)
        .map_err(|err| tracing::warn!("uma foto não abriu: {err}"))
        .ok()?;
    let (width, height, rgba) = shrink(picture.width, picture.height, picture.rgba);
    Photo::new(width, height, rgba)
}

/// Pula pontos até caber. As do app já vêm com 128 pontos: isto é pra quem mandar outra coisa.
fn shrink(width: u32, height: u32, rgba: Vec<u8>) -> (u32, u32, Vec<u8>) {
    let step = width.max(height).div_ceil(PHOTO).max(1);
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

/// A pasta onde ficam os ajustes, a chave e os logs: a mesma da v0.1.3.
pub fn data_dir(id: &str) -> Option<PathBuf> {
    match std::env::var_os("JAMBO_DATA_DIR") {
        Some(dir) => Some(dir.into()),
        None => folder(&FOLDERID_RoamingAppData).map(|dir| dir.join(id)),
    }
}

/// Onde a v0.1.3 guardava os ajustes. Com `JAMBO_DATA_DIR`, uma pasta que não existe: um teste
/// não pode ler os de verdade.
pub fn old_settings(id: &str) -> PathBuf {
    let base = match std::env::var_os("JAMBO_DATA_DIR") {
        Some(dir) => Some(PathBuf::from(dir)),
        None => folder(&FOLDERID_LocalAppData).map(|dir| dir.join(id)),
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
        let (w, h, small) = shrink(width, height, rgba);
        assert_eq!((w, h), (200, 100));
        assert_eq!(small.len(), 200 * 100 * 4);
        // O ponto do canto de baixo, à direita.
        assert_eq!(small[small.len() - 4..], [5, 2, 0, 255]);
        assert_eq!(shrink(1, 1, vec![9; 4]), (1, 1, vec![9; 4]));
    }

    #[test]
    fn o_que_nao_e_foto_nao_abre() {
        assert!(open_photo("oi").is_none());
        assert!(open_photo("data:image/jpeg;base64,!!!").is_none());
        assert!(open_photo("data:image/jpeg;base64,AAAA").is_none());
    }

    #[test]
    fn o_resumo_diz_o_windows_e_a_placa() {
        let text = describe("9.9.9", "Placa X", "o resto");
        for part in ["9.9.9", "Windows 10.0.", "Placa X", "o resto"] {
            assert!(text.contains(part), "{text}");
        }
    }
}
