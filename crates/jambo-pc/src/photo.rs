//! As fotos de perfil, abertas e reduzidas pelo próprio Windows.

use std::path::{Path, PathBuf};

use jambo_core::{motion, Blob};
use windows::{
    core::{w, Interface, GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, GENERIC_READ, HWND, RPC_E_CHANGED_MODE},
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatGif, GUID_ContainerFormatJpeg,
            GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppPBGRA,
            GUID_WICPixelFormat32bppRGBA, IWICBitmapDecoder, IWICBitmapFrameDecode,
            IWICBitmapSource, IWICImagingFactory, IWICMetadataQueryReader, WICBitmapDitherTypeNone,
            WICBitmapEncoderNoCache, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
            WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical,
            WICBitmapTransformOptions, WICBitmapTransformRotate0, WICBitmapTransformRotate180,
            WICBitmapTransformRotate270, WICBitmapTransformRotate90,
            WICDecodeMetadataCacheOnDemand, WICRect,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IStream,
            StructuredStorage::{CreateStreamOnHGlobal, PROPBAG2, PROPVARIANT},
            CLSCTX_INPROC_SERVER, COINIT, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
            STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET,
        },
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FileOpenDialog, IFileOpenDialog, FOS_FILEMUSTEXIST,
            FOS_FORCEFILESYSTEM, SIGDN_FILESYSPATH,
        },
    },
};

/// Lado da foto que vai pros amigos, e a qualidade do JPEG. Fica em uns 5 a 10 KB.
pub const SIDE: u32 = 128;
const QUALITY: f32 = 0.82;

/// Largura e altura do banner do perfil.
pub const BANNER: (u32, u32) = (720, 240);

/// O que tentar com o banner até ele caber: por quanto dividir a medida, e a qualidade.
const BANNER_TRIES: [(u32, f32); 7] = [
    (1, 0.82),
    (1, 0.7),
    (1, 0.55),
    (1, 0.4),
    (2, 0.5),
    (3, 0.4),
    (4, 0.3),
];

/// O que tentar com cada quadro da foto que se mexe até tudo caber: o lado e a qualidade.
const MOTION_TRIES: [(u32, f32); 6] = [
    (SIDE, 0.75),
    (SIDE, 0.6),
    (SIDE, 0.45),
    (96, 0.5),
    (96, 0.3),
    (64, 0.3),
];

/// Um GIF maior que isto abriria centenas de MB.
const MAX_GIF_SIDE: u32 = 4_096;

/// Maior que isto não é foto.
const MAX_SIDE: u32 = 30_000;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PhotoError {
    #[error("esse arquivo não é uma imagem que o Windows saiba abrir")]
    NotAnImage,
    #[error("a imagem é grande demais")]
    TooBig,
    #[error("não deu pra ler o arquivo: {0}")]
    Unreadable(String),
}

impl From<windows::core::Error> for PhotoError {
    fn from(err: windows::core::Error) -> Self {
        // Os erros do próprio leitor de imagens começam assim.
        if err.code().0 as u32 & 0xFFFF_0000 == 0x8898_0000 {
            Self::NotAnImage
        } else {
            Self::Unreadable(err.message())
        }
    }
}

/// Uma imagem aberta: quatro bytes por ponto (vermelho, verde, azul e opacidade).
#[derive(Clone, PartialEq, Eq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Abre uma foto que veio da rede, já conferida pelo `jambo-core`.
pub fn open(image: &[u8]) -> Result<Picture, PhotoError> {
    let _com = Com::start(COINIT_MULTITHREADED)?;
    unsafe {
        let factory = factory()?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(image)?;
        let decoder = factory.CreateDecoderFromStream(
            &stream,
            std::ptr::null(),
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        size(&frame)?;
        let source = turn(&factory, &frame.cast()?, orientation(&frame))?;
        let source = convert(&factory, &source, &GUID_WICPixelFormat32bppRGBA)?;
        let (width, height) = size(&source)?;
        let mut rgba = vec![0; width as usize * height as usize * 4];
        source.CopyPixels(std::ptr::null(), width * 4, &mut rgba)?;
        Ok(Picture {
            width,
            height,
            rgba,
        })
    }
}

/// A foto que a pessoa escolheu, cortada no meio, reduzida e pronta pro perfil, no formato que
/// o `jambo-core` guarda. De um GIF que se mexe vêm também os quadros
/// ([`jambo_core::motion`]), e a foto é o primeiro. Pode levar um segundo numa foto grande.
pub fn avatar(file: &Path) -> Result<(String, Option<Blob>), PhotoError> {
    from_file(file, |factory, decoder| {
        // SAFETY: as peças do Windows são desta thread, e vivem até o fim da conta.
        unsafe {
            if let Some(gif) = Gif::open(decoder)? {
                let frames = gif.frames(factory, decoder)?;
                if let Some((_, first)) = frames.first() {
                    let still = bgra_jpeg(factory, SIDE, first, QUALITY)?;
                    return Ok((url_of(&still), pack(factory, &frames)?));
                }
            }
            let jpeg = shrink(factory, decoder, (SIDE, SIDE), QUALITY)?;
            Ok((url_of(&jpeg), None))
        }
    })
}

/// Um quadro já cortado, com [`SIDE`] pontos de lado: quanto dura, em ms, e os pontos.
type Drawn = (u16, Vec<u8>);

/// Um GIF com mais de um quadro.
struct Gif {
    size: (u32, u32),
    /// Quanto dura cada quadro usado, em ms.
    delays: Vec<u32>,
    /// Quanto dura tudo, até o limite.
    total: u32,
}

impl Gif {
    /// `None` se é outro tipo de imagem ou um GIF parado.
    unsafe fn open(decoder: &IWICBitmapDecoder) -> Result<Option<Self>, PhotoError> {
        if decoder.GetContainerFormat()? != GUID_ContainerFormatGif {
            return Ok(None);
        }
        let count = decoder.GetFrameCount()?;
        if count < 2 {
            return Ok(None);
        }
        let about = decoder.GetMetadataQueryReader()?;
        let side = |path| number(&about, path).map(u32::from).filter(|n| *n > 0);
        let (Some(width), Some(height)) = (
            side(w!("/logscrdesc/Width")),
            side(w!("/logscrdesc/Height")),
        ) else {
            return Err(PhotoError::NotAnImage);
        };
        if width.max(height) > MAX_GIF_SIDE {
            return Err(PhotoError::TooBig);
        }
        let (mut delays, mut total) = (Vec::new(), 0);
        for n in 0..count {
            let about = decoder.GetFrame(n)?.GetMetadataQueryReader()?;
            // Em centésimos. Quase zero quer dizer "tanto faz", e os navegadores usam 100 ms.
            let delay = number(&about, w!("/grctlext/Delay")).unwrap_or(0);
            let delay = if delay < 2 {
                100
            } else {
                u32::from(delay) * 10
            };
            delays.push(delay);
            total += delay;
            if total >= motion::MAX_MS {
                break;
            }
        }
        Ok((delays.len() > 1).then(|| Self {
            size: (width, height),
            delays,
            total: total.min(motion::MAX_MS),
        }))
    }

    /// Desenha um quadro por cima do outro, como o GIF manda, e fica com os que cabem.
    unsafe fn frames(
        &self,
        factory: &IWICImagingFactory,
        decoder: &IWICBitmapDecoder,
    ) -> Result<Vec<Drawn>, PhotoError> {
        let (width, height) = self.size;
        let mut canvas = vec![0; width as usize * height as usize * 4];
        // Quadros demais: pula alguns, sempre no mesmo passo.
        let step = self.total.div_ceil(motion::MAX_FRAMES as u32);
        let min = u32::from(motion::MIN_FRAME_MS);
        let mut kept: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut at = 0;
        for (n, delay) in self.delays.iter().enumerate() {
            let frame = decoder.GetFrame(n as u32)?;
            let about = frame.GetMetadataQueryReader()?;
            let get = |path| number(&about, path).map_or(0, usize::from);
            let (left, top) = (get(w!("/imgdesc/Left")), get(w!("/imgdesc/Top")));
            let disposal = get(w!("/grctlext/Disposal"));
            let before = (disposal == 3).then(|| canvas.clone());
            let area = Area {
                left,
                top,
                size: size(&frame)?,
                canvas: self.size,
            };
            let source = convert(factory, &frame.cast()?, &GUID_WICPixelFormat32bppPBGRA)?;
            let mut pixels = vec![0; area.size.0 as usize * area.size.1 as usize * 4];
            source.CopyPixels(std::ptr::null(), area.size.0 * 4, &mut pixels)?;
            area.draw(&mut canvas, Some(&pixels));
            let due = kept.last().is_none_or(|(last, _)| at >= last + step);
            if due && kept.len() < motion::MAX_FRAMES && self.total >= at + min {
                kept.push((at, small(factory, &canvas, self.size)?));
            }
            match (disposal, before) {
                (2, _) => area.draw(&mut canvas, None),
                (_, Some(before)) => canvas = before,
                _ => {}
            }
            at += delay;
        }
        let ends: Vec<u32> = (kept.iter().skip(1).map(|(at, _)| *at))
            .chain([self.total])
            .collect();
        let drawn = kept.into_iter().zip(ends);
        Ok(drawn
            .map(|((at, pixels), end)| ((end - at) as u16, pixels))
            .collect())
    }
}

/// Onde um quadro do GIF fica no desenho inteiro.
struct Area {
    left: usize,
    top: usize,
    size: (u32, u32),
    canvas: (u32, u32),
}

impl Area {
    /// Põe os pontos no lugar, ou apaga. O que sai do desenho é ignorado.
    fn draw(&self, canvas: &mut [u8], pixels: Option<&[u8]>) {
        let (width, height) = (self.canvas.0 as usize, self.canvas.1 as usize);
        let wide = self.size.0 as usize;
        let seen = wide.min(width.saturating_sub(self.left));
        for y in 0..(self.size.1 as usize).min(height.saturating_sub(self.top)) {
            let start = ((self.top + y) * width + self.left) * 4;
            let row = &mut canvas[start..start + seen * 4];
            let Some(pixels) = pixels else {
                row.fill(0);
                continue;
            };
            let new = &pixels[y * wide * 4..][..seen * 4];
            for (old, new) in row
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(new.as_chunks::<4>().0)
            {
                // No GIF um ponto é inteiro ou não é nada.
                if new[3] != 0 {
                    *old = *new;
                }
            }
        }
    }
}

/// O meio de um desenho, com [`SIDE`] pontos de lado.
unsafe fn small(
    factory: &IWICImagingFactory,
    pixels: &[u8],
    of: (u32, u32),
) -> Result<Vec<u8>, PhotoError> {
    let (width, height) = of;
    let format = &GUID_WICPixelFormat32bppPBGRA;
    let whole = factory.CreateBitmapFromMemory(width, height, format, width * 4, pixels)?;
    let cut = width.min(height);
    let clipper = factory.CreateBitmapClipper()?;
    let middle = WICRect {
        X: ((width - cut) / 2) as i32,
        Y: ((height - cut) / 2) as i32,
        Width: cut as i32,
        Height: cut as i32,
    };
    clipper.Initialize(&whole, &middle)?;
    Ok(scale(factory, &clipper.cast()?, SIDE)?)
}

unsafe fn scale(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    side: u32,
) -> windows::core::Result<Vec<u8>> {
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(source, side, side, WICBitmapInterpolationModeFant)?;
    let mut out = vec![0; (side * side * 4) as usize];
    scaler.CopyPixels(std::ptr::null(), side * 4, &mut out)?;
    Ok(out)
}

/// Os quadros num pacote que cabe, perdendo qualidade se preciso.
unsafe fn pack(factory: &IWICImagingFactory, frames: &[Drawn]) -> Result<Option<Blob>, PhotoError> {
    for (side, quality) in MOTION_TRIES {
        let mut images = Vec::new();
        for (ms, pixels) in frames {
            let image = if side == SIDE {
                bgra_jpeg(factory, side, pixels, quality)?
            } else {
                let format = &GUID_WICPixelFormat32bppPBGRA;
                let whole = factory.CreateBitmapFromMemory(SIDE, SIDE, format, SIDE * 4, pixels)?;
                let pixels = scale(factory, &whole.cast()?, side)?;
                bgra_jpeg(factory, side, &pixels, quality)?
            };
            images.push((*ms, image));
        }
        if let Some(pack) = motion::pack(&images) {
            return Ok(Some(pack));
        }
    }
    // Só com um quadro que preste.
    Ok(None)
}

unsafe fn bgra_jpeg(
    factory: &IWICImagingFactory,
    side: u32,
    bgra: &[u8],
    quality: f32,
) -> windows::core::Result<Vec<u8>> {
    jpeg(factory, side, side, &without_alpha(bgra), quality)
}

/// Já multiplicado pela opacidade: o que era transparente fica preto.
fn without_alpha(bgra: &[u8]) -> Vec<u8> {
    let points = bgra.as_chunks::<4>().0.iter();
    points.flat_map(|p| [p[0], p[1], p[2]]).collect()
}

/// Um número dos recados do arquivo.
unsafe fn number(about: &IWICMetadataQueryReader, path: PCWSTR) -> Option<u16> {
    let mut value = PROPVARIANT::default();
    about.GetMetadataByName(path, &mut value).ok()?;
    u16::try_from(&value).ok()
}

/// O mesmo, pro banner do perfil. Perde qualidade até caber em `max` letras.
pub fn banner(file: &Path, max: usize) -> Result<String, PhotoError> {
    from_file(file, |factory, decoder| {
        for (part, quality) in BANNER_TRIES {
            let size = (BANNER.0 / part, BANNER.1 / part);
            // SAFETY: igual ao de cima.
            let url = url_of(&unsafe { shrink(factory, decoder, size, quality)? });
            if url.len() <= max {
                return Ok(url);
            }
        }
        Err(PhotoError::TooBig)
    })
}

fn url_of(jpeg: &[u8]) -> String {
    format!("data:image/jpeg;base64,{}", base64(jpeg))
}

fn from_file<T>(
    file: &Path,
    make: impl FnOnce(&IWICImagingFactory, &IWICBitmapDecoder) -> Result<T, PhotoError>,
) -> Result<T, PhotoError> {
    let _com = Com::start(COINIT_MULTITHREADED)?;
    unsafe {
        let factory = factory()?;
        let path: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(file.as_os_str())
            .chain([0])
            .collect();
        let decoder = factory.CreateDecoderFromFilename(
            PCWSTR(path.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        make(&factory, &decoder)
    }
}

/// O maior pedaço de `of` com a proporção de `like`.
fn piece(of: (u32, u32), like: (u32, u32)) -> (u32, u32) {
    let part = |a: u32, b: u32, c: u32| (u64::from(a) * u64::from(b) / u64::from(c)) as u32;
    (
        of.0.min(part(of.1, like.0, like.1)).max(1),
        of.1.min(part(of.0, like.1, like.0)).max(1),
    )
}

unsafe fn shrink(
    factory: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
    wanted: (u32, u32),
    quality: f32,
) -> Result<Vec<u8>, PhotoError> {
    let frame = decoder.GetFrame(0)?;
    let (width, height) = size(&frame)?;
    // A foto de celular vem deitada, com um recado de como virar: o corte e a medida são os
    // de antes de virar.
    let orientation = orientation(&frame);
    let lying = if (5..=8).contains(&orientation) {
        (wanted.1, wanted.0)
    } else {
        wanted
    };
    let cut = piece((width, height), lying);
    let clipper = factory.CreateBitmapClipper()?;
    let middle = WICRect {
        X: ((width - cut.0) / 2) as i32,
        Y: ((height - cut.1) / 2) as i32,
        Width: cut.0 as i32,
        Height: cut.1 as i32,
    };
    clipper.Initialize(&frame, &middle)?;
    // Já multiplicado pela opacidade: o que é transparente fica preto, como na v0.1.3.
    let solid = convert(factory, &clipper.cast()?, &GUID_WICPixelFormat32bppPBGRA)?;
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(&solid, lying.0, lying.1, WICBitmapInterpolationModeFant)?;
    let turned = turn(factory, &scaler.cast()?, orientation)?;
    let (width, height) = wanted;
    let mut bgra = vec![0; (width * height * 4) as usize];
    turned.CopyPixels(std::ptr::null(), width * 4, &mut bgra)?;
    Ok(jpeg(
        factory,
        width,
        height,
        &without_alpha(&bgra),
        quality,
    )?)
}

unsafe fn factory() -> windows::core::Result<IWICImagingFactory> {
    CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
}

unsafe fn size(source: &IWICBitmapSource) -> Result<(u32, u32), PhotoError> {
    let (mut width, mut height) = (0, 0);
    source.GetSize(&mut width, &mut height)?;
    match (width, height) {
        (0, _) | (_, 0) => Err(PhotoError::NotAnImage),
        (width, height) if width.max(height) > MAX_SIDE => Err(PhotoError::TooBig),
        size => Ok(size),
    }
}

unsafe fn convert(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    format: &GUID,
) -> windows::core::Result<IWICBitmapSource> {
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(
        source,
        format,
        WICBitmapDitherTypeNone,
        None,
        0.0,
        WICBitmapPaletteTypeCustom,
    )?;
    converter.cast()
}

/// O recado da câmera de como a foto tem que ser virada. Sem ele, fica como está.
unsafe fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    let read = |path| {
        let reader = frame.GetMetadataQueryReader().ok()?;
        let mut value = PROPVARIANT::default();
        reader.GetMetadataByName(path, &mut value).ok()?;
        u16::try_from(&value).ok()
    };
    // No JPEG e no TIFF.
    read(w!("/app1/ifd/{ushort=274}"))
        .or_else(|| read(w!("/ifd/{ushort=274}")))
        .unwrap_or(1)
}

unsafe fn turn(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    orientation: u16,
) -> windows::core::Result<IWICBitmapSource> {
    let (rotate, flip) = match orientation {
        2 => (WICBitmapTransformRotate0, WICBitmapTransformFlipHorizontal),
        3 => (WICBitmapTransformRotate180, WICBitmapTransformRotate0),
        4 => (WICBitmapTransformRotate0, WICBitmapTransformFlipVertical),
        5 => (WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
        6 => (WICBitmapTransformRotate90, WICBitmapTransformRotate0),
        7 => (
            WICBitmapTransformRotate270,
            WICBitmapTransformFlipHorizontal,
        ),
        8 => (WICBitmapTransformRotate270, WICBitmapTransformRotate0),
        _ => return Ok(source.clone()),
    };
    // Virar primeiro e espelhar depois: juntos, a ordem não é a que se espera.
    let mut turned = source.clone();
    for step in [rotate, flip] {
        if step != WICBitmapTransformRotate0 {
            turned = transform(factory, &turned, step)?;
        }
    }
    Ok(turned)
}

unsafe fn transform(
    factory: &IWICImagingFactory,
    source: &IWICBitmapSource,
    step: WICBitmapTransformOptions,
) -> windows::core::Result<IWICBitmapSource> {
    let rotator = factory.CreateBitmapFlipRotator()?;
    rotator.Initialize(source, step)?;
    rotator.cast()
}

unsafe fn jpeg(
    factory: &IWICImagingFactory,
    width: u32,
    height: u32,
    bgr: &[u8],
    quality: f32,
) -> windows::core::Result<Vec<u8>> {
    let stream = CreateStreamOnHGlobal(Default::default(), true)?;
    let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
    encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
    let (mut frame, mut options) = (None, None);
    encoder.CreateNewFrame(&mut frame, &mut options)?;
    let frame = frame.ok_or_else(windows::core::Error::empty)?;
    if let Some(options) = &options {
        let mut name = crate::wide("ImageQuality");
        let option = PROPBAG2 {
            pstrName: PWSTR(name.as_mut_ptr()),
            ..Default::default()
        };
        options.Write(1, &option, &quality.into())?;
    }
    frame.Initialize(options.as_ref())?;
    frame.SetSize(width, height)?;
    let mut format = GUID_WICPixelFormat24bppBGR;
    frame.SetPixelFormat(&mut format)?;
    frame.WritePixels(height, width * 3, bgr)?;
    frame.Commit()?;
    encoder.Commit()?;
    read_all(&stream)
}

unsafe fn read_all(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    let mut about = STATSTG::default();
    stream.Stat(&mut about, STATFLAG_NONAME)?;
    stream.Seek(0, STREAM_SEEK_SET, None)?;
    let mut bytes = vec![0; about.cbSize as usize];
    let mut read = 0;
    let size = bytes.len() as u32;
    stream
        .Read(bytes.as_mut_ptr().cast(), size, Some(&mut read))
        .ok()?;
    bytes.truncate(read as usize);
    Ok(bytes)
}

/// Os tipos de arquivo que a janela de escolher mostra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Files {
    Images,
    Sounds,
}

/// A janela do Windows de escolher um arquivo. `None` se a pessoa desistiu. Fica parada até ela
/// responder: chame fora da thread das telas. `owner` é a janela do app, que espera por ela.
pub fn choose(owner: Option<isize>, title: &str, files: Files) -> Result<Option<PathBuf>, String> {
    let _com = Com::start(COINIT_APARTMENTTHREADED).map_err(|e| e.message())?;
    let chosen = unsafe { ask(owner.map(|w| HWND(w as *mut _)), title, files) };
    match chosen {
        Ok(path) => Ok(Some(path)),
        Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
        Err(err) => Err(err.message()),
    }
}

unsafe fn ask(owner: Option<HWND>, title: &str, files: Files) -> windows::core::Result<PathBuf> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    let title = crate::wide(title);
    dialog.SetTitle(PCWSTR(title.as_ptr()))?;
    let (name, endings) = match files {
        Files::Images => (
            w!("Imagens"),
            w!("*.jpg;*.jpeg;*.jfif;*.png;*.webp;*.bmp;*.gif;*.heic;*.heif;*.avif"),
        ),
        Files::Sounds => (
            w!("Sons"),
            w!("*.mp3;*.wav;*.m4a;*.aac;*.wma;*.flac;*.ogg;*.opus"),
        ),
    };
    dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
        pszName: name,
        pszSpec: endings,
    }])?;
    dialog.SetOptions(dialog.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_FILEMUSTEXIST)?;
    dialog.Show(owner)?;
    let name = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let path: std::ffi::OsString = std::os::windows::ffi::OsStringExt::from_wide(name.as_wide());
    CoTaskMemFree(Some(name.0.cast()));
    Ok(PathBuf::from(path))
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let mut three = [0; 3];
        three[..part.len()].copy_from_slice(part);
        let all = u32::from_be_bytes([0, three[0], three[1], three[2]]);
        for i in 0..4 {
            let letter = LETTERS[(all >> (18 - 6 * i)) as usize & 63];
            text.push(if i <= part.len() { letter.into() } else { '=' });
        }
    }
    text
}

/// As peças do Windows, ligadas nesta thread enquanto existir.
struct Com(bool);

impl Com {
    fn start(how: COINIT) -> windows::core::Result<Self> {
        let result = unsafe { CoInitializeEx(None, how) };
        // Já ligadas de outro jeito: servem igual, e quem ligou desliga.
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        result.ok()?;
        Ok(Self(true))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: [u8; 3] = [230, 20, 20];
    const GREEN: [u8; 3] = [20, 200, 20];
    const BLUE: [u8; 3] = [20, 20, 230];
    const WHITE: [u8; 3] = [240, 240, 240];

    /// Um JPEG com uma cor por canto: vermelho e verde em cima, azul e branco embaixo.
    fn corners(width: u32, height: u32) -> Vec<u8> {
        let mut bgr = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = match (x < width / 2, y < height / 2) {
                    (true, true) => RED,
                    (false, true) => GREEN,
                    (true, false) => BLUE,
                    (false, false) => WHITE,
                };
                bgr.extend([b, g, r]);
            }
        }
        let _com = Com::start(COINIT_MULTITHREADED).unwrap();
        // A fábrica tem que sair antes do `_com`.
        let factory = unsafe { factory().unwrap() };
        unsafe { jpeg(&factory, width, height, &bgr, QUALITY).unwrap() }
    }

    /// Põe o recado da câmera logo no começo do arquivo.
    fn with_orientation(jpeg: &[u8], orientation: u8) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1, 0, 34];
        out.extend(b"Exif\0\0MM\0*\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0");
        out.extend([orientation, 0, 0, 0, 0, 0, 0]);
        out.extend(&jpeg[2..]);
        out
    }

    fn at(picture: &Picture, x: u32, y: u32) -> [u8; 3] {
        let i = ((y * picture.width + x) * 4) as usize;
        [picture.rgba[i], picture.rgba[i + 1], picture.rgba[i + 2]]
    }

    fn near(seen: [u8; 3], wanted: [u8; 3]) -> bool {
        seen.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 25)
    }

    /// As cores dos cantos: em cima à esquerda e à direita, embaixo à esquerda e à direita.
    fn assert_corners(picture: &Picture, wanted: [[u8; 3]; 4], why: &str) {
        let (right, down) = (picture.width - 9, picture.height - 9);
        for ((x, y), color) in [(8, 8), (right, 8), (8, down), (right, down)]
            .into_iter()
            .zip(wanted)
        {
            let seen = at(picture, x, y);
            assert!(
                near(seen, color),
                "{why}: em {x},{y} há {seen:?}, e não {color:?}"
            );
        }
    }

    fn decode(url: &str) -> Picture {
        let text = url.strip_prefix("data:image/jpeg;base64,").unwrap();
        let value = |c: u8| match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63,
        };
        let mut bytes = Vec::new();
        for four in text.trim_end_matches('=').as_bytes().chunks(4) {
            let all = four
                .iter()
                .fold(0, |all, c| all << 6 | u32::from(value(*c)));
            let all = all << (6 * (4 - four.len()));
            bytes.extend(&all.to_be_bytes()[1..four.len()]);
        }
        open(&bytes).unwrap()
    }

    struct File(PathBuf);

    impl File {
        fn new(name: &str, bytes: &[u8]) -> Self {
            let name = format!("jambo-foto-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(name);
            std::fs::write(&path, bytes).unwrap();
            Self(path)
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn a_foto_escolhida_sai_cortada_no_meio_e_pequena() {
        let file = File::new("larga ção.jpg", &corners(900, 300));
        let (url, motion) = avatar(&file.0).unwrap();
        assert!(url.len() < 16 * 1024, "{}", url.len());
        assert!(motion.is_none());
        let picture = decode(&url);
        assert_eq!((picture.width, picture.height), (SIDE, SIDE));
        assert_corners(&picture, [RED, GREEN, BLUE, WHITE], "larga");
        // Uma imagem menor cresce.
        let file = File::new("pequena.jpg", &corners(20, 60));
        assert_eq!(decode(&avatar(&file.0).unwrap().0).width, SIDE);
    }

    #[test]
    fn a_foto_de_celular_sai_em_pe() {
        let jpeg = corners(200, 120);
        for (orientation, wanted) in [
            (1, [RED, GREEN, BLUE, WHITE]),
            (2, [GREEN, RED, WHITE, BLUE]),
            (3, [WHITE, BLUE, GREEN, RED]),
            (4, [BLUE, WHITE, RED, GREEN]),
            (5, [RED, BLUE, GREEN, WHITE]),
            (6, [BLUE, RED, WHITE, GREEN]),
            (7, [WHITE, GREEN, BLUE, RED]),
            (8, [GREEN, WHITE, RED, BLUE]),
            (9, [RED, GREEN, BLUE, WHITE]),
        ] {
            let turned = with_orientation(&jpeg, orientation);
            let why = format!("recado {orientation}");
            let picture = open(&turned).unwrap();
            let standing = (5..=8).contains(&orientation);
            let size = if standing { (120, 200) } else { (200, 120) };
            assert_eq!((picture.width, picture.height), size, "{why}");
            assert_corners(&picture, wanted, &why);
            let file = File::new(&format!("{orientation}.jpg"), &turned);
            assert_corners(&decode(&avatar(&file.0).unwrap().0), wanted, &why);
        }
    }

    #[test]
    fn o_banner_sai_largo_em_pe_e_cabe_no_limite() {
        const MAX: usize = 32 * 1024;
        let colors = [RED, GREEN, BLUE, WHITE];
        // Larga demais, quadrada, alta demais e menor que o banner.
        for (width, height) in [(1600, 300), (900, 900), (300, 1200), (40, 30)] {
            let file = File::new("banner.jpg", &corners(width, height));
            let url = banner(&file.0, MAX).unwrap();
            assert!(url.len() <= MAX);
            let picture = decode(&url);
            assert_eq!((picture.width, picture.height), BANNER);
            assert_corners(&picture, colors, &format!("{width}x{height}"));
        }
        let file = File::new("celular.jpg", &with_orientation(&corners(800, 600), 6));
        let picture = decode(&banner(&file.0, MAX).unwrap());
        assert_eq!((picture.width, picture.height), BANNER);
        assert_corners(&picture, [BLUE, RED, WHITE, GREEN], "celular");

        // Chuvisco é o que mais pesa: perde qualidade, mas cabe.
        let mut seed = 7_u32;
        let noise: Vec<u8> = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .take(1440 * 480 * 3)
        .collect();
        let jpeg = {
            let _com = Com::start(COINIT_MULTITHREADED).unwrap();
            let factory = unsafe { factory().unwrap() };
            unsafe { jpeg(&factory, 1440, 480, &noise, 0.9).unwrap() }
        };
        let file = File::new("chuvisco.jpg", &jpeg);
        assert!(banner(&file.0, MAX).unwrap().len() <= MAX);
        assert_eq!(banner(&file.0, 100).err(), Some(PhotoError::TooBig));
    }

    /// Um quadro de GIF de uma cor só: onde fica, a cor (3 é transparente), quanto dura e o
    /// que fazer com ele depois.
    struct GifFrame {
        area: [u16; 4],
        color: u8,
        delay: u16,
        disposal: u8,
    }

    /// Um GIF de verdade, com quatro cores: vermelho, verde, azul e transparente.
    fn gif(width: u16, height: u16, frames: &[GifFrame]) -> Vec<u8> {
        let mut out = b"GIF89a".to_vec();
        out.extend(width.to_le_bytes());
        out.extend(height.to_le_bytes());
        out.extend([0x91, 0, 0]);
        out.extend([RED, GREEN, BLUE, WHITE].concat());
        for frame in frames {
            out.extend([0x21, 0xF9, 4, frame.disposal << 2 | 1]);
            out.extend(frame.delay.to_le_bytes());
            out.extend([3, 0, 0x2C]);
            frame.area.iter().for_each(|n| out.extend(n.to_le_bytes()));
            out.extend([0, 2]);
            // Um "recomeça" a cada dois pontos: os códigos ficam sempre com 3 bits.
            let (mut bits, mut count, mut data) = (0_u32, 0, Vec::new());
            let mut put = |code: u8| {
                bits |= u32::from(code) << count;
                count += 3;
                while count >= 8 {
                    data.push(bits as u8);
                    bits >>= 8;
                    count -= 8;
                }
            };
            for n in 0..u32::from(frame.area[2]) * u32::from(frame.area[3]) {
                if n % 2 == 0 {
                    put(4);
                }
                put(frame.color);
            }
            put(5);
            put(0);
            put(0);
            for part in data.chunks(255) {
                out.push(part.len() as u8);
                out.extend(part);
            }
            out.push(0);
        }
        out.push(0x3B);
        out
    }

    fn whole(color: u8, delay: u16) -> GifFrame {
        GifFrame {
            area: [0, 0, 60, 40],
            color,
            delay,
            disposal: 1,
        }
    }

    #[test]
    fn o_gif_vira_quadros_e_a_foto_e_o_primeiro() {
        // O segundo cobre só a metade direita e depois some; o terceiro é um canto.
        let frames = [
            whole(0, 10),
            GifFrame {
                area: [30, 0, 30, 40],
                color: 1,
                delay: 20,
                disposal: 3,
            },
            GifFrame {
                area: [0, 20, 30, 20],
                color: 2,
                delay: 0,
                disposal: 2,
            },
            whole(3, 5),
        ];
        let file = File::new("mexe.gif", &gif(60, 40, &frames));
        let (url, motion) = avatar(&file.0).unwrap();
        assert_corners(&decode(&url), [RED; 4], "parada");
        let motion = motion.unwrap();
        let frames = motion::frames(&motion).unwrap();
        let times: Vec<u16> = frames.iter().map(|(ms, _)| *ms).collect();
        assert_eq!(times, [100, 200, 100, 50]);
        const BLACK: [u8; 3] = [0; 3];
        let wanted = [
            [RED; 4],
            [RED, GREEN, RED, GREEN],
            [RED, RED, BLUE, RED],
            // Apagado o canto, sobra um buraco.
            [RED, RED, BLACK, RED],
        ];
        for (n, ((_, image), wanted)) in frames.iter().zip(wanted).enumerate() {
            let picture = open(image).unwrap();
            assert_eq!((picture.width, picture.height), (SIDE, SIDE));
            assert_corners(&picture, wanted, &format!("quadro {n}"));
        }
    }

    #[test]
    fn gif_longo_e_cortado_e_o_parado_e_uma_foto() {
        // 10 segundos a 50 quadros por segundo.
        let frames: Vec<_> = (0..500).map(|n| whole((n / 5 % 3) as u8, 2)).collect();
        let file = File::new("longo.gif", &gif(60, 40, &frames));
        let (_, motion) = avatar(&file.0).unwrap();
        let motion = motion.unwrap();
        let frames = motion::frames(&motion).unwrap();
        let total: u32 = frames.iter().map(|(ms, _)| u32::from(*ms)).sum();
        assert_eq!(total, motion::MAX_MS);
        assert!((30..=motion::MAX_FRAMES).contains(&frames.len()));

        let file = File::new("parado.gif", &gif(60, 40, &[whole(2, 10)]));
        let (url, motion) = avatar(&file.0).unwrap();
        assert!(motion.is_none());
        assert_corners(&decode(&url), [BLUE; 4], "parado");

        // Cortado no meio, não derruba o app.
        let bytes = gif(60, 40, &[whole(0, 10), whole(1, 10), whole(2, 10)]);
        for cut in (0..bytes.len()).step_by(97) {
            let file = File::new("cortado.gif", &bytes[..cut]);
            let _ = avatar(&file.0);
        }
    }

    #[test]
    fn quadros_pesados_perdem_qualidade_e_cabem() {
        let mut seed = 7_u32;
        let mut noise = || {
            let next = || {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            };
            std::iter::repeat_with(next)
                .take((SIDE * SIDE * 4) as usize)
                .collect::<Vec<u8>>()
        };
        let frames: Vec<Drawn> = (0..motion::MAX_FRAMES).map(|_| (80, noise())).collect();
        let _com = Com::start(COINIT_MULTITHREADED).unwrap();
        let factory = unsafe { factory().unwrap() };
        let pack = unsafe { pack(&factory, &frames).unwrap() }.expect("não coube");
        assert!(pack.len() <= motion::MAX_BYTES);
        assert_eq!(motion::frames(&pack).unwrap().len(), motion::MAX_FRAMES);
    }

    #[test]
    fn o_que_nao_e_foto_diz_o_motivo() {
        assert_eq!(open(b"").err(), Some(PhotoError::NotAnImage));
        assert_eq!(open(b"isto e um texto").err(), Some(PhotoError::NotAnImage));
        let file = File::new("texto.jpg", b"isto e um texto");
        assert_eq!(avatar(&file.0).err(), Some(PhotoError::NotAnImage));
        let missing = avatar(Path::new("Z:\\nao existe\\foto.jpg"));
        assert!(matches!(missing, Err(PhotoError::Unreadable(_))));
        // Um arquivo cortado no meio não derruba o app.
        let whole = corners(400, 400);
        let _ = open(&whole[..whole.len() / 2]);
        let _ = open(&whole[..40]);
    }

    #[test]
    fn base64_fecha_certo_em_qualquer_tamanho() {
        for (bytes, text) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(bytes.as_bytes()), text);
        }
    }
}
