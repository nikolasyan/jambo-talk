//! Quem recebe: os bytes de uma pessoa entrando, e a imagem dela saindo.

use std::{
    collections::VecDeque,
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use crate::{
    alone::Alone,
    clock::now_us,
    decode::Decoder,
    encode::Engine,
    error::{Reject, Result, VideoError},
    frame::{Delivery, Download, Frame},
    gate::{Gate, Order, Packet, Verdict},
    gpu::Graphics,
    h264::MAX_BYTES,
};

/// O que sai da thread de quem descomprime.
#[derive(Debug)]
pub enum Seen {
    /// Uma imagem nova, em NV12, no lugar pedido. A hora é a da captura, no relógio de quem mandou.
    Frame(Frame),
    /// Parou no último quadro bom: peça um quadro-chave a quem manda. Repete no máximo uma
    /// vez por segundo, até ele chegar.
    NeedKeyframe,
    /// Chegou algo que passa do limite ou não é vídeo. Quem insiste perde a conexão.
    Rejected(Reject),
    /// Quem está descomprimindo: a placa ou o processador.
    Engine { on_card: bool },
    /// Deu um problema, e já está tentando de novo.
    Trouble(VideoError),
}

/// Quadros esperando a vez. Mais que isto, este PC não está dando conta: pula pro próximo
/// quadro-chave em vez de ir ficando pra trás.
const MOST_WAITING: usize = 45;

/// E quantos bytes eles podem ocupar.
const MOST_BYTES: usize = 16 << 20;

/// Quantas vezes a placa pode se perder, sem dar certo no meio, antes de passar pro processador.
const MOST_LOSSES: u32 = 3;

/// Funcionando há este tempo, a placa perdida é um caso novo, e não o mesmo de antes.
const STEADY: Duration = Duration::from_secs(5);

/// Um vídeo sendo recebido. Soltar para: nenhum aviso começa depois. Pode soltar de dentro de um
/// aviso, e soltar nunca prende por mais de 1,5 s.
pub struct Watch {
    shared: Arc<Shared>,
    thread: Alone,
}

#[derive(Default)]
struct Shared {
    inbox: Mutex<Inbox>,
    arrived: Condvar,
}

#[derive(Default)]
struct Inbox {
    packets: VecDeque<Packet>,
    bytes: usize,
    rejected: Option<Reject>,
    /// Passou do tanto: o que estava na fila foi jogado fora.
    skipped: bool,
    /// Quantas vezes a trilha mudou.
    track: u64,
    stop: bool,
}

/// O que fazer nesta volta.
struct Work {
    packet: Option<Packet>,
    rejected: Option<Reject>,
    skipped: bool,
    track: u64,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Inbox> {
        self.inbox.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ainda é pra mostrar os quadros desta trilha?
    fn wants(&self, track: u64) -> bool {
        let inbox = self.lock();
        !inbox.stop && inbox.track == track
    }
}

impl Watch {
    /// Começa a esperar os quadros de uma trilha. Já começa pedindo um quadro-chave.
    /// `on_event` roda na thread da descompressão: não pode demorar.
    pub fn start(
        graphics: Arc<Graphics>,
        engine: Engine,
        delivery: Delivery,
        on_event: impl FnMut(Seen) + Send + 'static,
    ) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        let thread = Alone::start("video-chegada", "começar a receber vídeo", move || {
            let mut worker = Worker {
                graphics,
                engine,
                delivery,
                download: Download::default(),
                shared: theirs,
                track: 0,
                order: Order::default(),
                gate: Gate::default(),
                decoder: None,
                on_card: None,
                failures: 0,
                losses: 0,
                good_since: None,
                on_event: Box::new(on_event),
            };
            worker.run();
        })?;
        Ok(Self { shared, thread })
    }

    /// Chame sempre que mudar **qual** vídeo entra aqui: trocou de versão (boa ou leve), ou a
    /// conexão voltou e o `epoch` do `jambo-core` é outro. Os números recomeçam, o que estava na
    /// fila é jogado fora, e a imagem fica no último quadro até o primeiro quadro-chave da nova.
    ///
    /// Sem chamar, a troca também é percebida, mas só depois de alguns quadros descartados.
    pub fn restart(&self) {
        let mut inbox = self.shared.lock();
        inbox.packets.clear();
        inbox.bytes = 0;
        inbox.track += 1;
        drop(inbox);
        self.shared.arrived.notify_one();
    }

    /// Entrega um quadro que chegou da rede, em qualquer ordem. Não espera nada.
    pub fn push(&self, packet: Packet) {
        let mut inbox = self.shared.lock();
        if packet.data.len() > MAX_BYTES {
            inbox.rejected = Some(Reject::TooManyBytes);
        } else {
            let full =
                inbox.packets.len() >= MOST_WAITING || inbox.bytes + packet.data.len() > MOST_BYTES;
            if full {
                inbox.packets.clear();
                inbox.bytes = 0;
                inbox.skipped = true;
            }
            inbox.bytes += packet.data.len();
            inbox.packets.push_back(packet);
        }
        drop(inbox);
        self.shared.arrived.notify_one();
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.arrived.notify_one();
        self.thread.finish();
    }
}

struct Worker {
    graphics: Arc<Graphics>,
    engine: Engine,
    delivery: Delivery,
    download: Download,
    shared: Arc<Shared>,
    track: u64,
    order: Order,
    gate: Gate,
    decoder: Option<Decoder>,
    on_card: Option<bool>,
    failures: u32,
    losses: u32,
    /// Desde quando a imagem sai sem a placa se perder.
    good_since: Option<Instant>,
    on_event: Box<dyn FnMut(Seen) + Send>,
}

impl Worker {
    fn run(&mut self) {
        while let Some(work) = self.receive() {
            if work.track != self.track {
                self.track = work.track;
                self.order = Order::default();
                self.gate.restart();
            }
            if let Some(why) = work.rejected {
                self.gate.stop();
                self.tell(Seen::Rejected(why));
            }
            if work.skipped {
                tracing::warn!("este PC não está dando conta de um vídeo; pulando");
                self.gate.stop();
                self.order.clear();
            }
            if let Some(packet) = work.packet {
                if self.order.push(packet) {
                    tracing::info!("a contagem dos quadros recomeçou");
                    self.gate.recount();
                }
            }
            // Mesmo sem ninguém novo, pode ter vencido a espera por um atrasado.
            self.advance();
            if self.gate.should_ask(now_us()) {
                self.tell(Seen::NeedKeyframe);
            }
        }
    }

    /// Avisa, se ainda é pra avisar.
    fn tell(&mut self, event: Seen) {
        if self.shared.wants(self.track) {
            (self.on_event)(event);
        }
    }

    /// Espera chegar algo, ou a hora de fazer algo sozinho. Pega um quadro de cada vez: o
    /// resto continua na fila, de onde `restart` pode tirar. `None`: é pra parar.
    fn receive(&self) -> Option<Work> {
        let now = now_us();
        let mut patience = Duration::from_millis(250);
        let waits = [self.order.patience(now), self.gate.ask_in(now)];
        for left in waits.into_iter().flatten() {
            patience = patience.min(Duration::from_micros(left.saturating_add(1_000)));
        }
        let quiet = |inbox: &mut Inbox| {
            let orders = inbox.stop || inbox.track != self.track || inbox.rejected.is_some();
            inbox.packets.is_empty() && !orders
        };
        let (mut inbox, _) = self
            .shared
            .arrived
            .wait_timeout_while(self.shared.lock(), patience, quiet)
            .unwrap_or_else(PoisonError::into_inner);
        if inbox.stop {
            return None;
        }
        let packet = inbox.packets.pop_front();
        inbox.bytes -= packet.as_ref().map_or(0, |packet| packet.data.len());
        Some(Work {
            packet,
            rejected: inbox.rejected.take(),
            skipped: std::mem::take(&mut inbox.skipped),
            track: inbox.track,
        })
    }

    fn advance(&mut self) {
        while let Some(packet) = self.order.pop(now_us()) {
            if !self.shared.wants(self.track) {
                return;
            }
            match self.gate.check(&packet, now_us()) {
                Verdict::Skip => {}
                Verdict::Reject(why) => self.tell(Seen::Rejected(why)),
                Verdict::Decode(contents) => {
                    if let Err(e) = self.decode(&packet, contents.size) {
                        self.failed(e);
                    }
                }
            }
        }
    }

    fn decode(&mut self, packet: &Packet, size: Option<crate::Size>) -> Result<()> {
        // O tamanho mudou: é outro vídeo.
        if size.is_some_and(|size| self.decoder.as_ref().is_none_or(|d| d.size() != size)) {
            self.decoder = None;
        }
        let decoder = match (&mut self.decoder, size) {
            (Some(decoder), _) => decoder,
            (slot, Some(size)) => {
                let gpu = match self.engine {
                    Engine::Auto => Some(self.graphics.current()?),
                    Engine::Processor => None,
                };
                slot.insert(Decoder::open(gpu.as_ref(), size, self.engine)?)
            }
            // A porta só deixa passar o primeiro com o tamanho junto.
            (None, None) => return Err(VideoError::Rejected(Reject::Malformed)),
        };
        let frames = decoder.decode(&packet.data, packet.time_us)?;
        if !frames.is_empty() {
            self.failures = 0;
            let since = *self.good_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= STEADY {
                self.losses = 0;
            }
            let on_card = decoder.on_card();
            if self.on_card.replace(on_card) != Some(on_card) {
                self.tell(Seen::Engine { on_card });
            }
        }
        for frame in frames {
            let frame = self.delivery.apply(frame, &mut self.download)?;
            self.tell(Seen::Frame(frame));
        }
        Ok(())
    }

    /// Joga fora o descompressor e espera um quadro-chave pra recomeçar.
    fn failed(&mut self, e: VideoError) {
        tracing::warn!("a descompressão falhou: {e}");
        self.decoder = None;
        self.gate.stop();
        if let VideoError::Rejected(why) = e {
            self.tell(Seen::Rejected(why));
            return;
        }
        if e == VideoError::GpuLost {
            self.losses += 1;
            self.good_since = None;
        } else {
            self.failures += 1;
        }
        if self.failures >= 2 || self.losses >= MOST_LOSSES {
            self.engine = Engine::Processor;
        }
        self.tell(Seen::Trouble(e));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    /// Um PC que não dá conta, com quadros no maior tamanho aceito.
    #[test]
    fn a_fila_tem_teto_em_bytes() {
        let (tell, stuck) = mpsc::channel();
        let (release, wait) = mpsc::channel::<()>();
        // O primeiro aviso prende a thread, e nada mais sai da fila.
        let on_event = move |_| {
            let _ = tell.send(());
            let _ = wait.recv();
        };
        let graphics = Arc::new(Graphics::new());
        let watch = Watch::start(graphics, Engine::Processor, Delivery::Memory, on_event).unwrap();
        stuck.recv().unwrap();
        for sequence in 1..=20 {
            watch.push(Packet {
                data: vec![0; MAX_BYTES],
                keyframe: false,
                time_us: sequence,
                sequence,
            });
            let inbox = watch.shared.lock();
            let held: usize = inbox.packets.iter().map(|p| p.data.len()).sum();
            assert_eq!(held, inbox.bytes);
            assert!(held <= MOST_BYTES, "{held}");
            // Estourou: quem mostra a imagem vai pedir um quadro-chave.
            assert_eq!(inbox.skipped, sequence > 8);
        }
        drop(release);
    }
}
