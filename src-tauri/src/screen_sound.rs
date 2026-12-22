//! O som da tela compartilhada, do Windows até a página.
//!
//! O `jambo-media` captura; aqui o som vira bytes e vai por um canal do Tauri. A página
//! põe ele na chamada. Só há uma captura por vez, como só há uma tela.

use std::sync::Mutex;

use jambo_media::{
    loopback::{Capture, Source},
    pcm,
};
use tauri::ipc::{Channel, Response};

use crate::processes::{sound_of_window, webview, WindowSound};

/// O som dessa janela traria a voz da galera. A página reconhece este texto e deixa a
/// tela muda, em vez de tentar pelo WebView2.
const APP_WINDOW: &str = "janela-do-app";

static CURRENT: Mutex<Current> = Mutex::new(Current {
    newest: 0,
    capture: None,
});

struct Current {
    /// O maior número que a página já usou. Eles só crescem: um pedido menor que este
    /// ficou preso no caminho, e a página já desistiu dele.
    newest: u64,
    capture: Option<Capture>,
}

impl Current {
    /// Esse pedido ainda vale? Se vale, passa a ser o mais novo.
    fn accept(&mut self, id: u64) -> bool {
        let fresh = id > self.newest;
        self.newest = self.newest.max(id);
        fresh
    }
}

/// Liga a captura e volta quando ela abriu. `window` é o número da janela no Windows;
/// sem ele, vai o som do PC inteiro menos o do WebView2, que é a voz da galera.
pub fn start(id: u64, window: Option<isize>, sound: Channel<Response>) -> Result<(), String> {
    let source = match window {
        // O WebView2, e não este processo: o Windows só tira os filhos diretos do que a gente
        // aponta, e a voz sai de um neto nosso (medido, ADR 0015).
        None => Source::AllExcept(
            webview().ok_or("não achei o WebView2 do app: a voz da galera iria junto")?,
        ),
        // Conferido aqui também: a página pode ter perguntado antes de algo mudar.
        Some(window) => match sound_of_window(window).ok_or("essa janela não existe mais")? {
            WindowSound::App => return Err(APP_WINDOW.into()),
            WindowSound::Program(pid) => Source::Only(pid),
        },
    };
    let mut current = CURRENT.lock().unwrap();
    if !current.accept(id) {
        return Err("a página já desistiu desta captura".into());
    }
    // A anterior desliga antes de a nova abrir.
    current.capture = None;
    current.capture = Some(Capture::start(source, move |chunk| {
        sound.send(Response::new(pcm::to_bytes(chunk))).is_ok()
    })?);
    tracing::info!("som da tela pelo Rust: {source:?}");
    Ok(())
}

/// Desliga a captura `id`, mesmo que ela ainda nem tenha começado. Se outra já tomou o
/// lugar, não mexe nela.
pub fn stop(id: u64) {
    let mut current = CURRENT.lock().unwrap();
    if id >= current.newest {
        current.newest = id;
        current.capture = None;
    }
}

/// Desliga o que houver: a página recarregou.
pub fn stop_all() {
    CURRENT.lock().unwrap().capture = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pedido_que_a_pagina_ja_largou_nao_abre() {
        let mut current = Current {
            newest: 5,
            capture: None,
        };
        assert_eq!(
            [4, 5, 7, 6].map(|id| current.accept(id)),
            [false, false, true, false]
        );
    }
}
