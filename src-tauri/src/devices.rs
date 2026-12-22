//! Percebe quando o microfone padrão do Windows muda.
//!
//! O som que sai pela saída padrão acompanha a troca sozinho, mas um microfone já
//! aberto continua no aparelho de antes, e a página não fica sabendo. Aqui uma
//! thread olha qual é o padrão e avisa o front, que abre o novo.

use std::time::Duration;

/// Evento com o aviso, sem dados. O mesmo nome de `src/lib/api/events.ts`.
pub const DEFAULT_MIC_CHANGED: &str = "default_mic_changed";

/// Perguntar custa pouco, e trocar de aparelho é raro.
const EVERY: Duration = Duration::from_secs(2);

/// Liga a thread que fica de olho. `changed` roda a cada troca, e `failed` se ela não
/// tiver como saber das trocas.
pub fn watch(changed: impl Fn() + Send + 'static, failed: impl Fn() + Send + 'static) {
    let spawned = std::thread::Builder::new()
        .name("microfone-padrao".into())
        .spawn(move || {
            if let Err(err) = imp::run(EVERY, &changed) {
                tracing::warn!("não consigo acompanhar o microfone padrão: {err}");
                failed();
            }
        });
    if let Err(err) = spawned {
        tracing::warn!("não consegui ligar a thread do microfone padrão: {err}");
    }
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;

    use windows::Win32::{
        Media::Audio::{eCapture, eConsole, IMMDeviceEnumerator, MMDeviceEnumerator},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
        },
    };

    pub fn run(every: Duration, changed: &dyn Fn()) -> windows::core::Result<()> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let mut current = default_mic(&devices);
        loop {
            std::thread::sleep(every);
            let now = default_mic(&devices);
            if now == current {
                continue;
            }
            // Sem nenhum, não há o que abrir: espera aparecer um.
            if now.is_some() {
                tracing::info!("o microfone padrão do Windows mudou");
                changed();
            }
            current = now;
        }
    }

    /// Id do microfone padrão, ou `None` se não há nenhum.
    fn default_mic(devices: &IMMDeviceEnumerator) -> Option<String> {
        unsafe {
            let id = devices
                .GetDefaultAudioEndpoint(eCapture, eConsole)
                .ok()?
                .GetId()
                .ok()?;
            let text = id.to_string().ok();
            CoTaskMemFree(Some(id.0 as *const _));
            text
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn run(_every: std::time::Duration, _changed: &dyn Fn()) -> Result<(), String> {
        Ok(())
    }
}
