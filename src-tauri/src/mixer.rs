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
            Foundation::CloseHandle,
            Media::Audio::{
                eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
                MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
            },
            System::{
                Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
                Diagnostics::ToolHelp::{
                    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
                    TH32CS_SNAPPROCESS,
                },
            },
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
    /// quantas eram do app.
    fn brand(
        enumerator: &IMMDeviceEnumerator,
        name: &[u16],
        icon: &[u16],
    ) -> windows::core::Result<usize> {
        let family = our_processes();
        let mut count = 0;
        unsafe {
            let devices = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            for d in 0..devices.GetCount()? {
                let device = devices.Item(d)?;
                let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
                let sessions = manager.GetSessionEnumerator()?;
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
            }
        }
        Ok(count)
    }

    /// Este processo e todos os que ele abriu, direta ou indiretamente (os
    /// do WebView2, inclusive o que toca o som).
    fn our_processes() -> HashSet<u32> {
        let me = std::process::id();
        let mut parents = Vec::new();
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return HashSet::from([me]);
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    parents.push((entry.th32ProcessID, entry.th32ParentProcessID));
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);
        }
        let mut family = HashSet::from([me]);
        // Desce a árvore até não achar mais ninguém novo.
        loop {
            let before = family.len();
            for (pid, parent) in &parents {
                if family.contains(parent) {
                    family.insert(*pid);
                }
            }
            if family.len() == before {
                break;
            }
        }
        family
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
