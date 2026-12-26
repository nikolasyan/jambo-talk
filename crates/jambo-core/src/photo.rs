//! O tamanho de uma foto pelo cabeçalho, sem abrir a imagem.
//!
//! Uma foto de 48 KB pode dizer que tem 30 mil pontos de lado, e abrir ela ocuparia
//! gigabytes. Por isso o tamanho é lido antes, do cabeçalho, e o que não dá pra entender é
//! recusado.

/// Largura e altura de um JPEG, PNG ou WebP. `None` se não é um deles ou está estragado.
pub(crate) fn size(image: &[u8]) -> Option<(u32, u32)> {
    let (width, height) = if image.starts_with(b"\x89PNG\r\n\x1a\n") {
        png(image)?
    } else if image.starts_with(&[0xff, 0xd8]) {
        jpeg(image)?
    } else if image.starts_with(b"RIFF") && image.get(8..12) == Some(b"WEBP") {
        webp(image)?
    } else {
        return None;
    };
    (width > 0 && height > 0).then_some((width, height))
}

fn part<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// O primeiro bloco é sempre o `IHDR`.
fn png(image: &[u8]) -> Option<(u32, u32)> {
    if part(image, 12)? != *b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(part(image, 16)?);
    Some((width, u32::from_be_bytes(part(image, 20)?)))
}

/// Anda de bloco em bloco até a imagem começar. Se houver mais de um tamanho, vale o maior.
fn jpeg(image: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2;
    let mut found: Option<(u32, u32)> = None;
    loop {
        let [mark, kind] = part(image, at)?;
        if mark != 0xff {
            return None;
        }
        match kind {
            // Enchimento entre blocos.
            0xff => {
                at += 1;
                continue;
            }
            // Blocos sem conteúdo.
            0x01 | 0xd0..=0xd7 => {
                at += 2;
                continue;
            }
            // Começou a imagem.
            0xda => return found,
            _ => {}
        }
        let len = usize::from(u16::from_be_bytes(part(image, at + 2)?));
        if len < 2 {
            return None;
        }
        if matches!(kind, 0xc0..=0xcf) && !matches!(kind, 0xc4 | 0xc8 | 0xcc) {
            let height = u16::from_be_bytes(part(image, at + 5)?);
            let width = u16::from_be_bytes(part(image, at + 7)?);
            found = Some(bigger(found, (width.into(), height.into())));
        }
        at += 2 + len;
    }
}

/// O tamanho pode estar no bloco do quadro inteiro (`VP8X`) e no da imagem. Vale o maior.
fn webp(image: &[u8]) -> Option<(u32, u32)> {
    let mut at = 12;
    let mut found = None;
    while let Some(kind) = part::<4>(image, at) {
        let len = u32::from_le_bytes(part(image, at + 4)?) as usize;
        let body = at + 8;
        let size = match &kind {
            b"VP8X" => {
                let side = |[a, b, c]: [u8; 3]| u32::from_le_bytes([a, b, c, 0]) + 1;
                Some((side(part(image, body + 4)?), side(part(image, body + 7)?)))
            }
            b"VP8 " => {
                if part(image, body + 3)? != [0x9d, 0x01, 0x2a] {
                    return None;
                }
                let side = |bytes| u32::from(u16::from_le_bytes(bytes) & 0x3fff);
                Some((side(part(image, body + 6)?), side(part(image, body + 8)?)))
            }
            b"VP8L" => {
                if part(image, body)? != [0x2f] {
                    return None;
                }
                let bits = u32::from_le_bytes(part(image, body + 1)?);
                Some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
            }
            _ => None,
        };
        if let Some(size) = size {
            found = Some(bigger(found, size));
        }
        // Cada bloco ocupa um número par de bytes.
        at = body.checked_add(len)?.checked_add(len % 2)?;
    }
    found
}

fn bigger(found: Option<(u32, u32)>, new: (u32, u32)) -> (u32, u32) {
    found.map_or(new, |old| (old.0.max(new.0), old.1.max(new.1)))
}

/// Abre um texto em base64. `None` se tiver qualquer coisa fora do alfabeto.
pub(crate) fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

pub(crate) fn to_base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let get = |n: usize| u32::from(three.get(n).copied().unwrap_or(0));
        let bits = get(0) << 16 | get(1) << 8 | get(2);
        for n in 0..4 {
            out.push(if n <= three.len() {
                LETTERS[(bits >> (18 - 6 * n) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

/// Cabeçalhos de mentira, com o tamanho pedido, pros testes daqui e de fora.
#[cfg(test)]
pub(crate) mod fake {
    pub(crate) fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        out.extend(width.to_be_bytes());
        out.extend(height.to_be_bytes());
        out
    }

    pub(crate) fn jpeg(width: u16, height: u16) -> Vec<u8> {
        // Um bloco qualquer antes, como a miniatura que a câmera do celular põe.
        let mut out =
            b"\xff\xd8\xff\xe1\x00\x08\xff\xc0\x00\x01\x00\x01\xff\xff\xc0\x00\x0b\x08".to_vec();
        out.extend(height.to_be_bytes());
        out.extend(width.to_be_bytes());
        out.extend(b"\x01\x01\x11\x00\xff\xda");
        out
    }

    pub(crate) use super::to_base64 as base64;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn riff(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut out = b"RIFF\0\0\0\0WEBP".to_vec();
        out.extend(kind);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out
    }

    #[test]
    fn le_o_tamanho_dos_tres_formatos() {
        assert_eq!(size(&fake::png(128, 30_000)), Some((128, 30_000)));
        assert_eq!(size(&fake::jpeg(640, 65_535)), Some((640, 65_535)));
        let lossy = riff(b"VP8 ", b"\0\0\0\x9d\x01\x2a\x80\x02\xe0\x01");
        assert_eq!(size(&lossy), Some((640, 480)));
        let bits = (640u32 - 1) | (480 - 1) << 14;
        let mut lossless = vec![0x2f];
        lossless.extend(bits.to_le_bytes());
        let lossless = riff(b"VP8L", &lossless);
        assert_eq!(size(&lossless), Some((640, 480)));
        // O bloco de fora diz pequeno e a imagem é grande: vale a grande.
        let mut mixed = riff(b"VP8X", &[0, 0, 0, 0, 9, 0, 0, 9, 0, 0]);
        assert_eq!(size(&mixed), Some((10, 10)));
        mixed.extend_from_slice(&lossy[12..]);
        assert_eq!(size(&mixed), Some((640, 480)));
    }

    #[test]
    fn cabecalho_cortado_ou_sem_tamanho_nao_vale() {
        assert_eq!(size(b""), None);
        assert_eq!(size(b"GIF89a\x01\0\x01\0"), None);
        assert_eq!(size(&fake::png(0, 10)), None);
        for good in [fake::png(8, 8), fake::jpeg(8, 8)] {
            for cut in 0..good.len() {
                assert_eq!(size(&good[..cut]), None, "{cut}");
            }
        }
        // Um bloco de tamanho zero não pode prender a leitura.
        assert_eq!(size(b"\xff\xd8\xff\xe0\x00\x00\xff\xe0\x00\x00"), None);
    }

    #[test]
    fn bytes_aleatorios_nao_quebram_a_leitura() {
        let mut seed = 1u64;
        let mut next = move || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            (seed >> 33) as u8
        };
        for start in [
            &b"\x89PNG\r\n\x1a\n"[..],
            b"\xff\xd8\xff",
            b"RIFF\0\0\0\0WEBPVP8 ",
        ] {
            for len in 0..20_000 {
                let mut image = start.to_vec();
                image.extend((0..len % 60).map(|_| next()));
                let _ = size(&image);
            }
        }
    }

    #[test]
    fn base64_abre_e_recusa_o_resto() {
        for len in 0..20u8 {
            let bytes: Vec<u8> = (0..len).map(|n| n.wrapping_mul(37)).collect();
            assert_eq!(from_base64(&fake::base64(&bytes)), Some(bytes));
        }
        assert_eq!(from_base64("ab c"), None);
        assert_eq!(from_base64("ab=c"), None);
    }
}
