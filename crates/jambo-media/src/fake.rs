//! Aparelhos, compressão e relógio de mentira, pra testar sem placa de som nem barulho.
//! O programa final não usa nada daqui.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex, MutexGuard, PoisonError,
};

use crate::{
    clock::Clock,
    codec::{Codec, CodecError, Damaged, Decoder, Encoder, Kind},
    device::{Device, DeviceError, DeviceId, Devices, Direction, Feed, Fill, ScreenFeed, Stream},
    loopback::Source,
    pcm::{CHANNELS, PACKET},
};

/// Um relógio que só anda quando mandam.
#[derive(Default)]
pub struct FakeClock(AtomicU64);

impl FakeClock {
    pub fn advance(&self, micros: u64) {
        self.0.fetch_add(micros, Ordering::Relaxed);
    }

    pub fn set(&self, micros: u64) {
        self.0.store(micros, Ordering::Relaxed);
    }
}

impl Clock for FakeClock {
    fn now(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// Uma compressão que quase não estraga o som: 8 bits por amostra. Em estéreo, manda
/// uma amostra sim, outra não, pra caber no pacote.
pub struct FakeCodec;

/// Quadros que cada amostra mandada representa.
const fn stride(channels: usize) -> usize {
    channels
}

/// Mais degraus perto do silêncio, como na telefonia (lei mu).
fn squeeze(sample: f32) -> u8 {
    let level = (1.0 + 255.0 * sample.abs().min(1.0)).ln() / 256_f32.ln();
    (level * 127.0).round() as u8 | if sample < 0.0 { 128 } else { 0 }
}

fn stretch(byte: u8) -> f32 {
    let level = (256_f32.powf(f32::from(byte & 127) / 127.0) - 1.0) / 255.0;
    if byte & 128 != 0 {
        -level
    } else {
        level
    }
}

struct FakeEncoder(usize);

impl Encoder for FakeEncoder {
    fn encode(&mut self, pcm: &[f32], out: &mut [u8]) -> Result<usize, CodecError> {
        let channels = self.0;
        let kept = pcm
            .chunks_exact(channels)
            .step_by(stride(channels))
            .flatten();
        let mut size = 0;
        for (byte, sample) in out.iter_mut().zip(kept) {
            *byte = squeeze(*sample);
            size += 1;
        }
        Ok(size)
    }
}

struct FakeDecoder {
    channels: usize,
    last: Box<[f32]>,
    /// O disfarce anterior foi de trás pra frente.
    backwards: bool,
}

impl Decoder for FakeDecoder {
    fn decode(&mut self, data: &[u8], out: &mut [f32]) -> Result<(), Damaged> {
        let (channels, stride) = (self.channels, stride(self.channels));
        if data.len() != PACKET / stride * channels || out.len() != PACKET * channels {
            return Err(Damaged);
        }
        for (i, sample) in out.iter_mut().enumerate() {
            let (frame, channel) = (i / channels, i % channels);
            let at = frame / stride;
            let next = (at + 1).min(PACKET / stride - 1);
            let get = |at: usize| stretch(data[at * channels + channel]);
            let part = (frame % stride) as f32 / stride as f32;
            *sample = get(at) + (get(next) - get(at)) * part;
        }
        self.last.copy_from_slice(out);
        self.backwards = false;
        Ok(())
    }

    /// Repete o último pacote de trás pra frente, e depois no sentido certo: assim o som
    /// não dá salto.
    fn conceal(&mut self, _next: Option<&[u8]>, out: &mut [f32]) -> Result<(), Damaged> {
        self.backwards = !self.backwards;
        let from = self.last.chunks_exact(self.channels);
        let to = out.chunks_exact_mut(self.channels);
        if self.backwards {
            to.zip(from.rev())
                .for_each(|(to, from)| to.copy_from_slice(from));
        } else {
            to.zip(from).for_each(|(to, from)| to.copy_from_slice(from));
        }
        Ok(())
    }

    fn reset(&mut self) {
        self.last.fill(0.0);
        self.backwards = false;
    }
}

impl Codec for FakeCodec {
    fn encoder(&self, kind: Kind) -> Result<Box<dyn Encoder>, CodecError> {
        Ok(Box::new(FakeEncoder(kind.channels())))
    }

    fn decoder(&self, kind: Kind) -> Result<Box<dyn Decoder>, CodecError> {
        Ok(Box::new(FakeDecoder {
            channels: kind.channels(),
            last: vec![0.0; PACKET * kind.channels()].into(),
            backwards: false,
        }))
    }
}

/// Um PC de mentira, com aparelhos que somem, voltam e recusam.
#[derive(Clone, Default)]
pub struct FakeDevices(Arc<Mutex<World>>);

#[derive(Default)]
struct World {
    list: Vec<(Direction, Device)>,
    defaults: Vec<(Direction, DeviceId)>,
    refused: Vec<(DeviceId, DeviceError)>,
    no_loopback: Option<DeviceError>,
    no_screen: Option<String>,
    /// Os que vão no ouvido.
    in_ear: Vec<DeviceId>,
    open: Vec<Opened>,
    next: u64,
    /// Som de outro programa na caixa, além do nosso.
    other: f32,
}

struct Opened {
    number: u64,
    /// `None` é a captura da tela.
    id: Option<DeviceId>,
    job: Job,
    failure: Arc<Mutex<Option<DeviceError>>>,
}

enum Job {
    Input(Feed),
    Output(Fill),
    Loopback(Feed),
    Screen(Source, ScreenFeed),
}

struct FakeStream {
    world: FakeDevices,
    number: u64,
    failure: Arc<Mutex<Option<DeviceError>>>,
}

impl Stream for FakeStream {
    fn failure(&self) -> Option<DeviceError> {
        lock(&self.failure).clone()
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        let mut world = self.world.world();
        let gone = world.open.iter().position(|o| o.number == self.number);
        let gone = gone.map(|i| world.open.remove(i));
        // Solta o que estava lá dentro só depois de destrancar.
        drop(world);
        drop(gone);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FakeDevices {
    fn world(&self) -> MutexGuard<'_, World> {
        lock(&self.0)
    }

    /// Conecta um aparelho. O primeiro de cada tipo vira o padrão.
    pub fn plug(&self, direction: Direction, id: &str) {
        let mut world = self.world();
        let device = Device {
            id: DeviceId(id.into()),
            name: format!("Aparelho {id}"),
        };
        if !world.list.iter().any(|(d, _)| *d == direction) {
            world.defaults.push((direction, device.id.clone()));
        }
        world.list.push((direction, device));
    }

    /// Desconecta: quem estava aberto nele cai, e outro vira o padrão.
    pub fn unplug(&self, id: &str) {
        let mut world = self.world();
        world.list.retain(|(_, d)| d.id.0 != id);
        world.defaults.retain(|(_, d)| d.0 != id);
        for direction in [Direction::Input, Direction::Output] {
            let has = world.defaults.iter().any(|(d, _)| *d == direction);
            let first = world.list.iter().find(|(d, _)| *d == direction).cloned();
            if let (false, Some((_, device))) = (has, first) {
                world.defaults.push((direction, device.id));
            }
        }
        for open in world.open.iter().filter(|o| is(&o.id, id)) {
            *lock(&open.failure) = Some(DeviceError::Gone);
        }
    }

    /// Quem está aberto nele cai, mas ele continua na lista.
    pub fn drop_open(&self, id: &str) {
        for open in self.world().open.iter().filter(|o| is(&o.id, id)) {
            *lock(&open.failure) = Some(DeviceError::Gone);
        }
    }

    pub fn set_default(&self, direction: Direction, id: &str) {
        let mut world = self.world();
        world.defaults.retain(|(d, _)| *d != direction);
        world.defaults.push((direction, DeviceId(id.into())));
    }

    /// Passa a recusar esse aparelho com este erro. `None` volta a aceitar.
    pub fn refuse(&self, id: &str, error: Option<DeviceError>) {
        let mut world = self.world();
        world.refused.retain(|(d, _)| d.0 != id);
        world
            .refused
            .extend(error.map(|error| (DeviceId(id.into()), error)));
    }

    /// Só a escuta da caixa cai; a saída continua.
    pub fn drop_loopback(&self) {
        for open in &self.world().open {
            if let Job::Loopback(_) = open.job {
                *lock(&open.failure) = Some(DeviceError::Gone);
            }
        }
    }

    pub fn refuse_loopback(&self, error: Option<DeviceError>) {
        self.world().no_loopback = error;
    }

    /// Essa saída é um fone.
    pub fn set_headphones(&self, id: &str) {
        self.world().in_ear.push(DeviceId(id.into()));
    }

    pub fn refuse_screen(&self, error: Option<String>) {
        self.world().no_screen = error;
    }

    /// Outro programa passa a tocar isto na mesma caixa de som.
    pub fn set_other_program(&self, sample: f32) {
        self.world().other = sample;
    }

    /// O microfone `id` ouviu isto.
    pub fn speak(&self, id: &str, samples: &[f32], at: u64) {
        for open in &mut self.world().open {
            if let (true, Job::Input(feed)) = (is(&open.id, id), &mut open.job) {
                feed(samples, at);
            }
        }
    }

    /// A caixa `id` pede `frames`. Devolve o que ela tocaria, em estéreo; vazio se ninguém
    /// abriu ela.
    pub fn listen(&self, id: &str, frames: usize, at: u64) -> Vec<f32> {
        let mut world = self.world();
        let other = world.other;
        let mut heard = Vec::new();
        for open in world.open.iter_mut().filter(|o| is(&o.id, id)) {
            if let Job::Output(fill) = &mut open.job {
                let mut out = vec![0.0; frames * CHANNELS];
                fill(&mut out);
                heard.resize(out.len(), 0.0);
                heard.iter_mut().zip(out).for_each(|(sum, s)| *sum += s);
            }
        }
        let all: Vec<f32> = heard
            .as_chunks::<CHANNELS>()
            .0
            .iter()
            .map(|frame| frame.iter().sum::<f32>() / CHANNELS as f32 + other)
            .collect();
        for open in world.open.iter_mut().filter(|o| is(&o.id, id)) {
            if let Job::Loopback(feed) = &mut open.job {
                feed(&all, at);
            }
        }
        heard
    }

    /// O PC tocou isto, e a captura da tela pegou. Devolve `false` se ninguém captura.
    pub fn screen(&self, chunk: &[i16], at: u64) -> bool {
        let mut going = false;
        for open in &mut self.world().open {
            if let Job::Screen(_, feed) = &mut open.job {
                going |= feed(chunk, at);
            }
        }
        going
    }

    /// De quem é o som que a tela captura agora.
    pub fn screen_source(&self) -> Option<Source> {
        self.world().open.iter().find_map(|o| match o.job {
            Job::Screen(source, _) => Some(source),
            _ => None,
        })
    }

    /// Os aparelhos abertos agora, sem contar a referência do eco.
    pub fn open(&self) -> Vec<String> {
        let world = self.world();
        let ours = world
            .open
            .iter()
            .filter(|o| matches!(o.job, Job::Input(_) | Job::Output(_)));
        ours.filter_map(|o| o.id.as_ref().map(|id| id.0.clone()))
            .collect()
    }

    fn start(&self, id: Option<&DeviceId>, job: Job) -> Result<Box<dyn Stream>, DeviceError> {
        let mut world = self.world();
        if let Some(id) = id {
            if let Some((_, error)) = world.refused.iter().find(|(d, _)| d == id) {
                return Err(error.clone());
            }
            if !world.list.iter().any(|(_, d)| d.id == *id) {
                return Err(DeviceError::Gone);
            }
        }
        world.next += 1;
        let (number, failure) = (world.next, Arc::new(Mutex::new(None)));
        world.open.push(Opened {
            number,
            id: id.cloned(),
            job,
            failure: failure.clone(),
        });
        Ok(Box::new(FakeStream {
            world: self.clone(),
            number,
            failure,
        }))
    }
}

fn is(open: &Option<DeviceId>, id: &str) -> bool {
    open.as_ref().is_some_and(|open| open.0 == id)
}

impl Devices for FakeDevices {
    fn is_headphones(&self, id: &DeviceId) -> bool {
        self.world().in_ear.contains(id)
    }

    fn list(&self, direction: Direction) -> Result<Vec<Device>, DeviceError> {
        let world = self.world();
        let of = world.list.iter().filter(|(d, _)| *d == direction);
        Ok(of.map(|(_, device)| device.clone()).collect())
    }

    fn default_id(&self, direction: Direction) -> Result<Option<DeviceId>, DeviceError> {
        let world = self.world();
        let of = world.defaults.iter().find(|(d, _)| *d == direction);
        Ok(of.map(|(_, id)| id.clone()))
    }

    fn open_input(&self, id: &DeviceId, feed: Feed) -> Result<Box<dyn Stream>, DeviceError> {
        self.start(Some(id), Job::Input(feed))
    }

    fn open_output(&self, id: &DeviceId, fill: Fill) -> Result<Box<dyn Stream>, DeviceError> {
        self.start(Some(id), Job::Output(fill))
    }

    fn open_loopback(&self, id: &DeviceId, feed: Feed) -> Result<Box<dyn Stream>, DeviceError> {
        if let Some(error) = &self.world().no_loopback {
            return Err(error.clone());
        }
        self.start(Some(id), Job::Loopback(feed))
    }

    fn open_screen(&self, source: Source, feed: ScreenFeed) -> Result<Box<dyn Stream>, String> {
        if let Some(error) = &self.world().no_screen {
            return Err(error.clone());
        }
        self.start(None, Job::Screen(source, feed))
            .map_err(|e| e.to_string())
    }
}
