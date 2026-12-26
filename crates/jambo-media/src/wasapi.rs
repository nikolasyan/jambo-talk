//! Os aparelhos de som do Windows, em modo compartilhado e a 48 kHz.
//!
//! O Windows converte do formato do aparelho pro nosso. Cada aparelho aberto tem a sua
//! thread, e as chamadas de [`Feed`] e [`Fill`] saem dela.

use std::{
    ffi::c_void,
    sync::{
        atomic::{AtomicBool, AtomicI32, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    time::{Duration, Instant},
};

use windows::{
    core::{Error, Result, HRESULT, HSTRING, PWSTR},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::{ERROR_NOT_FOUND, E_ACCESSDENIED, WAIT_OBJECT_0},
        Media::Audio::{
            eCapture, eConsole, eRender, EDataFlow, EndpointFormFactor, Headphones, Headset,
            IAudioCaptureClient, IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator,
            MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, AUDCLNT_BUFFERFLAGS_SILENT,
            AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_E_DEVICE_IN_USE,
            AUDCLNT_E_ENDPOINT_CREATE_FAILED, AUDCLNT_E_RESOURCES_INVALIDATED,
            AUDCLNT_E_SERVICE_NOT_RUNNING, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            DEVICE_STATE_ACTIVE,
        },
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ},
            Threading::WaitForSingleObject,
        },
    },
};

use crate::{
    alone::Fast,
    device::{Device, DeviceError, DeviceId, Devices, Direction, Feed, Fill, ScreenFeed, Stream},
    loopback::{captured_at, Capture, Source},
    pcm::{micros, BLOCK, CHANNELS},
    win::{format, Com, Event},
};

/// Quanto esperar um aparelho abrir. Um fone Bluetooth leva uns 3 segundos.
const OPEN_PATIENCE: Duration = Duration::from_secs(8);

/// Quanto esperar um aparelho fechar antes de deixar ele pra trás.
const CLOSE_PATIENCE: Duration = Duration::from_secs(1);

/// De quanto em quanto conferir se é pra parar, mesmo sem som nenhum.
const WAKE_MS: u32 = 100;

/// Aberto e sem dar sinal por este tempo: travou.
const SILENT_DRIVER: Duration = Duration::from_secs(5);

/// Quanto som a escuta da caixa guarda, em unidades de 100 ns (200 ms).
const LOOPBACK_BUFFER: i64 = 2_000_000;

/// O Windows não respondeu. O valor é nosso, e fica fora da faixa dos dele.
const NO_ANSWER: HRESULT = HRESULT(0xA04A_0001_u32 as i32);

/// Os aparelhos deste PC.
pub struct Wasapi;

impl Devices for Wasapi {
    fn is_headphones(&self, id: &DeviceId) -> bool {
        // Sem resposta, trata como caixa: é melhor cortar um pouco da fala que devolver eco.
        is_headphones(id).unwrap_or(false)
    }

    fn list(&self, direction: Direction) -> std::result::Result<Vec<Device>, DeviceError> {
        list(direction).map_err(|e| reason(e.code()))
    }

    fn default_id(
        &self,
        direction: Direction,
    ) -> std::result::Result<Option<DeviceId>, DeviceError> {
        match default_id(direction) {
            Ok(id) => Ok(Some(id)),
            Err(err) if is_missing(err.code()) => Ok(None),
            Err(err) => Err(reason(err.code())),
        }
    }

    fn open_input(
        &self,
        id: &DeviceId,
        mut feed: Feed,
    ) -> std::result::Result<Box<dyn Stream>, DeviceError> {
        let id = id.clone();
        open("microfone", move |signal| {
            capture(&id, 0, 0, Some(SILENT_DRIVER), signal, &mut feed)
        })
    }

    fn open_output(
        &self,
        id: &DeviceId,
        mut fill: Fill,
    ) -> std::result::Result<Box<dyn Stream>, DeviceError> {
        let id = id.clone();
        open("saida-de-som", move |signal| play(&id, signal, &mut fill)).map_err(not_privacy)
    }

    fn open_loopback(
        &self,
        id: &DeviceId,
        mut feed: Feed,
    ) -> std::result::Result<Box<dyn Stream>, DeviceError> {
        let id = id.clone();
        open("referencia-do-eco", move |signal| {
            // Sem nada tocando, o Windows não manda nada: calado aqui não é travado.
            let flags = AUDCLNT_STREAMFLAGS_LOOPBACK;
            capture(&id, flags, LOOPBACK_BUFFER, None, signal, &mut feed)
        })
        .map_err(not_privacy)
    }

    fn open_screen(
        &self,
        source: Source,
        feed: ScreenFeed,
    ) -> std::result::Result<Box<dyn Stream>, String> {
        Ok(Box::new(Screen(Capture::start_timed(source, feed)?)))
    }
}

/// O som da tela avisa que caiu pelo próprio pedaço vazio.
struct Screen(#[allow(dead_code)] Capture);

impl Stream for Screen {
    fn failure(&self) -> Option<DeviceError> {
        None
    }
}

/// O que o código do Windows quer dizer pra pessoa.
fn reason(code: HRESULT) -> DeviceError {
    match code {
        AUDCLNT_E_DEVICE_INVALIDATED
        | AUDCLNT_E_RESOURCES_INVALIDATED
        | AUDCLNT_E_ENDPOINT_CREATE_FAILED => DeviceError::Gone,
        AUDCLNT_E_DEVICE_IN_USE => DeviceError::Busy,
        AUDCLNT_E_SERVICE_NOT_RUNNING => DeviceError::ServiceStopped,
        E_ACCESSDENIED => DeviceError::Blocked,
        NO_ANSWER => DeviceError::NoAnswer,
        code if is_missing(code) => DeviceError::Gone,
        code => DeviceError::Other(Error::from_hresult(code).to_string()),
    }
}

/// A privacidade só vale pro microfone: numa saída, a recusa é outra coisa.
fn not_privacy(error: DeviceError) -> DeviceError {
    match error {
        DeviceError::Blocked => DeviceError::Other(Error::from_hresult(E_ACCESSDENIED).to_string()),
        error => error,
    }
}

fn is_missing(code: HRESULT) -> bool {
    code == ERROR_NOT_FOUND.to_hresult()
}

fn flow(direction: Direction) -> EDataFlow {
    match direction {
        Direction::Input => eCapture,
        Direction::Output => eRender,
    }
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    // SAFETY: só chamado com o COM ligado na thread.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn list(direction: Direction) -> Result<Vec<Device>> {
    let _com = Com::start()?;
    let mut devices = Vec::new();
    // SAFETY: tudo que é usado aqui vive até o fim da função, dentro do `_com`.
    unsafe {
        let all = enumerator()?.EnumAudioEndpoints(flow(direction), DEVICE_STATE_ACTIVE)?;
        for i in 0..all.GetCount()? {
            // Um que sumiu no meio da lista não estraga os outros.
            if let Ok(device) = all.Item(i).and_then(|device| describe(&device)) {
                devices.push(device);
            }
        }
    }
    Ok(devices)
}

unsafe fn describe(device: &IMMDevice) -> Result<Device> {
    let id = id_of(device)?;
    let name = device
        .OpenPropertyStore(STGM_READ)
        .and_then(|store| store.GetValue(&PKEY_Device_FriendlyName))
        .map(|name| name.to_string())
        .unwrap_or_default();
    let name = if name.is_empty() {
        "Aparelho sem nome".into()
    } else {
        name
    };
    Ok(Device { id, name })
}

fn is_headphones(id: &DeviceId) -> Result<bool> {
    let _com = Com::start()?;
    // SAFETY: ver `list`.
    unsafe {
        let form = enumerator()?
            .GetDevice(&HSTRING::from(&id.0))?
            .OpenPropertyStore(STGM_READ)?
            .GetValue(&PKEY_AudioEndpoint_FormFactor)?;
        let form = EndpointFormFactor(u32::try_from(&form)? as i32);
        Ok(form == Headphones || form == Headset)
    }
}

unsafe fn id_of(device: &IMMDevice) -> Result<DeviceId> {
    let id: PWSTR = device.GetId()?;
    let text = id.to_string();
    CoTaskMemFree(Some(id.0 as *const c_void));
    Ok(DeviceId(text?))
}

fn default_id(direction: Direction) -> Result<DeviceId> {
    let _com = Com::start()?;
    // SAFETY: ver `list`.
    unsafe {
        let device = enumerator()?.GetDefaultAudioEndpoint(flow(direction), eConsole)?;
        id_of(&device)
    }
}

/// O que a thread do aparelho e quem abriu dividem.
struct Shared {
    stop: AtomicBool,
    /// O código do Windows com que parou sozinho, ou zero.
    failure: AtomicI32,
}

/// Como a thread avisa que abriu e pergunta se é pra parar.
struct Signal {
    shared: Arc<Shared>,
    opened: Option<Sender<Result<()>>>,
}

impl Signal {
    fn opened(&mut self) {
        if let Some(opened) = self.opened.take() {
            let _ = opened.send(Ok(()));
        }
    }

    fn stopping(&self) -> bool {
        self.shared.stop.load(Ordering::Relaxed)
    }
}

struct Open {
    shared: Arc<Shared>,
    /// Fecha quando a thread acaba.
    done: Receiver<()>,
}

impl Stream for Open {
    fn failure(&self) -> Option<DeviceError> {
        let code = self.shared.failure.load(Ordering::Acquire);
        (code != 0).then(|| reason(HRESULT(code)))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        // Presa dentro do Windows: esperar pra sempre prenderia quem chamou.
        if self.done.recv_timeout(CLOSE_PATIENCE) == Err(mpsc::RecvTimeoutError::Timeout) {
            tracing::warn!("um aparelho de som não fechou a tempo e ficou pra trás");
        }
    }
}

/// Roda `work` numa thread própria e só volta quando o aparelho abriu.
fn open(
    name: &str,
    work: impl FnOnce(&mut Signal) -> Result<()> + Send + 'static,
) -> std::result::Result<Box<dyn Stream>, DeviceError> {
    let shared = Arc::new(Shared {
        stop: AtomicBool::new(false),
        failure: AtomicI32::new(0),
    });
    let (opened, wait) = mpsc::channel();
    let (alive, done) = mpsc::channel();
    let mut signal = Signal {
        shared: shared.clone(),
        opened: Some(opened),
    };
    std::thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let _alive: Sender<()> = alive;
            let result = Com::start().and_then(|_com| {
                let _fast = Fast::start();
                work(&mut signal)
            });
            let Err(err) = result else { return };
            match signal.opened.take() {
                Some(opened) => {
                    let _ = opened.send(Err(err));
                }
                None => signal.shared.failure.store(err.code().0, Ordering::Release),
            }
        })
        .map_err(|e| DeviceError::Other(e.to_string()))?;
    // Daqui pra frente, qualquer saída manda a thread fechar. Se o aparelho abrir depois
    // do prazo, ela vê o pedido e fecha na hora.
    let stream = Open { shared, done };
    match wait.recv_timeout(OPEN_PATIENCE) {
        Ok(Ok(())) => Ok(Box::new(stream)),
        Ok(Err(err)) => Err(reason(err.code())),
        Err(_) => Err(DeviceError::NoAnswer),
    }
}

/// Um aparelho pronto pra ligar, que avisa por `ready` a cada pedaço de som.
unsafe fn prepare(
    id: &DeviceId,
    channels: usize,
    flags: u32,
    buffer: i64,
    ready: &Event,
) -> Result<IAudioClient> {
    let device = enumerator()?.GetDevice(&HSTRING::from(id.0.as_str()))?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        flags
            | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
            // O Windows converte entre o formato do aparelho e o nosso.
            | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
            | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
        buffer,
        0,
        &format(channels),
        None,
    )?;
    client.SetEventHandle(ready.0)?;
    Ok(client)
}

/// Espera o próximo aviso do aparelho. Dá erro se ele passou de `patience` calado.
fn wait(ready: &Event, patience: Option<Duration>, heard: &mut Instant) -> Result<bool> {
    // SAFETY: o evento vive enquanto o aparelho estiver aberto.
    if unsafe { WaitForSingleObject(ready.0, WAKE_MS) } == WAIT_OBJECT_0 {
        *heard = Instant::now();
        return Ok(true);
    }
    match patience {
        Some(patience) if heard.elapsed() > patience => Err(Error::from_hresult(NO_ANSWER)),
        _ => Ok(false),
    }
}

fn capture(
    id: &DeviceId,
    flags: u32,
    buffer: i64,
    patience: Option<Duration>,
    signal: &mut Signal,
    feed: &mut Feed,
) -> Result<()> {
    // Antes do `client`: o que é criado primeiro é solto por último.
    let ready = Event::new()?;
    let silence = [0.0; BLOCK];
    // SAFETY: cada trecho do Windows só é lido entre o `GetBuffer` e o `ReleaseBuffer`.
    unsafe {
        let client = prepare(id, 1, flags, buffer, &ready)?;
        let packets: IAudioCaptureClient = client.GetService()?;
        if signal.stopping() {
            return Ok(());
        }
        client.Start()?;
        signal.opened();
        let mut heard = Instant::now();
        while !signal.stopping() {
            wait(&ready, patience, &mut heard)?;
            while packets.GetNextPacketSize()? > 0 {
                let (mut data, mut count, mut flags) = (std::ptr::null_mut(), 0, 0);
                let mut qpc = 0;
                packets.GetBuffer(&mut data, &mut count, &mut flags, None, Some(&mut qpc))?;
                let frames = count as usize;
                let at = captured_at(qpc, flags, frames);
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    for start in (0..frames).step_by(BLOCK) {
                        feed(&silence[..BLOCK.min(frames - start)], at + micros(start));
                    }
                } else {
                    feed(std::slice::from_raw_parts(data.cast(), frames), at);
                }
                packets.ReleaseBuffer(count)?;
            }
        }
        client.Stop()
    }
}

fn play(id: &DeviceId, signal: &mut Signal, fill: &mut Fill) -> Result<()> {
    let ready = Event::new()?;
    // SAFETY: cada trecho do Windows só é escrito entre o `GetBuffer` e o `ReleaseBuffer`,
    // com o tamanho que foi pedido.
    unsafe {
        let client = prepare(id, CHANNELS, 0, 0, &ready)?;
        let size = client.GetBufferSize()?;
        let render: IAudioRenderClient = client.GetService()?;
        if signal.stopping() {
            return Ok(());
        }
        // Começa calado, pra primeira volta já ter o que tocar.
        render.GetBuffer(size)?;
        render.ReleaseBuffer(size, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)?;
        client.Start()?;
        signal.opened();
        let mut heard = Instant::now();
        while !signal.stopping() {
            if !wait(&ready, Some(SILENT_DRIVER), &mut heard)? {
                continue;
            }
            let count = size - client.GetCurrentPadding()?;
            if count == 0 {
                continue;
            }
            let buffer = render.GetBuffer(count)?.cast::<f32>();
            fill(std::slice::from_raw_parts_mut(
                buffer,
                count as usize * CHANNELS,
            ));
            render.ReleaseBuffer(count, 0)?;
        }
        client.Stop()
    }
}

/// Nenhum destes abre aparelho: o que precisa de um de verdade é conferido à mão.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_codigo_do_windows_vira_o_motivo_certo() {
        let missing = ERROR_NOT_FOUND.to_hresult();
        for (code, expected) in [
            (AUDCLNT_E_DEVICE_INVALIDATED, DeviceError::Gone),
            (missing, DeviceError::Gone),
            (AUDCLNT_E_DEVICE_IN_USE, DeviceError::Busy),
            (E_ACCESSDENIED, DeviceError::Blocked),
            (AUDCLNT_E_SERVICE_NOT_RUNNING, DeviceError::ServiceStopped),
            (NO_ANSWER, DeviceError::NoAnswer),
        ] {
            assert_eq!(reason(code), expected);
        }
        let other = reason(windows::Win32::Foundation::E_OUTOFMEMORY);
        assert!(matches!(other, DeviceError::Other(text) if !text.is_empty()));
    }

    #[test]
    fn aparelho_que_nao_existe_da_erro_sem_travar() {
        let id = DeviceId("este aparelho não existe".into());
        let began = Instant::now();
        assert!(Wasapi.open_input(&id, Box::new(|_, _| {})).is_err());
        assert!(Wasapi.open_output(&id, Box::new(|_| {})).is_err());
        assert!(Wasapi.open_loopback(&id, Box::new(|_, _| {})).is_err());
        assert!(began.elapsed() < OPEN_PATIENCE);
    }

    #[test]
    fn thread_que_trava_ou_cai_nao_prende_quem_abriu() {
        // Abre e cai: o motivo aparece.
        let stream = open("teste", |signal| {
            signal.opened();
            Err(Error::from_hresult(AUDCLNT_E_DEVICE_INVALIDATED))
        });
        let stream = stream.unwrap();
        let began = Instant::now();
        while stream.failure().is_none() && began.elapsed() < Duration::from_secs(5) {
            std::thread::yield_now();
        }
        assert_eq!(stream.failure(), Some(DeviceError::Gone));
        // Abre e nunca mais volta: fechar desiste de esperar.
        let stuck = open("teste", |signal| {
            signal.opened();
            std::thread::sleep(Duration::from_secs(20));
            Ok(())
        });
        let began = Instant::now();
        drop(stuck.unwrap());
        assert!(began.elapsed() < Duration::from_secs(3));
    }

    /// Abre a saída (calada), a escuta dela e o microfone por um instante. Só mede alturas
    /// e horas; não toca nem guarda nada.
    #[test]
    #[ignore = "abre o microfone e a saída de verdade: só com quem está no PC combinando"]
    fn abre_tudo_calado_e_fecha_rapido() {
        let first = |direction| {
            let id = Wasapi.default_id(direction).unwrap().unwrap();
            let name = Wasapi.list(direction).unwrap();
            println!("{:?}", name.iter().find(|d| d.id == id));
            id
        };
        let (mic, speaker) = (first(Direction::Input), first(Direction::Output));
        let (send, times) = mpsc::channel();
        let (heard, echoed) = (send.clone(), send);
        let streams = [
            Wasapi.open_output(&speaker, Box::new(|out| out.fill(0.0))),
            Wasapi.open_loopback(
                &speaker,
                Box::new(move |s, at| {
                    let _ = echoed.send(("caixa", s.len(), at));
                }),
            ),
            Wasapi.open_input(
                &mic,
                Box::new(move |s, at| {
                    let _ = heard.send(("microfone", s.len(), at));
                }),
            ),
        ]
        .map(|stream| stream.unwrap());
        std::thread::sleep(Duration::from_secs(1));
        assert!(streams.iter().all(|s| s.failure().is_none()));
        let began = Instant::now();
        drop(streams);
        println!("fechou em {:?}", began.elapsed());
        let all: Vec<_> = times.try_iter().collect();
        for name in ["caixa", "microfone"] {
            let of: Vec<_> = all.iter().filter(|t| t.0 == name).collect();
            let frames: usize = of.iter().map(|t| t.1).sum();
            println!("{name}: {frames} quadros, {:?}", &of[..of.len().min(5)]);
            assert!(frames > 24_000);
        }
    }
}
