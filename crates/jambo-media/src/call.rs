//! Tudo ligado, do jeito que o programa final usa.
//!
//! | Thread | Trabalho |
//! | --- | --- |
//! | do microfone | só guarda o que chegou |
//! | da referência | idem, com o que sai na caixa inteira |
//! | `voz` | tratamento, compressão e o `send` de quem chamou |
//! | da saída | fila de cada pessoa, soma e limitador |
//! | `aparelhos-*` | abre, fecha e troca os aparelhos |

use std::{
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex, PoisonError, TryLockError,
    },
    thread::JoinHandle,
    time::Duration,
};

use crate::{
    alone::{join, Fast},
    clock::Clock,
    codec::{Codec, CodecError, Kind, Packer, Packet},
    device::{Choice, Device, DeviceError, DeviceId, Devices, Direction, Fill, Stream},
    keeper::Keeper,
    level::SILENCE_DB,
    mic::{Chain, Hush, MicControl, Steps},
    mixer::{mixer, Clip, Mixer, MixerControl, Source, SourceError},
    pcm::{micros, BLOCK},
    ring::{ring, Reader},
    screen::{ScreenError, ScreenPipe, ScreenSound, Shared, Voices},
    watch::Leak,
};

/// O que a pessoa precisa saber. Cada um vira um aviso no `jambo-app` (ADR 0016).
///
/// `ask` é o número do último pedido que já tinha sido atendido: um aviso com número velho
/// não responde ao pedido de agora.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Um aparelho abriu.
    Opened {
        direction: Direction,
        ask: u32,
        device: Device,
        why: Why,
    },
    /// A troca não deu certo, e o de antes continua. `why` diz se era um pedido da pessoa
    /// ([`Why::Asked`]) ou uma troca sozinha.
    Refused {
        direction: Direction,
        ask: u32,
        why: Why,
        error: DeviceError,
    },
    /// Parou sozinho. O microfone fica calado até um [`MicControl::resume`].
    Lost {
        direction: Direction,
        ask: u32,
        device: Device,
        error: DeviceError,
    },
    /// Não há nenhum aberto. Continua tentando sozinho; o microfone, quando abrir, também
    /// espera o [`MicControl::resume`].
    Missing {
        direction: Direction,
        ask: u32,
        error: DeviceError,
    },
    /// Não dá pra saber se os aparelhos mudaram.
    Blind {
        direction: Direction,
        error: DeviceError,
    },
    /// O eco só vai tirar o som do próprio app, e não o dos outros programas.
    PartialEcho(DeviceError),
    /// Voltou a tirar tudo, ou não precisa mais.
    FullEcho,
    /// A voz não está saindo. Avisa uma vez a cada vez que começa.
    EncodeFailed(CodecError),
    /// A voz voltou a sair.
    EncodeBack,
    /// O PC não deu conta da redução de ruído forte, e a voz vai com a normal.
    NoiseGaveUp,
    /// A forte voltou, ou não é mais a pedida.
    NoiseBack,
    /// Um som de [`Sound::play`] acabou. Com `whole` em `false`, foi cortado: não há saída.
    Played { number: u32, whole: bool },
    // Nos da tela, `share` é o número dado em [`Sound::share`].
    /// A voz da galera estava no som da tela: ele foi cortado.
    ScreenLeak { share: u32, leak: Leak },
    /// O som da tela parou, e a captura não voltou.
    ScreenLost { share: u32 },
    /// O som da tela não está saindo.
    ScreenEncodeFailed { share: u32, error: CodecError },
    /// O som da tela voltou a sair.
    ScreenEncodeBack { share: u32 },
    /// O som da tela sai tão baixo que quase não se ouve, mesmo subindo; ou deixou de sair assim.
    ScreenFaint { share: u32, faint: bool },
    /// As alturas médias do som da tela nos últimos 10 s, em dB: o que o Windows deu e o que
    /// saiu, já com o ganho.
    ScreenLevels { share: u32, got: f32, sent: f32 },
}

/// Por que esse aparelho abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// É o que foi pedido.
    Asked,
    /// O escolhido não abriu; este é o padrão do Windows.
    Fallback,
    /// O escolhido reapareceu.
    Back,
    /// O padrão do Windows mudou.
    DefaultMoved,
    /// Voltou depois de uma queda.
    Recovered,
}

/// O que muda entre o programa de verdade e os testes.
pub struct Parts {
    pub devices: Arc<dyn Devices>,
    pub codec: Arc<dyn Codec>,
    pub clock: Arc<dyn Clock>,
    pub steps: Steps,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StartError {
    #[error(transparent)]
    Codec(#[from] CodecError),
    #[error("o Windows não criou uma thread: {0}")]
    Thread(String),
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AddError {
    #[error(transparent)]
    Codec(#[from] CodecError),
    #[error(transparent)]
    Source(#[from] SourceError),
}

pub(crate) type Events = Arc<dyn Fn(Event) + Send + Sync>;

/// Som que a thread do aparelho pode adiantar, em amostras: 170 ms. Mais que isto, a
/// `voz` travou, e guardar só atrasaria tudo.
const PENDING: usize = 8_192;

/// Voltas da `voz` sem som até o medidor zerar: uns 0,2 s.
const IDLE: u32 = 10;

/// De quanto em quanto conferir os aparelhos.
const TICK: Duration = Duration::from_millis(100);

/// O som de uma chamada. Soltar fecha tudo, e pode levar uns segundos se um aparelho ainda
/// estiver abrindo: melhor não ser na thread das telas.
pub struct Sound {
    devices: Arc<dyn Devices>,
    codec: Arc<dyn Codec>,
    clock: Arc<dyn Clock>,
    events: Events,
    mic: Arc<MicControl>,
    mixer: Arc<MixerControl>,
    /// As vozes que saem, pro vigia.
    voices: Voices,
    deaf: Deaf,
    /// Some primeiro: os aparelhos fecham antes do resto.
    input: Hand,
    output: Hand,
    stop: Arc<AtomicBool>,
    voice: Option<JoinHandle<()>>,
}

impl Sound {
    /// Liga as threads, ainda sem abrir aparelho nenhum: isso é com `set_input` e
    /// `set_output`.
    ///
    /// Soltar o [`Sound`] de dentro de `send` ou de `events` é permitido.
    ///
    /// `send` recebe cada pacote de voz pronto pra rede, na thread `voz`; demorar ali
    /// atrasa a voz. `events` pode vir de várias threads.
    pub fn start(
        parts: Parts,
        send: impl FnMut(Packet) + Send + 'static,
        events: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self, StartError> {
        let Parts {
            devices,
            codec,
            clock,
            steps,
        } = parts;
        let events: Events = Arc::new(events);
        let mic = Arc::new(MicControl::default());
        let (mixer, control, taps) = mixer(clock.clone());
        let control = Arc::new(control);
        let packer = Packer::new(codec.encoder(Kind::Voice)?, Kind::Voice);

        let (inbox, messages) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let mut side = VoiceSide {
            messages,
            mic: None,
            speaker: None,
            own: taps.echo,
            chain: Chain::new(steps),
            control: mic.clone(),
            packer,
            failing: false,
            noisy: false,
            idle: 0,
            heard_to: 0,
            clock: clock.clone(),
            stop: stop.clone(),
            events: events.clone(),
        };
        let (stopping, mut send) = (stop.clone(), send);
        let voice = std::thread::Builder::new()
            .name("voz".into())
            .spawn(move || {
                let _fast = Fast::start();
                while !stopping.load(Ordering::Relaxed) {
                    side.step(&mut send);
                    // Quem capta acorda esta thread. O prazo é só pra garantir.
                    std::thread::park_timeout(Duration::from_millis(20));
                }
            })
            .map_err(|e| StartError::Thread(e.to_string()))?;
        // Daqui pra frente, qualquer saída desliga a thread.
        let voice = Joined {
            stop: stop.clone(),
            thread: Some(voice),
        };
        let waker = voice.thread.as_ref().map(|t| t.thread().clone());
        let wake = move || {
            if let Some(thread) = &waker {
                thread.unpark();
            }
        };

        let open_input = {
            let (devices, inbox, wake) = (devices.clone(), inbox.clone(), wake.clone());
            let quiet = mic.clone();
            move |id: &DeviceId, waits: bool| {
                let (mut writer, reader) = ring(PENDING);
                let wake = wake.clone();
                let stream = devices.open_input(
                    id,
                    Box::new(move |samples, at| {
                        writer.push(samples, at);
                        wake();
                    }),
                )?;
                if waits {
                    quiet.stop();
                }
                let _ = inbox.send(Message::Mic(reader));
                Ok(stream)
            }
        };
        let deaf: Deaf = Arc::default();
        let mut open_output = OpenOutput {
            devices: devices.clone(),
            mixer: Arc::new(Mutex::new(mixer)),
            turn: Arc::default(),
            deaf: deaf.clone(),
            clock: clock.clone(),
            inbox: inbox.clone(),
            events: events.clone(),
            partial: false,
        };
        let mixer = open_output.mixer.clone();
        let quiet = mic.clone();
        let (closed, lost, shut) = (inbox.clone(), inbox.clone(), inbox.clone());
        let input = Hand::start(
            "aparelhos-entrada",
            clock.clone(),
            Keeper::new(
                devices.clone(),
                Direction::Input,
                Box::new(open_input),
                Box::new(move || {
                    quiet.stop();
                    let _ = inbox.send(Message::NoMic(None));
                }),
                events.clone(),
            ),
            // Só volta a poder falar depois de esquecer o que o microfone ainda tinha.
            move |hush| {
                let _ = closed.send(Message::NoMic(hush));
            },
            |_| {},
        )?;
        let (tidy, say) = (control.clone(), events.clone());
        let output = Hand::start(
            "aparelhos-saida",
            clock.clone(),
            Keeper::new(
                devices.clone(),
                Direction::Output,
                Box::new(move |id, _| open_output.open(id)),
                Box::new(move || {
                    let _ = lost.send(Message::Speaker(Heard::Own));
                }),
                events.clone(),
            ),
            // Sem saída, não há o que esperar dela.
            move |_| {
                let _ = shut.send(Message::Speaker(Heard::Own));
            },
            move |open| {
                if !open {
                    // Ninguém pede som: esvazia a entrada das pessoas do mesmo jeito.
                    let mut mixer = mixer.lock().unwrap_or_else(PoisonError::into_inner);
                    mixer.cut_clips();
                    mixer.fill(&mut [0.0; BLOCK * 2]);
                }
                tidy.tidy();
                for clip in tidy.ended() {
                    let (number, whole) = (clip.number, clip.played());
                    say(Event::Played { number, whole });
                }
            },
        )?;
        Ok(Self {
            devices,
            codec,
            clock,
            events,
            mic,
            mixer: control,
            voices: Voices::new(taps.voices),
            deaf,
            input,
            output,
            stop,
            voice: voice.release(),
        })
    }

    /// Mudo, tecla de falar, volume, corte e medidor.
    pub fn mic(&self) -> &Arc<MicControl> {
        &self.mic
    }

    /// Abre ou troca o microfone. `None` fecha, e cala na hora. O resultado vem por
    /// [`Event`], com o número `ask`. A voz só sai depois de um `set_muted(false)`.
    pub fn set_input(&self, choice: Option<Choice>, ask: u32) {
        let hush = choice.is_none().then(|| Hush::new(&self.mic));
        self.input.choose(choice, ask, hush);
    }

    /// Abre ou troca a saída de som.
    pub fn set_output(&self, choice: Option<Choice>, ask: u32) {
        *self.deaf.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.output.choose(choice, ask, None);
    }

    /// Cala tudo que sai do app ("Desligar áudio").
    pub fn set_silenced(&self, silenced: bool) {
        self.mixer.set_silenced(silenced);
    }

    /// Alguém entrou, ou uma tela com som abriu. Soltar o [`Source`] tira.
    pub fn add(&self, kind: Kind) -> Result<Source, AddError> {
        Ok(self.mixer.add(kind, self.codec.decoder(kind)?)?)
    }

    /// Toca um som curto na saída da chamada, junto com as vozes: assim o tira-eco conhece ele.
    /// `samples` é estéreo, a 48 kHz. O fim vem em [`Event::Played`]. `false` se já há sons
    /// demais; aí não vem nada.
    pub fn play(&self, number: u32, samples: Arc<[f32]>) -> bool {
        self.mixer.play(Clip::new(number, samples))
    }

    /// Para um som de [`Sound::play`] que ainda toca, sem estalar. O [`Event::Played`] dele vem
    /// com `whole: false`; se já tinha acabado, não muda nada.
    pub fn cut(&self, number: u32) {
        self.mixer.cut(number);
    }

    /// Manda o som da tela ou de uma janela, sem a voz da galera. Só volta quando a captura
    /// abriu. `send` roda na thread da captura. `share` volta nos avisos deste som.
    pub fn share(
        &self,
        share: u32,
        what: Shared,
        send: impl FnMut(Packet) + Send + 'static,
    ) -> Result<ScreenSound, ScreenError> {
        let source = what.source()?;
        let pipe = ScreenPipe::new(
            share,
            Packer::new(self.codec.encoder(Kind::Screen)?, Kind::Screen),
            self.voices.clone(),
            Box::new(send),
            self.events.clone(),
        );
        ScreenSound::open(&*self.devices, source, pipe)
    }

    /// A hora que vai em cada pacote, em microssegundos.
    pub fn now(&self) -> u64 {
        self.clock.now()
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        // Primeiro o microfone. Fechar pode esperar um aparelho que não responde: até lá,
        // calado.
        self.mic.stop();
        self.stop.store(true, Ordering::Relaxed);
        self.input.close();
        self.output.close();
        drop(Joined {
            stop: self.stop.clone(),
            thread: self.voice.take(),
        });
    }
}

/// Uma thread que acaba junto com isto.
struct Joined {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Joined {
    fn release(mut self) -> Option<JoinHandle<()>> {
        self.thread.take()
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.stop.store(true, Ordering::Relaxed);
            join(thread);
        }
    }
}

/// Um pedido: qual aparelho, o número dele e, pra fechar o microfone, o silêncio até lá.
type Asked = (Option<Choice>, u32, Option<Hush>);

/// A thread que cuida de um aparelho.
struct Hand {
    choices: Option<Sender<Asked>>,
    thread: Option<JoinHandle<()>>,
}

impl Hand {
    fn start(
        name: &str,
        clock: Arc<dyn Clock>,
        mut keeper: Keeper,
        closed: impl Fn(Option<Hush>) + Send + 'static,
        mut each: impl FnMut(bool) + Send + 'static,
    ) -> Result<Self, StartError> {
        let (choices, asked) = mpsc::channel::<Asked>();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || loop {
                match asked.recv_timeout(TICK) {
                    Ok((choice, ask, hush)) => {
                        let close = choice.is_none();
                        keeper.choose(choice, ask, clock.now());
                        if close {
                            closed(hush);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                keeper.tick(clock.now());
                each(keeper.is_open());
            })
            .map_err(|e| StartError::Thread(e.to_string()))?;
        Ok(Self {
            choices: Some(choices),
            thread: Some(thread),
        })
    }

    fn choose(&self, choice: Option<Choice>, ask: u32, hush: Option<Hush>) {
        if let Some(choices) = &self.choices {
            let _ = choices.send((choice, ask, hush));
        }
    }

    fn close(&mut self) {
        self.choices = None;
        if let Some(thread) = self.thread.take() {
            join(thread);
        }
    }
}

impl Drop for Hand {
    fn drop(&mut self) {
        self.close();
    }
}

enum Message {
    /// Um microfone novo tomou o lugar do anterior.
    Mic(Reader),
    /// Não há mais nenhum.
    NoMic(Option<Hush>),
    Speaker(Heard),
}

/// O que dá pra saber da saída, pro eco.
enum Heard {
    /// Tudo que sai nela.
    All(Reader),
    /// Só o nosso som.
    Own,
    /// É um fone: não volta pro microfone.
    InEar,
}

/// O lado de quem fala, na thread `voz`.
struct VoiceSide {
    messages: Receiver<Message>,
    mic: Option<Reader>,
    speaker: Option<Reader>,
    /// O que o próprio app toca, pra quando não dá pra escutar a caixa.
    own: Reader,
    chain: Chain,
    control: Arc<MicControl>,
    packer: Packer,
    /// A última compressão falhou, e a pessoa já sabe.
    failing: bool,
    /// O mesmo, com a redução de ruído forte.
    noisy: bool,
    /// Voltas seguidas sem som do microfone.
    idle: u32,
    /// Até que hora já se sabe o que saiu na caixa.
    heard_to: u64,
    clock: Arc<dyn Clock>,
    /// O [`Sound`] está sendo solto: nada mais sai.
    stop: Arc<AtomicBool>,
    events: Events,
}

/// Quanto o microfone espera pelo som da caixa da mesma hora: 30 ms.
const WAIT: usize = 3 * BLOCK;

impl VoiceSide {
    /// Trata tudo que chegou até agora.
    fn step(&mut self, send: &mut impl FnMut(Packet)) {
        while let Ok(message) = self.messages.try_recv() {
            match message {
                Message::Mic(reader) => {
                    self.mic = Some(reader);
                    self.packer.restart();
                    self.chain.new_mic();
                }
                Message::NoMic(_hush) => {
                    self.mic = None;
                    self.packer.restart();
                }
                Message::Speaker(heard) => {
                    self.chain.new_speaker(matches!(heard, Heard::InEar));
                    self.speaker = match heard {
                        Heard::All(reader) => Some(reader),
                        Heard::Own | Heard::InEar => None,
                    };
                    self.heard_to = 0;
                }
            }
        }
        // Fechado ou parado, o medidor não pode ficar preso no último valor.
        self.idle = self.idle.saturating_add(1);
        if self.idle == IDLE {
            self.control.level.set(SILENCE_DB);
        }
        if let Some(lost @ 1..) = self.mic.as_ref().map(Reader::take_lost) {
            tracing::warn!("a voz atrasou e perdeu {} ms", micros(lost) / 1_000);
        }
        self.chain.look(&self.control, self.clock.now());
        let mut block = [0.0; BLOCK];
        while !self.stop.load(Ordering::Relaxed) {
            self.hear_speaker(&mut block);
            // O cancelador só tira o eco de um som que ele já ouviu sair.
            let now = self.clock.now();
            let early = |mic: &Reader| {
                mic.len() < BLOCK + WAIT && mic.next_at().min(now) + micros(BLOCK) > self.heard_to
            };
            if self.speaker.is_some()
                && self.chain.cancels_echo(&self.control)
                && self.mic.as_ref().is_some_and(early)
            {
                return;
            }
            let Some(at) = self.mic.as_mut().and_then(|mic| mic.pop(&mut block)) else {
                return;
            };
            // Um driver que diz a hora errada não pode jogar a voz pro futuro.
            let at = at.min(self.clock.now());
            self.idle = 0;
            let air = self.chain.process(&mut block, at, &self.control);
            let noisy = self.chain.noise_gave_up();
            if std::mem::replace(&mut self.noisy, noisy) != noisy {
                (self.events)(if noisy {
                    Event::NoiseGaveUp
                } else {
                    Event::NoiseBack
                });
            }
            let failing = &mut self.failing;
            let mut back = false;
            let result = self.packer.push(&block, at, air, |packet| {
                back |= std::mem::take(failing);
                send(packet);
            });
            if back {
                (self.events)(Event::EncodeBack);
            }
            if let Err(err) = result {
                if !std::mem::replace(failing, true) {
                    (self.events)(Event::EncodeFailed(err));
                }
            }
        }
    }

    fn hear_speaker(&mut self, block: &mut [f32; BLOCK]) {
        let from = match &mut self.speaker {
            Some(speaker) => {
                self.own.clear();
                speaker
            }
            None => &mut self.own,
        };
        while let Some(at) = from.pop(block) {
            let at = at.min(self.clock.now());
            self.chain.reference(block, at);
            self.heard_to = at + micros(BLOCK);
        }
    }
}

/// Abre uma saída já com a mistura, e a escuta dela pro eco.
struct OpenOutput {
    devices: Arc<dyn Devices>,
    mixer: Arc<Mutex<Mixer>>,
    /// De qual saída é a vez: trocando, há duas abertas por um instante.
    turn: Arc<AtomicU64>,
    deaf: Deaf,
    clock: Arc<dyn Clock>,
    inbox: Sender<Message>,
    events: Events,
    /// A pessoa sabe que o eco está pela metade.
    partial: bool,
}

/// A saída e a escuta dela.
struct Speaker {
    out: Box<dyn Stream>,
    loopback: Option<Loopback>,
}

struct Loopback {
    stream: Box<dyn Stream>,
    id: DeviceId,
    opened_at: u64,
    clock: Arc<dyn Clock>,
    deaf: Deaf,
}

/// Uma escuta que cai antes disto não funciona nesse aparelho...
const LISTENS: u64 = 10_000_000;
/// ...e só vale tentar de novo depois disto.
const DEAF_FOR: u64 = 300_000_000;

/// A saída em que a escuta abre e cai, e até quando ela fica sem.
type Deaf = Arc<Mutex<Option<(DeviceId, u64)>>>;

impl Stream for Speaker {
    /// Se só a escuta cair, os dois reabrem: sem ela, o eco voltaria sem ninguém saber.
    fn failure(&self) -> Option<DeviceError> {
        self.out.failure().or_else(|| {
            let loopback = self.loopback.as_ref()?;
            let error = loopback.stream.failure()?;
            // Mal abriu: a próxima vai sem ela, pra chamada não perder o som.
            let now = loopback.clock.now();
            if now.saturating_sub(loopback.opened_at) < LISTENS {
                let mut deaf = loopback.deaf.lock().unwrap_or_else(PoisonError::into_inner);
                *deaf = Some((loopback.id.clone(), now + DEAF_FOR));
            }
            Some(error)
        })
    }
}

impl OpenOutput {
    fn open(&mut self, id: &DeviceId) -> Result<Box<dyn Stream>, DeviceError> {
        let mine = self.turn.load(Ordering::Relaxed) + 1;
        let out = self.devices.open_output(id, self.fill(mine))?;
        self.turn.store(mine, Ordering::Relaxed);

        if self.devices.is_headphones(id) {
            let _ = self.inbox.send(Message::Speaker(Heard::InEar));
            self.echo_is_whole();
            return Ok(Box::new(Speaker {
                out,
                loopback: None,
            }));
        }
        let (mut writer, reader) = ring(PENDING);
        let feed = Box::new(move |samples: &[f32], at| writer.push(samples, at));
        let deaf = {
            let mut deaf = self.deaf.lock().unwrap_or_else(PoisonError::into_inner);
            let now = self.clock.now();
            deaf.take_if(|(deaf, until)| deaf != id || now >= *until);
            deaf.is_some()
        };
        let opened = if deaf {
            Err(DeviceError::Gone)
        } else {
            self.devices.open_loopback(id, feed)
        };
        let loopback = match opened {
            Ok(stream) => {
                let _ = self.inbox.send(Message::Speaker(Heard::All(reader)));
                self.echo_is_whole();
                Some(Loopback {
                    stream,
                    id: id.clone(),
                    opened_at: self.clock.now(),
                    clock: self.clock.clone(),
                    deaf: self.deaf.clone(),
                })
            }
            Err(err) => {
                let _ = self.inbox.send(Message::Speaker(Heard::Own));
                self.partial = true;
                (self.events)(Event::PartialEcho(err));
                None
            }
        };
        Ok(Box::new(Speaker { out, loopback }))
    }

    fn echo_is_whole(&mut self) {
        if std::mem::take(&mut self.partial) {
            (self.events)(Event::FullEcho);
        }
    }

    fn fill(&self, mine: u64) -> Fill {
        let (mixer, turn) = (self.mixer.clone(), self.turn.clone());
        Box::new(move |out| {
            if turn.load(Ordering::Relaxed) != mine {
                out.fill(0.0);
                return;
            }
            // Só há disputa no instante da troca de saída: aí este pedaço sai calado.
            match mixer.try_lock() {
                Ok(mut mixer) => mixer.fill(out),
                Err(TryLockError::Poisoned(mixer)) => mixer.into_inner().fill(out),
                Err(TryLockError::WouldBlock) => out.fill(0.0),
            }
        })
    }
}
