//! A placa de vídeo: abre o dispositivo D3D11 que a captura, a compressão, a descompressão
//! e a interface dividem, e percebe quando ele se perde.

use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex, OnceLock, PoisonError, Weak,
};

use windows::{
    core::Interface,
    Win32::{
        Foundation::{HMODULE, LUID},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP,
                D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
            },
            Direct3D11::{
                D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
                ID3D11VideoContext1, ID3D11VideoDevice, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_SDK_VERSION,
            },
            Dxgi::IDXGIDevice,
        },
        Media::MediaFoundation::{
            IMFDXGIDeviceManager, MFCreateDXGIDeviceManager, MFStartup, MFSTARTUP_FULL, MF_VERSION,
        },
        System::Com::CoIncrementMTAUsage,
    },
};

use crate::{
    convert::Machine,
    error::{Doing, Result, VideoError},
};

/// Liga o COM e o Media Foundation pro processo todo, uma vez só. Nunca desliga: ligar e
/// desligar a cada chamada só daria chance de alguém usar no meio.
pub(crate) fn start_windows_media() -> Result<()> {
    static STARTED: OnceLock<Result<()>> = OnceLock::new();
    STARTED
        .get_or_init(|| {
            // SAFETY: chamadas sem ponteiros. Com o COM assim, qualquer thread nossa já
            // nasce podendo usar, sem cada uma ter que ligar e desligar o seu.
            unsafe {
                CoIncrementMTAUsage().doing("ligar o COM")?;
                MFStartup(MF_VERSION, MFSTARTUP_FULL).doing("ligar o Media Foundation")
            }
        })
        .clone()
}

/// Um dispositivo da placa de vídeo. Clonar é barato e aponta pro mesmo.
#[derive(Clone)]
pub struct Gpu(Arc<Inner>);

struct Inner {
    id: u64,
    name: String,
    hardware: bool,
    luid: LUID,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    video: Option<(ID3D11VideoDevice, ID3D11VideoContext1)>,
    manager: IMFDXGIDeviceManager,
    machine: Mutex<Weak<Machine>>,
    lost: AtomicBool,
}

// SAFETY: o dispositivo do D3D11 pode ser usado de qualquer thread, e o contexto também,
// porque `wrap` liga a proteção dele. O gerente do Media Foundation tem a trava própria.
unsafe impl Send for Inner {}
unsafe impl Sync for Inner {}

impl std::fmt::Debug for Gpu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Gpu({}, {})", self.0.id, self.0.name)
    }
}

impl PartialEq for Gpu {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Gpu {
    /// Abre a placa principal. Sem placa que sirva, abre a de mentira do Windows (WARP),
    /// que desenha no processador: devagar, mas a captura ainda funciona.
    pub fn open() -> Result<Self> {
        start_windows_media()?;
        Self::create(D3D_DRIVER_TYPE_HARDWARE).or_else(|e| {
            tracing::warn!("sem placa de vídeo, usando o processador: {e}");
            Self::open_software()
        })
    }

    /// Abre só a placa de mentira do Windows.
    pub fn open_software() -> Result<Self> {
        start_windows_media()?;
        Self::create(D3D_DRIVER_TYPE_WARP)
    }

    fn create(kind: D3D_DRIVER_TYPE) -> Result<Self> {
        let open = |flags: D3D11_CREATE_DEVICE_FLAG| {
            let levels = [
                D3D_FEATURE_LEVEL_11_1,
                D3D_FEATURE_LEVEL_11_0,
                D3D_FEATURE_LEVEL_10_1,
            ];
            let mut device = None;
            // SAFETY: os ponteiros valem durante a chamada, e `device` é nosso.
            unsafe {
                D3D11CreateDevice(
                    None,
                    kind,
                    HMODULE::default(),
                    flags,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    None,
                )
            }?;
            device.ok_or_else(windows::core::Error::empty)
        };
        // Driver sem a parte de vídeo ainda serve pra capturar.
        let device = open(D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)
            .or_else(|_| open(D3D11_CREATE_DEVICE_BGRA_SUPPORT))
            .doing("abrir a placa de vídeo")?;
        Self::wrap(device, kind == D3D_DRIVER_TYPE_HARDWARE)
    }

    /// Usa um dispositivo que já existe.
    pub(crate) fn wrap(device: ID3D11Device, hardware: bool) -> Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let what = "preparar a placa de vídeo";
        // SAFETY: chamadas simples num dispositivo aberto; os ponteiros são de variáveis daqui.
        unsafe {
            let context = device.GetImmediateContext().doing(what)?;
            // Várias threads usam o mesmo contexto, e o Media Foundation exige isto.
            let shared: ID3D11Multithread = device.cast().doing(what)?;
            let _ = shared.SetMultithreadProtected(true);
            let adapter = device
                .cast::<IDXGIDevice>()
                .and_then(|dxgi| dxgi.GetAdapter())
                .and_then(|adapter| adapter.GetDesc())
                .doing(what)?;
            let video = device
                .cast::<ID3D11VideoDevice>()
                .and_then(|video| Ok((video, context.cast::<ID3D11VideoContext1>()?)))
                .ok();
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager).doing(what)?;
            let manager = manager.ok_or(VideoError::Unsupported("o vídeo na placa"))?;
            manager.ResetDevice(&device, token).doing(what)?;
            let name = String::from_utf16_lossy(&adapter.Description);
            Ok(Self(Arc::new(Inner {
                id: NEXT.fetch_add(1, Ordering::Relaxed),
                name: name.trim_end_matches('\0').to_owned(),
                hardware,
                luid: adapter.AdapterLuid,
                device,
                context,
                video,
                manager,
                machine: Mutex::default(),
                lost: AtomicBool::new(false),
            })))
        }
    }

    /// Muda a cada dispositivo aberto. É o que diz de quem é cada quadro.
    pub fn id(&self) -> u64 {
        self.0.id
    }

    /// O nome da placa, como o Windows mostra.
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// `false` na placa de mentira, que roda no processador.
    pub fn is_hardware(&self) -> bool {
        self.0.hardware
    }

    /// O dispositivo, pra interface desenhar os quadros direto dele.
    pub fn device(&self) -> &ID3D11Device {
        &self.0.device
    }

    pub(crate) fn context(&self) -> &ID3D11DeviceContext {
        &self.0.context
    }

    pub(crate) fn video(&self) -> Option<&(ID3D11VideoDevice, ID3D11VideoContext1)> {
        self.0.video.as_ref()
    }

    /// O conversor de imagem desta placa, que todos dividem.
    pub(crate) fn machine(&self) -> &Mutex<Weak<Machine>> {
        &self.0.machine
    }

    pub(crate) fn luid(&self) -> LUID {
        self.0.luid
    }

    pub(crate) fn manager(&self) -> &IMFDXGIDeviceManager {
        &self.0.manager
    }

    /// O gerente que o Media Foundation usa pra trabalhar nesta placa, como as peças dele
    /// pedem: o endereço, que vale enquanto este `Gpu` existir.
    pub(crate) fn manager_address(&self) -> usize {
        self.0.manager.as_raw() as usize
    }

    /// Erro se o dispositivo se perdeu: o driver reiniciou, a placa foi trocada ou saiu.
    pub fn check(&self) -> Result<()> {
        // SAFETY: só pergunta o estado.
        let gone = self.0.lost.load(Ordering::Relaxed)
            || unsafe { self.0.device.GetDeviceRemovedReason() }.is_err();
        if gone {
            self.0.lost.store(true, Ordering::Relaxed);
            return Err(VideoError::GpuLost);
        }
        Ok(())
    }

    /// Finge que o driver reiniciou, pra testar a volta sem mexer no driver de verdade.
    #[doc(hidden)]
    pub fn pretend_lost(&self) {
        self.0.lost.store(true, Ordering::Relaxed);
    }

    /// Um erro qualquer pode ser só o sintoma de a placa ter se perdido: nesse caso, é isso
    /// que quem chama precisa saber.
    pub(crate) fn explain(&self, e: VideoError) -> VideoError {
        if self.check().is_err() {
            return VideoError::GpuLost;
        }
        e
    }
}

/// A placa que todo mundo usa agora. Quando ela se perde, o primeiro que pedir abre outra, e
/// os seguintes recebem essa mesma.
#[derive(Default)]
pub struct Graphics(Mutex<Option<Gpu>>);

impl Graphics {
    pub fn new() -> Self {
        Self::default()
    }

    /// Começa com esta placa, já aberta.
    pub fn with(gpu: Gpu) -> Self {
        Self(Mutex::new(Some(gpu)))
    }

    /// A placa que vale agora, aberta de novo se a anterior se perdeu.
    pub fn current(&self) -> Result<Gpu> {
        let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(gpu) = now.as_ref() {
            if gpu.check().is_ok() {
                return Ok(gpu.clone());
            }
        }
        // Solta a perdida antes: o Windows só libera a memória dela sem ninguém usando.
        *now = None;
        let gpu = Gpu::open()?;
        tracing::info!("placa de vídeo: {}", gpu.name());
        *now = Some(gpu.clone());
        Ok(gpu)
    }
}

#[cfg(test)]
mod tests {
    use windows::{
        core::{IUnknown, Interface},
        Win32::Graphics::{
            Direct3D11on12::D3D11On12CreateDevice,
            Direct3D12::{
                D3D12CreateDevice, ID3D12CommandQueue, ID3D12Device5, D3D12_COMMAND_QUEUE_DESC,
            },
        },
    };

    use super::*;
    use crate::{pattern::bars, Converter, Format, Frame, Size};

    /// Arranca de verdade um dispositivo, sem mexer no driver nem nos outros programas: o
    /// D3D12 deixa remover só o próprio, e o D3D11 montado em cima dele cai junto.
    #[test]
    fn dispositivo_arrancado_de_verdade_vira_placa_perdida() {
        start_windows_media().unwrap();
        let (below, gpu) = unsafe {
            let mut below: Option<ID3D12Device5> = None;
            if D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut below).is_err() {
                return;
            }
            let below = below.unwrap();
            let queue: ID3D12CommandQueue = below
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default())
                .unwrap();
            let queues = [Some(queue.cast::<IUnknown>().unwrap())];
            let mut device = None;
            D3D11On12CreateDevice(
                &below,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT.0,
                None,
                Some(&queues),
                0,
                Some(&mut device),
                None,
                None,
            )
            .unwrap();
            (below, Gpu::wrap(device.unwrap(), true).unwrap())
        };
        assert!(gpu.check().is_ok());
        let size = Size::new(320, 180);
        let texture = crate::frame::Texture::upload(&gpu, &bars(size, 0)).unwrap();
        unsafe { below.RemoveDevice() };
        assert_eq!(gpu.check(), Err(VideoError::GpuLost));
        let image = crate::Image::Texture(texture);
        let lost = Frame { image, time_us: 0 }.to_memory();
        assert_eq!(lost.unwrap_err(), VideoError::GpuLost);
        if gpu.video().is_some() {
            let frame = Frame::in_memory(bars(size, 0), 0);
            let lost = Converter::new(Some(&gpu)).convert(&frame, size, Format::Nv12);
            assert_eq!(lost.unwrap_err(), VideoError::GpuLost);
        }
        // Os outros dispositivos do PC seguem vivos.
        assert!(Gpu::open().unwrap().check().is_ok());
    }
}
