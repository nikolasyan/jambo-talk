//! Imagens geradas, pra testar sem câmera e sem olhar a tela de ninguém.

use crate::{
    pixels::{Format, Pixels},
    size::Size,
};

/// Barras coloridas com um quadrado claro que anda, um degradê e linhas finas embaixo. Sempre
/// igual pro mesmo `step`.
pub fn bars(size: Size, step: u32) -> Pixels {
    const COLOURS: [[u8; 3]; 8] = [
        [235, 235, 235],
        [20, 220, 220],
        [220, 220, 20],
        [20, 220, 20],
        [220, 20, 220],
        [20, 20, 220],
        [220, 20, 20],
        [20, 20, 20],
    ];
    let (w, h) = (size.width.max(1), size.height.max(1));
    let side = (h / 5).max(2);
    let left = step * (w / 100).max(2) % w;
    let top = step * (h / 150).max(1) % h;
    let mut data = Vec::with_capacity(Format::Bgra.bytes(size));
    for y in 0..size.height {
        for x in 0..size.width {
            let inside = (left..left + side).contains(&x) && (top..top + side).contains(&y);
            let [b, g, r] = if inside {
                [90, 170, 250]
            } else if y < h * 3 / 5 {
                COLOURS[(x * 8 / w).min(7) as usize]
            } else if y < h * 4 / 5 {
                [(x * 255 / w) as u8, (y * 255 / h) as u8, 128]
            } else {
                let on = (x / 4 + y / 4 + step).is_multiple_of(2);
                [if on { 200 } else { 60 }; 3]
            };
            data.extend_from_slice(&[b, g, r, 255]);
        }
    }
    Pixels::new(size, Format::Bgra, data).unwrap_or_else(|| Pixels::black(size, Format::Bgra))
}

/// Um degradê coberto de um chiado fino que muda a cada `step`. É difícil de comprimir, mas
/// dá pra jogar o chiado fora: serve pra medir se o compressor respeita o limite.
pub fn storm(size: Size, step: u32) -> Pixels {
    let mut data = Vec::with_capacity(Format::Bgra.bytes(size));
    for y in 0..size.height {
        for x in 0..size.width {
            let mut v = (x / 2).wrapping_mul(0x9E37_79B1)
                ^ (y / 2).wrapping_mul(0x85EB_CA77)
                ^ step.wrapping_mul(0xC2B2_AE3D);
            v = (v ^ v >> 15).wrapping_mul(0x2C1B_3C6D);
            v = (v ^ v >> 12).wrapping_mul(0x297A_2D39);
            let grain = ((v ^ v >> 15) & 31) as u8;
            let slope = (64 + (x + y + step * 4) % 1024 / 8) as u8;
            data.extend_from_slice(&[
                slope + grain,
                slope / 2 + grain,
                160 - slope / 2 + grain,
                255,
            ]);
        }
    }
    Pixels::new(size, Format::Bgra, data).unwrap_or_else(|| Pixels::black(size, Format::Bgra))
}
