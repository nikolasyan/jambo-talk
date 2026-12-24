//! O quadro de vídeo: uma textura da placa ou uma imagem em memória comum.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use windows::Win32::Graphics::{
    Direct3D11::{
        ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE, D3D11_BOX,
        D3D11_CPU_ACCESS_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_FLAG_DO_NOT_WAIT,
        D3D11_MAP_READ, D3D11_SUBRESOURCE_DATA, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
        D3D11_USAGE_STAGING,
    },
    Dxgi::{
        Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_NV12, DXGI_SAMPLE_DESC},
        DXGI_ERROR_WAS_STILL_DRAWING,
    },
};

use crate::{
    error::{Doing, Result, VideoError},
    gpu::Gpu,
    pixels::{Format, Pixels},
    size::Size,
};

/// Quanto se espera a placa terminar uma cópia. Muito além disso, ela travou.
const COPY_PATIENCE: Duration = Duration::from_secs(2);

/// Um quadro e a hora em que foi capturado. Clonar não copia a imagem.
#[derive(Debug, Clone)]
pub struct Frame {
    pub image: Image,
    /// No relógio de quem capturou ([`crate::now_us`]), em microssegundos.
    pub time_us: u64,
}

/// Onde a imagem está.
#[derive(Debug, Clone)]
pub enum Image {
    /// Na placa de vídeo.
    Texture(Texture),
    /// Em memória comum.
    Memory(Arc<Pixels>),
}

impl Frame {
    pub fn in_memory(pixels: Pixels, time_us: u64) -> Self {
        Self {
            image: Image::Memory(Arc::new(pixels)),
            time_us,
        }
    }

    pub fn size(&self) -> Size {
        match &self.image {
            Image::Texture(texture) => texture.size(),
            Image::Memory(pixels) => pixels.size(),
        }
    }

    pub fn format(&self) -> Format {
        match &self.image {
            Image::Texture(texture) => texture.format(),
            Image::Memory(pixels) => pixels.format(),
        }
    }

    /// De qual placa é a textura. `None` em memória comum.
    pub fn gpu(&self) -> Option<&Gpu> {
        match &self.image {
            Image::Texture(texture) => Some(&texture.0.gpu),
            Image::Memory(_) => None,
        }
    }

    /// A imagem em memória comum, pra quem desenha em outra placa. Copia da placa se precisar.
    pub fn to_memory(&self) -> Result<Arc<Pixels>> {
        match &self.image {
            Image::Texture(texture) => Download::default().read(texture).map(Arc::new),
            Image::Memory(pixels) => Ok(pixels.clone()),
        }
    }
}

/// Onde quem chama quer receber as imagens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Delivery {
    /// Em memória comum, pra quem desenha em outro dispositivo (o iced, por exemplo).
    #[default]
    Memory,
    /// Como textura do dispositivo de [`crate::Graphics`], quando a placa fez o trabalho.
    Texture,
}

impl Delivery {
    pub(crate) fn apply(self, frame: Frame, download: &mut Download) -> Result<Frame> {
        match (self, &frame.image) {
            (Self::Memory, Image::Texture(texture)) => {
                Ok(Frame::in_memory(download.read(texture)?, frame.time_us))
            }
            _ => Ok(frame),
        }
    }
}

/// Uma imagem na placa de vídeo.
#[derive(Debug, Clone)]
pub struct Texture(Arc<Inner>);

struct Inner {
    raw: ID3D11Texture2D,
    size: Size,
    format: Format,
    gpu: Gpu,
    /// Quem é dono da textura e só pode soltar ela depois.
    _owner: Option<Box<dyn Send + Sync>>,
}

impl std::fmt::Debug for Inner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {:?} em {:?}", self.format, self.size, self.gpu)
    }
}

impl Texture {
    /// Embrulha uma textura do Windows. `size` é a parte que vale, a partir do canto.
    pub(crate) fn wrap(
        gpu: &Gpu,
        raw: ID3D11Texture2D,
        size: Size,
        format: Format,
        owner: Option<Box<dyn Send + Sync>>,
    ) -> Self {
        Self(Arc::new(Inner {
            raw,
            size,
            format,
            gpu: gpu.clone(),
            _owner: owner,
        }))
    }

    /// Uma textura nova, vazia.
    fn create(gpu: &Gpu, size: Size, format: Format) -> Result<Self> {
        let flags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        let desc = describe(size, format, flags.0 as u32);
        let raw = make(gpu, &desc, None)?;
        Ok(Self::wrap(gpu, raw, size, format, None))
    }

    /// Sobe uma imagem da memória comum pra placa.
    pub(crate) fn upload(gpu: &Gpu, pixels: &Pixels) -> Result<Self> {
        let size = pixels.size();
        let flags = D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE;
        let desc = describe(size, pixels.format(), flags.0 as u32);
        let line = match pixels.format() {
            Format::Bgra => size.width * 4,
            Format::Nv12 => size.width,
        };
        // Em NV12, o Windows lê a cor logo depois do brilho, com a mesma linha: é
        // exatamente como o `Pixels` guarda.
        let start = D3D11_SUBRESOURCE_DATA {
            pSysMem: pixels.data().as_ptr().cast(),
            SysMemPitch: line,
            SysMemSlicePitch: 0,
        };
        let raw = make(gpu, &desc, Some(&start))?;
        Ok(Self::wrap(gpu, raw, size, pixels.format(), None))
    }

    /// A textura do Windows, pra desenhar. A imagem vai do canto até [`Texture::size`]; o que
    /// passar disso é sobra. Não escreva nela: outras partes podem estar lendo.
    pub fn raw(&self) -> &ID3D11Texture2D {
        &self.0.raw
    }

    pub fn size(&self) -> Size {
        self.0.size
    }

    pub fn format(&self) -> Format {
        self.0.format
    }

    pub fn gpu(&self) -> &Gpu {
        &self.0.gpu
    }
}

/// Traz imagens da placa pra memória comum. Guarda a cópia do meio do caminho entre um quadro
/// e outro, então vale ter um pra cada vídeo.
#[derive(Default)]
pub(crate) struct Download(Option<(Gpu, Size, Format, ID3D11Texture2D)>);

impl Download {
    /// Espera a placa terminar, sem segurar quem mais usa ela.
    pub fn read(&mut self, from: &Texture) -> Result<Pixels> {
        let gpu = from.gpu();
        gpu.check()?;
        let what = "copiar a imagem da placa";
        let (size, format) = (from.size(), from.format());
        let kept = self
            .0
            .take()
            .filter(|(g, s, f, _)| (g, *s, *f) == (gpu, size, format));
        let copy = match kept {
            Some((_, _, _, copy)) => copy,
            None => {
                let mut desc = describe(size, format, 0);
                desc.Usage = D3D11_USAGE_STAGING;
                desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                make(gpu, &desc, None)?
            }
        };
        copy_visible(gpu, &copy, from.raw(), 0, size);

        let began = Instant::now();
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        loop {
            // SAFETY: `copy` é nossa e pode ser lida. Sem esperar lá dentro, a trava do
            // contexto não fica presa.
            let done = unsafe {
                gpu.context().Map(
                    &copy,
                    0,
                    D3D11_MAP_READ,
                    D3D11_MAP_FLAG_DO_NOT_WAIT.0 as u32,
                    Some(&mut map),
                )
            };
            match done {
                Ok(()) => break,
                Err(e) if e.code() == DXGI_ERROR_WAS_STILL_DRAWING => {}
                Err(e) => return Err(gpu.explain(crate::error::from_windows(what, &e))),
            }
            if began.elapsed() > COPY_PATIENCE {
                return Err(gpu.explain(VideoError::Stuck(what)));
            }
            std::thread::sleep(Duration::from_micros(300));
        }
        let (rows, line) = match format {
            Format::Bgra => (size.height as usize, size.width as usize * 4),
            Format::Nv12 => (size.height as usize * 3 / 2, size.width as usize),
        };
        let pitch = map.RowPitch as usize;
        let mut data = Vec::with_capacity(rows * line);
        if !map.pData.is_null() && pitch >= line {
            // SAFETY: o Windows mapeou `rows` linhas de `pitch` bytes, e nada escreve nelas
            // até o `Unmap`. Da última, só se lê a parte que existe.
            let from = unsafe {
                std::slice::from_raw_parts(map.pData.cast::<u8>(), pitch * (rows - 1) + line)
            };
            for row in from.chunks(pitch) {
                data.extend_from_slice(&row[..line]);
            }
        }
        // SAFETY: mapeada logo acima.
        unsafe { gpu.context().Unmap(&copy, 0) };
        gpu.check()?;
        self.0 = Some((gpu.clone(), size, format, copy));
        Pixels::new(size, format, data).ok_or(VideoError::Stuck(what))
    }
}

/// Copia a parte que vale de `from`, na fatia `slice`, pro canto de `to`.
pub(crate) fn copy_visible(
    gpu: &Gpu,
    to: &ID3D11Texture2D,
    from: &ID3D11Texture2D,
    slice: u32,
    size: Size,
) {
    let area = D3D11_BOX {
        left: 0,
        top: 0,
        front: 0,
        right: size.width,
        bottom: size.height,
        back: 1,
    };
    // SAFETY: as duas são da mesma placa, com o mesmo formato, e a área cabe nas duas.
    unsafe {
        gpu.context()
            .CopySubresourceRegion(to, 0, 0, 0, 0, from, slice, Some(&area));
    }
}

fn describe(size: Size, format: Format, bind: u32) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: size.width,
        Height: size.height,
        MipLevels: 1,
        ArraySize: 1,
        Format: dxgi(format),
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: bind,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    }
}

pub(crate) fn dxgi(format: Format) -> DXGI_FORMAT {
    match format {
        Format::Bgra => DXGI_FORMAT_B8G8R8A8_UNORM,
        Format::Nv12 => DXGI_FORMAT_NV12,
    }
}

fn make(
    gpu: &Gpu,
    desc: &D3D11_TEXTURE2D_DESC,
    start: Option<&D3D11_SUBRESOURCE_DATA>,
) -> Result<ID3D11Texture2D> {
    let mut texture = None;
    // SAFETY: `desc` e `start` valem durante a chamada; o Windows copia o que precisa.
    unsafe {
        gpu.device()
            .CreateTexture2D(desc, start.map(std::ptr::from_ref), Some(&mut texture))
    }
    .doing("criar uma imagem na placa")
    .map_err(|e| gpu.explain(e))?;
    texture.ok_or(VideoError::Stuck("criar uma imagem na placa"))
}

/// Texturas reaproveitadas: criar uma por quadro custa caro. Uma volta pra fila quando
/// ninguém mais está com ela.
pub(crate) struct Pool {
    gpu: Gpu,
    size: Size,
    format: Format,
    textures: Vec<Texture>,
}

/// Guarda até este tanto. Se a interface segurar mais, as outras são criadas e soltas.
const POOL: usize = 8;

impl Pool {
    pub fn new(gpu: &Gpu, size: Size, format: Format) -> Self {
        Self {
            gpu: gpu.clone(),
            size,
            format,
            textures: Vec::new(),
        }
    }

    pub fn fits(&self, gpu: &Gpu, size: Size, format: Format) -> bool {
        self.gpu == *gpu && self.size == size && self.format == format
    }

    /// Uma textura que ninguém está usando.
    pub fn take(&mut self) -> Result<Texture> {
        // `get_mut` só dá certo quando a única cópia é a daqui.
        let free = self
            .textures
            .iter_mut()
            .find_map(|t| Arc::get_mut(&mut t.0).is_some().then(|| t.clone()));
        if let Some(texture) = free {
            return Ok(texture);
        }
        let texture = Texture::create(&self.gpu, self.size, self.format)?;
        if self.textures.len() < POOL {
            self.textures.push(texture.clone());
        }
        Ok(texture)
    }
}
