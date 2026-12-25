//! A foto que se mexe: os quadros de um GIF, já pequenos, num pacote só.
//!
//! A foto parada continua indo no perfil, então quem tem uma versão antiga vê o primeiro
//! quadro. O pacote é um número de versão e, por quadro, quanto ele dura (em ms), o tamanho e
//! um JPEG.

use crate::{blob::Blob, photo};

/// Tamanho máximo do pacote. Ele passa pela mesma internet que a voz.
pub const MAX_BYTES: usize = 96 * 1024;

/// Máximo de quadros.
pub const MAX_FRAMES: usize = 36;

/// Quanto a animação pode durar, em ms. O que passa disto é cortado ao escolher.
pub const MAX_MS: u32 = 3_000;

/// Lado de cada quadro, em pontos.
pub const SIDE: u32 = 128;

/// O menor tempo de um quadro. Menos que isto só gasta processador.
pub const MIN_FRAME_MS: u16 = 20;

const VERSION: u8 = 1;

/// Um quadro: quanto dura, em ms, e o JPEG.
pub type Frame<'a> = (u16, &'a [u8]);

/// Junta os quadros. `None` se não dá uma animação que os amigos aceitem.
pub fn pack(frames: &[(u16, Vec<u8>)]) -> Option<Blob> {
    let mut out = vec![VERSION];
    for (ms, image) in frames {
        out.extend(ms.to_le_bytes());
        out.extend(u16::try_from(image.len()).ok()?.to_le_bytes());
        out.extend(image);
    }
    self::frames(&out).is_some().then(|| out.into())
}

/// Os quadros de um pacote. `None` se ele passa dos limites, venha da tela ou da rede. As
/// imagens não são abertas, só o cabeçalho.
pub fn frames(pack: &[u8]) -> Option<Vec<Frame<'_>>> {
    if pack.len() > MAX_BYTES {
        return None;
    }
    let (version, mut rest) = pack.split_first()?;
    if *version != VERSION {
        return None;
    }
    let mut out = Vec::new();
    let mut total = 0;
    while !rest.is_empty() {
        let (ms, after) = rest.split_first_chunk::<2>()?;
        let (len, after) = after.split_first_chunk::<2>()?;
        let (image, after) = after.split_at_checked(usize::from(u16::from_le_bytes(*len)))?;
        let ms = u16::from_le_bytes(*ms);
        let (width, height) = photo::size(image).filter(|_| image.starts_with(&[0xff, 0xd8]))?;
        total += u32::from(ms);
        if ms < MIN_FRAME_MS || width.max(height) > SIDE || total > MAX_MS {
            return None;
        }
        out.push((ms, image));
        rest = after;
    }
    // Um quadro só é uma foto parada.
    (2..=MAX_FRAMES).contains(&out.len()).then_some(out)
}

pub fn is_valid(pack: &[u8]) -> bool {
    frames(pack).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::photo::fake::jpeg;

    #[test]
    fn junta_e_separa_os_mesmos_quadros() {
        let all = [(100, jpeg(128, 128)), (50, jpeg(64, 128))];
        let pack = pack(&all).unwrap();
        let back: Vec<_> = frames(&pack).unwrap();
        assert_eq!(back.len(), 2);
        for ((ms, image), (ms_back, image_back)) in all.iter().zip(back) {
            assert_eq!((*ms, image.as_slice()), (ms_back, image_back));
        }
        // Cortado em qualquer lugar, não vale ou perde quadros inteiros: nunca quebra.
        for cut in 0..pack.len() {
            assert!(!is_valid(&pack[..cut]), "{cut}");
        }
    }

    #[test]
    fn fora_dos_limites_nao_vale() {
        let small = || jpeg(128, 128);
        let many = |n, ms| vec![(ms, small()); n];
        assert!(pack(&many(MAX_FRAMES, 50)).is_some());
        assert!(pack(&many(MAX_FRAMES + 1, 50)).is_none(), "quadros demais");
        assert!(pack(&many(1, 100)).is_none(), "parada");
        assert!(pack(&many(4, 1_000)).is_none(), "longa");
        assert!(pack(&many(4, 5)).is_none(), "rápida demais");
        assert!(
            pack(&[(50, small()), (50, jpeg(129, 10))]).is_none(),
            "grande"
        );
        assert!(pack(&[(50, small()), (50, b"\x89PNG".to_vec())]).is_none());
        let mut heavy = small();
        heavy.resize(MAX_BYTES / 2, 0);
        assert!(
            pack(&[(50, heavy.clone()), (50, heavy)]).is_none(),
            "pesada"
        );
    }
}
