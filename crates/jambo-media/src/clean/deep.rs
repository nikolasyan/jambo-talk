//! O DeepFilterNet: limpa mais que o RNNoise e mexe menos na voz, mas pesa mais no PC.
//!
//! Abrir leva uns 0,3 s, então é numa thread à parte. Se o PC não der conta dele, ele sai de
//! cena, porque a voz picotar é pior que o ruído. Uma travada solta não conta: ele descansa e volta.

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
/// Depois de travar, quantos blocos esperar pra abrir de novo: 10 s.
const REST: u32 = 1_000;
/// Travando esta quantidade de vezes, é este PC que não dá conta...
const FALLS: u32 = 3;
/// ...a não ser que ele tenha trabalhado bem por tantos blocos seguidos: 5 min.
const FORGIVEN: u32 = 30_000;

#[derive(Default)]
pub(super) struct Strong {
    pub state: State,
    /// Quantas vezes travou há pouco.
    falls: u32,
    /// Blocos limpos desde a última travada.
    good: u32,
}

/// O modelo mora numa thread só dele, e nunca sai de lá: por dentro ele não é `Send`. Soltar
/// isto acaba com ela.
#[derive(Default)]
pub(super) enum State {
    #[default]
    Closed,
    Opening(Line),
    Open(Line, Pace),
    /// Travou, e abre de novo depois de tantos blocos.
    Resting(u32),
    GaveUp,
}

pub(super) struct Line {
    dirty: SyncSender<Block>,
    /// O primeiro só diz que abriu.
    clean: Receiver<Block>,
}

impl Strong {
    /// Limpa o bloco, ou deixa como está e devolve `false` se não está aberto agora.
    pub fn process(&mut self, block: &mut Block) -> bool {
        let (line, mut pace) = match std::mem::replace(&mut self.state, State::GaveUp) {
            State::Open(line, pace) => (line, pace),
            State::Closed | State::Resting(0) => {
                self.state = open().map_or(State::GaveUp, State::Opening);
                return false;
            }
            State::Resting(left) => {
                self.state = State::Resting(left - 1);
                return false;
            }
            State::Opening(line) => {
                match line.clean.try_recv() {
                    Ok(_) => self.state = State::Open(line, Pace::default()),
                    Err(TryRecvError::Empty) => self.state = State::Opening(line),
                    Err(TryRecvError::Disconnected) => {}
                }
                return false;
            }
            State::GaveUp => return false,
        };
        let started = Instant::now();
        let sent = line.dirty.try_send(*block).is_ok();
        let Some(clean) = sent
            .then(|| line.clean.recv_timeout(pace.stuck).ok())
            .flatten()
        else {
            self.state = self.fall();
            return false;
        };
        *block = clean;
        self.good = self.good.saturating_add(1);
        if !pace.too_slow(started.elapsed()) {
            self.state = State::Open(line, pace);
        }
        true
    }

    /// Travou: descansa ou, se isso se repete, desiste.
    fn fall(&mut self) -> State {
        if std::mem::take(&mut self.good) >= FORGIVEN {
            self.falls = 0;
        }
        self.falls += 1;
        if self.falls >= FALLS {
            tracing::error!("o supressor forte travou {FALLS} vezes: é demais pra este PC");
            return State::GaveUp;
        }
        tracing::warn!("o supressor forte parou de responder, e volta daqui a pouco");
        State::Resting(REST)
    }

    pub fn gave_up(&self) -> bool {
        matches!(self.state, State::GaveUp)
    }

    /// Pros testes do som, que não podem depender da folga do PC.
    #[cfg(test)]
    pub fn be_patient(&mut self) {
        if let State::Open(_, pace) = &mut self.state {
            *pace = Pace::patient();
        }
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
        wait_open(&mut strong);
        assert!(strong.process(&mut block) && !strong.gave_up());
        assert_ne!(block, [0.1; BLOCK]);
    }

    fn wait_open(strong: &mut Strong) {
        let until = Instant::now() + Duration::from_secs(60);
        while matches!(strong.state, State::Opening(_)) {
            assert!(Instant::now() < until);
            assert!(!strong.process(&mut [0.1; BLOCK]));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(matches!(strong.state, State::Open(..)), "não abriu");
        strong.be_patient();
    }

    /// Um que aceita o bloco e nunca devolve. As pontas soltas aqui precisam ficar vivas.
    fn stuck() -> (State, (Receiver<Block>, SyncSender<Block>)) {
        let (dirty, asked) = sync_channel(1);
        let (done, clean) = sync_channel(1);
        let pace = Pace {
            stuck: Duration::from_millis(1),
            ..Pace::default()
        };
        (State::Open(Line { dirty, clean }, pace), (asked, done))
    }

    fn get_stuck(strong: &mut Strong) {
        let (state, _ends) = stuck();
        strong.state = state;
        let mut block = [0.1; BLOCK];
        assert!(!strong.process(&mut block));
        assert_eq!(block, [0.1; BLOCK], "a voz segue, pro supressor normal");
    }

    #[test]
    fn uma_travada_solta_nao_tira_ele_de_cena() {
        let mut strong = Strong::default();
        get_stuck(&mut strong);
        for _ in 0..REST {
            assert!(!strong.process(&mut [0.1; BLOCK]));
            assert!(!strong.gave_up());
        }
        assert!(matches!(strong.state, State::Resting(0)));
        assert!(!strong.process(&mut [0.1; BLOCK]));
        wait_open(&mut strong);
        let mut block = [0.1; BLOCK];
        assert!(strong.process(&mut block), "voltou sozinho");
        assert_ne!(block, [0.1; BLOCK]);
    }

    #[test]
    fn travando_sempre_ele_desiste_mas_travadas_de_longe_em_longe_nao_somam() {
        let mut strong = Strong::default();
        for n in 1..=FALLS {
            get_stuck(&mut strong);
            assert_eq!(strong.gave_up(), n == FALLS, "travada {n}");
        }
        assert!(!strong.process(&mut [0.1; BLOCK]) && strong.gave_up());

        let mut strong = Strong::default();
        for _ in 0..FALLS * 3 {
            strong.good = FORGIVEN;
            get_stuck(&mut strong);
            assert!(!strong.gave_up());
        }
    }
}
