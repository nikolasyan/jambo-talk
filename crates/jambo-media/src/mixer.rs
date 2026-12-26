//! Junta o som de todo mundo pra uma saída só.
//!
//! O [`Mixer`] vive na thread do som: não aloca, não trava e não escreve no log. Quem
//! entra chega por um canal já reservado, e quem sai é devolvido pra ser solto fora dali.

use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    mpsc::{sync_channel, Receiver, SyncSender},
    Arc, Mutex, PoisonError,
};

use crate::{
    clean::RnNoise,
    clock::Clock,
    codec::{Decoder, Kind, Packet, MAX_PACKET},
    level::{ramp, Limiter, Meter, SILENCE_DB},
    mic::clean_volume,
    pcm::{Block, BLOCK, CHANNELS},
    queue::{Parcel, Queue},
    ring::{ring, AtomicF32, Reader, Writer},
};

pub use crate::queue::Stats;

/// O volume máximo de uma voz ou do som de uma tela: 4 = 400%.
pub const MAX_VOLUME: f32 = 4.0;

/// Quantas vozes e telas ao mesmo tempo.
pub const MAX_SOURCES: usize = 32;

/// Pacotes de uma pessoa que esperam a thread do som pegar: mais de 1 s.
const INBOX: usize = 64;

/// O mais alto que a soma sai.
const CEILING: f32 = 0.98;

/// O que sobra pra quem escuta a mistura (eco e vigia): 1 s.
const TAP: usize = 48_000;

/// Quantos sons curtos ao mesmo tempo.
const MAX_CLIPS: usize = 8;

/// Um som curto do próprio app (alguém entrou, mudo). Toca mesmo com o áudio desligado: é ele
/// que confirma o botão.
pub struct Clip {
    /// O número que volta no aviso do fim.
    pub number: u32,
    samples: Arc<[f32]>,
    at: usize,
    cut: Cut,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cut {
    No,
    /// Desce até o silêncio no próximo bloco.
    Now,
    /// Já calou, e só falta sair.
    Done,
}

impl Clip {
    /// `samples` é estéreo, a 48 kHz, já no volume.
    pub fn new(number: u32, samples: Arc<[f32]>) -> Self {
        Self {
            number,
            samples,
            at: 0,
            cut: Cut::No,
        }
    }

    pub fn played(&self) -> bool {
        self.at >= self.samples.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("já há sons demais ao mesmo tempo")]
    TooMany,
    #[error("o pacote de som passa de {MAX_PACKET} bytes")]
    TooBig,
}

/// O que os dois lados de uma pessoa dividem.
struct Shared {
    volume: AtomicF32,
    clean: AtomicBool,
    gone: AtomicBool,
    level: AtomicF32,
    average: AtomicF32,
    dropped: AtomicU32,
    /// Os campos de [`Stats`], na ordem.
    stats: [AtomicU32; 7],
}

impl Shared {
    fn publish(&self, stats: Stats) {
        let Stats {
            received,
            hidden,
            late,
            skipped,
            damaged,
            delay,
            target,
        } = stats;
        let all = [received, hidden, late, skipped, damaged, delay, target];
        for (to, value) in self.stats.iter().zip(all) {
            to.store(value, Ordering::Relaxed);
        }
    }
}

/// A voz de uma pessoa, ou o som de uma tela. Soltar tira ela da mistura.
pub struct Source {
    shared: Arc<Shared>,
    inbox: SyncSender<Parcel>,
    clock: Arc<dyn Clock>,
    count: Arc<AtomicUsize>,
}

impl Source {
    /// Um pacote que chegou da rede, na ordem que vier. Pode ser de qualquer thread.
    pub fn push(&self, packet: Packet) -> Result<(), SourceError> {
        let parcel = Parcel::new(self.clock.now(), &packet).ok_or(SourceError::TooBig)?;
        if self.inbox.try_send(parcel).is_err() {
            self.shared.dropped.fetch_add(1, Ordering::Relaxed);
        }
        Ok(())
    }

    /// De 0 a [`MAX_VOLUME`].
    pub fn set_volume(&self, volume: f32) {
        self.shared.volume.set(clean_volume(volume, MAX_VOLUME));
    }

    /// Tira daqui o ruído de fundo desta voz, sem depender do outro lado. No som de uma tela
    /// não faz nada.
    pub fn set_clean(&self, on: bool) {
        self.shared.clean.store(on, Ordering::Relaxed);
    }

    /// A altura agora, em dB, antes do volume escolhido aqui: serve pra mostrar quem fala.
    pub fn level(&self) -> f32 {
        self.shared.level.get()
    }

    /// A altura média do último meio segundo, em dB, também antes do volume.
    pub fn average_level(&self) -> f32 {
        self.shared.average.get()
    }

    pub fn stats(&self) -> Stats {
        let get = |i: usize| self.shared.stats[i].load(Ordering::Relaxed);
        Stats {
            received: get(0),
            hidden: get(1),
            late: get(2),
            // Os que nem couberam na entrada contam junto.
            skipped: get(3).wrapping_add(self.shared.dropped.load(Ordering::Relaxed)),
            damaged: get(4),
            delay: get(5),
            target: get(6),
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.shared.gone.store(true, Ordering::Relaxed);
        self.count.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Tira o ruído de uma voz que chega.
struct Cleaner {
    noise: RnNoise,
    on: bool,
}

impl Cleaner {
    /// Ligar e desligar passa de um som pro outro em 10 ms, sem estalo.
    fn process(&mut self, block: &mut Block, on: bool) {
        let before = std::mem::replace(&mut self.on, on);
        if !on && !before {
            return;
        }
        let raw = *block;
        self.noise.process(block);
        let (from, to) = (f32::from(u8::from(before)), f32::from(u8::from(on)));
        for (i, (out, raw)) in block.iter_mut().zip(raw).enumerate() {
            let part = from + (to - from) * i as f32 / BLOCK as f32;
            *out = *out * part + raw * (1.0 - part);
        }
    }
}

/// O lado da thread do som.
struct Lane {
    kind: Kind,
    queue: Queue,
    /// Só nas vozes.
    cleaner: Option<Cleaner>,
    inbox: Receiver<Parcel>,
    shared: Arc<Shared>,
    volume: f32,
    limiter: Limiter,
    now: Meter,
    average: Meter,
}

impl Lane {
    /// Enche `out` com 10 ms já no volume. Devolve `false` se a pessoa saiu e já calou.
    fn render(&mut self, now: u64, out: &mut [f32]) -> bool {
        let gone = self.shared.gone.load(Ordering::Relaxed);
        if gone && self.volume == 0.0 {
            return false;
        }
        for _ in 0..INBOX {
            let Ok(parcel) = self.inbox.try_recv() else {
                break;
            };
            self.queue.push(parcel);
        }
        self.queue.pull(now, out);
        if let (Some(cleaner), Ok(voice)) = (&mut self.cleaner, <&mut Block>::try_from(&mut *out)) {
            cleaner.process(voice, self.shared.clean.load(Ordering::Relaxed));
        }
        self.shared.level.set(self.now.push(out));
        self.shared.average.set(self.average.push(out));
        self.shared.publish(self.queue.stats());
        let volume = if gone { 0.0 } else { self.shared.volume.get() };
        ramp(out, self.kind.channels(), self.volume, volume, BLOCK);
        self.volume = volume;
        // Um grito a 400% abaixa só ele mesmo, e não os outros.
        self.limiter.process(out);
        true
    }
}

pub struct Mixer {
    /// Em caixas: entram e saem por canais, e assim só o endereço muda de lugar.
    #[allow(clippy::vec_box)]
    lanes: Vec<Box<Lane>>,
    arriving: Receiver<Box<Lane>>,
    leaving: SyncSender<Box<Lane>>,
    clips: Vec<Clip>,
    new_clips: Receiver<Clip>,
    /// Os números dos que têm que parar.
    cuts: Receiver<u32>,
    old_clips: SyncSender<Clip>,
    clock: Arc<dyn Clock>,
    silenced: Arc<AtomicBool>,
    volume: f32,
    limiter: Limiter,
    /// Depois de entrar os sons curtos.
    last: Limiter,
    /// Só as vozes, em mono: é o que o vigia procura no som da tela.
    voices: [f32; BLOCK],
    echo: Writer,
    watch: Writer,
    /// 10 ms prontos, e quanto deles já saiu.
    block: [f32; BLOCK * CHANNELS],
    taken: usize,
}

/// O lado de fora da mistura.
pub struct MixerControl {
    arriving: SyncSender<Box<Lane>>,
    left: Mutex<Receiver<Box<Lane>>>,
    clips: SyncSender<Clip>,
    cuts: SyncSender<u32>,
    old_clips: Mutex<Receiver<Clip>>,
    count: Arc<AtomicUsize>,
    silenced: Arc<AtomicBool>,
    clock: Arc<dyn Clock>,
}

/// Quem mais escuta a mistura, em mono.
pub struct Taps {
    /// Tudo que sai: a referência do eco, quando não dá pra escutar a caixa inteira.
    pub echo: Reader,
    /// Só as vozes, no volume em que tocam.
    pub voices: Reader,
}

pub fn mixer(clock: Arc<dyn Clock>) -> (Mixer, MixerControl, Taps) {
    let (arriving, arrives) = sync_channel(MAX_SOURCES);
    let (leaving, left) = sync_channel(MAX_SOURCES);
    let (clips, new_clips) = sync_channel(MAX_CLIPS);
    let (cut, cuts) = sync_channel(MAX_CLIPS);
    let (old, old_clips) = sync_channel(MAX_CLIPS * 2);
    let (echo, echo_reader) = ring(TAP);
    let (watch, voices) = ring(TAP);
    let silenced = Arc::new(AtomicBool::new(false));
    let mixer = Mixer {
        // O dobro: quem sai ainda ocupa lugar por uns instantes.
        lanes: Vec::with_capacity(MAX_SOURCES * 2),
        arriving: arrives,
        leaving,
        clips: Vec::with_capacity(MAX_CLIPS),
        new_clips,
        cuts,
        old_clips: old,
        clock: clock.clone(),
        silenced: silenced.clone(),
        volume: 1.0,
        limiter: Limiter::new(CHANNELS, CEILING),
        last: Limiter::new(CHANNELS, CEILING),
        voices: [0.0; BLOCK],
        echo,
        watch,
        block: [0.0; BLOCK * CHANNELS],
        taken: BLOCK * CHANNELS,
    };
    let control = MixerControl {
        arriving,
        left: Mutex::new(left),
        clips,
        cuts: cut,
        old_clips: Mutex::new(old_clips),
        count: Arc::default(),
        silenced,
        clock,
    };
    let taps = Taps {
        echo: echo_reader,
        voices,
    };
    (mixer, control, taps)
}

impl MixerControl {
    /// Põe alguém na mistura, a 100%.
    pub fn add(&self, kind: Kind, decoder: Box<dyn Decoder>) -> Result<Source, SourceError> {
        self.tidy();
        if self.count.fetch_add(1, Ordering::Relaxed) >= MAX_SOURCES {
            self.count.fetch_sub(1, Ordering::Relaxed);
            return Err(SourceError::TooMany);
        }
        let shared = Arc::new(Shared {
            volume: AtomicF32::new(1.0),
            clean: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            level: AtomicF32::new(SILENCE_DB),
            average: AtomicF32::new(SILENCE_DB),
            dropped: AtomicU32::new(0),
            stats: Default::default(),
        });
        let (sender, inbox) = sync_channel(INBOX);
        // Daqui pra frente, qualquer saída desconta a pessoa.
        let source = Source {
            shared: shared.clone(),
            inbox: sender,
            clock: self.clock.clone(),
            count: self.count.clone(),
        };
        let lane = Box::new(Lane {
            kind,
            queue: Queue::new(kind, decoder),
            cleaner: (kind == Kind::Voice).then(|| Cleaner {
                noise: RnNoise::new(),
                on: false,
            }),
            inbox,
            shared,
            volume: 1.0,
            limiter: Limiter::new(kind.channels(), 1.0),
            now: Meter::new(0.02),
            average: Meter::new(0.5),
        });
        match self.arriving.try_send(lane) {
            Ok(()) => Ok(source),
            Err(_) => Err(SourceError::TooMany),
        }
    }

    /// Cala tudo que sai do app ("Desligar áudio").
    pub fn set_silenced(&self, silenced: bool) {
        self.silenced.store(silenced, Ordering::Relaxed);
    }

    /// Toca um som curto junto com a chamada. `false` se já há muitos esperando.
    pub fn play(&self, clip: Clip) -> bool {
        self.clips.try_send(clip).is_ok()
    }

    /// Para um som curto que ainda toca. Se ele já acabou, não muda nada.
    pub fn cut(&self, number: u32) {
        let _ = self.cuts.try_send(number);
    }

    /// Os sons curtos que acabaram ou foram cortados desde a última vez.
    pub fn ended(&self) -> Vec<Clip> {
        let old = self.old_clips.lock();
        old.unwrap_or_else(PoisonError::into_inner)
            .try_iter()
            .collect()
    }

    /// Solta quem já saiu, fora da thread do som.
    pub fn tidy(&self) {
        let left = self.left.lock().unwrap_or_else(PoisonError::into_inner);
        while left.try_recv().is_ok() {}
    }
}

impl Mixer {
    /// Não há saída aberta: os sons curtos não vão tocar.
    pub fn cut_clips(&mut self) {
        let waiting = self.clips.drain(..).chain(self.new_clips.try_iter());
        for clip in waiting {
            let _ = self.old_clips.try_send(clip);
        }
        self.cuts.try_iter().for_each(drop);
    }

    fn play_clips(&mut self) {
        while self.clips.len() < self.clips.capacity() {
            let Ok(clip) = self.new_clips.try_recv() else {
                break;
            };
            self.clips.push(clip);
        }
        for number in self.cuts.try_iter() {
            let playing = |c: &&mut Clip| c.number == number && c.cut == Cut::No;
            for clip in self.clips.iter_mut().filter(playing) {
                clip.cut = Cut::Now;
            }
        }
        let mut i = 0;
        while i < self.clips.len() {
            let clip = &mut self.clips[i];
            let left = clip.samples.get(clip.at..).unwrap_or_default();
            match clip.cut {
                Cut::No => {
                    self.block.iter_mut().zip(left).for_each(|(to, s)| *to += s);
                    clip.at += self.block.len();
                }
                // Parar de uma vez estala. `at` fica onde estava, e é assim que se sabe que ele
                // não tocou inteiro.
                Cut::Now => {
                    let step = 1.0 / self.block.len() as f32;
                    let left = left.iter().enumerate();
                    (self.block.iter_mut().zip(left))
                        .for_each(|(to, (n, s))| *to += s * (1.0 - n as f32 * step));
                    clip.cut = Cut::Done;
                }
                Cut::Done => {}
            }
            if clip.cut == Cut::No && !clip.played() {
                i += 1;
                continue;
            }
            // Solto fora daqui. Sem lugar pra devolver, espera calado.
            let clip = self.clips.swap_remove(i);
            if let Err(back) = self.old_clips.try_send(clip) {
                use std::sync::mpsc::TrySendError::{Disconnected, Full};
                let (Full(clip) | Disconnected(clip)) = back;
                self.clips.push(clip);
                i += 1;
            }
        }
    }

    /// Enche `out`, estéreo intercalado, de qualquer tamanho.
    pub fn fill(&mut self, out: &mut [f32]) {
        let mut done = 0;
        while done < out.len() {
            if self.taken == self.block.len() {
                self.render();
                self.taken = 0;
            }
            let count = (out.len() - done).min(self.block.len() - self.taken);
            out[done..done + count].copy_from_slice(&self.block[self.taken..self.taken + count]);
            self.taken += count;
            done += count;
        }
    }

    fn render(&mut self) {
        while self.lanes.len() < self.lanes.capacity() {
            let Ok(lane) = self.arriving.try_recv() else {
                break;
            };
            self.lanes.push(lane);
        }
        let now = self.clock.now();
        self.block.fill(0.0);
        self.voices.fill(0.0);
        let mut i = 0;
        while i < self.lanes.len() {
            let mut own = [0.0; BLOCK * CHANNELS];
            let channels = self.lanes[i].kind.channels();
            let own = &mut own[..BLOCK * channels];
            if !self.lanes[i].render(now, own) {
                // Sem lugar pra devolver, fica calada aqui até ter.
                let lane = self.lanes.swap_remove(i);
                if let Err(back) = self.leaving.try_send(lane) {
                    use std::sync::mpsc::TrySendError::{Disconnected, Full};
                    let (Full(lane) | Disconnected(lane)) = back;
                    self.lanes.push(lane);
                    i += 1;
                }
                continue;
            }
            let frames = self.block.as_chunks_mut::<CHANNELS>().0;
            for (to, from) in frames.iter_mut().zip(own.chunks_exact(channels)) {
                to[0] += from[0];
                to[1] += from[channels - 1];
            }
            if channels == 1 {
                self.voices.iter_mut().zip(&*own).for_each(|(v, s)| *v += s);
            }
            i += 1;
        }
        let volume = f32::from(u8::from(!self.silenced.load(Ordering::Relaxed)));
        // Depois do limitador, que segura 1 ms: o "desligar áudio" vale na hora.
        self.limiter.process(&mut self.block);
        ramp(&mut self.block, CHANNELS, self.volume, volume, BLOCK);
        ramp(&mut self.voices, 1, self.volume, volume, BLOCK);
        self.volume = volume;
        self.play_clips();
        self.last.process(&mut self.block);
        self.watch.push(&self.voices, now);
        // O espaço das vozes serve pra soma em mono.
        for (to, frame) in self
            .voices
            .iter_mut()
            .zip(self.block.as_chunks::<CHANNELS>().0)
        {
            *to = (frame[0] + frame[1]) / 2.0;
        }
        self.echo.push(&self.voices, now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        codec::{Codec, MAX_PACKET},
        fake::{FakeClock, FakeCodec},
        no_alloc,
        pcm::PACKET,
    };

    struct Room {
        clock: Arc<FakeClock>,
        mixer: Mixer,
        control: MixerControl,
        taps: Taps,
    }

    impl Room {
        fn new() -> Self {
            let clock = Arc::new(FakeClock::default());
            clock.set(1_000_000);
            let (mixer, control, taps) = mixer(clock.clone());
            Self {
                clock,
                mixer,
                control,
                taps,
            }
        }

        fn add(&self, kind: Kind) -> Source {
            let decoder = FakeCodec.decoder(kind).unwrap();
            self.control.add(kind, decoder).unwrap()
        }

        /// 10 ms de saída.
        fn listen(&mut self) -> Vec<f32> {
            self.clock.advance(10_000);
            let mut out = vec![0.0; BLOCK * CHANNELS];
            no_alloc::check(|| self.mixer.fill(&mut out));
            out
        }
    }

    /// Uma pessoa com um som constante em cada lado: a altura diz tudo.
    struct Person {
        source: Source,
        data: Vec<u8>,
        sent: u32,
    }

    impl Person {
        fn new(room: &Room, kind: Kind, sides: [f32; 2]) -> Self {
            let pcm: Vec<f32> = (0..PACKET * kind.channels())
                .map(|i| sides[i % kind.channels()])
                .collect();
            let mut data = vec![0; MAX_PACKET];
            let mut encoder = FakeCodec.encoder(kind).unwrap();
            let size = encoder.encode(&pcm, &mut data).unwrap();
            data.truncate(size);
            Self {
                source: room.add(kind),
                data,
                sent: 0,
            }
        }

        fn send(&mut self) {
            let packet = Packet {
                seq: self.sent,
                time: u64::from(self.sent) * 20_000,
                last: false,
                data: &self.data,
            };
            self.source.push(packet).unwrap();
            self.sent += 1;
        }
    }

    /// Meio segundo com todos falando; devolve o último quadro.
    fn talk(room: &mut Room, people: &mut [&mut Person]) -> [f32; 2] {
        let mut last = [0.0; 2];
        for block in 0..50 {
            if block % 2 == 0 {
                people.iter_mut().for_each(|p| p.send());
            }
            let out = room.listen();
            assert!(out.iter().all(|s| s.abs() <= CEILING));
            last = [out[out.len() - 2], out[out.len() - 1]];
        }
        last
    }

    fn near(a: [f32; 2], b: [f32; 2]) {
        let close = a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        assert!(close, "{a:?} e não {b:?}");
    }

    #[test]
    fn soma_vozes_e_telas_cada_uma_no_seu_volume() {
        let mut room = Room::new();
        let mut voice = Person::new(&room, Kind::Voice, [0.1; 2]);
        let mut screen = Person::new(&room, Kind::Screen, [0.05, 0.2]);
        near(talk(&mut room, &mut [&mut voice, &mut screen]), [0.15, 0.3]);
        voice.source.set_volume(4.0);
        screen.source.set_volume(0.0);
        near(talk(&mut room, &mut [&mut voice, &mut screen]), [0.4; 2]);
        // O medidor é de antes do volume.
        assert!((voice.source.level() + 20.0).abs() < 0.5);
        assert!((voice.source.average_level() + 20.0).abs() < 1.5);
        assert_eq!(voice.source.stats().hidden, 0);
    }

    #[test]
    fn muita_gente_gritando_a_400_por_cento_nao_estoura() {
        let mut room = Room::new();
        let mut people: Vec<Person> = (0..8)
            .map(|_| Person::new(&room, Kind::Voice, [0.9; 2]))
            .collect();
        people.iter().for_each(|p| p.source.set_volume(4.0));
        let mut all: Vec<&mut Person> = people.iter_mut().collect();
        let end = talk(&mut room, &mut all);
        assert!(end[0] > 0.9, "{end:?}");
    }

    #[test]
    fn desligar_o_audio_cala_tudo_e_quem_sai_some() {
        let mut room = Room::new();
        let mut a = Person::new(&room, Kind::Voice, [0.1; 2]);
        let mut b = Person::new(&room, Kind::Voice, [0.2; 2]);
        near(talk(&mut room, &mut [&mut a, &mut b]), [0.3; 2]);
        room.control.set_silenced(true);
        assert_eq!(talk(&mut room, &mut [&mut a, &mut b]), [0.0; 2]);
        room.control.set_silenced(false);
        near(talk(&mut room, &mut [&mut a, &mut b]), [0.3; 2]);
        drop(b);
        near(talk(&mut room, &mut [&mut a]), [0.1; 2]);
        assert_eq!(room.mixer.lanes.len(), 1);
        room.control.tidy();
    }

    /// Limpar a voz de alguém aqui não depende do PC dele, e não mexe na dos outros.
    #[test]
    fn da_pra_tirar_o_ruido_de_uma_pessoa_so() {
        let mut cleaner = Cleaner {
            noise: RnNoise::new(),
            on: false,
        };
        let mut seed = 1_u32;
        let mut hiss = || -> Block {
            std::array::from_fn(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed as f32 / u32::MAX as f32 - 0.5) * 0.05
            })
        };
        let power = crate::level::power;
        crate::no_alloc::check(|| {
            let raw = hiss();
            let mut same = raw;
            cleaner.process(&mut same, false);
            assert!(same == raw, "desligado, não encosta no som");
            let (mut before, mut after) = (0.0, 0.0);
            for n in 0..600 {
                let raw = hiss();
                let mut out = raw;
                cleaner.process(&mut out, true);
                if n >= 400 {
                    (before, after) = (before + power(&raw), after + power(&out));
                }
            }
            assert!(before / after > 100.0, "{}", before / after);
            // Desligar passa de um pro outro dentro de um bloco.
            cleaner.process(&mut hiss(), false);
            let raw = hiss();
            let mut same = raw;
            cleaner.process(&mut same, false);
            assert!(same == raw);
        });
    }

    #[test]
    fn o_eco_ouve_tudo_e_o_vigia_so_as_vozes() {
        let mut room = Room::new();
        let mut voice = Person::new(&room, Kind::Voice, [0.1; 2]);
        let mut screen = Person::new(&room, Kind::Screen, [0.2, 0.4]);
        talk(&mut room, &mut [&mut voice, &mut screen]);
        let last = |reader: &mut Reader| {
            let mut block = [0.0; BLOCK];
            let mut at = 0;
            while let Some(time) = reader.pop(&mut block) {
                at = time;
            }
            (block[BLOCK - 1], at)
        };
        let (echo, at) = last(&mut room.taps.echo);
        assert!((echo - 0.4).abs() < 0.01, "{echo}");
        assert_eq!(at, room.clock.now());
        let (voices, _) = last(&mut room.taps.voices);
        assert!((voices - 0.1).abs() < 0.01, "{voices}");
    }

    #[test]
    fn pedidos_de_qualquer_tamanho_dao_o_mesmo_som() {
        let run = |sizes: &[usize]| {
            let mut room = Room::new();
            let mut a = Person::new(&room, Kind::Voice, [0.1; 2]);
            (0..5).for_each(|_| a.send());
            let mut all = Vec::new();
            for size in sizes.iter().cycle() {
                let mut out = vec![0.0; size * CHANNELS];
                room.mixer.fill(&mut out);
                all.extend(out);
                if all.len() > 9_600 {
                    return all[..9_600].to_vec();
                }
            }
            all
        };
        assert_eq!(run(&[480]), run(&[1, 441, 1_056, 7]));
    }

    #[test]
    fn ha_um_limite_de_gente_e_sair_abre_vaga() {
        let mut room = Room::new();
        let mut all: Vec<Source> = (0..MAX_SOURCES).map(|_| room.add(Kind::Voice)).collect();
        let decoder = || FakeCodec.decoder(Kind::Voice).unwrap();
        let more = room.control.add(Kind::Voice, decoder());
        assert_eq!(more.err(), Some(SourceError::TooMany));
        room.listen();
        for _ in 0..200 {
            all.remove(0);
            (0..3).for_each(|_| drop(room.listen()));
            all.push(room.add(Kind::Voice));
            room.listen();
        }
        assert_eq!(room.mixer.lanes.len(), MAX_SOURCES);
    }

    #[test]
    fn pacote_grande_demais_e_recusado_e_entrada_cheia_so_conta() {
        let room = Room::new();
        let source = room.add(Kind::Voice);
        let packet = |data| Packet {
            seq: 0,
            time: 0,
            last: false,
            data,
        };
        let big = [0; MAX_PACKET + 1];
        assert_eq!(source.push(packet(&big)), Err(SourceError::TooBig));
        for _ in 0..INBOX + 5 {
            source.push(packet(&[])).unwrap();
        }
        assert_eq!(source.stats().skipped, 5);
    }

    #[test]
    fn sons_curtos_nao_alocam_e_o_nono_espera_recusado() {
        let mut room = Room::new();
        let short: Arc<[f32]> = vec![0.01; BLOCK * CHANNELS + 6].into();
        for number in 0..8 {
            assert!(room.control.play(Clip::new(number, short.clone())));
        }
        assert!(!room.control.play(Clip::new(8, short.clone())));
        room.listen();
        assert!(room.control.ended().is_empty());
        room.listen();
        let ended = room.control.ended();
        assert_eq!(ended.len(), 8);
        assert!(ended.iter().all(Clip::played));
        assert!(room.listen()[96..].iter().all(|s| *s == 0.0));
    }

    #[test]
    fn cortar_um_som_desce_sem_estalo_e_deixa_os_outros() {
        let mut room = Room::new();
        let long: Arc<[f32]> = vec![0.2; BLOCK * CHANNELS * 200].into();
        room.control.play(Clip::new(1, long.clone()));
        room.control.play(Clip::new(2, long));
        room.listen();
        room.listen();
        room.control.cut(1);
        room.control.cut(1);
        room.control.cut(77);
        let mut heard = room.listen();
        heard.extend(room.listen());
        let jump = |pair: &[f32]| (pair[1] - pair[0]).abs();
        assert!(heard.windows(2).map(jump).fold(0.0, f32::max) < 0.01);
        assert!((heard[0] - 0.4).abs() < 0.01 && (heard[heard.len() - 1] - 0.2).abs() < 0.001);
        let ended = room.control.ended();
        assert_eq!(ended.len(), 1);
        assert!(ended[0].number == 1 && !ended[0].played());

        // Sem ninguém recolhendo os que acabaram, um cortado não volta a tocar.
        for number in 10..40 {
            room.control
                .play(Clip::new(number, vec![0.2; 48_000].into()));
            room.listen();
            room.control.cut(number);
            room.listen();
        }
        room.listen();
        let last = room.listen()[BLOCK];
        assert!((last - 0.2).abs() < 0.001, "{last}");
    }
}
