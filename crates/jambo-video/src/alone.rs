//! As threads de vídeo: acabar bem, e nunca prender quem manda acabar.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError},
    thread::JoinHandle,
    time::Duration,
};

use crate::error::{Result, VideoError};

/// O maior tempo que soltar um vídeo pode prender quem soltou. Passou disso, a thread está
/// presa dentro do Windows: ela solta tudo sozinha quando ele devolver.
const END_PATIENCE: Duration = Duration::from_millis(1_500);

pub(crate) struct Alone {
    thread: Option<JoinHandle<()>>,
    /// Nunca recebe nada: só fecha, quando a thread já soltou tudo.
    done: Receiver<()>,
}

impl Alone {
    /// `doing` é o que dizer se o Windows não der a thread.
    pub fn start(
        name: &str,
        doing: &'static str,
        work: impl FnOnce() + Send + 'static,
    ) -> Result<Self> {
        let (running, done) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // Declarado antes, solto por último: `work` leva a fonte junto quando acaba.
                let _running = running;
                work();
            })
            .map_err(|_| VideoError::Stuck(doing))?;
        Ok(Self {
            thread: Some(thread),
            done,
        })
    }

    /// Espera acabar, depois de pedir. De dentro da própria thread (alguém soltou o vídeo num
    /// aviso) não espera: ela já viu o pedido, e acaba quando o aviso voltar.
    pub fn finish(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        thread.thread().unpark();
        if thread.thread().id() == std::thread::current().id() {
            return;
        }
        match self.done.recv_timeout(END_PATIENCE) {
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!("o vídeo não parou a tempo; vai acabar sozinho");
            }
            _ => {
                let _ = thread.join();
            }
        }
    }
}
