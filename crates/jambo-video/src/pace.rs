//! Limita os quadros por segundo sem perder o último: o que chegou cedo demais espera a
//! vez, em vez de sumir. Numa tela de texto, o último quadro é o que fica valendo.

/// Diz quando o próximo quadro pode ir. Horas em microssegundos.
#[derive(Debug, Clone)]
pub struct Pace {
    interval: u64,
    next: u64,
}

impl Default for Pace {
    fn default() -> Self {
        Self::new(30)
    }
}

impl Pace {
    pub fn new(fps: u32) -> Self {
        Self {
            interval: 1_000_000 / u64::from(fps.max(1)),
            next: 0,
        }
    }

    /// Muda o limite. Vale já pro próximo quadro.
    pub fn set_fps(&mut self, fps: u32) {
        let interval = 1_000_000 / u64::from(fps.max(1));
        self.next = (self.next + interval).saturating_sub(self.interval);
        self.interval = interval;
    }

    /// Quanto falta pra poder mandar outro. Um quadro um pouco adiantado passa: o monitor e
    /// o limite nunca batem certinho.
    pub fn wait(&self, now: u64) -> u64 {
        self.next
            .saturating_sub(self.interval / 8)
            .saturating_sub(now)
    }

    /// Um quadro foi agora.
    pub fn sent(&mut self, now: u64) {
        // Conta a partir da vez dele, pra não ir perdendo um pouco a cada quadro. Se ficou
        // muito pra trás, recomeça: nada de rajada pra recuperar.
        let next = self.next + self.interval;
        self.next = if next < now || next > now + 2 * self.interval {
            now + self.interval
        } else {
            next
        };
    }
}

/// O teto de quadros de uma trilha, contando os que não vêm da fonte (os repetidos e os
/// quadros-chave sob pedido). Quem recebe corta a conexão de quem passa disso.
#[derive(Debug, Clone, Copy, Default)]
pub struct Budget {
    /// Até quando o que já foi mandado ocupa a vez.
    paid: u64,
}

impl Budget {
    pub const MAX_FPS: u32 = 60;
    /// Arredondado pra cima: a média nunca passa do teto.
    const COST: u64 = 1_000_000_u64.div_ceil(Self::MAX_FPS as u64);

    /// Quanto falta pra caber mais um. Dois podem sair juntos, mas os próximos esperam.
    pub fn wait(&self, now: u64) -> u64 {
        self.paid.saturating_sub(Self::COST).saturating_sub(now)
    }

    pub fn sent(&mut self, now: u64) {
        self.paid = self.paid.max(now) + Self::COST;
    }
}

/// Confere se o compressor obedeceu a uma troca de taxa. Há driver que diz que sim e continua
/// como estava (a Intel, no modo constante, fez isso).
#[derive(Debug, Clone, Copy)]
pub struct RateCheck {
    limit: u64,
    since: u64,
    bits: u64,
}

impl RateCheck {
    /// O primeiro trecho é da mudança, e não conta.
    const SKIP: u64 = 1_000_000;
    const LONG: u64 = 3_000_000;

    pub fn new(bitrate: u32, now: u64) -> Self {
        Self {
            limit: u64::from(bitrate),
            since: now + Self::SKIP,
            bits: 0,
        }
    }

    /// Soma um quadro. Quando já dá pra saber, diz se obedeceu.
    pub fn add(&mut self, bytes: usize, now: u64) -> Option<bool> {
        if now < self.since {
            return None;
        }
        self.bits += bytes as u64 * 8;
        let long = now - self.since;
        (long >= Self::LONG).then(|| self.bits * 1_000_000 / long <= self.limit * 3 / 2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quantos passam em um segundo, com a tela a `hz`.
    fn passed(hz: u64, fps: u32) -> usize {
        let mut pace = Pace::new(fps);
        (0..hz)
            .map(|i| 5_000_000 + i * 1_000_000 / hz)
            .filter(|now| {
                let ok = pace.wait(*now) == 0;
                if ok {
                    pace.sent(*now);
                }
                ok
            })
            .count()
    }

    #[test]
    fn percebe_o_compressor_que_ignora_a_troca() {
        // 30 quadros por segundo, com este tanto de bytes cada, e limite de 1 Mbps.
        let obeyed = |bytes: usize| {
            let mut check = RateCheck::new(1_000_000, 0);
            (0..200).find_map(|i| check.add(bytes, i * 33_333))
        };
        assert_eq!(obeyed(4_000), Some(true));
        assert_eq!(obeyed(12_500), Some(false));
    }

    #[test]
    fn o_teto_vale_mesmo_com_quadros_a_mais() {
        let mut budget = Budget::default();
        let minute = 60_000_000;
        // Alguém tentando mandar a cada milissegundo.
        let sent = (0..minute / 1_000).filter(|i| {
            let now = 5_000_000 + i * 1_000;
            let fits = budget.wait(now) == 0;
            if fits {
                budget.sent(now);
            }
            fits
        });
        let sent = sent.count();
        assert!((3_500..=3_601).contains(&sent), "{sent} em um minuto");
    }

    #[test]
    fn respeita_o_limite_em_qualquer_monitor() {
        for (hz, fps, least, most) in [
            (60, 60, 60, 60),
            (60, 30, 30, 31),
            (144, 60, 57, 61),
            (165, 30, 29, 31),
            (75, 60, 56, 61),
            (60, 10, 10, 11),
        ] {
            let count = passed(hz, fps);
            assert!((least..=most).contains(&count), "{hz} Hz a {fps}: {count}");
        }
    }

    #[test]
    fn depois_de_um_silencio_nao_solta_rajada() {
        let mut pace = Pace::new(30);
        pace.sent(1_000_000);
        assert_eq!(pace.wait(9_000_000), 0);
        pace.sent(9_000_000);
        assert!(pace.wait(9_001_000) > 20_000);
    }

    #[test]
    fn subir_o_limite_vale_ja() {
        let mut pace = Pace::new(1);
        pace.sent(1_000_000);
        pace.set_fps(50);
        assert!(pace.wait(1_000_000) <= 20_000);
    }
}
