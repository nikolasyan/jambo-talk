//! Tamanhos: como a imagem cabe no limite escolhido sem esticar.

/// Largura e altura, em pontos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// Onde a imagem fica dentro do quadro. O resto é preto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub x: u32,
    pub y: u32,
    pub size: Size,
}

/// O menor quadro que as placas de vídeo aceitam comprimir. Uma janela menor vai com
/// borda preta.
pub const MIN_CANVAS: Size = Size::new(160, 96);

impl Size {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height }
    }

    pub const fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }

    /// Uma imagem deste outro tamanho cabe neste?
    pub(crate) const fn covers(self, other: Size) -> bool {
        self.width >= other.width && self.height >= other.height
    }

    /// O menor tamanho em que cabem os dois.
    pub(crate) fn join(self, other: Size) -> Size {
        Size::new(self.width.max(other.width), self.height.max(other.height))
    }

    /// O maior tamanho com a mesma proporção que cabe em `max`, sem nunca aumentar.
    fn shrink(self, max: Size) -> Size {
        if self.width <= max.width && self.height <= max.height {
            return self;
        }
        let (w, h) = (u64::from(self.width), u64::from(self.height));
        let (max_w, max_h) = (u64::from(max.width), u64::from(max.height));
        // Compara as proporções sem dividir: quem estoura primeiro manda.
        let (width, height) = if w * max_h >= h * max_w {
            (max_w, (h * max_w + w / 2) / w)
        } else {
            ((w * max_h + h / 2) / h, max_h)
        };
        Size::new((width as u32).max(1), (height as u32).max(1))
    }

    /// O quadro a comprimir pra esta imagem: cabe em `max`, com medidas pares (o NV12
    /// exige) e nunca menor que [`MIN_CANVAS`].
    pub fn canvas(self, max: Size) -> Size {
        let fit = self.shrink(max);
        Size::new(
            (fit.width & !1).max(MIN_CANVAS.width),
            (fit.height & !1).max(MIN_CANVAS.height),
        )
    }

    /// Onde esta imagem fica dentro de `canvas`: no meio, na proporção certa e sem esticar.
    pub fn place_in(self, canvas: Size) -> Place {
        let mut size = self.shrink(canvas);
        // Sobrou um ponto só por causa do arredondamento: ocupa o quadro todo.
        if canvas.width - size.width <= 1 {
            size.width = canvas.width;
        }
        if canvas.height - size.height <= 1 {
            size.height = canvas.height;
        }
        Place {
            x: ((canvas.width - size.width) / 2) & !1,
            y: ((canvas.height - size.height) / 2) & !1,
            size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FHD: Size = Size::new(1920, 1080);

    #[test]
    fn cabe_no_limite_sem_esticar_e_com_medida_par() {
        for (from, max, to) in [
            (FHD, FHD, FHD),
            (Size::new(3840, 2160), FHD, FHD),
            (Size::new(2560, 1080), FHD, Size::new(1920, 810)),
            (Size::new(1080, 1920), FHD, Size::new(608, 1080)),
            (Size::new(801, 601), FHD, Size::new(800, 600)),
            (FHD, Size::new(854, 480), Size::new(852, 480)),
            (Size::new(40, 20), FHD, MIN_CANVAS),
        ] {
            let got = from.canvas(max);
            assert!(
                got.width.abs_diff(to.width) <= 2 && got.height == to.height,
                "{from:?} → {got:?}"
            );
            assert!(got.width % 2 == 0 && got.height % 2 == 0);
        }
    }

    #[test]
    fn so_cabe_se_couber_nos_dois_lados() {
        let (wide, tall) = (Size::new(900, 400), Size::new(400, 900));
        assert!(!wide.covers(tall) && !tall.covers(wide) && wide.covers(wide));
        let both = wide.join(tall);
        assert!(both == Size::new(900, 900) && both.covers(wide) && both.covers(tall));
    }

    #[test]
    fn a_imagem_sempre_fica_dentro_do_quadro() {
        for w in [1, 2, 3, 99, 160, 853, 1919, 1920, 5000] {
            for h in [1, 2, 95, 97, 481, 1080, 4000] {
                for canvas in [MIN_CANVAS, FHD, Size::new(854, 480)] {
                    let place = Size::new(w, h).place_in(canvas);
                    assert!(!place.size.is_empty());
                    assert!(place.x + place.size.width <= canvas.width);
                    assert!(place.y + place.size.height <= canvas.height);
                }
            }
        }
        let place = Size::new(100, 50).place_in(MIN_CANVAS);
        assert_eq!((place.x, place.y, place.size), (30, 22, Size::new(100, 50)));
    }
}
