//! O que o app pede pro Windows abrir: uma pasta, um arquivo marcado, uma página das
//! Configurações.

use std::{io, os::windows::process::CommandExt, path::Path, process::Command};

/// Páginas das Configurações que o app abre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Clock,
    Microphone,
    Camera,
}

pub fn open_page(page: Page) -> io::Result<()> {
    explorer(match page {
        Page::Clock => "ms-settings:dateandtime",
        Page::Microphone => "ms-settings:privacy-microphone",
        Page::Camera => "ms-settings:privacy-webcam",
    })
}

/// Abre uma pasta. Se ela não existe, é erro: sozinho, o Explorador abriria Documentos.
pub fn open_folder(path: &Path) -> io::Result<()> {
    if !path.is_dir() {
        return Err(io::ErrorKind::NotFound.into());
    }
    explorer(&format!("\"{}\"", path.display()))
}

/// Abre a pasta com o arquivo já marcado.
pub fn reveal(path: &Path) -> io::Result<()> {
    // As aspas vão só em volta do caminho, e não do argumento todo.
    explorer(&format!("/select,\"{}\"", path.display()))
}

fn explorer(argument: &str) -> io::Result<()> {
    // Ele devolve erro mesmo quando dá certo: só interessa se abriu.
    Command::new("explorer")
        .raw_arg(argument)
        .spawn()
        .map(|_| ())
}

/// `10.0.26100`.
pub fn windows_version() -> String {
    let v = windows_version::OsVersion::current();
    format!("{}.{}.{}", v.major, v.minor, v.build)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasta_que_nao_existe_nao_abre_outra() {
        assert!(open_folder(Path::new("Z:\\nao\\existe")).is_err());
        assert!(windows_version().starts_with("10.0."));
    }
}
