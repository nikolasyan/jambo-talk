//! As contas das animações: de onde até onde, com que freada.

/// As curvas `cubic-bezier` do CSS: quanto já andou quando passou esta parte do tempo.
#[derive(Debug, Clone, Copy)]
pub struct Curve(pub f32, pub f32, pub f32, pub f32);

pub const EASE_IN: Curve = Curve(0.42, 0.0, 1.0, 1.0);
pub const EASE_OUT: Curve = Curve(0.0, 0.0, 0.58, 1.0);
pub const EASE_IN_OUT: Curve = Curve(0.42, 0.0, 0.58, 1.0);

impl Curve {
    pub fn at(self, part: f32) -> f32 {
        let part = part.clamp(0.0, 1.0);
        if part == 0.0 || part == 1.0 {
            return part;
        }
        let point = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        // O tempo só cresce ao longo da curva: acha o ponto por metades.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..20 {
            let middle = (low + high) / 2.0;
            if point(self.0, self.2, middle) < part {
                low = middle;
            } else {
                high = middle;
            }
        }
        point(self.1, self.3, (low + high) / 2.0)
    }
}

pub fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

/// Que parte de um trecho já passou, de 0 a 1.
pub fn part(secs: f32, start: f32, lasts: f32) -> f32 {
    ((secs - start) / lasts).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_curvas_comecam_e_acabam_no_lugar_e_a_que_passa_do_ponto_passa() {
        for curve in [EASE_IN, EASE_OUT, EASE_IN_OUT, Curve(0.2, 1.6, 0.5, 1.0)] {
            assert_eq!(
                [curve.at(0.0), curve.at(1.0), curve.at(7.0)],
                [0.0, 1.0, 1.0]
            );
        }
        assert!((EASE_IN_OUT.at(0.5) - 0.5).abs() < 0.001);
        assert!(EASE_IN.at(0.5) < 0.4 && EASE_OUT.at(0.5) > 0.6);
        assert!(Curve(0.2, 1.6, 0.5, 1.0).at(0.5) > 1.0);
    }
}
