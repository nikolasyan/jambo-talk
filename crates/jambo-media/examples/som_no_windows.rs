//! O que este Windows entrega do som dos programas, em cada jeito de pedir. Pra rodar no PC de
//! quem compartilha a tela e ninguém ouve. Não toca nem grava nada: só mede a altura.
//!
//! O resultado sai na tela e em `resultado-do-som.txt`, ao lado do programa.

#[cfg(windows)]
fn main() {
    let mut out = String::new();
    say(
        &mut out,
        "Teste do som da tela. Deixe um video tocando e espere uns 30 segundos.\n",
    );
    if let Err(err) = win::run(&mut out) {
        say(&mut out, &format!("PAROU: {err}"));
    }
    let file = std::env::current_exe()
        .ok()
        .and_then(|exe| Some(exe.parent()?.join("resultado-do-som.txt")));
    let saved = file.map(|file| (std::fs::write(&file, &out), file));
    match saved {
        Some((Ok(()), file)) => println!("\nPronto! Mande este arquivo: {}", file.display()),
        _ => println!("\nNao consegui salvar o arquivo. Mande uma foto desta tela."),
    }
    if !std::env::args().any(|a| a == "--direto") {
        println!("Aperte Enter pra fechar.");
        let _ = std::io::stdin().read_line(&mut String::new());
    }
}

#[cfg(windows)]
fn say(out: &mut String, line: &str) {
    println!("{line}");
    out.push_str(line);
    out.push_str("\r\n");
}

#[cfg(windows)]
mod win {
    use std::{
        mem::ManuallyDrop,
        sync::Arc,
        time::{Duration, Instant},
    };

    use jambo_media::process::{sound_of_window, WindowSound};
    use windows::{
        core::{implement, Interface, Ref, Result, HRESULT, PWSTR},
        Win32::{
            Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
            Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0},
            Media::Audio::{Endpoints::IAudioMeterInformation, *},
            System::{
                Com::{
                    CoCreateInstance, CoInitializeEx, CoTaskMemFree,
                    StructuredStorage::{
                        PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                    },
                    BLOB, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
                },
                Threading::{
                    CreateEventW, OpenProcess, QueryFullProcessImageNameW, SetEvent,
                    WaitForSingleObject, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                },
                Variant::VT_BLOB,
            },
            UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible},
        },
    };
    use windows_core::BOOL;

    use super::say;

    const EACH: Duration = Duration::from_secs(4);
    const FLOAT: u16 = 3;
    const PCM: u16 = 1;
    const EXTENSIBLE: u16 = 0xFFFE;

    /// Uma sessão de som: de que programa é, e a altura dela agora.
    struct Session {
        pid: u32,
        meter: IAudioMeterInformation,
        peak: f32,
        state: i32,
        device: String,
    }

    #[derive(Clone, Copy)]
    enum Shape {
        /// O que o app usa hoje.
        Float,
        /// O mesmo, descrito como o OBS faz.
        Extensible,
        /// 16 bits a 44,1 kHz com conversão, como o exemplo da Microsoft.
        Sample,
    }

    pub fn run(out: &mut String) -> Result<()> {
        // SAFETY: tudo vive até o fim do programa, que é quem desliga o COM.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            say(out, &format!("Windows: {}", version()));
            let default = all.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let format = default
                .Activate::<IAudioClient>(CLSCTX_ALL, None)?
                .GetMixFormat()?;
            let f = *format;
            CoTaskMemFree(Some(format.cast()));
            let (rate, channels, bits) = (f.nSamplesPerSec, f.nChannels, f.wBitsPerSample);
            say(
                out,
                &format!(
                    "Saida padrao: {} ({rate} Hz, {channels} canais, {bits} bits)",
                    name(&default)
                ),
            );

            let mut sessions = sessions(&all)?;
            listen(&mut sessions, Duration::from_secs(2));
            sessions.sort_by(|a, b| b.peak.total_cmp(&a.peak));
            say(out, "\nProgramas com som aberto:");
            for s in &sessions {
                let line = format!(
                    "  {} (pid {}, estado {}) {} em {}",
                    program(s.pid),
                    s.pid,
                    s.state,
                    db(s.peak),
                    s.device
                );
                say(out, &line);
            }
            // O próprio Jambo não serve de prova: é a voz da galera.
            let quiet = std::env::args().any(|a| a == "--mesmo-mudo");
            let loudest = sessions
                .iter()
                .filter(|s| s.pid != 0 && !program(s.pid).starts_with("jambo"))
                .find(|s| s.peak > 0.001 || quiet)
                .map(|s| s.pid);
            let Some(loudest) = loudest else {
                say(
                    out,
                    "\nNADA TOCANDO. Ponha um video pra tocar e rode de novo.",
                );
                return Ok(());
            };
            let me = std::process::id();
            let root = window_root(loudest);
            say(
                out,
                &format!(
                    "\nO mais alto: {} (pid {loudest}); a janela dele aponta pra {root:?}",
                    program(loudest)
                ),
            );

            say(out, "\nJeito de pedir -> o que veio");
            let except = PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE;
            let only = PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE;
            let mut tries = vec![
                ("PC inteiro, sem separar".to_owned(), None, Shape::Float),
                (
                    "tudo menos este teste (o do app)".to_owned(),
                    Some((me, except)),
                    Shape::Float,
                ),
                (
                    "tudo menos este teste, como o OBS".to_owned(),
                    Some((me, except)),
                    Shape::Extensible,
                ),
                (
                    "tudo menos este teste, como a Microsoft".to_owned(),
                    Some((me, except)),
                    Shape::Sample,
                ),
                (
                    "so o programa que toca (o do app)".to_owned(),
                    Some((loudest, only)),
                    Shape::Float,
                ),
                (
                    "so o programa que toca, como o OBS".to_owned(),
                    Some((loudest, only)),
                    Shape::Extensible,
                ),
                (
                    "so o programa que toca, como a Microsoft".to_owned(),
                    Some((loudest, only)),
                    Shape::Sample,
                ),
            ];
            if let Some(root) = root.filter(|root| *root != loudest) {
                tries.push((
                    "so o dono da janela (o do app)".to_owned(),
                    Some((root, only)),
                    Shape::Float,
                ));
            }
            for (label, target, shape) in tries {
                let result = match target {
                    None => default.Activate::<IAudioClient>(CLSCTX_ALL, None),
                    Some((pid, mode)) => activate(pid, mode),
                };
                let line = match result
                    .and_then(|client| measure(&client, shape, target.is_none(), &mut sessions))
                {
                    Ok(text) => format!("  {label}: {text}"),
                    Err(err) => format!("  {label}: ERRO {err} ({:#010x})", err.code().0),
                };
                say(out, &line);
            }
        }
        Ok(())
    }

    /// Escuta por uns segundos, sem guardar nada, e diz a altura e o que os medidores do
    /// Windows mostravam ao mesmo tempo.
    unsafe fn measure(
        client: &IAudioClient,
        shape: Shape,
        whole: bool,
        sessions: &mut [Session],
    ) -> Result<String> {
        let mut format = WAVEFORMATEXTENSIBLE::default();
        let (tag, rate, channels, bits) = match shape {
            Shape::Float => (FLOAT, 48_000, 2, 32),
            Shape::Extensible => (EXTENSIBLE, 48_000, 2, 32),
            Shape::Sample => (PCM, 44_100, 2, 16),
        };
        format.Format = WAVEFORMATEX {
            wFormatTag: tag,
            nChannels: channels,
            nSamplesPerSec: rate,
            nAvgBytesPerSec: rate * u32::from(channels * bits / 8),
            nBlockAlign: channels * bits / 8,
            wBitsPerSample: bits,
            cbSize: if tag == EXTENSIBLE { 22 } else { 0 },
        };
        format.Samples.wValidBitsPerSample = bits;
        format.dwChannelMask = 3;
        // KSDATAFORMAT_SUBTYPE_IEEE_FLOAT.
        format.SubFormat = windows::core::GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

        let mut flags = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK;
        if whole || matches!(shape, Shape::Sample) {
            flags |= AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        }
        let pointer = (&raw const format).cast::<WAVEFORMATEX>();
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, pointer, None)?;
        let ready = CreateEventW(None, false, false, None)?;
        client.SetEventHandle(ready)?;
        let packets: IAudioCaptureClient = client.GetService()?;
        sessions.iter_mut().for_each(|s| s.peak = 0.0);
        client.Start()?;
        let (mut count, mut total, mut silent, mut hidden) = (0u32, 0u64, 0u32, 0u32);
        let (mut peak, mut energy, mut values) = (0f32, 0f64, 0u64);
        let end = Instant::now() + EACH;
        while Instant::now() < end {
            WaitForSingleObject(ready, 50);
            for s in sessions.iter_mut() {
                s.peak = s.peak.max(s.meter.GetPeakValue().unwrap_or(0.0));
            }
            while packets.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
                packets.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let marked = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                count += 1;
                total += u64::from(frames);
                silent += u32::from(marked);
                if !data.is_null() {
                    let n = frames as usize * usize::from(channels);
                    let mut loud = 0f32;
                    let mut add = |v: f32| {
                        loud = loud.max(v.abs());
                        energy += f64::from(v * v);
                        values += 1;
                    };
                    if bits == 16 {
                        std::slice::from_raw_parts(data.cast::<i16>(), n)
                            .iter()
                            .for_each(|v| add(f32::from(*v) / 32_768.0));
                    } else {
                        std::slice::from_raw_parts(data.cast::<f32>(), n)
                            .iter()
                            .for_each(|v| add(*v));
                    }
                    hidden += u32::from(marked && loud > 0.0001);
                    peak = peak.max(loud);
                }
                packets.ReleaseBuffer(frames)?;
            }
        }
        client.Stop()?;
        let _ = CloseHandle(ready);
        let mean = (energy / values.max(1) as f64).sqrt() as f32;
        let windows = sessions.iter().map(|s| s.peak).fold(0.0, f32::max);
        Ok(format!(
            "pico {}, media {} | {count} pedacos, {:.1} s, {silent} marcados como silencio ({hidden} com som dentro) | o Windows mostrava {}",
            db(peak), db(mean), total as f64 / f64::from(rate), db(windows)
        ))
    }

    unsafe fn sessions(all: &IMMDeviceEnumerator) -> Result<Vec<Session>> {
        let mut found = Vec::new();
        let devices = all.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..devices.GetCount()? {
            let device = devices.Item(i)?;
            let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let list = manager.GetSessionEnumerator()?;
            for n in 0..list.GetCount()? {
                let control = list.GetSession(n)?;
                let more: IAudioSessionControl2 = control.cast()?;
                found.push(Session {
                    // Dá um "sucesso" diferente quando vários programas dividem a sessão.
                    pid: more.GetProcessId().unwrap_or(0),
                    meter: control.cast()?,
                    peak: 0.0,
                    state: more.GetState()?.0,
                    device: name(&device),
                });
            }
        }
        Ok(found)
    }

    unsafe fn listen(sessions: &mut [Session], time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            for s in sessions.iter_mut() {
                s.peak = s.peak.max(s.meter.GetPeakValue().unwrap_or(0.0));
            }
            std::thread::sleep(Duration::from_millis(30));
        }
    }

    unsafe fn name(device: &IMMDevice) -> String {
        device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
            .map(|name| name.to_string())
            .unwrap_or_default()
    }

    /// Só o nome do arquivo do programa, sem a pasta.
    unsafe fn program(pid: u32) -> String {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return if pid == 0 {
                "sons do Windows".into()
            } else {
                "?".into()
            };
        };
        let mut text = [0u16; 1024];
        let mut len = text.len() as u32;
        let done = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(text.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(process);
        let path = String::from_utf16_lossy(&text[..len as usize]);
        match done {
            Ok(()) => path.rsplit('\\').next().unwrap_or("?").to_owned(),
            Err(_) => "?".into(),
        }
    }

    /// O programa que o app escolheria pra uma janela da mesma família de quem toca.
    unsafe fn window_root(pid: u32) -> Option<u32> {
        struct Search {
            exe: String,
            window: isize,
        }
        unsafe extern "system" fn each(window: HWND, search: LPARAM) -> BOOL {
            let search = &mut *(search.0 as *mut Search);
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            if IsWindowVisible(window).as_bool() && program(pid) == search.exe {
                search.window = window.0 as isize;
                return false.into();
            }
            true.into()
        }
        let mut search = Search {
            exe: program(pid),
            window: 0,
        };
        let _ = EnumWindows(Some(each), LPARAM(&raw mut search as isize));
        match sound_of_window(search.window) {
            WindowSound::Program(root) => Some(root),
            _ => None,
        }
    }

    fn version() -> String {
        let out = std::process::Command::new("cmd")
            .args(["/c", "ver"])
            .output();
        out.map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '.')
                .collect()
        })
        .unwrap_or_default()
    }

    fn db(value: f32) -> String {
        if value <= 0.0 {
            "ZERO".into()
        } else {
            format!("{:.0} dB", 20.0 * value.log10())
        }
    }

    /// O mesmo pedido do app (`loopback.rs`).
    unsafe fn activate(pid: u32, mode: PROCESS_LOOPBACK_MODE) -> Result<IAudioClient> {
        let mut params = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: mode,
                },
            },
        });
        let variant = ManuallyDrop::new(PROPVARIANT {
            Anonymous: PROPVARIANT_0 {
                Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                    vt: VT_BLOB,
                    Anonymous: PROPVARIANT_0_0_0 {
                        blob: BLOB {
                            cbSize: std::mem::size_of_val(&*params) as u32,
                            pBlobData: (&raw mut *params).cast(),
                        },
                    },
                    ..Default::default()
                }),
            },
        });
        let done = Arc::new(Signal(CreateEventW(None, false, false, None)?));
        let handler: IActivateAudioInterfaceCompletionHandler = Done(done.clone()).into();
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*variant),
            &handler,
        )?;
        if WaitForSingleObject(done.0, 4_000) != WAIT_OBJECT_0 {
            std::mem::forget(params);
            return Err(windows::core::Error::from_hresult(
                windows::Win32::Foundation::E_FAIL,
            ));
        }
        let (mut result, mut client) = (HRESULT(0), None);
        operation.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        client.ok_or_else(windows::core::Error::empty)?.cast()
    }

    /// Fica aberto até o programa acabar.
    struct Signal(HANDLE);
    // SAFETY: um evento pode ser sinalizado e esperado de qualquer thread.
    unsafe impl Send for Signal {}
    unsafe impl Sync for Signal {}

    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Done(Arc<Signal>);

    impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
        fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
            // SAFETY: o `Arc` segura o evento.
            unsafe { SetEvent(self.0 .0) }
        }
    }
}

#[cfg(not(windows))]
fn main() {}
