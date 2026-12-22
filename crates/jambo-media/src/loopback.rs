//! O som que o PC está tocando, separado por programa.
//!
//! Usa o "process loopback" do Windows: ele entrega só o som de um programa e dos
//! que ele abriu, ou o de todos menos esse. É o segundo caso que deixa a voz da
//! galera fora da tela compartilhada. A Microsoft só garante o recurso em versões
//! mais novas que o Windows 10 comum, mas o OBS usa ele no 10 desde a versão 2004. Onde
//! não existe, [`Capture::start`] dá erro, e nada é mandado.
//!
//! "Os que ele abriu" são só os filhos diretos: num Windows 11, apontar pro avô de quem
//! tocava não separou nada, nem num modo nem no outro (`testes/eco-da-tela`).

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use crate::pcm::Chunker;

/// Que som pegar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// Tudo, menos esse processo e os que ele abriu (só os filhos diretos).
    AllExcept(u32),
    /// Só esse processo e os que ele abriu (só os filhos diretos).
    Only(u32),
}

/// Abrir é coisa de milissegundos; além disso, o serviço de som travou.
const OPEN_PATIENCE: Duration = Duration::from_secs(5);

/// Pausas antes de reabrir uma captura que caiu no meio. Acabaram, desiste.
const REOPEN_PAUSES: [Duration; 5] = [
    Duration::from_millis(200),
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// Ficou aberta por este tempo: a queda seguinte é outro problema, e as pausas recomeçam.
const STEADY: Duration = Duration::from_secs(30);

/// Uma captura ligada. Soltar desliga.
pub struct Capture {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Capture {
    /// Liga a captura e só volta quando ela abriu mesmo. `on_chunk` recebe pedaços
    /// de 20 ms (ver [`crate::pcm`]) e devolve `false` quando ninguém mais ouve. Um
    /// pedaço vazio é o último: a captura caiu e não deu pra reabrir.
    pub fn start(
        source: Source,
        mut on_chunk: impl FnMut(&[i16]) -> bool + Send + 'static,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let (opened, wait) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("som-da-tela".into())
            .spawn(move || {
                let mut opened = Some(opened);
                let mut chunker = Chunker::default();
                let mut pauses = REOPEN_PAUSES.iter();
                while !stopping.load(Ordering::Relaxed) {
                    let began = Instant::now();
                    let result = imp::run(
                        source,
                        &stopping,
                        &mut chunker,
                        &mut || {
                            if let Some(opened) = opened.take() {
                                let _ = opened.send(Ok(()));
                            }
                        },
                        &mut on_chunk,
                    );
                    let Err(err) = result else { return };
                    // Não abriu nem uma vez: quem pediu decide o que fazer.
                    if let Some(opened) = opened.take() {
                        let _ = opened.send(Err(err));
                        return;
                    }
                    if began.elapsed() >= STEADY {
                        pauses = REOPEN_PAUSES.iter();
                    }
                    let Some(pause) = pauses.next() else {
                        tracing::error!("a captura do som da tela caiu de vez: {err}");
                        on_chunk(&[]);
                        return;
                    };
                    tracing::warn!("a captura do som da tela caiu, reabrindo: {err}");
                    rest(*pause, &stopping);
                }
            })
            .map_err(|e| e.to_string())?;
        // Daqui pra frente, qualquer saída desliga a thread.
        let mut capture = Self {
            stop,
            thread: Some(thread),
        };
        match wait.recv_timeout(OPEN_PATIENCE) {
            Ok(result) => result.map(|()| capture),
            Err(_) => {
                // Presa dentro do Windows: esperar por ela prenderia quem chamou.
                capture.thread = None;
                Err("o Windows não respondeu".into())
            }
        }
    }
}

/// Espera `pause`, ou até a captura ser solta: o `drop` acorda a thread.
fn rest(pause: Duration, stop: &AtomicBool) {
    let until = Instant::now() + pause;
    while !stop.load(Ordering::Relaxed) {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return;
        }
        std::thread::park_timeout(left);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
mod imp {
    use std::{
        mem::ManuallyDrop,
        sync::atomic::{AtomicBool, Ordering},
    };

    use windows::{
        core::{implement, Interface, Ref, Result, HRESULT},
        Win32::{
            Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
            Media::Audio::{
                ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
                IActivateAudioInterfaceCompletionHandler,
                IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
                AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
                AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
                AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
                PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
            },
            System::{
                Com::{
                    CoInitializeEx, CoUninitialize,
                    StructuredStorage::{
                        PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                    },
                    BLOB, COINIT_MULTITHREADED,
                },
                Threading::{CreateEventW, SetEvent, WaitForSingleObject},
                Variant::VT_BLOB,
            },
        },
    };

    use super::Source;
    use crate::pcm::{Chunker, CHANNELS, RATE};

    /// `WAVE_FORMAT_IEEE_FLOAT`, que o crate só tem numa parte que não usamos.
    const FLOAT: u16 = 3;

    /// Quanto som o Windows guarda pra nós, em unidades de 100 ns (200 ms).
    const BUFFER: i64 = 2_000_000;

    /// De quanto em quanto conferir se é pra parar, mesmo sem som nenhum.
    const WAKE_MS: u32 = 100;

    /// Quanto esperar o Windows montar a captura.
    const ACTIVATE_MS: u32 = 4_000;

    pub fn run(
        source: Source,
        stop: &AtomicBool,
        chunker: &mut Chunker,
        opened: &mut dyn FnMut(),
        on_chunk: &mut dyn FnMut(&[i16]) -> bool,
    ) -> std::result::Result<(), String> {
        let _com = Com::start()?;
        capture(source, stop, chunker, opened, on_chunk).map_err(|e| e.to_string())
    }

    fn capture(
        source: Source,
        stop: &AtomicBool,
        chunker: &mut Chunker,
        opened: &mut dyn FnMut(),
        on_chunk: &mut dyn FnMut(&[i16]) -> bool,
    ) -> Result<()> {
        let format = WAVEFORMATEX {
            wFormatTag: FLOAT,
            nChannels: CHANNELS as u16,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * CHANNELS as u32 * 4,
            nBlockAlign: CHANNELS as u16 * 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        // Antes do `client`: o que é criado primeiro é solto por último.
        let ready = Event::new()?;
        let client = activate(source)?;
        // SAFETY: `format` e `ready` vivem mais que as chamadas que os usam, e cada
        // trecho do Windows só é lido entre o `GetBuffer` e o `ReleaseBuffer` dele.
        unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                BUFFER,
                0,
                &format,
                None,
            )?;
            client.SetEventHandle(ready.0)?;
            let packets: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            opened();

            let mut heard = true;
            while heard && !stop.load(Ordering::Relaxed) {
                WaitForSingleObject(ready.0, WAKE_MS);
                while packets.GetNextPacketSize()? > 0 {
                    let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                    packets.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let emit = |chunk: &[i16]| heard = heard && on_chunk(chunk);
                    if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                        chunker.push_silence(frames as usize, emit);
                    } else {
                        let count = frames as usize * CHANNELS;
                        chunker.push(std::slice::from_raw_parts(data.cast(), count), emit);
                    }
                    packets.ReleaseBuffer(frames)?;
                }
            }
            client.Stop()
        }
    }

    /// Pede ao Windows a captura de `source` e espera ele montar.
    fn activate(source: Source) -> Result<IAudioClient> {
        let (pid, mode) = match source {
            Source::AllExcept(pid) => (pid, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE),
            Source::Only(pid) => (pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
        };
        let mut params = Box::new(AUDIOCLIENT_ACTIVATION_PARAMS {
            ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
            Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
                ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                    TargetProcessId: pid,
                    ProcessLoopbackMode: mode,
                },
            },
        });
        // O `PROPVARIANT` só aponta pra `params`. Sem o `ManuallyDrop` de fora, ele
        // tentaria liberar essa memória, que é nossa.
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

        let done = std::sync::Arc::new(Event::new()?);
        let handler: IActivateAudioInterfaceCompletionHandler = Done(done.clone()).into();
        // SAFETY: `variant` vive até o fim da espera, e `params` até o Windows terminar.
        unsafe {
            let operation = ActivateAudioInterfaceAsync(
                VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
                &IAudioClient::IID,
                Some(&*variant),
                &handler,
            )?;
            if WaitForSingleObject(done.0, ACTIVATE_MS) != WAIT_OBJECT_0 {
                // O Windows ainda pode ler `params` depois: essa memória fica pra ele.
                std::mem::forget(params);
                return Err(windows::core::Error::new(
                    windows::Win32::Foundation::E_FAIL,
                    "o Windows não montou a captura",
                ));
            }
            let (mut result, mut client) = (HRESULT(0), None);
            operation.GetActivateResult(&mut result, &mut client)?;
            result.ok()?;
            client
                .ok_or_else(windows::core::Error::empty)?
                .cast::<IAudioClient>()
        }
    }

    /// O Windows chama isto, de outra thread, quando a captura está montada.
    #[implement(IActivateAudioInterfaceCompletionHandler)]
    struct Done(std::sync::Arc<Event>);

    impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
        fn ActivateCompleted(
            &self,
            _operation: Ref<IActivateAudioInterfaceAsyncOperation>,
        ) -> Result<()> {
            // SAFETY: o `Arc` segura o evento aberto.
            unsafe { SetEvent(self.0 .0) }
        }
    }

    /// Um sinal do Windows, fechado quando ninguém mais usa.
    struct Event(HANDLE);

    // SAFETY: um evento pode ser sinalizado e esperado de qualquer thread.
    unsafe impl Send for Event {}
    unsafe impl Sync for Event {}

    impl Event {
        fn new() -> Result<Self> {
            // SAFETY: sem nome nem atributos; o próprio `Event` fecha.
            unsafe { CreateEventW(None, false, false, None).map(Self) }
        }
    }

    impl Drop for Event {
        fn drop(&mut self) {
            // SAFETY: aberto em `new` e fechado só aqui.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// O COM ligado nesta thread.
    struct Com;

    impl Com {
        fn start() -> std::result::Result<Self, String> {
            // SAFETY: cada `start` que dá certo tem o seu `CoUninitialize`.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                .ok()
                .map_err(|e| e.to_string())?;
            Ok(Self)
        }
    }

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: ver `start`.
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use std::sync::atomic::AtomicBool;

    use super::Source;
    use crate::pcm::Chunker;

    pub fn run(
        _: Source,
        _: &AtomicBool,
        _: &mut Chunker,
        _: &mut dyn FnMut(),
        _: &mut dyn FnMut(&[i16]) -> bool,
    ) -> Result<(), String> {
        Err("só funciona no Windows".into())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use std::sync::Mutex;

    use super::*;

    #[test]
    fn soltar_no_meio_da_pausa_nao_espera_ela_acabar() {
        let stop = Arc::new(AtomicBool::new(false));
        let resting = stop.clone();
        let began = Instant::now();
        let thread = std::thread::spawn(move || rest(Duration::from_secs(4), &resting));
        drop(Capture {
            stop,
            thread: Some(thread),
        });
        assert!(began.elapsed() < Duration::from_secs(1));
    }

    /// Abre de verdade, mas não toca nada: mede só a altura do que o Windows entrega.
    /// Fica fora do `cargo test` comum porque o PC do GitHub não tem placa de som.
    #[test]
    #[ignore = "precisa de um PC com som; não toca nada"]
    fn abre_nos_dois_modos_e_desliga_rapido() {
        let me = std::process::id();
        for source in [Source::AllExcept(me), Source::Only(me)] {
            let peaks = Arc::new(Mutex::new(Vec::new()));
            let seen = peaks.clone();
            let capture = Capture::start(source, move |chunk| {
                let peak = chunk.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                seen.lock().unwrap().push(peak);
                true
            })
            .unwrap();
            std::thread::sleep(Duration::from_millis(600));
            let before = std::time::Instant::now();
            drop(capture);
            let took = before.elapsed();
            let peaks = peaks.lock().unwrap();
            println!("{source:?}: parou em {took:?}, alturas {peaks:?}");
            assert!(took < Duration::from_millis(400));
            // Este teste está calado: do som dele, não pode vir nada, nem com o PC tocando.
            if source == Source::Only(me) {
                assert!(!peaks.is_empty() && peaks.iter().all(|peak| *peak == 0));
            }
        }
    }
}
