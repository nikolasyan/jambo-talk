//! O Opus, que comprime a voz e o som da tela. É a `ropus`, a biblioteca oficial (libopus)
//! refeita em Rust.

use ropus::{
    Application, Bitrate, Channels, Encoder as RopusEncoder, InbandFec, OpusDecoder, Signal,
};

use crate::{
    codec::{Codec, CodecError, Damaged, Decoder, Encoder, Kind},
    pcm::{PACKET, RATE},
};

/// Bits por segundo, os mesmos da v0.1.3.
const VOICE_BITRATE: u32 = 64_000;
const SCREEN_BITRATE: u32 = 128_000;

/// Quanta perda esperar, em %. Com isto, cada pacote de voz leva uma cópia mais simples do
/// anterior, que cobre uma perda isolada.
const EXPECTED_LOSS: u8 = 10;

pub struct Opus;

impl Opus {
    /// Pra um som curto que chega inteiro: sem as cópias que cobrem a perda.
    pub(crate) fn clip_encoder(bitrate: u32) -> Result<Box<dyn Encoder>, CodecError> {
        let encoder = RopusEncoder::builder(RATE, Channels::Stereo, Application::Audio)
            .bitrate(Bitrate::Bits(bitrate))
            .signal(Signal::Music)
            .build()
            .map_err(|err| CodecError(err.to_string()))?;
        Ok(Box::new(OpusEncoder(encoder)))
    }
}

impl Codec for Opus {
    fn encoder(&self, kind: Kind) -> Result<Box<dyn Encoder>, CodecError> {
        let (channels, application, signal, bitrate) = match kind {
            Kind::Voice => (
                Channels::Mono,
                Application::Voip,
                Signal::Voice,
                VOICE_BITRATE,
            ),
            Kind::Screen => (
                Channels::Stereo,
                Application::Audio,
                Signal::Music,
                SCREEN_BITRATE,
            ),
        };
        let encoder = RopusEncoder::builder(RATE, channels, application)
            .bitrate(Bitrate::Bits(bitrate))
            .signal(signal)
            .inband_fec(InbandFec::Enabled)
            .packet_loss_perc(EXPECTED_LOSS)
            .build()
            .map_err(|err| CodecError(err.to_string()))?;
        Ok(Box::new(OpusEncoder(encoder)))
    }

    fn decoder(&self, kind: Kind) -> Result<Box<dyn Decoder>, CodecError> {
        let channels = kind.channels();
        let inner = OpusDecoder::new(RATE as i32, channels as i32)
            .map_err(|code| CodecError(format!("o Opus não abriu ({code})")))?;
        Ok(Box::new(OpusReader { inner, channels }))
    }
}

struct OpusEncoder(RopusEncoder);

impl Encoder for OpusEncoder {
    fn encode(&mut self, pcm: &[f32], out: &mut [u8]) -> Result<usize, CodecError> {
        self.0
            .encode_float(pcm, out)
            .map_err(|err| CodecError(err.to_string()))
    }
}

struct OpusReader {
    inner: OpusDecoder,
    channels: usize,
}

impl OpusReader {
    /// Sem `data`, inventa. Um pacote que não dá 20 ms não veio do nosso app.
    fn read(&mut self, data: Option<&[u8]>, fec: bool, out: &mut [f32]) -> Result<(), Damaged> {
        if out.len() != PACKET * self.channels {
            return Err(Damaged);
        }
        match self.inner.decode_float(data, out, PACKET as i32, fec) {
            Ok(frames) if frames as usize == PACKET => Ok(()),
            _ => Err(Damaged),
        }
    }
}

impl Decoder for OpusReader {
    fn decode(&mut self, data: &[u8], out: &mut [f32]) -> Result<(), Damaged> {
        if data.is_empty() {
            return Err(Damaged);
        }
        self.read(Some(data), false, out)
    }

    fn conceal(&mut self, next: Option<&[u8]>, out: &mut [f32]) -> Result<(), Damaged> {
        match next {
            Some(next) if !next.is_empty() && self.read(Some(next), true, out).is_ok() => Ok(()),
            _ => self.read(None, false, out),
        }
    }

    fn reset(&mut self) {
        self.inner.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::MAX_PACKET;

    /// Uma "voz": um tom de 200 Hz com harmônicos, que fala e para.
    fn voice(packet: usize, channels: usize) -> Vec<f32> {
        (0..PACKET)
            .flat_map(|i| {
                let t = (packet * PACKET + i) as f32 / RATE as f32;
                let env = (t * 9.0).sin().max(0.0) * 0.25;
                let s: f32 = (1..12)
                    .map(|h| (std::f32::consts::TAU * 200.0 * h as f32 * t).sin() / h as f32)
                    .sum();
                std::iter::repeat_n(s * env, channels)
            })
            .collect()
    }

    fn encode(kind: Kind, packets: usize) -> Vec<Vec<u8>> {
        let mut encoder = Opus.encoder(kind).unwrap();
        (0..packets)
            .map(|n| {
                let mut out = [0; MAX_PACKET];
                let size = encoder
                    .encode(&voice(n, kind.channels()), &mut out)
                    .unwrap();
                out[..size].to_vec()
            })
            .collect()
    }

    fn energy(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32
    }

    #[test]
    fn vai_e_volta_com_a_mesma_forca_e_cabe_no_pacote() {
        for (kind, bps) in [(Kind::Voice, VOICE_BITRATE), (Kind::Screen, SCREEN_BITRATE)] {
            let packets = encode(kind, 150);
            let average = packets.iter().map(Vec::len).sum::<usize>() / packets.len();
            assert!(average * 8 * 50 < bps as usize * 5 / 4, "{average} bytes");
            let mut decoder = Opus.decoder(kind).unwrap();
            let (mut sent, mut heard) = (0.0, 0.0);
            for (n, packet) in packets.iter().enumerate() {
                let mut out = vec![0.0; PACKET * kind.channels()];
                decoder.decode(packet, &mut out).unwrap();
                sent += energy(&voice(n, kind.channels()));
                heard += energy(&out);
            }
            assert!((heard / sent - 1.0).abs() < 0.1, "{}", heard / sent);
        }
    }

    #[test]
    fn o_pacote_seguinte_traz_uma_copia_do_perdido() {
        let packets = encode(Kind::Voice, 100);
        // O quanto o disfarce erra, comparado com o que teria tocado sem perda.
        let error = |copy: bool| {
            let mut whole = Opus.decoder(Kind::Voice).unwrap();
            let mut lossy = Opus.decoder(Kind::Voice).unwrap();
            let (mut sum, mut loud) = (0.0, 0.0);
            for (n, packet) in packets.iter().enumerate() {
                let (mut good, mut out) = (vec![0.0; PACKET], vec![0.0; PACKET]);
                whole.decode(packet, &mut good).unwrap();
                if n % 5 == 3 {
                    let next = packets.get(n + 1).filter(|_| copy);
                    lossy.conceal(next.map(Vec::as_slice), &mut out).unwrap();
                    assert!(out.iter().any(|s| *s != 0.0), "disfarçou com silêncio");
                    sum += good
                        .iter()
                        .zip(&out)
                        .map(|(a, b)| (a - b).powi(2))
                        .sum::<f32>();
                    loud += good.iter().map(|s| s * s).sum::<f32>();
                } else {
                    lossy.decode(packet, &mut out).unwrap();
                }
            }
            sum / loud
        };
        let (with, without) = (error(true), error(false));
        assert!(with < without / 2.0, "com a cópia {with}, sem {without}");
    }

    #[test]
    fn perda_isolada_e_seguida_viram_som_e_nao_erro() {
        let packets = encode(Kind::Voice, 100);
        let mut decoder = Opus.decoder(Kind::Voice).unwrap();
        for (n, packet) in packets.iter().enumerate() {
            let mut out = vec![9.0; PACKET];
            match n % 10 {
                3 => decoder.conceal(packets.get(n + 1).map(Vec::as_slice), &mut out),
                6..=8 => decoder.conceal(None, &mut out),
                _ => decoder.decode(packet, &mut out),
            }
            .unwrap();
            assert!(out.iter().all(|s| s.abs() <= 1.5));
        }
    }

    /// O app fecha com qualquer panic, e isto vem da rede.
    #[test]
    fn lixo_da_rede_nao_derruba() {
        let mut seed = 0x9E37_79B9_u32;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed
        };
        for kind in [Kind::Voice, Kind::Screen] {
            let good = encode(kind, 60);
            let mut decoder = Opus.decoder(kind).unwrap();
            let mut out = vec![0.0; PACKET * kind.channels()];
            for round in 0..20_000_usize {
                let mut data = good[round % good.len()].clone();
                match random() % 4 {
                    0 => data = (0..random() % 400).map(|_| random() as u8).collect(),
                    1 => data.truncate(random() as usize % (data.len() + 1)),
                    2 => (0..=random() % 8).for_each(|_| {
                        let at = random() as usize % data.len();
                        data[at] = random() as u8;
                    }),
                    _ => {}
                }
                let _ = match random() % 5 {
                    0 => decoder.conceal(Some(&data), &mut out),
                    1 => decoder.conceal(None, &mut out),
                    _ => decoder.decode(&data, &mut out),
                };
                assert!(out.iter().all(|s| s.is_finite()));
                if random() % 5_000 == 0 {
                    decoder.reset();
                }
            }
        }
    }

    #[test]
    fn tamanho_errado_e_recusado() {
        let packet = &encode(Kind::Voice, 1)[0];
        let mut decoder = Opus.decoder(Kind::Voice).unwrap();
        assert_eq!(decoder.decode(packet, &mut [0.0; 10]), Err(Damaged));
        assert_eq!(decoder.decode(&[], &mut [0.0; PACKET]), Err(Damaged));
    }
}
