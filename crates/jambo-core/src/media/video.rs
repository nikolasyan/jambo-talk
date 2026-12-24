//! As regras do vídeo, sem rede: que quadro vai, qual já não adianta e quando pedir um
//! quadro-chave.
//!
//! Cada quadro depende do anterior, até o próximo quadro-chave. Por isso um **grupo** (o
//! quadro-chave e os que vêm depois dele) vai inteiro num stream só, na ordem. Atrasou demais:
//! o stream é abandonado, nada mais daquele grupo serve, e a imagem volta no próximo
//! quadro-chave.

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use bytes::Bytes;

use super::{
    meter::RateLimit,
    packet::{newer, FrameHead},
    Layer, OutFrame, VideoTrack,
};

/// Quadro que não chegou do outro lado nesse tempo está perdido.
const LATE: Duration = Duration::from_secs(1);

/// O mesmo, com a fila do caminho cheia e nada podendo sair: mandar depois só atrasaria a voz.
const LATE_STUCK: Duration = Duration::from_millis(700);

/// Um quadro-chave é bem maior, e os de trás esperam por ele.
const LATE_AFTER_KEY: Duration = Duration::from_secs(3);

/// Pedidos de quadro-chave são juntados neste intervalo.
pub(super) const KEY_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
pub(super) struct Job {
    pub(super) head: FrameHead,
    pub(super) data: Bytes,
}

/// Uma câmera ou tela minha, a caminho de uma pessoa.
#[derive(Debug)]
pub(super) struct VideoOut {
    track: VideoTrack,
    /// Ligada, com a época.
    epoch: Option<u16>,
    /// A pessoa quer ver.
    wanted: bool,
    /// Qual das duas versões o app decidiu mandar pra ela.
    serve: Option<Layer>,
    /// A versão do grupo em andamento. Sem grupo, espera um quadro-chave.
    current: Option<Layer>,
    /// A pessoa pediu um quadro-chave.
    asked: bool,
    next_seq: u32,
    queue: VecDeque<(Instant, Job)>,
    /// O que já saiu e a pessoa ainda não confirmou.
    flying: VecDeque<(Instant, u32, bool)>,
    last_key: Option<Instant>,
}

impl VideoOut {
    pub(super) fn new(track: VideoTrack) -> Self {
        Self {
            track,
            epoch: None,
            wanted: false,
            serve: Some(Layer::Good),
            current: None,
            asked: false,
            next_seq: 0,
            queue: VecDeque::new(),
            flying: VecDeque::new(),
            last_key: None,
        }
    }

    pub(super) fn wanted(&self) -> bool {
        self.wanted
    }

    pub(super) fn flowing(&self) -> bool {
        self.current.is_some()
    }

    /// A versão que essa pessoa deve receber agora, se alguma.
    fn target(&self) -> Option<Layer> {
        self.serve.filter(|_| self.wanted && self.epoch.is_some())
    }

    /// Há uma versão indo pra ela, ou esperando só um quadro-chave.
    pub(super) fn is_served(&self) -> bool {
        self.target().is_some()
    }

    /// Muda ligada, querida ou versão. Devolve se o que estava indo parou de valer.
    pub(super) fn set(&mut self, epoch: Option<u16>, wanted: bool, serve: Option<Layer>) -> bool {
        let restart = epoch != self.epoch;
        (self.epoch, self.wanted, self.serve) = (epoch, wanted, serve);
        // Só trocar de versão não corta: a antiga segue até chegar o quadro-chave da nova.
        (restart || self.target().is_none()) && self.abandon()
    }

    pub(super) fn state(&self) -> (Option<u16>, bool, Option<Layer>) {
        (self.epoch, self.wanted, self.serve)
    }

    /// Larga o grupo em andamento. Devolve se havia um.
    pub(super) fn abandon(&mut self) -> bool {
        self.queue.clear();
        self.flying.clear();
        self.current.take().is_some()
    }

    /// Põe um quadro na fila dessa pessoa. Devolve se entrou.
    pub(super) fn push(&mut self, layer: Layer, frame: &OutFrame, now: Instant) -> bool {
        let (Some(target), Some(epoch)) = (self.target(), self.epoch) else {
            return false;
        };
        if frame.key && layer == target {
            // O que ainda não saiu do grupo velho ficou inútil.
            self.queue.clear();
            self.current = Some(layer);
            self.asked = false;
            self.last_key = Some(now);
        } else if self.current != Some(layer) {
            return false;
        }
        let head = FrameHead {
            track: self.track,
            layer,
            key: frame.key,
            epoch,
            seq: self.next_seq,
            time_us: frame.time_us,
            len: frame.data.len(),
        };
        self.next_seq = self.next_seq.wrapping_add(1);
        let data = frame.data.clone();
        self.queue.push_back((now, Job { head, data }));
        true
    }

    pub(super) fn pop(&mut self) -> Option<Job> {
        let (at, job) = self.queue.pop_front()?;
        self.flying.push_back((at, job.head.seq, job.head.key));
        Some(job)
    }

    /// A pessoa recebeu tudo até este.
    pub(super) fn confirm(&mut self, seq: u32) {
        while self.flying.front().is_some_and(|(_, s, _)| *s <= seq) {
            self.flying.pop_front();
        }
    }

    /// O mais velho que ainda não chegou passou da hora.
    pub(super) fn is_late(&self, now: Instant, stuck: bool) -> bool {
        let since = |at: Instant| now.saturating_duration_since(at);
        let oldest = self.flying.front().map(|(at, ..)| *at);
        let Some(oldest) = oldest.or(self.queue.front().map(|(at, _)| *at)) else {
            return false;
        };
        let near_key = self.last_key.is_some_and(|at| since(at) < LATE_AFTER_KEY);
        let limit = match (stuck, near_key) {
            (true, _) => LATE_STUCK,
            (_, true) => LATE_AFTER_KEY,
            _ => LATE,
        };
        since(oldest) > limit
    }

    /// A pessoa pediu um quadro-chave. Se já há um a caminho, é esse.
    pub(super) fn ask(&mut self) {
        let coming = self.flying.iter().any(|(_, _, key)| *key)
            || self.queue.iter().any(|(_, job)| job.head.key);
        self.asked |= !coming;
    }

    /// De qual versão falta um quadro-chave pra essa pessoa.
    pub(super) fn needs_key(&self) -> Option<Layer> {
        self.target()
            .filter(|layer| self.asked || self.current != Some(*layer))
    }
}

/// O que fazer com um quadro que está chegando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    Take,
    /// Não serve mais (não quero ver, é de antes): o stream dele pode parar.
    Stop,
    /// Não segue as regras.
    Bad,
}

/// A câmera ou a tela de uma pessoa, chegando aqui.
#[derive(Debug)]
pub(super) struct VideoIn {
    pub(super) want: bool,
    epoch: Option<u16>,
    last: Option<u32>,
    /// Espera um quadro-chave.
    broken: bool,
    asked: Option<Instant>,
    rate: RateLimit,
}

impl VideoIn {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            want: false,
            epoch: None,
            last: None,
            broken: true,
            asked: None,
            // 60 quadros por segundo, com folga pro que se junta no caminho.
            rate: RateLimit::new(75, 120, now),
        }
    }

    /// Confere o cabeçalho antes de receber o resto. `before` é o quadro anterior no mesmo
    /// stream.
    pub(super) fn check(
        &mut self,
        head: &FrameHead,
        before: Option<FrameHead>,
        now: Instant,
    ) -> Verdict {
        let follows = match before {
            None => head.key,
            Some(b) => {
                Some(head.seq) == b.seq.checked_add(1)
                    && (head.epoch, head.track) == (b.epoch, b.track)
            }
        };
        if !follows || !self.rate.allow(now) {
            return Verdict::Bad;
        }
        if !self.want || self.is_old(head) {
            return Verdict::Stop;
        }
        Verdict::Take
    }

    fn is_old(&self, head: &FrameHead) -> bool {
        match self.epoch {
            Some(epoch) if epoch != head.epoch => newer(epoch, head.epoch),
            Some(_) => self.last.is_some_and(|last| head.seq <= last),
            None => false,
        }
    }

    /// Um quadro inteiro chegou. Devolve se ele segue o último bom.
    pub(super) fn arrive(&mut self, head: &FrameHead) -> bool {
        if !self.want || self.is_old(head) {
            return false;
        }
        let follows = self.epoch == Some(head.epoch)
            && self.last.and_then(|last| last.checked_add(1)) == Some(head.seq);
        if !head.key && !follows {
            self.broken = true;
            return false;
        }
        self.epoch = Some(head.epoch);
        self.last = Some(head.seq);
        self.broken &= !head.key;
        !self.broken
    }

    pub(super) fn last(&self) -> Option<u32> {
        self.last
    }

    /// Só volta a mostrar num quadro-chave.
    pub(super) fn wait_key(&mut self) {
        self.broken = true;
    }

    /// Está na hora de pedir um quadro-chave?
    pub(super) fn should_ask(&mut self, now: Instant) -> bool {
        let recent = |at: Instant| now.saturating_duration_since(at) < KEY_EVERY;
        if !self.want || !self.broken || self.asked.is_some_and(recent) {
            return false;
        }
        self.asked = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(key: bool) -> OutFrame {
        OutFrame {
            time_us: 0,
            key,
            data: Bytes::from_static(b"quadro"),
        }
    }

    fn drain(out: &mut VideoOut) -> Vec<(u32, bool, Layer)> {
        std::iter::from_fn(|| out.pop())
            .map(|j| (j.head.seq, j.head.key, j.head.layer))
            .collect()
    }

    const GOOD: Layer = Layer::Good;
    const LIGHT: Layer = Layer::Light;

    #[test]
    fn so_vai_pra_quem_assiste_e_comeca_num_quadro_chave() {
        let now = Instant::now();
        let mut out = VideoOut::new(VideoTrack::Screen);
        assert!(!out.push(GOOD, &frame(true), now), "desligada");
        out.set(Some(1), false, Some(GOOD));
        assert!(!out.push(GOOD, &frame(true), now), "ninguém vendo");
        assert_eq!(out.needs_key(), None);
        out.set(Some(1), true, Some(GOOD));
        assert_eq!(out.needs_key(), Some(GOOD));
        assert!(!out.push(GOOD, &frame(false), now));
        assert!(out.push(GOOD, &frame(true), now));
        assert!(out.push(GOOD, &frame(false), now));
        assert_eq!(out.needs_key(), None);
        assert_eq!(drain(&mut out), [(0, true, GOOD), (1, false, GOOD)]);
        assert!(out.set(Some(1), false, Some(GOOD)), "o que ia parou");
        assert!(!out.push(GOOD, &frame(false), now));
    }

    #[test]
    fn trocar_de_versao_nao_deixa_a_pessoa_sem_imagem() {
        let now = Instant::now();
        let mut out = VideoOut::new(VideoTrack::Screen);
        out.set(Some(1), true, Some(GOOD));
        out.push(GOOD, &frame(true), now);
        assert!(!out.set(Some(1), true, Some(LIGHT)));
        assert_eq!(out.needs_key(), Some(LIGHT));
        // Até o quadro-chave da leve, a boa segue.
        assert!(out.push(GOOD, &frame(false), now));
        assert!(!out.push(LIGHT, &frame(false), now));
        drain(&mut out);
        assert!(out.push(LIGHT, &frame(true), now));
        assert!(!out.push(GOOD, &frame(false), now));
        assert_eq!(drain(&mut out), [(2, true, LIGHT)]);
        assert_eq!(out.needs_key(), None);
    }

    #[test]
    fn quadro_que_nao_chega_a_tempo_abandona_o_grupo() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut out = VideoOut::new(VideoTrack::Camera);
        out.set(Some(1), true, Some(GOOD));
        out.push(GOOD, &frame(true), start);
        drain(&mut out);
        // O quadro-chave tem mais tempo.
        assert!(!out.is_late(at(2_900), false));
        assert!(out.is_late(at(3_100), false));
        assert!(out.is_late(at(800), true));
        out.confirm(0);
        assert!(!out.is_late(at(9_000), false));
        out.push(GOOD, &frame(false), at(5_000));
        assert!(!out.is_late(at(5_900), false));
        assert!(out.is_late(at(6_100), false));
        assert!(out.abandon());
        assert_eq!(out.needs_key(), Some(GOOD));
        assert!(!out.push(GOOD, &frame(false), at(6_100)));
    }

    #[test]
    fn pedido_com_quadro_chave_a_caminho_nao_pede_outro() {
        let now = Instant::now();
        let mut out = VideoOut::new(VideoTrack::Camera);
        out.set(Some(1), true, Some(GOOD));
        out.push(GOOD, &frame(true), now);
        out.ask();
        drain(&mut out);
        out.ask();
        assert_eq!(out.needs_key(), None);
        out.confirm(0);
        out.ask();
        assert_eq!(out.needs_key(), Some(GOOD));
    }

    fn head(epoch: u16, seq: u32, key: bool) -> FrameHead {
        FrameHead {
            track: VideoTrack::Camera,
            layer: GOOD,
            key,
            epoch,
            seq,
            time_us: 0,
            len: 1,
        }
    }

    #[test]
    fn quem_recebe_para_no_ultimo_bom_e_so_volta_num_quadro_chave() {
        let start = Instant::now();
        let mut video = VideoIn::new(start);
        assert_eq!(video.check(&head(1, 0, true), None, start), Verdict::Stop);
        video.want = true;
        assert!(video.should_ask(start));
        assert!(!video.should_ask(start + KEY_EVERY / 2), "juntado");
        assert!(!video.arrive(&head(1, 4, false)));
        assert!(video.arrive(&head(1, 5, true)));
        assert!(video.arrive(&head(1, 6, false)));
        assert!(!video.should_ask(start + KEY_EVERY * 9));
        // Faltou o 7.
        assert!(!video.arrive(&head(1, 8, false)));
        assert!(video.should_ask(start + KEY_EVERY * 9));
        assert!(video.arrive(&head(1, 9, true)));
        // O resto do grupo velho chega depois: não serve.
        assert_eq!(
            video.check(&head(1, 7, false), Some(head(1, 6, false)), start),
            Verdict::Stop
        );
        // Época nova recomeça; a velha não volta.
        assert!(video.arrive(&head(2, 0, true)));
        assert!(!video.arrive(&head(1, 99, true)));
        assert_eq!(video.last(), Some(0));
    }

    #[test]
    fn stream_fora_das_regras_e_recusado() {
        let now = Instant::now();
        let mut video = VideoIn::new(now);
        video.want = true;
        let mut check = |head, before| video.check(&head, before, now);
        assert_eq!(check(head(1, 0, false), None), Verdict::Bad);
        let first = Some(head(1, 0, true));
        assert_eq!(check(head(1, 2, false), first), Verdict::Bad);
        assert_eq!(check(head(2, 1, false), first), Verdict::Bad);
        assert_eq!(
            check(head(1, 0, false), Some(head(1, u32::MAX, true))),
            Verdict::Bad
        );
        assert_eq!(check(head(1, 1, false), first), Verdict::Take);
        let flood = (0..500).filter(|_| check(head(1, 0, true), None) == Verdict::Take);
        assert!(flood.count() < 121);
    }
}
