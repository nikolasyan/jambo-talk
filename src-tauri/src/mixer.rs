//! Nome e ícone do Jambo Talk no mixer de volume do Windows.
//!
//! O som da chamada não sai do processo do Jambo Talk, e sim dos processos
//! do WebView2 que ele abre por dentro. Por isso o mixer do Windows mostrava
//! um ícone genérico. Aqui uma thread olha, a cada poucos segundos, as sessões
//! de som de todas as saídas ativas e, nas que vêm de um processo "filho" do
//! app, põe o nome "Jambo Talk" e o ícone do próprio `.exe`.
//!
//! Se algo falhar (COM indisponível, permissão), só fica registrado no log:
//! o som em si não depende disso.

use std::time::Duration;

/// Nome que aparece no mixer.
const NAME: &str = "Jambo Talk";

/// De quanto em quanto tempo conferir: sessões novas aparecem quando alguém
/// entra no canal ou troca a saída de som.
const EVERY: Duration = Duration::from_secs(5);

/// Liga a thread que batiza as sessões de som.
pub fn spawn() {
    let spawned = std::thread::Builder::new()
        .name("mixer-do-windows".into())
        .spawn(|| {
            if let Err(err) = imp::run(EVERY) {
                tracing::warn!("não consegui pôr o nome no mixer do Windows: {err}");
            }
        });
    if let Err(err) = spawned {
        tracing::warn!("não consegui ligar a thread do mixer: {err}");
    }
}

#[cfg(windows)]
mod imp {
    use std::{collections::HashSet, time::Duration};

    use windows::{
        core::{Interface, PCWSTR},
        Win32::{
            Media::Audio::{
                eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
                IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
            },
            System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
        },
    };

    use super::NAME;

    pub fn run(every: Duration) -> windows::core::Result<()> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

        let icon = std::env::current_exe()
            .map(|p| format!("{},0", p.display()))
            .unwrap_or_default();
        let name = wide(NAME);
        let icon = wide(&icon);
        let mut announced = 0usize;

        loop {
            match brand(&enumerator, &name, &icon) {
                Ok(count) if count != announced => {
                    tracing::info!(sessoes = count, "nome e ícone do app no mixer do Windows");
                    announced = count;
                }
                Ok(_) => {}
                Err(err) => tracing::debug!("mixer do Windows: {err}"),
            }
            std::thread::sleep(every);
        }
    }

    /// Batiza as sessões de som do app em todas as saídas ativas. Devolve
    /// quantas eram do app. Uma saída que falha (sumiu bem agora, por exemplo)
    /// não impede as outras.
    fn brand(
        enumerator: &IMMDeviceEnumerator,
        name: &[u16],
        icon: &[u16],
    ) -> windows::core::Result<usize> {
        let family = crate::processes::family();
        let mut count = 0;
        unsafe {
            let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for d in 0..devices.GetCount()? {
                match brand_device(&devices.Item(d)?, &family, name, icon) {
                    Ok(found) => count += found,
                    Err(err) => tracing::debug!("mixer do Windows, saída {d}: {err}"),
                }
            }
        }
        Ok(count)
    }

    unsafe fn brand_device(
        device: &IMMDevice,
        family: &HashSet<u32>,
        name: &[u16],
        icon: &[u16],
    ) -> windows::core::Result<usize> {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let sessions = manager.GetSessionEnumerator()?;
        let mut count = 0;
        for s in 0..sessions.GetCount()? {
            let control = sessions.GetSession(s)?;
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };
            let Ok(pid) = control2.GetProcessId() else {
                continue;
            };
            if !family.contains(&pid) {
                continue;
            }
            count += 1;
            let _ = control.SetDisplayName(PCWSTR(name.as_ptr()), std::ptr::null());
            if icon.len() > 1 {
                let _ = control.SetIconPath(PCWSTR(icon.as_ptr()), std::ptr::null());
            }
        }
        Ok(count)
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn run(_every: std::time::Duration) -> Result<(), String> {
        Ok(())
    }
}
