//! O que toda thread de som precisa: acabar bem e não ficar esperando o processador.

use std::thread::JoinHandle;

/// Espera a thread acabar. Se quem pede é ela mesma (alguém soltou o som de dentro de um
/// aviso), não espera: ela já viu o pedido e acaba sozinha.
pub(crate) fn join(thread: JoinHandle<()>) {
    thread.thread().unpark();
    if thread.thread().id() != std::thread::current().id() {
        let _ = thread.join();
    }
}

/// Pede ao Windows pra não deixar esta thread esperando quando um jogo ocupa o processador.
/// Vale até soltar, na mesma thread.
pub(crate) struct Fast {
    #[cfg(windows)]
    handle: Option<windows::Win32::Foundation::HANDLE>,
}

impl Fast {
    #[cfg(windows)]
    pub fn start() -> Self {
        use windows::{core::w, Win32::System::Threading::AvSetMmThreadCharacteristicsW};
        let mut task = 0;
        // SAFETY: vale pra esta thread, e é desfeito nela mesma.
        let handle = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task) };
        if let Err(err) = &handle {
            tracing::warn!("a thread do som ficou sem prioridade: {err}");
        }
        Self {
            handle: handle.ok(),
        }
    }

    #[cfg(not(windows))]
    pub fn start() -> Self {
        Self {}
    }
}

#[cfg(windows)]
impl Drop for Fast {
    fn drop(&mut self) {
        use windows::Win32::System::Threading::AvRevertMmThreadCharacteristics;
        if let Some(handle) = self.handle {
            // SAFETY: ver `start`.
            let _ = unsafe { AvRevertMmThreadCharacteristics(handle) };
        }
    }
}
