//! Sons curtos que a pessoa escolhe, como o de entrada do grupo: abre o arquivo, comprime pra
//! mandar aos amigos e acerta o volume na hora de tocar.

use std::sync::Arc;

use crate::{
    codec::{Codec, CodecError, Kind, MAX_PACKET},
    opus::Opus,
    pcm::{CHANNELS, PACKET, RATE},
};

/// Quanto um som pode durar, em segundos. O que passa é cortado.
pub const MAX_SECS: usize = 3;

/// Amostras de um pacote, dos dois lados.
const WHOLE: usize = PACKET * CHANNELS;

/// Abaixo disto é silêncio (-50 dB).
const SILENCE: f32 = 0.003;

/// Quanto dura a descida no fim de um som cortado, em quadros: 60 ms.
const FADE: usize = RATE as usize * 60 / 1_000;

/// A força de um som, no trecho mais forte: a dos avisos do app.
const LOUD: f32 = 0.12;

/// Um estalo mais alto que isto não passa, por mais curto que seja.
const PEAK: f32 = 0.5;

/// Quanto um som baixo pode subir.
const MAX_GAIN: f32 = 4.0;

/// Em quanto tempo se mede a força, em amostras: 100 ms.
const WINDOW: usize = RATE as usize / 10 * CHANNELS;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ClipError {
    #[error("esse arquivo não é um som que o Windows saiba abrir")]
    NotASound,
    #[error("o som está vazio ou é só silêncio")]
    Silent,
    #[error("não deu pra ler o arquivo: {0}")]
    Unreadable(String),
    #[error(transparent)]
    Codec(#[from] CodecError),
}

/// O começo que se ouve, em estéreo a 48 kHz: sem o silêncio da frente e até [`MAX_SECS`].
pub fn trim(samples: &[f32]) -> Result<Vec<f32>, ClipError> {
    let heard = samples.iter().position(|s| s.abs() > SILENCE);
    let start = heard.ok_or(ClipError::Silent)? / CHANNELS * CHANNELS;
    let samples = &samples[start..];
    let max = MAX_SECS * RATE as usize * CHANNELS;
    if samples.len() <= max {
        return Ok(samples.to_vec());
    }
    let mut out = samples[..max].to_vec();
    for (i, frame) in out.rchunks_mut(CHANNELS).take(FADE).enumerate() {
        frame.iter_mut().for_each(|s| *s *= i as f32 / FADE as f32);
    }
    Ok(out)
}

/// Comprime, com `bitrate` bits por segundo. Cada pacote tem 20 ms.
pub fn encode(samples: &[f32], bitrate: u32) -> Result<Vec<Vec<u8>>, CodecError> {
    let mut encoder = Opus::clip_encoder(bitrate)?;
    let mut packets = Vec::new();
    for part in samples.chunks(WHOLE) {
        let mut whole = part.to_vec();
        whole.resize(WHOLE, 0.0);
        let mut out = [0; MAX_PACKET];
        let size = encoder.encode(&whole, &mut out)?;
        packets.push(out[..size].to_vec());
    }
    Ok(packets)
}

/// Abre os pacotes e deixa na altura dos avisos do app, venha como vier. Um pacote estragado
/// vira silêncio.
pub fn decode<'a>(packets: impl IntoIterator<Item = &'a [u8]>) -> Result<Arc<[f32]>, CodecError> {
    let mut decoder = Opus.decoder(Kind::Screen)?;
    let mut all = Vec::new();
    for packet in packets {
        let start = all.len();
        all.resize(start + WHOLE, 0.0);
        if decoder.decode(packet, &mut all[start..]).is_err() {
            all[start..].fill(0.0);
        }
    }
    level(&mut all);
    Ok(all.into())
}

/// Sobe ou desce o som inteiro, pra ninguém levar susto nem ficar sem ouvir.
fn level(samples: &mut [f32]) {
    for sample in samples.iter_mut().filter(|s| !s.is_finite()) {
        *sample = 0.0;
    }
    let power = |part: &[f32]| part.iter().map(|s| s * s).sum::<f32>() / WINDOW as f32;
    // Janelas pela metade: um grito entre duas não escapa.
    let loudest = (0..samples.len())
        .step_by(WINDOW / 2)
        .map(|at| power(&samples[at..samples.len().min(at + WINDOW)]))
        .fold(0.0, f32::max)
        .sqrt();
    let peak = samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
    if loudest <= 0.0 || peak <= 0.0 {
        return;
    }
    let gain = (LOUD / loudest).min(PEAK / peak).min(MAX_GAIN);
    samples.iter_mut().for_each(|s| *s *= gain);
}

/// Muda de `from` pra 48 kHz.
fn resample(samples: &[f32], from: u32) -> Vec<f32> {
    /// Quantas amostras de cada lado entram na conta.
    const REACH: isize = 16;
    if from == RATE || from == 0 {
        return samples.to_vec();
    }
    let frames = samples.len() / CHANNELS;
    let step = f64::from(from) / f64::from(RATE);
    // Descendo, corta antes o agudo que não cabe mais.
    let cut = (1.0 / step).min(1.0);
    let reach = (REACH as f64 / cut).ceil() as isize;
    let count = (frames as f64 / step) as usize;
    let mut out = Vec::with_capacity(count * CHANNELS);
    for n in 0..count {
        let at = n as f64 * step;
        let near = at.floor() as isize;
        let mut sum = [0.0f64; CHANNELS];
        for i in (near - reach + 1).max(0)..=(near + reach).min(frames as isize - 1) {
            let x = i as f64 - at;
            let turn = std::f64::consts::PI * x;
            let sinc = if x == 0.0 {
                cut
            } else {
                (turn * cut).sin() / turn
            };
            let window = 0.5 + 0.5 * (turn / reach as f64).cos();
            for (side, sum) in sum.iter_mut().enumerate() {
                *sum += f64::from(samples[i as usize * CHANNELS + side]) * sinc * window;
            }
        }
        out.extend(sum.map(|s| s as f32));
    }
    out
}

/// Abre um arquivo de som, em estéreo a 48 kHz. Lê só o que pode ser usado: um arquivo de
/// horas não ocupa a memória. Pode demorar: chame fora da thread das telas.
#[cfg(windows)]
pub fn read(file: &std::path::Path) -> Result<Vec<f32>, ClipError> {
    self::windows::read(file)
}

#[cfg(windows)]
mod windows {
    use std::{os::windows::ffi::OsStrExt, path::Path, sync::OnceLock};

    use windows::{
        core::{Error, PCWSTR},
        Win32::Media::MediaFoundation::*,
    };

    use super::{resample, ClipError, SILENCE};
    use crate::{pcm::CHANNELS, win::Com};

    const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;

    /// Quanto ler depois de o som começar. Sobra um pouco pro corte.
    const READ_SECS: usize = super::MAX_SECS + 1;

    /// Quanto procurar pelo começo do som.
    const SEARCH_SECS: usize = 60;

    /// Liga o Media Foundation uma vez só, e nunca desliga: a câmera usa o mesmo.
    fn start() -> Result<(), ClipError> {
        static STARTED: OnceLock<Result<(), ClipError>> = OnceLock::new();
        // SAFETY: sem ponteiros.
        let start = || unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE).map_err(failed) };
        STARTED.get_or_init(start).clone()
    }

    fn failed(err: Error) -> ClipError {
        // Os erros do Media Foundation começam assim.
        if err.code().0 as u32 & 0xFFFF_0000 == 0xC00D_0000 {
            tracing::warn!("o Windows não abriu o som: {err}");
            ClipError::NotASound
        } else {
            ClipError::Unreadable(err.message())
        }
    }

    pub fn read(file: &Path) -> Result<Vec<f32>, ClipError> {
        // Um arquivo que não existe teria um erro sem explicação.
        std::fs::File::open(file).map_err(|err| ClipError::Unreadable(err.to_string()))?;
        let _com = Com::start().map_err(failed)?;
        start()?;
        // SAFETY: as peças do Windows são desta thread e caem antes do `_com`.
        unsafe { read_with(file).map_err(failed)? }
    }

    unsafe fn read_with(file: &Path) -> windows::core::Result<Result<Vec<f32>, ClipError>> {
        let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
        let reader = MFCreateSourceReaderFromURL(PCWSTR(path.as_ptr()), None)?;
        reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        reader.SetStreamSelection(SOUND, true)?;
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
        reader.SetCurrentMediaType(SOUND, None, &wanted)?;
        let mut samples = Vec::new();
        // Até onde é silêncio.
        let mut quiet = 0;
        let (mut rate, mut channels) = format(&reader)?;
        loop {
            let (mut flags, mut sample) = (0, None);
            reader.ReadSample(SOUND, 0, None, Some(&mut flags), None, Some(&mut sample))?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Ok(Err(ClipError::NotASound));
            }
            if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
                (rate, channels) = format(&reader)?;
            }
            if let Some(sample) = sample {
                let buffer = sample.ConvertToContiguousBuffer()?;
                add(&buffer, channels, &mut samples)?;
            }
            // O silêncio do começo não conta, e nem precisa ficar na memória.
            let second = rate as usize * CHANNELS;
            let more = samples[quiet..].iter();
            quiet += more.take_while(|s: &&f32| s.abs() <= SILENCE).count();
            let heard = samples.len() - quiet;
            if heard >= READ_SECS * second || quiet >= SEARCH_SECS * second {
                break;
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
        }
        Ok(Ok(resample(&samples, rate)))
    }

    unsafe fn format(reader: &IMFSourceReader) -> windows::core::Result<(u32, usize)> {
        let format = reader.GetCurrentMediaType(SOUND)?;
        let rate = format.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
        let channels = format.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)?;
        Ok((rate.max(1), channels.max(1) as usize))
    }

    /// Copia o som, sempre com dois lados: o mono vai nos dois, e do surround ficam os da
    /// frente.
    unsafe fn add(
        buffer: &IMFMediaBuffer,
        channels: usize,
        out: &mut Vec<f32>,
    ) -> windows::core::Result<()> {
        let (mut data, mut size) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut size))?;
        if !data.is_null() {
            let bytes = std::slice::from_raw_parts(data, size as usize);
            let mut samples = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b));
            while let Some(left) = samples.next() {
                let right = (channels > 1).then(|| samples.next()).flatten();
                out.extend([left, right.unwrap_or(left)]);
                for _ in CHANNELS..channels {
                    samples.next();
                }
            }
        }
        buffer.Unlock()
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    fn tone(hz: f32, secs: f32, volume: f32, rate: u32) -> Vec<f32> {
        let count = (secs * rate as f32) as usize;
        let wave = (0..count).map(|n| (TAU * hz * n as f32 / rate as f32).sin() * volume);
        wave.flat_map(|s| [s; CHANNELS]).collect()
    }

    fn strength(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn there_and_back(samples: &[f32]) -> Arc<[f32]> {
        let packets = encode(&trim(samples).unwrap(), 64_000).unwrap();
        decode(packets.iter().map(Vec::as_slice)).unwrap()
    }

    #[test]
    fn corta_o_silencio_da_frente_e_o_que_passa_do_limite() {
        let max = MAX_SECS * RATE as usize * CHANNELS;
        let mut long = vec![0.0; RATE as usize * CHANNELS];
        long.extend(tone(440.0, 5.0, 0.5, RATE));
        let cut = trim(&long).unwrap();
        assert_eq!(cut.len(), max);
        assert!(cut[..200].iter().any(|s| s.abs() > SILENCE));
        assert!(cut[max - 40..].iter().all(|s| s.abs() < 0.01), "sem estalo");
        let short = tone(440.0, 0.5, 0.5, RATE);
        assert!(trim(&short).unwrap().len() >= short.len() - 100);
        assert_eq!(trim(&[0.0; 9_600]), Err(ClipError::Silent));
        assert_eq!(trim(&[]), Err(ClipError::Silent));
    }

    /// O que foi prometido: ninguém leva susto.
    #[test]
    fn alto_ou_baixo_toca_na_altura_dos_avisos() {
        for volume in [1.0, 0.3, 0.08] {
            let out = there_and_back(&tone(440.0, 1.0, volume, RATE));
            let loud = strength(&out[WINDOW..WINDOW * 5]);
            assert!((loud / LOUD - 1.0).abs() < 0.1, "{volume}: {loud}");
        }
        // Baixinho sobe só até um ponto: o chiado viria junto.
        let out = there_and_back(&tone(440.0, 1.0, 0.01, RATE));
        assert!(strength(&out) < 0.04);
        // Um estalo no meio do silêncio.
        let mut click = vec![0.0; WINDOW * 4];
        click[WINDOW..WINDOW + 40].fill(1.0);
        let out = there_and_back(&click);
        assert!(out.iter().all(|s| s.abs() <= PEAK + 0.001));
    }

    #[test]
    fn o_pior_som_cabe_e_o_estragado_nao_derruba() {
        let mut seed = 9_u32;
        let noise: Vec<f32> = std::iter::repeat_with(|| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed as f32 / u32::MAX as f32 * 1.8 - 0.9
        })
        .take(MAX_SECS * RATE as usize * CHANNELS)
        .collect();
        for bitrate in [64_000, 32_000] {
            let packets = encode(&noise, bitrate).unwrap();
            assert_eq!(packets.len(), MAX_SECS * 50);
            let size: usize = packets.iter().map(Vec::len).sum();
            let promised = bitrate as usize / 8 * MAX_SECS;
            println!("{bitrate} bits/s: {size} bytes de {promised}");
            assert!(size < promised * 5 / 4, "{size}");
        }
        let junk: Vec<Vec<u8>> = (0..150).map(|n| vec![n as u8 ^ 0x5a; 1 + n * 3]).collect();
        let out = decode(junk.iter().map(Vec::as_slice)).unwrap();
        assert!(out.iter().all(|s| s.abs() <= PEAK + 0.001));
        assert!(decode([]).unwrap().is_empty());
    }

    #[test]
    fn mudar_o_ritmo_nao_muda_a_nota_nem_a_forca() {
        for from in [8_000, 22_050, 44_100, 96_000] {
            let out = resample(&tone(1_000.0, 0.5, 0.5, from), from);
            let wanted = tone(1_000.0, 0.5, 0.5, RATE);
            assert!(out.len().abs_diff(wanted.len()) <= 2 * CHANNELS, "{from}");
            let middle = 9_600..19_200;
            let error: Vec<f32> = (out[middle.clone()].iter().zip(&wanted[middle]))
                .map(|(a, b)| a - b)
                .collect();
            assert!(strength(&error) < 0.01, "{from}: {}", strength(&error));
        }
        // Um agudo que não cabe em 48 kHz some, em vez de virar outra nota.
        let out = resample(&tone(40_000.0, 0.2, 0.5, 96_000), 96_000);
        assert!(strength(&out[2_000..out.len() - 2_000]) < 0.01);
    }

    #[cfg(windows)]
    #[test]
    fn abre_um_wav_de_verdade_e_diz_o_motivo_quando_nao_da() {
        let path = |name: &str| {
            std::env::temp_dir().join(format!("jambo-som-{}-{name}", std::process::id()))
        };
        // 44,1 kHz, 16 bits, mono, com um segundo de silêncio antes.
        let rate = 44_100_u32;
        let mut pcm = vec![0_u8; rate as usize * 2];
        for pair in tone(500.0, 6.0, 0.5, rate).chunks(2) {
            pcm.extend(((pair[0] * 32_767.0) as i16).to_le_bytes());
        }
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + pcm.len() as u32).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        wav.extend(rate.to_le_bytes());
        wav.extend((rate * 2).to_le_bytes());
        wav.extend(b"\x02\0\x10\0data");
        wav.extend((pcm.len() as u32).to_le_bytes());
        wav.extend(&pcm);
        let file = path("a ção.wav");
        std::fs::write(&file, &wav).unwrap();
        let read_back = read(&file);
        std::fs::remove_file(&file).unwrap();
        let samples = read_back.unwrap();
        assert!(samples.len() < 6 * RATE as usize * CHANNELS, "leu demais");
        let clip = trim(&samples).unwrap();
        assert_eq!(clip.len(), MAX_SECS * RATE as usize * CHANNELS);
        // A nota é a mesma: conta as subidas em um segundo.
        let left: Vec<f32> = clip.iter().step_by(2).copied().take(48_000).collect();
        let rises = left.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        assert!(rises.count().abs_diff(500) <= 2);

        let text = path("texto.mp3");
        std::fs::write(&text, b"isto nao e um som").unwrap();
        let result = read(&text);
        std::fs::remove_file(&text).unwrap();
        assert_eq!(result, Err(ClipError::NotASound));
        assert!(matches!(
            read(&path("nao existe")),
            Err(ClipError::Unreadable(_))
        ));
    }
}
