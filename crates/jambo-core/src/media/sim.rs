//! Uma internet de mentira entre dois nós deste PC: envio limitado, fila no roteador, atraso,
//! troca de ordem e perda.
//!
//! Um lado só tem IPv4 e o outro só IPv6, os dois na rede interna do PC. Assim o iroh não tem
//! como achar um atalho por fora daqui.

use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    net::{SocketAddr, UdpSocket},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

/// Como é um sentido do caminho.
#[derive(Debug, Clone, Copy)]
pub(super) struct Road {
    pub(super) bps: u64,
    pub(super) delay: Duration,
    /// Até quanto a mais cada pacote pode demorar. Troca a ordem deles.
    pub(super) jitter: Duration,
    /// De 0 a 1.
    pub(super) loss: f64,
    /// Fila do roteador, em bytes. Cheia, o que chega se perde.
    pub(super) queue: u64,
    pub(super) cut: bool,
}

impl Road {
    /// Folgado: 100 Mbps e 5 ms.
    pub(super) const GOOD: Self = Self {
        bps: 100_000_000,
        delay: Duration::from_millis(5),
        jitter: Duration::ZERO,
        loss: 0.0,
        queue: 1_000_000,
        cut: false,
    };
}

type Packet = (Instant, u64, Vec<u8>);

/// Quando o fio fica livre. Dois caminhos com o mesmo dividem a internet.
type Wire = Arc<Mutex<Instant>>;

/// Quanto o roteador ou o firewall deixa a porta aberta depois do último pacote que saiu.
const DOOR_OPEN: Duration = Duration::from_secs(30);

/// Quando um lado mandou algo pela última vez.
type Door = Arc<Mutex<Option<Instant>>>;

/// Um roteador que estranha quem bate antes de ser chamado: por `lasts` depois da última batida, o
/// que a casa manda sai por outra porta, e o roteador do outro lado não reconhece.
#[derive(Debug, Default)]
struct Grudge {
    lasts: Duration,
    knocked: Option<Instant>,
}

impl Grudge {
    fn holds(&self) -> bool {
        self.knocked.is_some_and(|at| at.elapsed() < self.lasts)
    }
}

struct Way {
    road: Mutex<Road>,
    wire: Mutex<Wire>,
    from: UdpSocket,
    to: UdpSocket,
    /// Quem manda por aqui e quem recebe. Aprendidos pelo que chega.
    source: Arc<Mutex<Option<SocketAddr>>>,
    target: Arc<Mutex<Option<SocketAddr>>>,
    /// A porta de quem manda, que se abre ao mandar, e a de quem recebe.
    mine: Door,
    theirs: Door,
    /// O roteador de quem manda e o de quem recebe.
    my_grudge: Arc<Mutex<Grudge>>,
    their_grudge: Arc<Mutex<Grudge>>,
    walls: Arc<AtomicBool>,
    passed: AtomicU64,
    stop: Arc<AtomicBool>,
}

/// O caminho entre dois nós.
pub(super) struct Net {
    there: Arc<Way>,
    back: Arc<Way>,
    /// Endereço em que o lado IPv4 acha o outro.
    pub(super) for_v4: SocketAddr,
    pub(super) for_v6: SocketAddr,
    walls: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
}

impl Net {
    pub(super) fn open(v4: SocketAddr, v6: SocketAddr, there: Road, back: Road) -> Self {
        let four = UdpSocket::bind("127.0.0.1:0").unwrap();
        let six = UdpSocket::bind("[::1]:0").unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let ends = [v4, v6].map(|addr| Arc::new(Mutex::new(Some(addr))));
        let doors = [Door::default(), Door::default()];
        let grudges: [Arc<Mutex<Grudge>>; 2] = Default::default();
        let walls = Arc::new(AtomicBool::new(false));
        let way = |from: &UdpSocket, to: &UdpSocket, a: usize, b: usize, road| {
            Arc::new(Way {
                road: Mutex::new(road),
                wire: Mutex::new(Arc::new(Mutex::new(Instant::now()))),
                from: from.try_clone().unwrap(),
                to: to.try_clone().unwrap(),
                source: ends[a].clone(),
                target: ends[b].clone(),
                mine: doors[a].clone(),
                theirs: doors[b].clone(),
                my_grudge: grudges[a].clone(),
                their_grudge: grudges[b].clone(),
                walls: walls.clone(),
                passed: AtomicU64::new(0),
                stop: stop.clone(),
            })
        };
        let net = Self {
            there: way(&four, &six, 0, 1, there),
            back: way(&six, &four, 1, 0, back),
            for_v4: four.local_addr().unwrap(),
            for_v6: six.local_addr().unwrap(),
            walls: walls.clone(),
            stop: stop.clone(),
        };
        for way in [&net.there, &net.back] {
            let (tx, rx) = channel();
            let (reader, writer) = (way.clone(), way.clone());
            thread::spawn(move || read(&reader, &tx));
            thread::spawn(move || write(&writer, &rx));
        }
        net
    }

    /// O que sai do lado IPv4 passa a dividir o fio com o do outro caminho.
    pub(super) fn share_upload(&self, with: &Self) {
        let wire = with.there.wire.lock().unwrap().clone();
        *self.there.wire.lock().unwrap() = wire;
    }

    /// Como em casa e no 4G: só entra algo por onde já saiu algo.
    pub(super) fn raise_walls(&self) {
        self.walls.store(true, Ordering::Relaxed);
    }

    /// O roteador do lado IPv6 (ou do IPv4) passa a estranhar quem bate sem ser chamado.
    pub(super) fn hold_grudge(&self, on_v6: bool, lasts: Duration) {
        let way = if on_v6 { &self.there } else { &self.back };
        way.their_grudge.lock().unwrap().lasts = lasts;
    }

    pub(super) fn both(&self, change: impl Fn(&mut Road)) {
        change(&mut self.there.road.lock().unwrap());
        change(&mut self.back.road.lock().unwrap());
    }

    /// Corta (ou religa) cada sentido: do lado IPv4 pro IPv6, e a volta.
    pub(super) fn cut_ways(&self, there: bool, back: bool) {
        self.there.road.lock().unwrap().cut = there;
        self.back.road.lock().unwrap().cut = back;
    }

    /// Bytes que passaram no sentido IPv4 → IPv6.
    pub(super) fn passed(&self) -> u64 {
        self.there.passed.load(Ordering::Relaxed)
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn read(way: &Way, out: &Sender<Packet>) {
    way.from
        .set_read_timeout(Some(Duration::from_millis(200)))
        .unwrap();
    let mut buffer = vec![0; 65_536];
    let mut dice = 0x9e37_79b9_7f4a_7c15u64;
    let mut roll = move || {
        dice ^= dice << 13;
        dice ^= dice >> 7;
        dice ^= dice << 17;
        (dice >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut number = 0;
    while !way.stop.load(Ordering::Relaxed) {
        let Ok((size, from)) = way.from.recv_from(&mut buffer) else {
            continue;
        };
        *way.source.lock().unwrap() = Some(from);
        // Sai por outra porta: a de sempre continua fechada.
        if way.my_grudge.lock().unwrap().holds() {
            continue;
        }
        *way.mine.lock().unwrap() = Some(Instant::now());
        let road = *way.road.lock().unwrap();
        let wire = way.wire.lock().unwrap().clone();
        let mut free_at = wire.lock().unwrap();
        let now = Instant::now();
        *free_at = (*free_at).max(now);
        let waiting = (*free_at - now).as_secs_f64() * road.bps as f64 / 8.0;
        if road.cut || roll() < road.loss || waiting as u64 + size as u64 > road.queue {
            continue;
        }
        // IP e UDP também ocupam o fio.
        *free_at += Duration::from_secs_f64((size + 28) as f64 * 8.0 / road.bps as f64);
        number += 1;
        let at = *free_at + road.delay + road.jitter.mul_f64(roll());
        if out.send((at, number, buffer[..size].to_vec())).is_err() {
            return;
        }
    }
}

fn write(way: &Way, inbox: &Receiver<Packet>) {
    let mut line = BinaryHeap::new();
    loop {
        let wait = line.peek().map_or(
            Duration::from_secs(1),
            |Reverse((at, ..)): &Reverse<Packet>| at.saturating_duration_since(Instant::now()),
        );
        // Esperas curtas dormem de verdade: o canal só acorda a cada 15 ms.
        if wait > Duration::from_millis(1) && !line.is_empty() {
            thread::sleep(Duration::from_millis(1));
            line.extend(inbox.try_iter().map(Reverse));
        } else if line.is_empty() {
            match inbox.recv_timeout(wait) {
                Ok(packet) => line.push(Reverse(packet)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            line.extend(inbox.try_iter().map(Reverse));
        }
        while let Some(Reverse((at, ..))) = line.peek() {
            if *at > Instant::now() {
                break;
            }
            let Some(Reverse((_, _, bytes))) = line.pop() else {
                break;
            };
            let open = way.theirs.lock().unwrap();
            let shut = open.is_none_or(|at| at.elapsed() > DOOR_OPEN);
            drop(open);
            if shut && way.walls.load(Ordering::Relaxed) {
                way.their_grudge.lock().unwrap().knocked = Some(Instant::now());
                continue;
            }
            let target = *way.target.lock().unwrap();
            if let Some(target) = target {
                way.passed.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                let _ = way.to.send_to(&bytes, target);
            }
        }
    }
}
