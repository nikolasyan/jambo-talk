//! A imagem em memória comum, e a conversão dela no processador.
//!
//! É o caminho de reserva, pra quando a placa de vídeo não ajuda, e o que os testes usam
//! pra conferir a placa. A cor segue sempre a mesma regra: BT.709, faixa limitada.

use crate::size::{Place, Size};

/// Como os pontos estão guardados.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    /// Azul, verde, vermelho e transparência, um byte cada. É o que o Windows captura.
    Bgra,
    /// O brilho de cada ponto, e depois a cor de cada bloco de 2 × 2. É o que o vídeo usa.
    Nv12,
}

impl Format {
    /// Quantos bytes tem uma imagem deste tamanho, sem sobra no fim das linhas.
    pub const fn bytes(self, size: Size) -> usize {
        let area = size.width as usize * size.height as usize;
        match self {
            Self::Bgra => area * 4,
            Self::Nv12 => {
                area + (size.width as usize).div_ceil(2) * 2 * (size.height as usize).div_ceil(2)
            }
        }
    }
}

/// Uma imagem em memória comum, com as linhas coladas uma na outra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    size: Size,
    format: Format,
    data: Vec<u8>,
}

impl Pixels {
    /// `None` se a quantidade de bytes não bate com o tamanho.
    pub fn new(size: Size, format: Format, data: Vec<u8>) -> Option<Self> {
        let whole = !size.is_empty()
            && data.len() == format.bytes(size)
            && (format == Format::Bgra
                || (size.width.is_multiple_of(2) && size.height.is_multiple_of(2)));
        whole.then_some(Self { size, format, data })
    }

    /// Uma imagem toda preta. Em NV12, a medida ímpar vira par.
    pub fn black(size: Size, format: Format) -> Self {
        match format {
            Format::Bgra => Self {
                size,
                format,
                data: [0, 0, 0, 255].repeat(size.width as usize * size.height as usize),
            },
            Format::Nv12 => {
                let size = Size::new((size.width + 1) & !1, (size.height + 1) & !1);
                let mut data = vec![128; format.bytes(size)];
                data[..size.width as usize * size.height as usize].fill(16);
                Self { size, format, data }
            }
        }
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn format(&self) -> Format {
        self.format
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub(crate) fn data_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }

    /// Em NV12, o brilho e a cor em separado.
    pub fn planes(&self) -> (&[u8], &[u8]) {
        match self.format {
            Format::Bgra => (&self.data, &[]),
            Format::Nv12 => self
                .data
                .split_at(self.size.width as usize * self.size.height as usize),
        }
    }

    /// Muda o tamanho e o formato, com borda preta onde a proporção não bate.
    pub fn convert(&self, canvas: Size, format: Format) -> Pixels {
        let place = self.size.place_in(canvas);
        let whole = place.size == canvas;
        if whole && self.size == canvas {
            return match (self.format, format) {
                (Format::Bgra, Format::Nv12) => bgra_to_nv12(self),
                (Format::Nv12, Format::Bgra) => nv12_to_bgra(self),
                _ => self.clone(),
            };
        }
        let same = Pixels::black(canvas, self.format);
        let resized = self.resize_into(same, place);
        resized.convert(resized.size, format)
    }

    fn resize_into(&self, mut out: Pixels, place: Place) -> Pixels {
        let (from, to) = (self.size, out.size);
        match self.format {
            Format::Bgra => {
                shrink::<4>(&self.data, from, &mut out.data, to, place);
            }
            Format::Nv12 => {
                let half = |s: Size| Size::new(s.width.div_ceil(2), s.height.div_ceil(2));
                let (y, uv) = self.planes();
                let (out_y, out_uv) = out
                    .data
                    .split_at_mut(to.width as usize * to.height as usize);
                shrink::<1>(y, from, out_y, to, place);
                let colour = Place {
                    x: place.x / 2,
                    y: place.y / 2,
                    size: half(place.size),
                };
                shrink::<2>(uv, half(from), out_uv, half(to), colour);
            }
        }
        out
    }
}

/// Diminui tirando a média dos pontos que caem em cada ponto novo. `N` é quantos bytes
/// tem um ponto.
fn shrink<const N: usize>(
    from: &[u8],
    from_size: Size,
    to: &mut [u8],
    to_size: Size,
    place: Place,
) {
    let (fw, fh) = (from_size.width as usize, from_size.height as usize);
    let (pw, ph) = (place.size.width as usize, place.size.height as usize);
    let columns: Vec<(usize, usize)> = (0..pw).map(|x| span(x, pw, fw)).collect();
    let mut sums = vec![[0u32; N]; pw];
    for y in 0..ph {
        let (top, bottom) = span(y, ph, fh);
        sums.fill([0; N]);
        for row in from[top * fw * N..bottom * fw * N].chunks_exact(fw * N) {
            for (sum, &(left, right)) in sums.iter_mut().zip(&columns) {
                for point in row[left * N..right * N].as_chunks::<N>().0 {
                    for (total, value) in sum.iter_mut().zip(point) {
                        *total += u32::from(*value);
                    }
                }
            }
        }
        let start = ((place.y as usize + y) * to_size.width as usize + place.x as usize) * N;
        let line = to[start..start + pw * N].as_chunks_mut::<N>().0;
        for ((point, sum), &(left, right)) in line.iter_mut().zip(&sums).zip(&columns) {
            let count = ((right - left) * (bottom - top)) as u32;
            for (value, total) in point.iter_mut().zip(sum) {
                *value = ((total + count / 2) / count) as u8;
            }
        }
    }
}

/// Os pontos antigos que formam o ponto novo `i`: pelo menos um.
fn span(i: usize, new: usize, old: usize) -> (usize, usize) {
    let start = (i * old / new).min(old - 1);
    let end = ((i + 1) * old / new).clamp(start + 1, old);
    (start, end)
}

/// Contas em inteiros, com 16 bits depois da vírgula.
const HALF: i32 = 1 << 15;

fn bgra_to_nv12(from: &Pixels) -> Pixels {
    let mut out = Pixels::black(from.size, Format::Nv12);
    let (fw, fh) = (from.size.width as usize, from.size.height as usize);
    let width = out.size.width as usize;
    let split = width * out.size.height as usize;
    let (luma, colour) = out.data.split_at_mut(split);
    let rows = luma.chunks_exact_mut(width * 2);
    for (block, (luma, colour)) in rows.zip(colour.chunks_exact_mut(width)).enumerate() {
        // Medida ímpar: a última linha ou coluna se repete.
        let line = |n: usize| {
            let start = (block * 2 + n).min(fh - 1) * fw * 4;
            &from.data[start..start + fw * 4]
        };
        let (upper, lower) = luma.split_at_mut(width);
        for (values, line) in [(upper, line(0)), (lower, line(1))] {
            for (x, value) in values.iter_mut().enumerate() {
                let at = x.min(fw - 1) * 4;
                let [b, g, r] = [line[at], line[at + 1], line[at + 2]].map(i32::from);
                *value = (16 + ((11966 * r + 40254 * g + 4064 * b + HALF) >> 16)) as u8;
            }
        }
        for (x, uv) in colour.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let (left, right) = ((x * 2).min(fw - 1) * 4, (x * 2 + 1).min(fw - 1) * 4);
            let sum = |c: usize| {
                let (a, b) = (line(0), line(1));
                i32::from(a[left + c])
                    + i32::from(a[right + c])
                    + i32::from(b[left + c])
                    + i32::from(b[right + c])
            };
            // Soma de quatro pontos: são 2 bits a mais depois da vírgula.
            let (b, g, r) = (sum(0), sum(1), sum(2));
            uv[0] = (128 + ((-6596 * r - 22189 * g + 28784 * b + HALF * 4) >> 18)) as u8;
            uv[1] = (128 + ((28784 * r - 26145 * g - 2639 * b + HALF * 4) >> 18)) as u8;
        }
    }
    out
}

fn nv12_to_bgra(from: &Pixels) -> Pixels {
    let mut out = Pixels::black(from.size, Format::Bgra);
    let width = from.size.width as usize;
    let (luma, colour) = from.planes();
    let lines = out
        .data
        .chunks_exact_mut(width * 4)
        .zip(luma.chunks_exact(width));
    for (y, (line, luma)) in lines.enumerate() {
        let colour = &colour[y / 2 * width..(y / 2 + 1) * width];
        for (x, (point, light)) in line.as_chunks_mut::<4>().0.iter_mut().zip(luma).enumerate() {
            let light = 76309 * (i32::from(*light) - 16) + HALF;
            let u = i32::from(colour[x & !1]) - 128;
            let v = i32::from(colour[x | 1]) - 128;
            let byte = |v: i32| (v >> 16).clamp(0, 255) as u8;
            point[0] = byte(light + 138438 * u);
            point[1] = byte(light - 13975 * u - 34925 * v);
            point[2] = byte(light + 117489 * v);
        }
    }
    out
}

/// Quanto duas imagens iguais no tamanho e no formato se parecem, em decibéis (PSNR). Acima
/// de 30 é difícil de notar; iguais dá infinito. `None` se não dá pra comparar.
pub fn likeness(a: &Pixels, b: &Pixels) -> Option<f64> {
    if a.size != b.size || a.format != b.format {
        return None;
    }
    let error: u64 = a
        .data
        .iter()
        .zip(&b.data)
        .map(|(a, b)| u64::from(a.abs_diff(*b)).pow(2))
        .sum();
    let mean = error as f64 / a.data.len() as f64;
    Some(10.0 * (255.0 * 255.0 / mean).log10())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(size: Size, bgr: [u8; 3]) -> Pixels {
        let count = size.width as usize * size.height as usize;
        Pixels::new(
            size,
            Format::Bgra,
            [bgr[0], bgr[1], bgr[2], 255].repeat(count),
        )
        .unwrap()
    }

    #[test]
    fn cores_conhecidas_batem_com_a_tabela_do_bt709() {
        for (bgr, yuv) in [
            ([0, 0, 0], [16, 128, 128]),
            ([255, 255, 255], [235, 128, 128]),
            ([0, 0, 255], [63, 102, 240]),
            ([0, 255, 0], [173, 42, 26]),
            ([255, 0, 0], [32, 240, 118]),
        ] {
            let image = flat(Size::new(4, 4), bgr).convert(Size::new(4, 4), Format::Nv12);
            let (y, uv) = image.planes();
            for (got, want) in [y[0], uv[0], uv[1]].iter().zip(yuv) {
                assert!(
                    got.abs_diff(want) <= 1,
                    "{bgr:?}: {:?}",
                    [y[0], uv[0], uv[1]]
                );
            }
            let back = image.convert(Size::new(4, 4), Format::Bgra);
            for (got, want) in back.data()[..3].iter().zip(bgr) {
                assert!(
                    got.abs_diff(want) <= 3,
                    "{bgr:?} voltou {:?}",
                    &back.data()[..3]
                );
            }
        }
    }

    #[test]
    fn diminuir_e_por_borda_nao_muda_a_cor() {
        let image = flat(Size::new(400, 100), [10, 200, 90]);
        let out = image.convert(Size::new(160, 96), Format::Bgra);
        let at = |x: usize, y: usize| &out.data()[(y * 160 + x) * 4..][..3];
        assert_eq!(at(80, 48), [10, 200, 90]);
        assert_eq!(at(80, 2), [0, 0, 0]);
    }

    #[test]
    fn medida_impar_e_minuscula_nao_estoura() {
        for (w, h) in [(1, 1), (3, 5), (161, 97), (1919, 3)] {
            for format in [Format::Bgra, Format::Nv12] {
                let out = flat(Size::new(w, h), [1, 2, 3]).convert(Size::new(160, 96), format);
                assert_eq!(out.size(), Size::new(160, 96));
                out.convert(Size::new(80, 48), Format::Bgra);
            }
        }
    }

    #[test]
    fn so_aceita_a_quantidade_certa_de_bytes() {
        assert!(Pixels::new(Size::new(4, 4), Format::Nv12, vec![0; 24]).is_some());
        assert!(Pixels::new(Size::new(4, 4), Format::Nv12, vec![0; 23]).is_none());
        assert!(Pixels::new(Size::new(3, 4), Format::Nv12, vec![0; 20]).is_none());
        assert!(Pixels::new(Size::new(0, 4), Format::Bgra, vec![]).is_none());
    }
}
