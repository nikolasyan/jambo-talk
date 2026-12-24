//! O mínimo de H.264 pra não confiar no que vem da rede: separa as partes de um quadro,
//! lê o tamanho da imagem no SPS e recusa o que não é do nosso tipo, tudo antes de o
//! descompressor do Windows ver qualquer byte.

use crate::{error::Reject, size::Size};

/// O maior quadro comprimido que se aceita.
pub const MAX_BYTES: usize = 2 * 1024 * 1024;

/// A maior imagem que se aceita.
pub const MAX_SIZE: Size = Size::new(3840, 2160);

/// Partes demais num quadro só é sinal de defeito, não de vídeo.
const MAX_PARTS: usize = 512;

const SLICE: u8 = 1;
const IDR: u8 = 5;
const SPS: u8 = 7;
const PPS: u8 = 8;

/// O que tem dentro de um quadro comprimido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Contents {
    /// Dá pra começar por ele: é um quadro inteiro e traz SPS e PPS.
    pub keyframe: bool,
    /// Tem um quadro inteiro (IDR), mesmo sem SPS e PPS.
    pub idr: bool,
    /// O tamanho da imagem, quando o SPS veio junto.
    pub size: Option<Size>,
}

/// As partes de um quadro em Annex B, sem os zeros e uns que separam elas.
pub fn parts(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = after_mark(data);
    std::iter::from_fn(move || {
        let now = rest?;
        let (part, next) = match find_mark(now) {
            Some(at) => (&now[..at], Some(&now[at + 3..])),
            None => (now, None),
        };
        rest = next;
        // Zeros no fim são da marca de quatro bytes, ou enchimento.
        let end = part.iter().rposition(|b| *b != 0).map_or(0, |at| at + 1);
        Some(&part[..end])
    })
    .filter(|part| !part.is_empty())
}

fn after_mark(data: &[u8]) -> Option<&[u8]> {
    find_mark(data).map(|at| &data[at + 3..])
}

/// Onde está o próximo `00 00 01`.
fn find_mark(data: &[u8]) -> Option<usize> {
    let mut at = 0;
    // O terceiro byte diz quanto dá pra pular de uma vez.
    while let Some(third) = data.get(at + 2) {
        match third {
            0 => at += 1,
            1 if data[at] == 0 && data[at + 1] == 0 => return Some(at),
            _ => at += 3,
        }
    }
    None
}

/// Confere um quadro inteiro que chegou da rede.
pub fn inspect(data: &[u8]) -> Result<Contents, Reject> {
    if data.len() > MAX_BYTES {
        return Err(Reject::TooManyBytes);
    }
    // Tem que começar numa marca: lixo antes dela não é nosso.
    if !data.starts_with(&[0, 0, 1]) && !data.starts_with(&[0, 0, 0, 1]) {
        return Err(Reject::Malformed);
    }
    let (mut slices, mut idr, mut pps, mut size) = (0, false, false, None);
    for (count, part) in parts(data).enumerate() {
        let kind = part[0] & 0x1f;
        if count >= MAX_PARTS || part[0] & 0x80 != 0 {
            return Err(Reject::Malformed);
        }
        match kind {
            SLICE | IDR => {
                // Quadro inteiro e quadro de diferença não se misturam.
                if part.len() < 2 || (slices > 0 && idr != (kind == IDR)) {
                    return Err(Reject::Malformed);
                }
                idr = kind == IDR;
                slices += 1;
            }
            SPS => {
                let found = sps_size(part).ok_or(Reject::Malformed)?;
                if found.width > MAX_SIZE.width || found.height > MAX_SIZE.height {
                    return Err(Reject::TooManyPixels);
                }
                // Dois tamanhos no mesmo quadro: só um deles teria sido conferido.
                if slices > 0 || size.is_some_and(|size| size != found) {
                    return Err(Reject::Malformed);
                }
                size = Some(found);
            }
            PPS => {
                if slices > 0 || part.len() < 2 {
                    return Err(Reject::Malformed);
                }
                pps = true;
            }
            // Avisos, separador e enchimento: não mudam a imagem.
            6 | 9 | 10 | 11 | 12 => {}
            // Partições, camadas e auxiliares: nenhum compressor nosso faz.
            _ => return Err(Reject::Malformed),
        }
    }
    // SPS novo só vale junto de um quadro inteiro. O PPS vem em todos nas placas da Intel.
    if slices == 0 || (size.is_some() && !idr) {
        return Err(Reject::Malformed);
    }
    Ok(Contents {
        keyframe: idr && pps && size.is_some(),
        idr,
        size,
    })
}

/// Junta SPS e PPS num quadro inteiro que veio sem eles.
pub fn with_headers(data: Vec<u8>, headers: &[u8]) -> Vec<u8> {
    let (mut idr, mut sps, mut pps) = (false, false, false);
    for part in parts(&data) {
        match part[0] & 0x1f {
            IDR => idr = true,
            SPS => sps = true,
            PPS => pps = true,
            _ => {}
        }
    }
    if !idr || (sps && pps) || headers.is_empty() {
        return data;
    }
    let mut whole = Vec::with_capacity(headers.len() + data.len() + 8);
    // Refaz as marcas: o separador (AUD), se tiver, tem que continuar sendo o primeiro.
    let is_aud = |part: &[u8]| part[0] & 0x1f == 9;
    let is_header = |part: &[u8]| matches!(part[0] & 0x1f, SPS | PPS);
    let auds = parts(&data).filter(|p| is_aud(p));
    let others = parts(&data).filter(|p| !is_aud(p) && !is_header(p));
    for part in auds.chain(parts(headers)).chain(others) {
        whole.extend_from_slice(&[0, 0, 0, 1]);
        whole.extend_from_slice(part);
    }
    whole
}

/// O tamanho da imagem escrito no SPS. `None` se ele está quebrado ou é de um tipo que
/// nenhum compressor nosso faz (entrelaçado, 10 bits, outra amostragem de cor).
fn sps_size(part: &[u8]) -> Option<Size> {
    let mut bits = Bits::new(part.get(1..)?);
    let profile = bits.take(8)?;
    bits.take(8)?; // Restrições.
    let level = bits.take(8)?;
    if !matches!(profile, 66 | 77 | 100) || !(9..=62).contains(&level) {
        return None;
    }
    (bits.golomb()? <= 31).then_some(())?; // Número do SPS.
    if profile == 100 {
        let (chroma, luma_depth, chroma_depth) = (bits.golomb()?, bits.golomb()?, bits.golomb()?);
        if (chroma, luma_depth, chroma_depth) != (1, 0, 0) || bits.take(1)? != 0 {
            return None;
        }
        if bits.take(1)? != 0 {
            for i in 0..8 {
                if bits.take(1)? != 0 {
                    skip_scaling(&mut bits, if i < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    (bits.golomb()? <= 12).then_some(())?; // Contador de quadros.
    match bits.golomb()? {
        0 => (bits.golomb()? <= 12).then_some(())?,
        1 => {
            bits.take(1)?;
            bits.signed()?;
            bits.signed()?;
            let cycle = bits.golomb()?;
            (cycle <= 255).then_some(())?;
            for _ in 0..cycle {
                bits.signed()?;
            }
        }
        2 => {}
        _ => return None,
    }
    (bits.golomb()? <= 16).then_some(())?; // Quadros de referência.
    bits.take(1)?;
    let blocks_wide = bits.golomb()?.checked_add(1)?;
    let blocks_high = bits.golomb()?.checked_add(1)?;
    if bits.take(1)? != 1 {
        return None; // Entrelaçado.
    }
    bits.take(1)?;
    let (width, height) = (blocks_wide.checked_mul(16)?, blocks_high.checked_mul(16)?);
    let mut crop = [0u32; 4];
    if bits.take(1)? != 0 {
        for side in &mut crop {
            // O corte serve pra acertar o múltiplo de 16. Um corte maior esconderia uma
            // imagem enorme atrás de um tamanho pequeno.
            *side = bits.golomb()?.checked_mul(2).filter(|side| *side < 16)?;
        }
    }
    // Tem que sobrar a parte das opções extras: sem ela, o SPS veio cortado.
    bits.take(1)?;
    Some(Size::new(
        width.checked_sub(crop[0] + crop[1])?,
        height.checked_sub(crop[2] + crop[3])?,
    ))
    .filter(|size| !size.is_empty())
}

fn skip_scaling(bits: &mut Bits, count: usize) -> Option<()> {
    let (mut last, mut next) = (8i32, 8i32);
    for _ in 0..count {
        if next != 0 {
            let delta = bits.signed()?;
            next = (last.checked_add(delta)?).rem_euclid(256);
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

/// Lê bit a bit, pulando o `03` que o H.264 põe pra não imitar uma marca.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    zeros: u32,
    now: u8,
    left: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            at: 0,
            zeros: 0,
            now: 0,
            left: 0,
        }
    }

    fn bit(&mut self) -> Option<u32> {
        if self.left == 0 {
            let mut byte = *self.data.get(self.at)?;
            self.at += 1;
            if self.zeros >= 2 && byte == 3 {
                byte = *self.data.get(self.at)?;
                self.at += 1;
                self.zeros = 0;
            }
            self.zeros = if byte == 0 { self.zeros + 1 } else { 0 };
            self.now = byte;
            self.left = 8;
        }
        self.left -= 1;
        Some(u32::from(self.now >> self.left) & 1)
    }

    /// Até 32 bits.
    fn take(&mut self, count: u32) -> Option<u32> {
        (0..count).try_fold(0u32, |value, _| Some(value << 1 | self.bit()?))
    }

    /// Um número no jeito Exp-Golomb.
    fn golomb(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        let rest = self.take(zeros)?;
        ((1u32 << zeros) - 1).checked_add(rest)
    }

    fn signed(&mut self) -> Option<i32> {
        let value = self.golomb()?;
        let half = i32::try_from(value.div_ceil(2)).ok()?;
        Some(if value % 2 == 0 { -half } else { half })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Escreve bits, pra montar SPS de mentira.
    #[derive(Default)]
    pub struct Writer(Vec<bool>);

    impl Writer {
        pub fn put(mut self, value: u32, count: u32) -> Self {
            self.0.extend((0..count).rev().map(|i| value >> i & 1 == 1));
            self
        }

        pub fn golomb(self, value: u32) -> Self {
            let count = 32 - (value + 1).leading_zeros();
            self.put(0, count - 1).put(value + 1, count)
        }

        fn bytes(self) -> Vec<u8> {
            let mut bits = self.put(1, 1).0;
            bits.resize(bits.len().next_multiple_of(8), false);
            let mut out = Vec::new();
            for byte in bits
                .chunks(8)
                .map(|b| b.iter().fold(0, |v, b| v << 1 | u8::from(*b)))
            {
                if out.ends_with(&[0, 0]) && byte <= 3 {
                    out.push(3);
                }
                out.push(byte);
            }
            out
        }
    }

    /// Um SPS do perfil simples com este tamanho em blocos de 16 e este corte embaixo.
    pub fn sps(blocks_wide: u32, blocks_high: u32, crop_bottom: u32) -> Vec<u8> {
        let bits = Writer::default()
            .put(66, 8)
            .put(0, 8)
            .put(40, 8)
            .golomb(0)
            .golomb(0)
            .golomb(2)
            .golomb(1)
            .put(0, 1)
            .golomb(blocks_wide - 1)
            .golomb(blocks_high - 1)
            .put(1, 1)
            .put(1, 1)
            .put(1, 1)
            .golomb(0)
            .golomb(0)
            .golomb(0)
            .golomb(crop_bottom)
            .put(0, 1);
        [vec![0x67], bits.bytes()].concat()
    }

    pub fn join(parts: &[&[u8]]) -> Vec<u8> {
        parts
            .iter()
            .flat_map(|p| [&[0, 0, 0, 1], *p].concat())
            .collect()
    }

    const PPS_PART: &[u8] = &[0x68, 0xce, 0x3c, 0x80];
    const IDR_PART: &[u8] = &[0x65, 0x88, 0x84];
    const DIFF_PART: &[u8] = &[0x41, 0x9a, 0x02];

    #[test]
    fn le_o_tamanho_no_sps() {
        assert_eq!(sps_size(&sps(120, 68, 4)), Some(Size::new(1920, 1080)));
        assert_eq!(sps_size(&sps(40, 30, 0)), Some(Size::new(640, 480)));
        assert_eq!(sps_size(&sps(240, 135, 0)), Some(Size::new(3840, 2160)));
    }

    #[test]
    fn separa_as_partes_com_marca_de_tres_e_de_quatro() {
        let data = [
            &[0, 0, 0, 1, 9, 16, 0, 0, 1][..],
            IDR_PART,
            &[0, 0, 0, 1],
            DIFF_PART,
        ]
        .concat();
        let found: Vec<_> = parts(&data).collect();
        assert_eq!(found, [&[9, 16][..], IDR_PART, DIFF_PART]);
        assert_eq!(
            parts(&[]).count() + parts(&[0, 0]).count() + parts(&[0, 0, 1]).count(),
            0
        );
    }

    #[test]
    fn reconhece_o_quadro_chave_e_a_diferenca() {
        let key = inspect(&join(&[&sps(120, 68, 4), PPS_PART, IDR_PART])).unwrap();
        assert!(key.keyframe && key.idr && key.size == Some(Size::new(1920, 1080)));
        let diff = inspect(&join(&[DIFF_PART])).unwrap();
        assert!(!diff.keyframe && !diff.idr && diff.size.is_none());
        // Sem SPS e PPS não dá pra começar por ele.
        assert!(!inspect(&join(&[IDR_PART])).unwrap().keyframe);
    }

    #[test]
    fn recusa_o_que_nao_e_nosso() {
        let good = sps(120, 68, 4);
        let huge = join(&[&sps(241, 135, 0), PPS_PART, IDR_PART]);
        assert_eq!(inspect(&huge), Err(Reject::TooManyPixels));
        // O maior número que o SPS consegue escrever.
        let absurd = join(&[&sps(1 << 27, 1 << 27, 0), PPS_PART, IDR_PART]);
        assert!(inspect(&absurd).is_err());
        assert_eq!(inspect(&vec![0; MAX_BYTES + 1]), Err(Reject::TooManyBytes));
        for bad in [
            vec![],
            vec![0, 0, 0, 1],
            b"nada a ver com video".to_vec(),
            [&[7, 7][..], &join(&[DIFF_PART])].concat(),
            join(&[&good, PPS_PART]),
            join(&[&good, PPS_PART, DIFF_PART]),
            join(&[IDR_PART, DIFF_PART]),
            join(&[&good[..6], PPS_PART, IDR_PART]),
            join(&[&good, &sps(20, 20, 0), PPS_PART, IDR_PART]),
            // Um corte que esconde quase toda a imagem.
            join(&[&sps(120, 68, 500), PPS_PART, IDR_PART]),
            join(&[&[0x74, 1, 2], DIFF_PART]),
            join(&vec![DIFF_PART; MAX_PARTS + 1]),
        ] {
            assert_eq!(inspect(&bad), Err(Reject::Malformed), "{bad:?}");
        }
    }

    #[test]
    fn poe_sps_e_pps_so_onde_falta() {
        let headers = join(&[&sps(120, 68, 4), PPS_PART]);
        let whole = with_headers(join(&[&[9, 16], IDR_PART]), &headers);
        assert!(inspect(&whole).unwrap().keyframe);
        assert_eq!(whole[4], 9);
        assert_eq!(with_headers(whole.clone(), &headers), whole);
        let diff = join(&[DIFF_PART]);
        assert_eq!(with_headers(diff.clone(), &headers), diff);
    }

    /// Bytes ao acaso, sempre os mesmos: um gerador simples com semente fixa.
    pub fn noise(seed: u64) -> impl FnMut() -> u8 {
        let mut state = seed | 1;
        move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 32) as u8
        }
    }

    #[test]
    fn nada_que_venha_da_rede_derruba_a_leitura() {
        let good = join(&[&sps(120, 68, 4), PPS_PART, IDR_PART]);
        let mut byte = noise(42);
        for cut in 0..good.len() {
            let _ = inspect(&good[..cut]);
        }
        for round in 0..20_000usize {
            let mut data = if round % 2 == 0 {
                good.clone()
            } else {
                (0..byte()).map(|_| byte()).collect()
            };
            for _ in 0..=round % 5 {
                if !data.is_empty() {
                    let at = usize::from(byte()) % data.len();
                    data[at] = byte();
                }
            }
            if round % 3 == 0 {
                data.splice(0..0, [0, 0, 1, 0x67]);
            }
            if let Ok(Contents {
                size: Some(size), ..
            }) = inspect(&data)
            {
                assert!(size.width <= MAX_SIZE.width && size.height <= MAX_SIZE.height);
            }
        }
    }
}
