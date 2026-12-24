//! Um intermediário de mentira, só dentro deste PC. O de verdade, do iroh, pede bibliotecas que
//! o projeto não usa. Este fala o mínimo do mesmo protocolo (`iroh-relay-v2`) e não confere a
//! assinatura de ninguém: não serve pra nada fora dos testes.

use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const CHALLENGE: u8 = 0;
const CONFIRMS: u8 = 2;
const TO_RELAY: u8 = 4;
const TO_RELAY_BATCH: u8 = 5;
const PING: u8 = 9;
const PONG: u8 = 10;

/// Quanto o intermediário deixa passar de cada pessoa. Passando disso ele para de ler, e a
/// conexão inteira espera: é assim que o gratuito do iroh se comporta.
#[derive(Debug, Clone, Copy)]
pub(super) struct Limits {
    pub(super) bps: u64,
    pub(super) delay: Duration,
}

type Id = [u8; 32];
type Mail = (Instant, Vec<u8>);

struct State {
    limits: Limits,
    bps: AtomicU64,
    people: Mutex<HashMap<Id, Sender<Mail>>>,
    sockets: Mutex<Vec<TcpStream>>,
    passed: AtomicU64,
    stop: AtomicBool,
    held: AtomicBool,
}

pub(super) struct Relay {
    addr: SocketAddr,
    state: Arc<State>,
}

impl Relay {
    pub(super) fn open(limits: Limits) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(State {
            limits,
            bps: AtomicU64::new(limits.bps),
            people: Mutex::default(),
            sockets: Mutex::default(),
            passed: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            held: AtomicBool::new(false),
        });
        let door = state.clone();
        thread::spawn(move || {
            for socket in listener.incoming().flatten() {
                if door.stop.load(Ordering::Relaxed) {
                    return;
                }
                if door.held.load(Ordering::Relaxed) {
                    continue;
                }
                let _ = socket.set_nodelay(true);
                door.sockets.lock().unwrap().extend(socket.try_clone());
                let state = door.clone();
                thread::spawn(move || {
                    let _ = serve(&state, &socket);
                    let _ = socket.shutdown(Shutdown::Both);
                });
            }
        });
        Self { addr, state }
    }

    pub(super) fn url(&self) -> iroh::RelayUrl {
        format!("http://{}", self.addr).parse().unwrap()
    }

    /// Recusa quem chega e corta quem está, até soltar.
    pub(super) fn hold(&self, held: bool) {
        self.state.held.store(held, Ordering::Relaxed);
        if held {
            for socket in self.state.sockets.lock().unwrap().drain(..) {
                let _ = socket.shutdown(Shutdown::Both);
            }
        }
    }

    /// Muda o limite no meio da conversa.
    pub(super) fn set_bps(&self, bps: u64) {
        self.state.bps.store(bps, Ordering::Relaxed);
    }

    /// Bytes que passaram de uma pessoa pra outra.
    pub(super) fn passed(&self) -> u64 {
        self.state.passed.load(Ordering::Relaxed)
    }
}

impl Drop for Relay {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::Relaxed);
        for socket in self.state.sockets.lock().unwrap().iter() {
            let _ = socket.shutdown(Shutdown::Both);
        }
        // Acorda quem espera a próxima ligação.
        let _ = TcpStream::connect(self.addr);
    }
}

fn serve(state: &Arc<State>, mut socket: &TcpStream) -> io::Result<()> {
    let mut head = Vec::new();
    let mut byte = [0];
    while !head.ends_with(b"\r\n\r\n") && head.len() < 16_384 {
        socket.read_exact(&mut byte)?;
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let key = head.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("sec-websocket-key")
            .then(|| value.trim().to_owned())
    });
    let Some(key) = key else {
        // As medidas que o iroh faz por HTTP.
        return socket
            .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
    };
    let mut hash = sha1_smol::Sha1::from(key);
    hash.update(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    let accept = data_encoding::BASE64.encode(&hash.digest().bytes());
    write!(
        socket,
        "HTTP/1.1 101 Switching Protocols\r\nupgrade: websocket\r\nconnection: Upgrade\r\n\
         sec-websocket-accept: {accept}\r\nsec-websocket-protocol: iroh-relay-v2\r\n\r\n"
    )?;

    send(socket, &[&[CHALLENGE][..], &[7; 16]].concat())?;
    let auth = receive(socket)?;
    // Chave, tamanho da assinatura (1 byte) e assinatura.
    let end = auth
        .len()
        .checked_sub(65)
        .ok_or(io::ErrorKind::InvalidData)?;
    let me: Id = auth
        .get(end.saturating_sub(32)..end)
        .and_then(|id| id.try_into().ok())
        .ok_or(io::ErrorKind::InvalidData)?;
    send(socket, &[CONFIRMS])?;

    let (tx, rx) = channel();
    let writer = socket.try_clone()?;
    thread::spawn(move || deliver(&writer, &rx));
    state.people.lock().unwrap().insert(me, tx.clone());

    let mut free_at = Instant::now();
    loop {
        let mut frame = receive(socket)?;
        let now = Instant::now();
        match frame.first().copied() {
            Some(PING) => {
                frame[0] = PONG;
                let _ = tx.send((now, frame));
            }
            Some(kind @ (TO_RELAY | TO_RELAY_BATCH)) if frame.len() > 33 => {
                free_at = free_at.max(now)
                    + Duration::from_secs_f64(
                        frame.len() as f64 * 8.0 / state.bps.load(Ordering::Relaxed) as f64,
                    );
                let target: Id = frame[1..33].try_into().unwrap();
                // Na volta o tipo é o par seguinte, e o id vira o de quem mandou.
                frame[0] = kind + 2;
                frame[1..33].copy_from_slice(&me);
                let size = frame.len() as u64;
                if let Some(to) = state.people.lock().unwrap().get(&target) {
                    state.passed.fetch_add(size, Ordering::Relaxed);
                    let _ = to.send((free_at + state.limits.delay, frame));
                }
                // Uma folga de 20 ms, e depois segura a leitura.
                let ahead = free_at.saturating_duration_since(Instant::now());
                if ahead > Duration::from_millis(20) {
                    thread::sleep(ahead - Duration::from_millis(20));
                }
            }
            _ => {}
        }
    }
}

fn deliver(socket: &TcpStream, inbox: &Receiver<Mail>) {
    while let Ok((at, frame)) = inbox.recv() {
        // Dormir zero cede a vez no Windows: com o PC ocupado, cada pacote atrasado atrasava
        // mais os de trás.
        let wait = at.saturating_duration_since(Instant::now());
        if !wait.is_zero() {
            thread::sleep(wait);
        }
        if send(socket, &frame).is_err() {
            return;
        }
    }
}

/// Um quadro binário de WebSocket.
fn send(mut socket: &TcpStream, data: &[u8]) -> io::Result<()> {
    let mut out = vec![0x82];
    match data.len() {
        n @ 0..=125 => out.push(n as u8),
        n @ 126..=65_535 => {
            out.push(126);
            out.extend((n as u16).to_be_bytes());
        }
        n => {
            out.push(127);
            out.extend((n as u64).to_be_bytes());
        }
    }
    out.extend(data);
    socket.write_all(&out)
}

/// O próximo quadro binário, já sem a máscara.
fn receive(mut socket: &TcpStream) -> io::Result<Vec<u8>> {
    loop {
        let mut start = [0; 2];
        socket.read_exact(&mut start)?;
        let size = match start[1] & 0x7f {
            126 => {
                let mut size = [0; 2];
                socket.read_exact(&mut size)?;
                usize::from(u16::from_be_bytes(size))
            }
            127 => {
                let mut size = [0; 8];
                socket.read_exact(&mut size)?;
                u64::from_be_bytes(size) as usize
            }
            small => usize::from(small),
        };
        if size > 1 << 20 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let mut mask = [0; 4];
        if start[1] & 0x80 != 0 {
            socket.read_exact(&mut mask)?;
        }
        let mut data = vec![0; size];
        socket.read_exact(&mut data)?;
        for (i, byte) in data.iter_mut().enumerate() {
            *byte ^= mask[i % 4];
        }
        match start[0] & 0x0f {
            2 => return Ok(data),
            8 => return Err(io::ErrorKind::UnexpectedEof.into()),
            _ => {}
        }
    }
}
