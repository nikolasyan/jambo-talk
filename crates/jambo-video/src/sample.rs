//! Tira a imagem de dentro de uma amostra do Media Foundation, venha da câmera ou do
//! descompressor.

use windows::{
    core::Interface,
    Win32::{
        Graphics::Direct3D11::{ID3D11Texture2D, D3D11_TEXTURE2D_DESC},
        Media::MediaFoundation::{
            IMFDXGIBuffer, IMFMediaType, IMFSample, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE,
        },
    },
};

use crate::{
    error::{Doing, Reject, Result, VideoError},
    frame::{copy_visible, dxgi, Image, Pool},
    gpu::Gpu,
    mft,
    pixels::{Format, Pixels},
    size::Size,
};

/// Copia imagens NV12 de um tamanho só pra texturas nossas, ou pra memória comum.
pub(crate) struct Unpacker {
    gpu: Option<Gpu>,
    /// A parte que vale, sempre par.
    size: Size,
    pool: Option<Pool>,
    /// O tamanho com sobra e o passo das linhas, quando vem em memória comum.
    coded: Size,
    stride: usize,
    on_card: bool,
}

impl Unpacker {
    pub fn new(gpu: Option<&Gpu>, size: Size) -> Self {
        let size = Size::new(size.width & !1, size.height & !1);
        Self {
            gpu: gpu.cloned(),
            size,
            pool: None,
            coded: size,
            stride: size.width as usize,
            on_card: false,
        }
    }

    /// Lê no tipo combinado como as linhas estão na memória.
    pub fn learn(&mut self, kind: &IMFMediaType) {
        self.coded = mft::get_pair(kind, &MF_MT_FRAME_SIZE)
            .map_or(self.size, |(width, height)| Size::new(width, height));
        let width = self.coded.width as usize;
        // SAFETY: só lê um número.
        self.stride = unsafe { kind.GetUINT32(&MF_MT_DEFAULT_STRIDE) }
            .ok()
            .and_then(|stride| usize::try_from(stride as i32).ok())
            .filter(|stride| *stride >= width)
            .unwrap_or(width);
    }

    /// A última imagem veio mesmo numa textura da placa?
    pub fn on_card(&self) -> bool {
        self.on_card
    }

    pub fn image(&mut self, sample: &IMFSample) -> Result<Image> {
        let texture = texture_of(sample)?;
        let image = match (texture, self.gpu.clone()) {
            (Some((raw, slice)), Some(gpu)) => {
                self.on_card = true;
                self.read_card(&gpu, &raw, slice)?
            }
            _ => {
                self.on_card = false;
                Image::Memory(self.read_memory(sample)?.into())
            }
        };
        Ok(image)
    }

    /// Copia pra uma textura nossa: as de quem entregou são poucas, e ele precisa delas.
    fn read_card(&mut self, gpu: &Gpu, raw: &ID3D11Texture2D, slice: u32) -> Result<Image> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: só escreve em `desc`.
        unsafe { raw.GetDesc(&mut desc) };
        let fits = desc.Width >= self.size.width
            && desc.Height >= self.size.height
            && slice < desc.ArraySize * desc.MipLevels
            && desc.Format == dxgi(Format::Nv12);
        if !fits {
            return Err(VideoError::Rejected(Reject::Malformed));
        }
        let pool = match &mut self.pool {
            Some(pool) => pool,
            slot => slot.insert(Pool::new(gpu, self.size, Format::Nv12)),
        };
        let out = pool.take()?;
        copy_visible(gpu, out.raw(), raw, slice, self.size);
        Ok(Image::Texture(out))
    }

    fn read_memory(&self, sample: &IMFSample) -> Result<Pixels> {
        let wrong = VideoError::Rejected(Reject::Malformed);
        let (size, coded, stride) = (self.size, self.coded, self.stride);
        if coded.width < size.width || coded.height < size.height {
            return Err(wrong);
        }
        let mut out = Pixels::black(size, Format::Nv12);
        let copied = mft::read_sample(sample, |from| {
            let (width, light) = (size.width as usize, size.height as usize);
            // A cor vem depois do brilho inteiro, com a sobra.
            let skipped = coded.height as usize;
            let rows = (0..light).chain(skipped..skipped + light / 2);
            for (row, to) in rows.zip(out.data_mut().chunks_exact_mut(width)) {
                match from.get(row * stride..row * stride + width) {
                    Some(line) => to.copy_from_slice(line),
                    None => return false,
                }
            }
            true
        })?;
        copied.then_some(out).ok_or(wrong)
    }
}

/// A textura da amostra e a fatia dela, se a imagem está na placa.
fn texture_of(sample: &IMFSample) -> Result<Option<(ID3D11Texture2D, u32)>> {
    // SAFETY: pede as peças da amostra. O ponteiro que volta já traz a nossa referência, e
    // `from_raw` é quem vai soltar ela.
    unsafe {
        let buffer = sample.GetBufferByIndex(0).doing("receber uma imagem")?;
        let Ok(buffer) = buffer.cast::<IMFDXGIBuffer>() else {
            return Ok(None);
        };
        let mut raw = std::ptr::null_mut();
        if buffer.GetResource(&ID3D11Texture2D::IID, &mut raw).is_err() || raw.is_null() {
            return Ok(None);
        }
        let texture = ID3D11Texture2D::from_raw(raw);
        let slice = buffer.GetSubresourceIndex().doing("receber uma imagem")?;
        Ok(Some((texture, slice)))
    }
}
