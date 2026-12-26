//! A captura da tela ou de uma janela, por Windows.Graphics.Capture.
//!
//! O que muda com a versão do Windows:
//! - Windows 10 1903 (18362): a menor em que dá pra capturar por aqui.
//! - Windows 10 2004 (19041): dá pra tirar o cursor. Antes dela, ele vai sempre.
//! - Windows 11 (22000): dá pra tirar a borda amarela. No Windows 10 ela fica em volta da
//!   janela capturada, só na tela de quem compartilha. A tela inteira, lá, vem por outro
//!   caminho, sem borda ([`crate::desktop`]).
//! - Windows 11 24H2 (26100): o próprio Windows segura os quadros por segundo. Antes, ele
//!   captura todos, e o que sobra é jogado fora aqui.

use std::{
    ffi::c_void,
    sync::{Arc, Condvar, Mutex, OnceLock, PoisonError},
    time::{Duration, Instant},
};

use windows::{
    core::{factory, h, IInspectable, Interface, Ref},
    Foundation::{Metadata::ApiInformation, TimeSpan, TypedEventHandler},
    Graphics::{
        Capture::{
            Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureAccess,
            GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession,
        },
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Graphics::{Direct3D11::ID3D11Texture2D, Dxgi::IDXGIDevice, Gdi::HMONITOR},
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN},
    },
};

use crate::{
    clock::now_us,
    convert::Converter,
    desktop::{Desktop, Trouble},
    error::{Doing, Result, VideoError},
    frame::{Frame, Image, Texture},
    gpu::{start_windows_media, Gpu},
    pace::Pace,
    pixels::{Format, Pixels},
    size::Size,
    source::{Next, Pause, Source},
    targets::Target,
};

/// Quadros que o Windows pode ter prontos ao mesmo tempo: um sendo escrito, um esperando e um
/// guardado por quem comprime, pra repetir quando nada muda.
const BUFFERS: i32 = 3;

/// Sem nada novo por este tempo, vale perguntar se um jogo tomou a tela.
const SUSPICIOUS: Duration = Duration::from_secs(2);

/// Depois de mudar de tamanho, quanto esperar pela imagem inteira antes de abrir de novo.
const SETTLE: Duration = Duration::from_millis(150);

/// E, depois disso, quando conferir uma vez a imagem. Num PC ocupado, a primeira inteira pode vir
/// antes de a janela pintar a parte nova, e o Windows nem sempre avisa da pintura.
const RECHECK: Duration = Duration::from_secs(1);

/// De quanto em quanto tempo olhar se a área de trabalho mudou.
const GLANCE: Duration = Duration::from_millis(3);

/// De quanto em quanto tempo tentar de novo, quando a cópia da área de trabalho cai.
const RETRY: Duration = Duration::from_millis(200);

/// Sem imagem da cópia por este tempo, a pessoa precisa saber: a galera vê a tela parada.
const STUCK: Duration = Duration::from_secs(3);

/// E, por este, vale mais ir pelo caminho com borda.
const GIVE_UP: Duration = Duration::from_secs(10);

/// O maior lado de textura que toda placa com D3D11 aceita.
const MAX_SIDE: i32 = 16_384;

/// Captura um monitor ou uma janela.
pub struct ScreenSource {
    target: Target,
    cursor: bool,
    fps: u32,
    pace: Pace,
    live: Option<Live>,
    /// Copia a área de trabalho direto, sem borda, enquanto der.
    direct: bool,
    desktop: Option<Copying>,
    /// Desde quando a cópia deve uma imagem: abriu ou caiu, e nada veio ainda.
    owing: Option<Instant>,
    /// A cópia já deu imagem neste PC: um erro agora deve ser passageiro.
    copied: bool,
    /// Quando conferir a imagem de uma janela que mudou de tamanho ([`RECHECK`]).
    recheck: Option<Instant>,
}

/// A cópia da área de trabalho.
enum Copying {
    On(Box<Desktop>),
    /// Caiu, e volta sozinha: tenta de novo nesta hora.
    Off {
        gpu: Gpu,
        at: Instant,
    },
}

struct Live {
    gpu: Gpu,
    item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    signal: Arc<Signal>,
    closed: i64,
    arrived: i64,
    last: Instant,
    /// Mudou de tamanho, e a imagem no tamanho novo ainda não veio.
    resized: Option<Instant>,
}

/// O que o Windows avisa, das threads dele.
#[derive(Default)]
struct Signal {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    arrived: bool,
    closed: bool,
}

impl Signal {
    fn set(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner));
        self.changed.notify_all();
    }

    /// Espera um aviso por até `patience`. Devolve se chegou quadro e se a fonte fechou.
    fn wait(&self, patience: Duration) -> (bool, bool) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let quiet = |state: &mut State| !state.arrived && !state.closed;
        let (mut state, _) = self
            .changed
            .wait_timeout_while(state, patience, quiet)
            .unwrap_or_else(PoisonError::into_inner);
        (std::mem::take(&mut state.arrived), state.closed)
    }
}

/// Este Windows sabe capturar a tela?
pub fn can_capture() -> bool {
    GraphicsCaptureSession::IsSupported().unwrap_or(false)
}

/// Este Windows deixa tirar a borda amarela de quem compartilha? No 10, não.
pub fn can_hide_border() -> bool {
    has("IsBorderRequired")
}

impl ScreenSource {
    pub fn new(target: Target, cursor: bool) -> Self {
        Self {
            target,
            cursor,
            fps: 30,
            pace: Pace::new(30),
            live: None,
            direct: matches!(target, Target::Monitor(_)) && !can_hide_border(),
            desktop: None,
            owing: None,
            copied: false,
            recheck: None,
        }
    }

    /// Copia a área de trabalho mesmo num Windows que não precisa, pra testar.
    #[doc(hidden)]
    pub fn copying_the_desktop(mut self) -> Self {
        self.direct = matches!(self.target, Target::Monitor(_));
        self
    }

    /// Está copiando a área de trabalho agora?
    #[doc(hidden)]
    pub fn is_copying(&self) -> bool {
        matches!(self.desktop, Some(Copying::On(_)))
    }

    /// O motivo certo de a captura ter acabado.
    fn gone(&self) -> VideoError {
        match self.target {
            Target::Window(_) => VideoError::WindowClosed,
            Target::Monitor(_) => VideoError::MonitorGone,
        }
    }

    fn start(&mut self, gpu: &Gpu) -> Result<Live> {
        let what = "abrir a captura da tela";
        start_windows_media()?;
        if !can_capture() {
            return Err(VideoError::Unsupported("a captura da tela"));
        }
        if !self.target.exists() {
            return Err(self.gone());
        }
        let maker = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().doing(what)?;
        // SAFETY: um número velho de janela ou monitor só dá erro.
        let item: GraphicsCaptureItem = unsafe {
            match self.target {
                Target::Window(_) => maker.CreateForWindow(self.target.window()),
                Target::Monitor(number) => maker.CreateForMonitor(HMONITOR(number as *mut c_void)),
            }
        }
        .doing(what)?;
        // De novo, agora que a captura já está presa a ela: nada de mostrar a janela de outro
        // programa que tenha ficado com o número desta.
        if !self.target.exists() {
            return Err(self.gone());
        }
        let size = usable(item.Size().doing(what)?);
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &for_capture(gpu)?,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            BUFFERS,
            size,
        )
        .doing(what)?;
        let session = pool.CreateCaptureSession(&item).doing(what)?;
        let signal = Arc::new(Signal::default());
        let (on_frame, on_close) = (signal.clone(), signal.clone());
        let arrived = pool
            .FrameArrived(&TypedEventHandler::new(
                move |_: Ref<Direct3D11CaptureFramePool>, _: Ref<IInspectable>| {
                    on_frame.set(|state| state.arrived = true);
                    Ok(())
                },
            ))
            .doing(what)?;
        let closed = item
            .Closed(&TypedEventHandler::new(
                move |_: Ref<GraphicsCaptureItem>, _: Ref<IInspectable>| {
                    on_close.set(|state| state.closed = true);
                    Ok(())
                },
            ))
            .doing(what)?;
        // Daqui pra frente, um erro solta o `Live`, que fecha tudo.
        let live = Live {
            gpu: gpu.clone(),
            item,
            pool,
            session,
            size,
            signal,
            closed,
            arrived,
            last: Instant::now(),
            resized: None,
        };
        if has("IsCursorCaptureEnabled") {
            let _ = live.session.SetIsCursorCaptureEnabled(self.cursor);
        }
        if can_hide_border() && may_hide_border() {
            let _ = live.session.SetIsBorderRequired(false);
        }
        live.set_fps(self.fps);
        live.session.StartCapture().doing(what)?;
        Ok(live)
    }

    /// Tenta copiar a área de trabalho. Se este PC não deixa, passa pro caminho com borda.
    fn copy_desktop(&mut self, gpu: &Gpu) -> Result<()> {
        let Target::Monitor(number) = self.target else {
            self.direct = false;
            return Ok(());
        };
        let owing = *self.owing.get_or_insert_with(Instant::now);
        match Desktop::open(gpu, number, self.cursor) {
            Ok(desktop) => {
                if !self.copied {
                    tracing::info!("tela inteira copiada direto, sem borda");
                }
                self.desktop = Some(Copying::On(Box::new(desktop)));
                Ok(())
            }
            Err(trouble) => self.fell(gpu, trouble, owing, RETRY),
        }
    }

    /// A cópia não deu. Tenta de novo daqui a `wait`, ou desiste dela.
    fn fell(&mut self, gpu: &Gpu, trouble: Trouble, owing: Instant, wait: Duration) -> Result<()> {
        gpu.check()?;
        let hopeless = match &trouble {
            // O outro caminho também não veria a tela do Windows.
            Trouble::Hidden => false,
            Trouble::Lost => owing.elapsed() > GIVE_UP,
            Trouble::Other(VideoError::Unsupported(_)) => true,
            Trouble::Other(_) => !self.copied || owing.elapsed() > GIVE_UP,
        };
        self.desktop = (!hopeless).then(|| Copying::Off {
            gpu: gpu.clone(),
            at: Instant::now() + wait,
        });
        if hopeless {
            tracing::warn!("a tela inteira vai com a borda amarela: {trouble:?}");
            self.direct = false;
        }
        Ok(())
    }

    /// O próximo quadro da cópia da área de trabalho. `None`: este PC não deixa mais, e o
    /// caminho com borda já está aberto.
    fn next_copied(&mut self, until: Instant) -> Result<Option<Next>> {
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let early = Duration::from_micros(self.pace.wait(now_us()));
            let nap = match &mut self.desktop {
                None => return Ok(None),
                Some(Copying::Off { gpu, at }) => {
                    gpu.check()?;
                    let wait = at.saturating_duration_since(Instant::now());
                    if wait.is_zero() {
                        let gpu = gpu.clone();
                        if !self.target.exists() {
                            return Err(self.gone());
                        }
                        self.open(&gpu)?;
                        continue;
                    }
                    wait
                }
                Some(Copying::On(desktop)) => {
                    desktop.gpu().check()?;
                    // Aberta, e muda desde então.
                    if self.owing.is_some_and(|since| since.elapsed() > GIVE_UP) {
                        let gpu = desktop.gpu().clone();
                        tracing::warn!("a cópia da tela não deu imagem: vai com a borda amarela");
                        self.direct = false;
                        self.open(&gpu)?;
                        continue;
                    }
                    if early.is_zero() {
                        match desktop.newest() {
                            Ok(Some(frame)) => {
                                (self.owing, self.copied) = (None, true);
                                self.pace.sent(now_us());
                                return Ok(Some(Next::Frame(frame)));
                            }
                            Ok(None) => GLANCE,
                            Err(trouble) => {
                                let gpu = desktop.gpu().clone();
                                let owing = *self.owing.get_or_insert_with(Instant::now);
                                self.fell(&gpu, trouble, owing, Duration::ZERO)?;
                                if self.desktop.is_none() {
                                    self.open(&gpu)?;
                                }
                                continue;
                            }
                        }
                    } else {
                        early
                    }
                }
            };
            if left.is_zero() {
                return self.idle().map(Some);
            }
            std::thread::sleep(nap.min(left));
        }
    }

    /// Nada novo. Está parada, acabou, ou só não mudou?
    fn idle(&self) -> Result<Next> {
        if !self.target.exists() {
            return Err(self.gone());
        }
        if self.target.is_minimized() {
            return Ok(Next::Paused(Pause::Minimized));
        }
        // A cópia também pega jogo em tela cheia: ali, só conta a imagem que ela deve.
        if self.desktop.is_some() {
            let stuck = self.owing.is_some_and(|since| since.elapsed() > STUCK);
            return Ok(match stuck {
                true => Next::Paused(Pause::Blocked),
                false => Next::Same,
            });
        }
        let quiet = self
            .live
            .as_ref()
            .is_some_and(|live| live.last.elapsed() > SUSPICIOUS);
        // SAFETY: só pergunta o estado. Ele vale pro PC todo: o jogo pode estar em outro
        // monitor, e aí esta tela só está parada.
        if quiet
            && self.target.is_in_front()
            && unsafe { SHQueryUserNotificationState() } == Ok(QUNS_RUNNING_D3D_FULL_SCREEN)
        {
            return Ok(Next::Paused(Pause::ExclusiveGame));
        }
        Ok(Next::Same)
    }
}

impl Source for ScreenSource {
    fn open(&mut self, gpu: &Gpu) -> Result<()> {
        // Fecha a anterior antes: duas da mesma janela brigariam.
        self.live = None;
        self.desktop = None;
        if self.direct && self.target.exists() {
            self.copy_desktop(gpu)?;
            if self.desktop.is_some() {
                return Ok(());
            }
        }
        let live = self.start(gpu).map_err(|e| gpu.explain(e))?;
        self.live = Some(live);
        Ok(())
    }

    fn tune(&mut self, _max: Size, fps: u32) {
        self.fps = fps.max(1);
        self.pace.set_fps(self.fps);
        if let Some(live) = &self.live {
            live.set_fps(self.fps);
        }
    }

    fn next(&mut self, patience: Duration) -> Result<Next> {
        let until = Instant::now() + patience;
        if let Some(next) = self.next_copied(until)? {
            return Ok(next);
        }
        loop {
            let Some(live) = &mut self.live else {
                return Err(VideoError::Stuck("capturar a tela"));
            };
            live.gpu.check()?;
            let left = until.saturating_duration_since(Instant::now());
            // Ainda não é a vez: o que chegar nesse meio tempo espera, e vai o mais novo.
            let early = Duration::from_micros(self.pace.wait(now_us()));
            if !early.is_zero() {
                std::thread::sleep(early.min(left));
                if early >= left {
                    return self.idle();
                }
                continue;
            }
            let newest = live.newest().map_err(|e| live.gpu.explain(e))?;
            if live.resized.is_some_and(|at| at.elapsed() < SETTLE) {
                self.recheck = Some(Instant::now() + RECHECK);
            }
            if let Some(frame) = newest {
                self.pace.sent(now_us());
                return Ok(Next::Frame(frame));
            }
            // Numa janela que mudou de tamanho e parou, o Windows só mandaria a imagem inteira
            // na próxima mudança. Uma captura nova sempre começa mandando uma.
            let settle = live.resized.map(|at| SETTLE.saturating_sub(at.elapsed()));
            let recheck = (self.recheck).map(|at| at.saturating_duration_since(Instant::now()));
            let now = |left: Option<Duration>| left.is_some_and(|left| left.is_zero());
            if (now(settle) || now(recheck)) && !self.target.is_minimized() {
                if now(recheck) {
                    self.recheck = None;
                }
                let gpu = live.gpu.clone();
                self.open(&gpu)?;
                continue;
            }
            let nap = [settle, recheck]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_zero())
                .fold(left, Duration::min);
            let (arrived, closed) = live.signal.wait(nap);
            if closed {
                return Err(self.gone());
            }
            if !arrived && Instant::now() >= until {
                return self.idle();
            }
        }
    }
}

impl Live {
    fn set_fps(&self, fps: u32) {
        if has("MinUpdateInterval") {
            // Metade do intervalo: quem acerta a conta é o `Pace`, e aqui só se poupa a
            // placa de copiar o que seria jogado fora.
            let ticks = 10_000_000 / i64::from(fps) / 2;
            let _ = self.session.SetMinUpdateInterval(TimeSpan {
                Duration: ticks.max(10_000),
            });
        }
    }

    /// O quadro mais novo que o Windows já entregou. Os de antes são devolvidos.
    fn newest(&mut self) -> Result<Option<Frame>> {
        let what = "receber a imagem da tela";
        let mut newest: Option<Direct3D11CaptureFrame> = None;
        // Vazio também volta como erro.
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = newest.replace(frame) {
                let _ = old.Close();
            }
        }
        let Some(frame) = newest.map(Owned) else {
            return Ok(None);
        };
        self.last = Instant::now();
        let content = frame.0.ContentSize().doing(what)?;
        let time = frame.0.SystemRelativeTime().doing(what)?.Duration;
        // SAFETY: a textura é do quadro, que vai junto dela até o fim.
        let raw: ID3D11Texture2D = unsafe {
            frame
                .0
                .Surface()
                .and_then(|surface| surface.cast::<IDirect3DDxgiInterfaceAccess>())
                .and_then(|surface| surface.GetInterface())
                .doing(what)?
        };
        // Até a troca abaixo valer, a imagem vem cortada no tamanho antigo.
        let size = Size::new(
            content.Width.clamp(0, self.size.Width) as u32,
            content.Height.clamp(0, self.size.Height) as u32,
        );
        let wanted = usable(content);
        self.resized = None;
        if wanted != self.size {
            self.pool
                .Recreate(
                    &for_capture(&self.gpu)?,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    BUFFERS,
                    wanted,
                )
                .doing("acompanhar o tamanho da janela")?;
            self.size = wanted;
            self.resized = Some(Instant::now());
        }
        if size.is_empty() {
            return Ok(None);
        }
        Ok(Some(Frame {
            image: Image::Texture(Texture::wrap(
                &self.gpu,
                raw,
                size,
                Format::Bgra,
                Some(Box::new(frame)),
            )),
            // O Windows às vezes marca a hora em que o quadro vai aparecer, um pouco à frente.
            time_us: u64::try_from(time / 10).unwrap_or(0).min(now_us()),
        }))
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.pool.RemoveFrameArrived(self.arrived);
        let _ = self.item.RemoveClosed(self.closed);
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Um quadro do Windows, devolvido pra ele assim que ninguém mais usa. Só soltar demoraria.
struct Owned(Direct3D11CaptureFrame);

impl Drop for Owned {
    fn drop(&mut self) {
        let _ = self.0.Close();
    }
}

/// A placa do jeito que a captura pede.
fn for_capture(gpu: &Gpu) -> Result<IDirect3DDevice> {
    let what = "usar a placa na captura";
    let dxgi: IDXGIDevice = gpu.device().cast().doing(what)?;
    // SAFETY: só embrulha o dispositivo, que está aberto.
    unsafe { CreateDirect3D11DeviceFromDXGIDevice(&dxgi) }
        .and_then(|device| device.cast())
        .doing(what)
}

fn usable(size: SizeInt32) -> SizeInt32 {
    SizeInt32 {
        Width: size.Width.clamp(1, MAX_SIDE),
        Height: size.Height.clamp(1, MAX_SIDE),
    }
}

/// Esta versão do Windows tem este ajuste da captura?
fn has(property: &str) -> bool {
    let session = h!("Windows.Graphics.Capture.GraphicsCaptureSession");
    ApiInformation::IsPropertyPresent(session, &property.into()).unwrap_or(false)
}

/// Tirar a borda pede licença ao Windows, uma vez por programa. Num programa comum como este,
/// ele responde sozinho, sem perguntar nada pra pessoa.
fn may_hide_border() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    *ASKED.get_or_init(|| {
        GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless)
            .and_then(|asking| asking.join())
            .is_ok()
    })
}

/// Uma miniatura do que seria compartilhado, em BGRA e memória comum, cabendo em `max`. Abre e
/// fecha uma captura: peça só do que estiver aparecendo, fora da thread da interface. No
/// Windows 10, a borda amarela pisca em volta do que é olhado.
pub fn thumbnail(gpu: &Gpu, target: Target, max: Size) -> Result<Arc<Pixels>> {
    let mut source = ScreenSource::new(target, false);
    source.open(gpu)?;
    let until = Instant::now() + Duration::from_secs(1);
    while Instant::now() < until {
        match source.next(Duration::from_millis(100))? {
            Next::Frame(frame) => {
                let size = frame.size().canvas(max);
                return Converter::new(Some(gpu))
                    .convert(&frame, size, Format::Bgra)?
                    .to_memory();
            }
            Next::Paused(Pause::Minimized) => return Err(VideoError::Minimized),
            _ => {}
        }
    }
    Err(VideoError::Stuck("tirar a miniatura"))
}
