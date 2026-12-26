//! O que vai em cada pacote de som e em cada quadro de vídeo.
//!
//! Nada aqui confia no que chegou: tamanho curto, versão estranha ou número fora do
//! limite devolve erro, e quem lê decide o que fazer com o par.

use bytes::{BufMut, Bytes, BytesMut};

use super::{Layer, OutSound, SoundTrack, VideoTrack, MAX_FRAME_BYTES, MAX_SOUND_BYTES};

/// Versão do formato, na metade de cima do primeiro byte.
const VERSION: u8 = 1;

/// Cabeçalho do som: versão e trilha, pausa e volume, época, sequência e hora.
pub(super) const SOUND_HEADER: usize = 16;

/// Cabeçalho do quadro: versão e trilha, avisos, época, sequência, hora e tamanho.
pub(super) const FRAME_HEADER: usize = 20;

const VOICE: u8 = 0;
const SCREEN_SOUND: u8 = 1;
const PROBE: u8 = 15;
const ECHO: u8 = 14;

const CAMERA: u8 = 2;
const SCREEN: u8 = 3;

const KEY: u8 = 1;
const LIGHT: u8 = 2;

/// O bit de cima do volume: depois deste pacote vem uma pausa.
const LAST: u8 = 0x80;

/// O menor volume que cabe no cabeçalho, em dB.
const QUIETEST_DB: f32 = -127.0;

/// O que chegou não segue o formato.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Malformed;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Datagram {
    Sound {
        track: SoundTrack,
        level_db: f32,
        last: bool,
        epoch: u16,
        seq: u32,
        time_us: u64,
        data: Bytes,
    },
    /// Só a hora de quem mandou, pra medir a fila do caminho.
    Probe { sent_us: u64 },
    /// A resposta a uma sonda.
    Echo(Echo),
    /// Um tipo que esta versão não conhece. Não é erro: é alguém mais novo.
    Unknown,
}

/// O que volta de uma sonda, na hora: com isso quem manda sabe a fila e a vazão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Echo {
    /// A hora que veio na sonda.
    pub(super) sent_us: u64,
    /// Quando ela chegou, no relógio de quem recebeu.
    pub(super) arrived_us: u64,
    /// Tudo o que já chegou nesta conexão.
    pub(super) bytes: u64,
}

fn array<const N: usize>(bytes: &[u8], at: usize) -> Result<[u8; N], Malformed> {
    let end = at.checked_add(N).ok_or(Malformed)?;
    bytes
        .get(at..end)
        .and_then(|part| part.try_into().ok())
        .ok_or(Malformed)
}

/// Separa a versão da trilha. Versão diferente nem é lida.
fn kind(bytes: &[u8]) -> Result<u8, Malformed> {
    let [first] = array(bytes, 0)?;
    if first >> 4 == VERSION {
        Ok(first & 0x0f)
    } else {
        Err(Malformed)
    }
}

/// O volume vai de 1 em 1 dB. Um número estragado vira silêncio.
fn pack_level(db: f32) -> u8 {
    let db = if db.is_nan() { QUIETEST_DB } else { db };
    -db.clamp(QUIETEST_DB, 0.0).round() as u8
}

pub(super) fn sound(track: SoundTrack, epoch: u16, seq: u32, packet: &OutSound) -> Bytes {
    let kind = match track {
        SoundTrack::Voice => VOICE,
        SoundTrack::Screen => SCREEN_SOUND,
    };
    let mut out = BytesMut::with_capacity(SOUND_HEADER + packet.data.len());
    out.put_u8(VERSION << 4 | kind);
    out.put_u8(pack_level(packet.level_db) | (u8::from(packet.last) * LAST));
    out.put_u16_le(epoch);
    out.put_u32_le(seq);
    out.put_u64_le(packet.time_us);
    out.put_slice(packet.data);
    out.freeze()
}

pub(super) fn probe(sent_us: u64) -> Bytes {
    let mut out = BytesMut::with_capacity(9);
    out.put_u8(VERSION << 4 | PROBE);
    out.put_u64_le(sent_us);
    out.freeze()
}

pub(super) fn echo(echo: Echo) -> Bytes {
    let mut out = BytesMut::with_capacity(25);
    out.put_u8(VERSION << 4 | ECHO);
    out.put_u64_le(echo.sent_us);
    out.put_u64_le(echo.arrived_us);
    out.put_u64_le(echo.bytes);
    out.freeze()
}

pub(super) fn read_datagram(bytes: &Bytes) -> Result<Datagram, Malformed> {
    let track = match kind(bytes)? {
        VOICE => SoundTrack::Voice,
        SCREEN_SOUND => SoundTrack::Screen,
        PROBE => {
            let sent_us = u64::from_le_bytes(array(bytes, 1)?);
            return Ok(Datagram::Probe { sent_us });
        }
        ECHO => {
            return Ok(Datagram::Echo(Echo {
                sent_us: u64::from_le_bytes(array(bytes, 1)?),
                arrived_us: u64::from_le_bytes(array(bytes, 9)?),
                bytes: u64::from_le_bytes(array(bytes, 17)?),
            }))
        }
        _ => return Ok(Datagram::Unknown),
    };
    let [loudness] = array(bytes, 1)?;
    let epoch = u16::from_le_bytes(array(bytes, 2)?);
    let seq = u32::from_le_bytes(array(bytes, 4)?);
    let time_us = u64::from_le_bytes(array(bytes, 8)?);
    let size = bytes.len().saturating_sub(SOUND_HEADER);
    if size == 0 || size > MAX_SOUND_BYTES {
        return Err(Malformed);
    }
    Ok(Datagram::Sound {
        track,
        level_db: -f32::from(loudness & !LAST),
        last: loudness & LAST != 0,
        epoch,
        seq,
        time_us,
        data: bytes.slice(SOUND_HEADER..),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrameHead {
    pub(super) track: VideoTrack,
    pub(super) layer: Layer,
    pub(super) key: bool,
    pub(super) epoch: u16,
    pub(super) seq: u32,
    pub(super) time_us: u64,
    pub(super) len: usize,
}

impl FrameHead {
    pub(super) fn write(&self) -> Bytes {
        let kind = match self.track {
            VideoTrack::Camera => CAMERA,
            VideoTrack::Screen => SCREEN,
        };
        let light = if self.layer == Layer::Light { LIGHT } else { 0 };
        let mut out = BytesMut::with_capacity(FRAME_HEADER);
        out.put_u8(VERSION << 4 | kind);
        out.put_u8((u8::from(self.key) * KEY) | light);
        out.put_u16_le(self.epoch);
        out.put_u32_le(self.seq);
        out.put_u64_le(self.time_us);
        out.put_u32_le(self.len as u32);
        out.freeze()
    }

    /// `None` é uma trilha que esta versão não conhece: quem manda é mais novo.
    pub(super) fn read(bytes: &[u8]) -> Result<Option<Self>, Malformed> {
        let track = match kind(bytes)? {
            CAMERA => VideoTrack::Camera,
            SCREEN => VideoTrack::Screen,
            _ => return Ok(None),
        };
        let [flags] = array(bytes, 1)?;
        let len = u32::from_le_bytes(array(bytes, 16)?) as usize;
        if len == 0 || len > MAX_FRAME_BYTES {
            return Err(Malformed);
        }
        Ok(Some(Self {
            track,
            layer: if flags & LIGHT != 0 {
                Layer::Light
            } else {
                Layer::Good
            },
            key: flags & KEY != 0,
            epoch: u16::from_le_bytes(array(bytes, 2)?),
            seq: u32::from_le_bytes(array(bytes, 4)?),
            time_us: u64::from_le_bytes(array(bytes, 8)?),
            len,
        }))
    }
}

/// `a` é mais novo que `b`, mesmo depois de a conta dar a volta.
pub(super) fn newer(a: u16, b: u16) -> bool {
    (a.wrapping_sub(b) as i16) > 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn som_vai_e_volta() {
        for last in [false, true] {
            let bytes = sound(
                SoundTrack::Screen,
                7,
                41,
                &OutSound {
                    time_us: 1 << 33 | 5,
                    level_db: -37.4,
                    last,
                    data: b"opus",
                },
            );
            assert_eq!(bytes.len(), SOUND_HEADER + 4);
            assert_eq!(
                read_datagram(&bytes).unwrap(),
                Datagram::Sound {
                    track: SoundTrack::Screen,
                    level_db: -37.0,
                    last,
                    epoch: 7,
                    seq: 41,
                    time_us: 1 << 33 | 5,
                    data: Bytes::from_static(b"opus"),
                }
            );
        }
        let probe = read_datagram(&probe(99)).unwrap();
        assert_eq!(probe, Datagram::Probe { sent_us: 99 });
        let back = Echo {
            sent_us: 99,
            arrived_us: u64::MAX,
            bytes: 7,
        };
        let bytes = echo(back);
        assert_eq!(read_datagram(&bytes), Ok(Datagram::Echo(back)));
        assert!(read_datagram(&bytes.slice(..24)).is_err());
    }

    /// Os bytes da 0.2.0. Se este teste quebrar, quem ainda não atualizou para de ouvir e de ver
    /// este PC: não ajuste os números.
    #[test]
    fn o_formato_e_o_da_0_2_0() {
        let voice = OutSound {
            time_us: 0x0102_0304_0506_0708,
            level_db: -37.0,
            last: true,
            data: b"opus",
        };
        assert_eq!(
            &sound(SoundTrack::Voice, 0x0a0b, 0x0c0d_0e0f, &voice)[..],
            b"\x10\xa5\x0b\x0a\x0f\x0e\x0d\x0c\x08\x07\x06\x05\x04\x03\x02\x01opus"
        );
        let screen = sound(SoundTrack::Screen, 0, 0, &voice);
        assert_eq!(screen[0], 0x11);
        assert_eq!(&probe(0x0102)[..], b"\x1f\x02\x01\0\0\0\0\0\0");
        let back = Echo {
            sent_us: 1,
            arrived_us: 2,
            bytes: 3,
        };
        assert_eq!(
            &echo(back)[..],
            b"\x1e\x01\0\0\0\0\0\0\0\x02\0\0\0\0\0\0\0\x03\0\0\0\0\0\0\0"
        );
        let head = FrameHead {
            track: VideoTrack::Camera,
            layer: Layer::Light,
            key: true,
            epoch: 0x0a0b,
            seq: 0x0c0d_0e0f,
            time_us: 0x0102_0304_0506_0708,
            len: 0x01_0203,
        };
        assert_eq!(
            &head.write()[..],
            b"\x12\x03\x0b\x0a\x0f\x0e\x0d\x0c\x08\x07\x06\x05\x04\x03\x02\x01\x03\x02\x01\x00"
        );
        let screen = FrameHead {
            track: VideoTrack::Screen,
            layer: Layer::Good,
            key: false,
            ..head
        };
        assert_eq!(screen.write()[..2], [0x13, 0]);
    }

    #[test]
    fn volume_estranho_nao_mexe_no_aviso_de_pausa() {
        let odd = [
            (0.0, 0),
            (12.0, 0),
            (-126.6, 127),
            (-300.0, 127),
            (f32::NAN, 127),
            (f32::INFINITY, 0),
            (f32::NEG_INFINITY, 127),
        ];
        for (db, packed) in odd {
            assert_eq!(pack_level(db), packed, "{db}");
        }
    }

    #[test]
    fn quadro_vai_e_volta() {
        let head = FrameHead {
            track: VideoTrack::Camera,
            layer: Layer::Light,
            key: true,
            epoch: 65_535,
            seq: 3,
            time_us: u64::MAX,
            len: MAX_FRAME_BYTES,
        };
        assert_eq!(FrameHead::read(&head.write()), Ok(Some(head)));
        let mut newer = head.write().to_vec();
        newer[0] = VERSION << 4 | 9;
        assert_eq!(FrameHead::read(&newer), Ok(None));
        for len in [0, MAX_FRAME_BYTES + 1, u32::MAX as usize] {
            let bytes = FrameHead { len, ..head }.write();
            assert_eq!(FrameHead::read(&bytes), Err(Malformed));
        }
    }

    #[test]
    fn som_curto_comprido_ou_de_outra_versao_e_recusado() {
        let voice = |data: &[u8]| {
            let packet = OutSound {
                time_us: 0,
                level_db: 0.0,
                last: false,
                data,
            };
            sound(SoundTrack::Voice, 0, 0, &packet)
        };
        let good = voice(b"x");
        for cut in 0..=SOUND_HEADER {
            assert!(read_datagram(&good.slice(..cut)).is_err(), "{cut}");
        }
        let big = |n| read_datagram(&voice(&vec![0; n]));
        assert!(big(MAX_SOUND_BYTES).is_ok());
        assert!(big(MAX_SOUND_BYTES + 1).is_err());
        let mut other = good.to_vec();
        other[0] = 0x20;
        assert!(read_datagram(&other.into()).is_err());
        // Um tipo novo não é erro.
        assert_eq!(
            read_datagram(&Bytes::from_static(&[0x17, 1, 2])),
            Ok(Datagram::Unknown)
        );
    }

    #[test]
    fn epoca_atravessa_a_volta_da_conta() {
        assert!(newer(0, 65_535) && newer(2, 1) && !newer(1, 1) && !newer(65_535, 0));
    }
}
