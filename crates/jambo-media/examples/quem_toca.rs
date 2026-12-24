//! Mostra o número de cada processo que abriu uma saída de som no Windows. Só pergunta: não
//! toca nem escuta nada. O `testes/eco-comparado` usa pra garantir que está mudo.

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use windows::{
        core::Interface,
        Win32::{
            Media::Audio::{
                eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
                MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
            },
            System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
        },
    };
    // SAFETY: tudo vive até o fim do programa, que é quem desliga o COM.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let manager: IAudioSessionManager2 = devices.Item(i)?.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for n in 0..sessions.GetCount()? {
                let session: IAudioSessionControl2 = sessions.GetSession(n)?.cast()?;
                println!("{} {}", session.GetProcessId()?, session.GetState()?.0);
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() {}
