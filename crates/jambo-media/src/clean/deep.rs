//! O DeepFilterNet: limpa mais que o RNNoise e mexe menos na voz, mas pesa mais no PC.
//!
//! Abrir leva uns 0,3 s, então é numa thread à parte. Se o PC não der conta dele, ele sai de
//! cena, porque a voz picotar é pior que o ruído.

use std::{
    sync::mpsc::{sync_channel, Receiver, SyncSender, TryRecvError},
    time::{Duration, Instant},
};

use df::tract::{DfParams, DfTract, RuntimeParams};
use ndarray::{ArrayView2, ArrayViewMut2};

use crate::{
    alone::Fast,
    pcm::{Block, BLOCK},
};

/// Quantos blocos olhar pra saber se o PC dá conta: 1 s.
const WINDOW: u32 = 100;
/// Quanto cada bloco de 10 ms pode levar, na média. O resto é do eco, da compressão e folga.
const MOST: Duration = Duration::from_millis(6);
/// Mais alto que isto, ele avisa no registro a cada bloco.
const LOUDEST: f32 = 0.999;

/// Mais que isto num bloco só, ele travou.
const STUCK: Duration = Duration::from_millis(150);

/// O modelo mora numa thread só dele, e nunca sai de lá: por dentro ele não é `Send`. Soltar
/// isto acaba com ela.
#[derive(Default)]
pub(super) enum Strong {
    #[default]
    Closed,
    Opening(Line),
    Open(Line, Pace),
    GaveUp,
}

pub(super) struct Line {
    dirty: SyncSender<Block>,
    /// O primeiro só diz que abriu.
    clean: Receiver<Block>,
}

impl Strong {
    /// Limpa o bloco, ou deixa como está e devolve `false` se ainda não abriu ou se desistiu.
    pub fn process(&mut self, block: &mut Block) -> bool {
        let (line, mut pace) = match std::mem::replace(self, Self::GaveUp) {
            Self::Open(line, pace) => (line, pace),
            Self::Closed => {
                *self = open().map_or(Self::GaveUp, Self::Opening);
                return false;
            }
            Self::Opening(line) => {
                match line.clean.try_recv() {
                    Ok(_) => *self = Self::Open(line, Pace::default()),
                    Err(TryRecvError::Empty) => *self = Self::Opening(line),
                    Err(TryRecvError::Disconnected) => {}
                }
                return false;
            }
            Self::GaveUp => return false,
        };
        let started = Instant::now();
        let sent = line.dirty.try_send(*block).is_ok();
        let Some(clean) = sent
            .then(|| line.clean.recv_timeout(pace.stuck).ok())
            .flatten()
        else {
            tracing::error!("o supressor forte parou de responder");
            return false;
        };
        *block = clean;
        if !pace.too_slow(started.elapsed()) {
            *self = Self::Open(line, pace);
        }
        true
    }

    pub fn gave_up(&self) -> bool {
        matches!(self, Self::GaveUp)
    }
}

fn open() -> Option<Line> {
    let (dirty, asked) = sync_channel::<Block>(1);
    let (done, clean) = sync_channel(1);
    let work = move || {
        let mut model = match Model::new() {
            Ok(model) => model,
            Err(err) => return tracing::error!("o supressor forte não abriu: {err}"),
        };
        let _fast = Fast::start();
        let mut block = [0.0; BLOCK];
        while done.send(block).is_ok() {
            let Ok(next) = asked.recv() else {
                return;
            };
            block = next;
            if let Err(err) = model.process(&mut block) {
                return tracing::error!("o supressor forte falhou: {err}");
            }
        }
    };
    let name = "supressor-forte".to_owned();
    match std::thread::Builder::new().name(name).spawn(work) {
        Ok(_) => Some(Line { dirty, clean }),
        Err(err) => {
            tracing::error!("o supressor forte ficou sem thread: {err}");
            None
        }
    }
}

/// Quanto ele está demorando.
pub(super) struct Pace {
    blocks: u32,
    took: Duration,
    /// Quanto cada bloco pode levar, na média...
    most: Duration,
    /// ...e um só.
    stuck: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            blocks: 0,
            took: Duration::ZERO,
            most: MOST,
            stuck: STUCK,
        }
    }
}

impl Pace {
    /// Pros testes do som, que não podem depender da folga do PC.
    #[cfg(test)]
    pub fn patient() -> Self {
        let minute = Duration::from_secs(60);
        Self {
            most: minute,
            stuck: minute,
            ..Self::default()
        }
    }

    fn too_slow(&mut self, took: Duration) -> bool {
        self.blocks += 1;
        self.took += took;
        if self.blocks < WINDOW {
            return false;
        }
        let average = std::mem::take(&mut self.took) / WINDOW;
        self.blocks = 0;
        if average > self.most {
            tracing::warn!("o supressor forte leva {average:?} a cada 10 ms: é demais pra este PC");
        }
        average > self.most
    }
}

struct Model(DfTract);

impl Model {
    fn new() -> Result<Self, String> {
        // De fábrica, com pouco ruído ele pula uma parte da conta. Só que ela guarda o que já
        // ouviu, perde o passo e passa a comer a fala. Assim a conta é sempre inteira.
        let params = RuntimeParams::default().with_thresholds(-100.0, 100.0, 100.0);
        let model = DfTract::new(DfParams::default(), &params).map_err(|err| err.to_string())?;
        if (model.sr, model.hop_size) != (crate::pcm::RATE as usize, BLOCK) {
            return Err(format!("{} Hz em {}", model.sr, model.hop_size));
        }
        Ok(Self(model))
    }

    fn process(&mut self, block: &mut Block) -> Result<(), String> {
        let input = block.map(|s| s.clamp(-LOUDEST, LOUDEST));
        let from = ArrayView2::from_shape((1, BLOCK), &input).map_err(|err| err.to_string())?;
        let to = ArrayViewMut2::from_shape((1, BLOCK), &mut block[..]);
        let to = to.map_err(|err| err.to_string())?;
        self.0.process(from, to).map_err(|err| err.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn so_desiste_se_o_pc_nao_der_conta() {
        let mut pace = Pace::default();
        // Uns engasgos no meio não contam.
        let bump = |n| Duration::from_millis(if n % 50 == 0 { 60 } else { 2 });
        assert!((0..1_000).all(|n| !pace.too_slow(bump(n))));
        let slow = Duration::from_millis(9);
        let gave = (1..=WINDOW).find(|_| pace.too_slow(slow));
        assert_eq!(gave, Some(WINDOW));
    }

    #[test]
    fn abre_por_fora_e_entra_quando_estiver_pronto() {
        let mut strong = Strong::default();
        let mut block = [0.1; BLOCK];
        assert!(!strong.process(&mut block));
        assert_eq!(block, [0.1; BLOCK], "sem ele, o som passa como estava");
        let until = Instant::now() + Duration::from_secs(60);
        while matches!(strong, Strong::Opening(_)) {
            assert!(Instant::now() < until);
            assert!(!strong.process(&mut block));
            std::thread::sleep(Duration::from_millis(5));
        }
        let Strong::Open(_, pace) = &mut strong else {
            panic!("não abriu");
        };
        *pace = Pace::patient();
        assert!(strong.process(&mut block) && !strong.gave_up());
        assert_ne!(block, [0.1; BLOCK]);
    }
}
