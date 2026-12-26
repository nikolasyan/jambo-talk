//! O que chega dos outros: a voz e o som da tela vão pra mistura, e o vídeo é descomprimido e
//! entregue na caixa que as telas desenham. As regras só ficam sabendo do que mudou.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

use jambo_app::{links::VideoNumbers, problems::ProblemId, Event, Sending, SoundOf, Video};
use jambo_media::{
    call::Sound,
    codec::{Kind, Packet as SoundPacket},
    mixer::Source,
    pcm::RATE,
};
use jambo_ui::VideoSlot;
use jambo_video::{Delivery, Engine, Graphics, Lane, Packet, Seen, Size, VideoError, Watch};

use crate::{
    jobs::drop_aside,
    mail::Mail,
    net::{short, Arrived, Net, PictureIn, SoundIn},
    picture::{show, Card},
};

/// Chegando vídeo e nenhuma imagem saindo por este tempo, este PC não consegue abrir.
const UNREADABLE: Duration = Duration::from_secs(2);

/// Um intervalo maior que este entre dois quadros da câmera é imagem travada.
const FROZEN: Duration = Duration::from_millis(500);

/// Depois de não conseguir pôr alguém na mistura, ou abrir um vídeo, quanto esperar.
const AGAIN: Duration = Duration::from_secs(1);

type Who = Arc<str>;

pub struct Incoming {
    sound: Arc<Sound>,
    net: Net,
    mail: Mail,
    graphics: Arc<Graphics>,
    engine: Engine,
    card: Card,
    /// O volume de cada um, mesmo de quem ainda não falou.
    gains: Mutex<BTreeMap<(String, SoundOf), f32>>,
    /// De quem tirar o ruído, também antes de falar.
    cleaned: Mutex<BTreeSet<String>>,
    voices: Mutex<BTreeMap<(Who, SoundOf), Voice>>,
    films: Mutex<BTreeMap<(Who, Video), Film>>,
    refused: Mutex<Option<Instant>>,
}

/// Uma voz, ou o som de uma tela.
struct Voice {
    source: Source,
    epoch: u16,
    bytes: u64,
    /// Quando chegou o último pacote, e se depois dele vinha uma pausa.
    last: (Instant, bool),
}

/// Um vídeo que a pessoa daqui quer ver.
struct Film {
    slot: VideoSlot,
    reel: Option<Reel>,
    /// O que já acabou: os atrasados dele não contam.
    ended: Option<u16>,
    /// Não deu pra abrir. Tenta de novo depois disto.
    retry: Option<(Instant, Arc<Look>)>,
}

/// Um vídeo chegando agora.
struct Reel {
    watch: Watch,
    lane: Lane,
    epoch: u16,
    look: Arc<Look>,
}

/// O que a thread da descompressão conta.
struct Look {
    who: Who,
    kind: Video,
    number: u64,
    slot: VideoSlot,
    net: Net,
    mail: Mail,
    card: Card,
    state: Mutex<State>,
}

struct State {
    /// Ninguém mais quer ver: um quadro que ainda saia não aparece.
    closed: bool,
    /// As regras sabem que há imagem.
    live: bool,
    /// As regras sabem que não dá pra abrir.
    unreadable: bool,
    bad_since: Option<Instant>,
    size: Option<Size>,
    /// Desde a última medida.
    since: Instant,
    bytes: u64,
    frames: u32,
    frozen: Duration,
    last: Option<Instant>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn kbps(bytes: u64, over: Duration) -> u32 {
    let ms = over.as_millis().max(1) as u64;
    (bytes * 8 / ms) as u32
}

impl Incoming {
    pub fn new(
        sound: Arc<Sound>,
        net: Net,
        mail: Mail,
        graphics: Arc<Graphics>,
        engine: Engine,
        card: Card,
    ) -> Self {
        Self {
            sound,
            net,
            mail,
            graphics,
            engine,
            card,
            gains: Mutex::default(),
            cleaned: Mutex::default(),
            voices: Mutex::default(),
            films: Mutex::default(),
            refused: Mutex::default(),
        }
    }

    /// Vale pra quem já está falando e pra quem ainda vai falar.
    pub fn gain(&self, who: &str, of: SoundOf, gain: f32) {
        // Primeiro guarda: quem está entrando agora lê daqui com as vozes na mão.
        lock(&self.gains).insert((who.into(), of), gain);
        if let Some(voice) = lock(&self.voices).get(&(who.into(), of)) {
            voice.source.set_volume(gain);
        }
    }

    /// Tira o ruído da voz de alguém. Como o volume, vale também pra quem ainda vai falar.
    pub fn clean(&self, who: &str, on: bool) {
        let mut cleaned = lock(&self.cleaned);
        if on {
            cleaned.insert(who.into());
        } else {
            cleaned.remove(who);
        }
        drop(cleaned);
        if let Some(voice) = lock(&self.voices).get(&(who.into(), SoundOf::Voice)) {
            voice.source.set_clean(on);
        }
    }

    /// A pessoa daqui quer ver esse vídeo, ou não quer mais.
    pub fn want(&self, who: &str, kind: Video, slot: Option<VideoSlot>) {
        let mut films = lock(&self.films);
        let key = (Who::from(who), kind);
        match slot {
            Some(slot) => {
                films.entry(key).or_insert_with(|| Film {
                    slot,
                    reel: None,
                    ended: None,
                    retry: None,
                });
            }
            None => {
                if let Some(mut film) = films.remove(&key) {
                    film.end();
                }
            }
        }
    }

    /// A altura da voz de cada um, em dB.
    pub fn levels(&self) -> Vec<(String, f32)> {
        let voices = lock(&self.voices);
        let only = voices.iter().filter(|((_, of), _)| *of == SoundOf::Voice);
        only.map(|((who, _), voice)| (who.to_string(), voice.source.level()))
            .collect()
    }

    pub fn sound(&self, packet: SoundIn) {
        let mut voices = lock(&self.voices);
        let key = (packet.who, packet.of);
        let same = voices.get(&key).is_some_and(|v| v.epoch == packet.epoch);
        if !same {
            // Outra contagem: outra fila, e já no volume certo.
            voices.remove(&key);
            let Some(source) = self.add(&key) else {
                return;
            };
            let voice = Voice {
                source,
                epoch: packet.epoch,
                bytes: 0,
                last: (Instant::now(), packet.last),
            };
            voices.insert(key.clone(), voice);
        }
        let Some(voice) = voices.get_mut(&key) else {
            return;
        };
        voice.bytes += packet.data.len() as u64;
        voice.last = (Instant::now(), packet.last);
        let pushed = voice.source.push(SoundPacket {
            seq: packet.seq,
            time: packet.time,
            last: packet.last,
            data: &packet.data,
        });
        if let Err(err) = pushed {
            tracing::debug!("um pacote de som de {} não entrou: {err}", short(&key.0));
        }
    }

    fn add(&self, (who, of): &(Who, SoundOf)) -> Option<Source> {
        let mut refused = lock(&self.refused);
        if refused.is_some_and(|at| at.elapsed() < AGAIN) {
            return None;
        }
        let kind = match of {
            SoundOf::Voice => Kind::Voice,
            SoundOf::Screen => Kind::Screen,
        };
        match self.sound.add(kind) {
            Ok(source) => {
                // Sem volume combinado ainda, fica calado: as regras mandam ele em seguida.
                let gains = lock(&self.gains);
                let gain = gains.get(&(who.to_string(), *of));
                source.set_volume(gain.copied().unwrap_or(0.0));
                source.set_clean(lock(&self.cleaned).contains(&**who));
                *refused = None;
                Some(source)
            }
            Err(err) => {
                tracing::error!("não consegui tocar o som de {}: {err}", short(who));
                if refused.replace(Instant::now()).is_none() {
                    self.mail.event(Event::Problem(ProblemId::Unexpected));
                }
                None
            }
        }
    }

    pub fn picture(&self, frame: PictureIn) {
        let mut films = lock(&self.films);
        let Some(film) = films.get_mut(&(frame.who.clone(), frame.kind)) else {
            return;
        };
        if film.ended == Some(frame.epoch) {
            return;
        }
        if film.reel.is_none() && !self.open(film, &frame) {
            return;
        }
        let Some(reel) = &mut film.reel else {
            return;
        };
        if (reel.lane, reel.epoch) != (frame.lane, frame.epoch) {
            (reel.lane, reel.epoch) = (frame.lane, frame.epoch);
            reel.watch.restart();
        }
        lock(&reel.look.state).bytes += frame.data.len() as u64;
        reel.watch.push(Packet {
            data: frame.data.into(),
            keyframe: frame.key,
            time_us: frame.time,
            sequence: frame.seq.into(),
        });
    }

    fn open(&self, film: &mut Film, first: &PictureIn) -> bool {
        if film
            .retry
            .as_ref()
            .is_some_and(|(at, _)| Instant::now() < *at)
        {
            return false;
        }
        let look = Arc::new(Look {
            who: first.who.clone(),
            kind: first.kind,
            number: Card::number(),
            slot: film.slot.clone(),
            net: self.net.clone(),
            mail: self.mail.clone(),
            card: self.card.clone(),
            state: Mutex::new(State {
                closed: false,
                live: false,
                unreadable: film.retry.is_some(),
                bad_since: None,
                size: None,
                since: Instant::now(),
                bytes: 0,
                frames: 0,
                frozen: Duration::ZERO,
                last: None,
            }),
        });
        let theirs = look.clone();
        let watch = Watch::start(
            self.graphics.clone(),
            self.engine,
            Delivery::Memory,
            move |seen| theirs.seen(seen),
        );
        match watch {
            Ok(watch) => {
                film.retry = None;
                film.reel = Some(Reel {
                    watch,
                    lane: first.lane,
                    epoch: first.epoch,
                    look,
                });
                true
            }
            Err(err) => {
                tracing::error!("não consegui abrir o vídeo de {}: {err}", short(&first.who));
                look.bad(&mut lock(&look.state), true);
                film.retry = Some((Instant::now() + AGAIN, look));
                false
            }
        }
    }

    /// A pessoa contou o que manda: o que parou some já, sem esperar o tempo passar.
    pub fn sending(&self, who: &str, sending: Sending) {
        let videos = [(Video::Cam, sending.cam), (Video::Screen, sending.screen)];
        let mut films = lock(&self.films);
        for (kind, on) in videos {
            let Some(film) = films.get_mut(&(who.into(), kind)) else {
                continue;
            };
            if on {
                // O "desliguei" pode chegar depois do primeiro quadro da vez seguinte, e acabar
                // com ela. Este "liguei", que vem logo atrás, abre de novo.
                film.ended = None;
            } else {
                film.end();
            }
        }
        drop(films);
        if !sending.screen_sound {
            lock(&self.voices).remove(&(who.into(), SoundOf::Screen));
        }
    }

    /// A ligação caiu. O que a pessoa daqui queria ver continua valendo quando ela voltar.
    pub fn down(&self, who: &str) {
        lock(&self.voices).retain(|(of, _), _| **of != *who);
        let mut films = lock(&self.films);
        let theirs = films.iter_mut().filter(|((of, _), _)| **of == *who);
        theirs.for_each(|(_, film)| film.end());
    }

    pub fn gone(&self, who: &str) {
        self.down(who);
        lock(&self.films).retain(|(of, _), _| **of != *who);
    }

    /// Uma vez por segundo pra cada pessoa.
    pub fn arrived(&self, who: &str) -> Arrived {
        let mut all = Arrived::default();
        let mut voices = lock(&self.voices);
        for ((_, sound), voice) in voices.iter_mut().filter(|((of, _), _)| **of == *who) {
            // Quem chama tem o segundo certo.
            all.kbps += (std::mem::take(&mut voice.bytes) * 8 / 1000) as u32;
            let average = voice.source.average_level().round() as i32;
            match sound {
                SoundOf::Voice => {
                    all.voice_db = Some(average);
                    all.wait_ms = Some(voice.source.stats().delay / (RATE / 1000));
                    let (at, pause) = voice.last;
                    all.silent_secs = (!pause).then(|| at.elapsed().as_secs());
                }
                SoundOf::Screen => all.screen_db = Some(average),
            }
        }
        drop(voices);
        let films = lock(&self.films);
        for (_, film) in films.iter().filter(|((of, _), _)| **of == *who) {
            if let Some(reel) = &film.reel {
                let numbers = reel.look.measure();
                all.kbps += numbers.kbps.unwrap_or(0);
                all.videos.push(numbers);
            }
        }
        all
    }
}

impl Film {
    fn end(&mut self) {
        if let Some((_, look)) = self.retry.take() {
            look.close();
        }
        let Some(reel) = self.reel.take() else {
            return;
        };
        self.ended = Some(reel.epoch);
        reel.look.close();
        // Soltar pode esperar o descompressor.
        drop_aside(reel.watch);
    }
}

impl Look {
    fn close(&self) {
        let mut state = lock(&self.state);
        state.closed = true;
        self.slot.clear();
        if state.live {
            self.video(false);
        }
        if state.unreadable {
            self.unreadable(false);
        }
        self.card.fine(self.number);
    }

    fn video(&self, on: bool) {
        let (id, kind) = (self.who.to_string(), self.kind);
        self.mail.event(Event::Video { id, kind, on });
    }

    fn unreadable(&self, on: bool) {
        let (id, kind) = (self.who.to_string(), self.kind);
        self.mail.event(Event::Unreadable { id, kind, on });
    }

    fn bad(&self, state: &mut State, at_once: bool) {
        let since = *state.bad_since.get_or_insert_with(Instant::now);
        if !state.unreadable && (at_once || since.elapsed() >= UNREADABLE) {
            state.unreadable = true;
            self.unreadable(true);
        }
    }

    /// Na thread da descompressão.
    fn seen(&self, seen: Seen) {
        let mut state = lock(&self.state);
        if state.closed {
            return;
        }
        match seen {
            Seen::Frame(frame) => {
                if !show(&self.slot, &frame) {
                    return self.bad(&mut state, false);
                }
                let now = Instant::now();
                if let Some(last) = state.last.replace(now) {
                    // Uma tela parada manda poucos quadros, e isso não é travar.
                    if self.kind == Video::Cam && now - last > FROZEN {
                        state.frozen += now - last;
                    }
                }
                state.frames += 1;
                state.size = Some(frame.size());
                state.bad_since = None;
                if std::mem::take(&mut state.unreadable) {
                    self.unreadable(false);
                }
                if !std::mem::replace(&mut state.live, true) {
                    self.video(true);
                }
                self.card.fine(self.number);
            }
            Seen::NeedKeyframe => self.net.ask_key(&self.who, self.kind),
            Seen::Rejected(why) => {
                tracing::warn!("vídeo recusado de {}: {why}", short(&self.who));
                self.net.report_bad(&self.who);
                self.bad(&mut state, false);
            }
            Seen::Engine { on_card } => {
                tracing::info!("vídeo de {}: placa de vídeo {on_card}", short(&self.who));
            }
            Seen::Trouble(VideoError::GpuLost) => self.card.lost(self.number),
            Seen::Trouble(err) => {
                let never = matches!(err, VideoError::NoCodec(_) | VideoError::Unsupported(_));
                self.bad(&mut state, never);
            }
        }
    }

    fn measure(&self) -> VideoNumbers {
        let mut state = lock(&self.state);
        let over = state.since.elapsed();
        state.since = Instant::now();
        if state.bad_since.is_some() {
            self.bad(&mut state, false);
        }
        VideoNumbers {
            screen: self.kind == Video::Screen,
            kbps: Some(kbps(std::mem::take(&mut state.bytes), over)),
            fps: Some(std::mem::take(&mut state.frames) as f32 / over.as_secs_f32().max(0.001)),
            size: state.size.map(|size| (size.width, size.height)),
            frozen_secs: std::mem::take(&mut state.frozen).as_secs_f32(),
            limited: None,
        }
    }
}
