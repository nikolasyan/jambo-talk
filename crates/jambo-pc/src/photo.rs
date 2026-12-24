//! As fotos de perfil, abertas e reduzidas pelo próprio Windows.

use std::path::{Path, PathBuf};

use windows::{
    core::{w, Interface, GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::{ERROR_CANCELLED, GENERIC_READ, HWND, RPC_E_CHANGED_MODE},
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR,
            GUID_WICPixelFormat32bppPBGRA, GUID_WICPixelFormat32bppRGBA, IWICBitmapDecoder,
            IWICBitmapFrameDecode, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone,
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
/// o `jambo-core` guarda. Pode levar um segundo numa foto grande.
pub fn avatar(file: &Path) -> Result<String, PhotoError> {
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
        let jpeg = shrink(&factory, &decoder)?;
        Ok(format!("data:image/jpeg;base64,{}", base64(&jpeg)))
    }
}

unsafe fn shrink(
    factory: &IWICImagingFactory,
    decoder: &IWICBitmapDecoder,
) -> Result<Vec<u8>, PhotoError> {
    let frame = decoder.GetFrame(0)?;
    let (width, height) = size(&frame)?;
    let side = width.min(height);
    let clipper = factory.CreateBitmapClipper()?;
    let middle = WICRect {
        X: ((width - side) / 2) as i32,
        Y: ((height - side) / 2) as i32,
        Width: side as i32,
        Height: side as i32,
    };
    clipper.Initialize(&frame, &middle)?;
    // Já multiplicado pela opacidade: o que é transparente fica preto, como na v0.1.3.
    let solid = convert(factory, &clipper.cast()?, &GUID_WICPixelFormat32bppPBGRA)?;
    let scaler = factory.CreateBitmapScaler()?;
    scaler.Initialize(&solid, SIDE, SIDE, WICBitmapInterpolationModeFant)?;
    // A foto de celular vem deitada, com um recado de como virar. O quadrado do meio é o mesmo
    // de qualquer lado.
    let turned = turn(factory, &scaler.cast()?, orientation(&frame))?;
    let mut bgra = vec![0; (SIDE * SIDE * 4) as usize];
    turned.CopyPixels(std::ptr::null(), SIDE * 4, &mut bgra)?;
    let bgr: Vec<u8> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    Ok(jpeg(factory, SIDE, SIDE, &bgr)?)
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
) -> windows::core::Result<Vec<u8>> {
    let stream = CreateStreamOnHGlobal(Default::default(), true)?;
    let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
    encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
    let (mut frame, mut options) = (None, None);
    encoder.CreateNewFrame(&mut frame, &mut options)?;
    let frame = frame.ok_or_else(windows::core::Error::empty)?;
    if let Some(options) = &options {
        let mut name = crate::wide("ImageQuality");
        let quality = PROPBAG2 {
            pstrName: PWSTR(name.as_mut_ptr()),
            ..Default::default()
        };
        options.Write(1, &quality, &QUALITY.into())?;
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

/// A janela do Windows de escolher um arquivo. `None` se a pessoa desistiu. Fica parada até ela
/// responder: chame fora da thread das telas. `owner` é a janela do app, que espera por ela.
pub fn choose(owner: Option<isize>) -> Result<Option<PathBuf>, String> {
    let _com = Com::start(COINIT_APARTMENTTHREADED).map_err(|e| e.message())?;
    let chosen = unsafe { ask(owner.map(|w| HWND(w as *mut _))) };
    match chosen {
        Ok(path) => Ok(Some(path)),
        Err(err) if err.code() == ERROR_CANCELLED.to_hresult() => Ok(None),
        Err(err) => Err(err.message()),
    }
}

unsafe fn ask(owner: Option<HWND>) -> windows::core::Result<PathBuf> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetTitle(w!("Escolha a sua foto"))?;
    dialog.SetFileTypes(&[COMDLG_FILTERSPEC {
        pszName: w!("Imagens"),
        pszSpec: w!("*.jpg;*.jpeg;*.jfif;*.png;*.webp;*.bmp;*.gif;*.heic;*.heif;*.avif"),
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
        unsafe { jpeg(&factory, width, height, &bgr).unwrap() }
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
        let url = avatar(&file.0).unwrap();
        assert!(url.len() < 16 * 1024, "{}", url.len());
        let picture = decode(&url);
        assert_eq!((picture.width, picture.height), (SIDE, SIDE));
        assert_corners(&picture, [RED, GREEN, BLUE, WHITE], "larga");
        // Uma imagem menor cresce.
        let file = File::new("pequena.jpg", &corners(20, 60));
        assert_eq!(decode(&avatar(&file.0).unwrap()).width, SIDE);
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
            assert_corners(&decode(&avatar(&file.0).unwrap()), wanted, &why);
        }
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
