//! O que a compressão e a descompressão têm em comum: as peças (MFT) do Media Foundation.

use std::{mem::ManuallyDrop, time::Duration};

use windows::{
    core::GUID,
    Win32::Media::MediaFoundation::{
        IMFMediaBuffer, IMFMediaType, IMFSample, IMFTransform, MFCreateMemoryBuffer,
        MFCreateSample, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES,
        MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MF_E_TRANSFORM_NEED_MORE_INPUT,
        MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
        MF_MT_MINIMUM_DISPLAY_APERTURE,
    },
};

use crate::{
    error::{from_windows, Doing, Result, VideoError},
    size::Size,
};

/// O Media Foundation conta o tempo em passos de 100 ns.
pub const TICKS_PER_US: u64 = 10;

/// Quanto se espera o driver antes de dar ele por travado.
pub const PATIENCE: Duration = Duration::from_secs(2);

/// Dois números num só, como o Media Foundation guarda tamanhos e frações.
fn pair(high: u32, low: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}

pub fn set_size(kind: &IMFMediaType, size: Size) -> windows::core::Result<()> {
    // SAFETY: a chave é uma constante.
    unsafe { kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(size.width, size.height)) }
}

pub fn set_fps(kind: &IMFMediaType, fps: u32) -> windows::core::Result<()> {
    // SAFETY: a chave é uma constante.
    unsafe { kind.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1)) }
}

pub fn get_pair(kind: &IMFMediaType, key: &GUID) -> Option<(u32, u32)> {
    // SAFETY: só lê um valor.
    let value = unsafe { kind.GetUINT64(key) }.ok()?;
    Some(((value >> 32) as u32, value as u32))
}

/// O tamanho da imagem que aparece. O H.264 trabalha em blocos de 16, então 360 linhas vêm
/// com 368, e as 8 de sobra não são imagem.
pub fn visible_size(kind: &IMFMediaType) -> Option<Size> {
    let (width, height) = get_pair(kind, &MF_MT_FRAME_SIZE)?;
    let whole = Size::new(width, height);
    // Canto (4 bytes de cada lado), largura e altura.
    let mut area = [0u8; 16];
    // SAFETY: o espaço é daqui, e o Windows confere o tamanho dele.
    let found = unsafe { kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None) };
    let number =
        |at: usize| u32::from_le_bytes([area[at], area[at + 1], area[at + 2], area[at + 3]]);
    let shown = Size::new(number(8), number(12));
    // Um corte que não começa no canto, ninguém usa: fica a imagem inteira.
    let usable = found.is_ok()
        && area[..8] == [0; 8]
        && !shown.is_empty()
        && shown.width <= width
        && shown.height <= height;
    Some(if usable { shown } else { whole })
}

/// Uma amostra com estes bytes, na hora `time_us`.
pub fn sample_from_bytes(data: &[u8], time_us: u64) -> Result<IMFSample> {
    let what = "montar um quadro na memória";
    let count = u32::try_from(data.len()).map_err(|_| VideoError::NoCodec(what))?;
    // SAFETY: sem ponteiros nossos.
    let buffer = unsafe { MFCreateMemoryBuffer(count) }.doing(what)?;
    write(&buffer, data)?;
    sample_with(&buffer, time_us)
}

pub fn sample_with(buffer: &IMFMediaBuffer, time_us: u64) -> Result<IMFSample> {
    // SAFETY: a amostra guarda a própria referência ao trecho.
    unsafe {
        let sample = MFCreateSample().doing("montar um quadro")?;
        sample.AddBuffer(buffer).doing("montar um quadro")?;
        let ticks = i64::try_from(time_us * TICKS_PER_US).unwrap_or(0);
        sample.SetSampleTime(ticks).doing("montar um quadro")?;
        Ok(sample)
    }
}

fn write(buffer: &IMFMediaBuffer, data: &[u8]) -> Result<()> {
    let what = "montar um quadro na memória";
    let (mut start, mut room) = (std::ptr::null_mut(), 0);
    // SAFETY: entre o `Lock` e o `Unlock`, `start` aponta pra `room` bytes que só nós usamos.
    unsafe {
        buffer.Lock(&mut start, Some(&mut room), None).doing(what)?;
        let fits = !start.is_null() && data.len() <= room as usize;
        if fits {
            std::ptr::copy_nonoverlapping(data.as_ptr(), start, data.len());
        }
        buffer.Unlock().doing(what)?;
        if !fits {
            return Err(VideoError::NoCodec(what));
        }
        buffer.SetCurrentLength(data.len() as u32).doing(what)
    }
}

/// Usa os bytes da amostra, juntos num pedaço só.
pub fn read_sample<T>(sample: &IMFSample, use_it: impl FnOnce(&[u8]) -> T) -> Result<T> {
    let what = "ler um quadro";
    let (mut start, mut count) = (std::ptr::null_mut(), 0);
    // SAFETY: entre o `Lock` e o `Unlock`, `start` aponta pra `count` bytes parados. O que
    // `use_it` devolve não pode apontar pra eles, porque o tempo de vida não sai daqui.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer().doing(what)?;
        buffer
            .Lock(&mut start, None, Some(&mut count))
            .doing(what)?;
        let bytes = if start.is_null() {
            &[][..]
        } else {
            std::slice::from_raw_parts(start, count as usize)
        };
        let out = use_it(bytes);
        buffer.Unlock().doing(what)?;
        Ok(out)
    }
}

/// O que saiu ao pedir um resultado.
pub enum Output {
    Sample(IMFSample),
    /// Só com mais entrada.
    Empty,
    /// O formato da saída mudou: combine de novo e peça outra vez.
    Changed,
}

/// Pede um resultado pronto.
pub fn pull(transform: &IMFTransform, what: &'static str) -> Result<Output> {
    // SAFETY: `out` é uma variável daqui, e os dois campos que não se soltam sozinhos são
    // tomados de volta logo depois da chamada.
    unsafe {
        let info = transform.GetOutputStreamInfo(0).doing(what)?;
        let brings =
            (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32;
        let ours = if info.dwFlags & brings != 0 {
            None
        } else {
            let sample = MFCreateSample().doing(what)?;
            let buffer = MFCreateMemoryBuffer(info.cbSize.max(1)).doing(what)?;
            sample.AddBuffer(&buffer).doing(what)?;
            Some(sample)
        };
        let mut out = [MFT_OUTPUT_DATA_BUFFER {
            pSample: ManuallyDrop::new(ours),
            ..Default::default()
        }];
        let mut status = 0;
        let done = transform.ProcessOutput(0, &mut out, &mut status);
        let [mut out] = out;
        let sample = ManuallyDrop::take(&mut out.pSample);
        drop(ManuallyDrop::take(&mut out.pEvents));
        match done {
            Ok(()) => Ok(sample.map_or(Output::Empty, Output::Sample)),
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => Ok(Output::Empty),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(Output::Changed),
            Err(e) => Err(from_windows(what, &e)),
        }
    }
}
