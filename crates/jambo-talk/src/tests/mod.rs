//! O programa inteiro sem janela, com aparelhos, câmera, tela e Windows de mentira e a rede de
//! verdade, só em 127.0.0.1. Nada toca, nada grava, nada sai deste PC.

mod answers;
mod call;
mod order;

use std::{
    f32::consts::TAU,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::SeqCst},
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

use jambo_app::{
    net::WindowsPage, settings::Device, storage::Store, Action, KeyError, Screen, Video, View,
};
use jambo_core::{channels::GENERAL_ID, lab::Lab, Blob};
use jambo_media::{
    clock::{Clock, SystemClock},
    device::Direction,
    fake::{FakeCodec, FakeDevices},
    mic::Steps,
    pcm::{BLOCK, CHUNK_FRAMES, RATE},
};
use jambo_ui::{Photo, PhotoTrouble, SoundTrouble};
use jambo_video::{
    now_us, pattern::bars, Engine, Frame, Gpu, Graphics, Image, Next, Pixels, Size, Source, Target,
    VideoError,
};

use crate::{
    capture::{Eyes, Sight},
    comeback::Back,
    mail::mail,
    net::Dial,
    outside::{Board, OnKey, Pc},
    program::{Order, Program, Setup},
    sound::Kit,
};

/// O bastante pra um PC ocupado. No normal, tudo leva poucos segundos.
const PATIENCE: Duration = Duration::from_secs(60);
/// O atraso de som que uma placa de verdade ainda guarda.
const LATE: Duration = Duration::from_millis(200);
/// O som calado tem que durar isto, e começar em até `SOON`.
const HUSH: Duration = Duration::from_millis(500);
const SOON: Duration = Duration::from_secs(2);
const CODE: &str = "codigo-de-teste-do-jambo";

/// Os tons cabem certinho em 10 ms, e nenhum aviso do app chega perto deles.
const VOICE: usize = 2_000;
const NOISE: usize = 3_000;
const QUIET: f32 = 0.005;

fn tone(hz: usize, at: usize) -> f32 {
    0.3 * (TAU * hz as f32 * at as f32 / RATE as f32).sin()
}

/// Quanto há deste tom em 10 ms de som estéreo.
fn strength(sound: &[f32], hz: usize) -> f32 {
    let (mut re, mut im) = (0.0, 0.0);
    for (i, frame) in sound.as_chunks::<2>().0.iter().enumerate() {
        let angle = TAU * hz as f32 * i as f32 / RATE as f32;
        re += frame[0] * angle.cos();
        im += frame[0] * angle.sin();
    }
    (re * re + im * im).sqrt() * 2.0 / BLOCK as f32
}

/// O PC em volta do programa: alguém fala no microfone, a caixa toca, a tela faz barulho.
#[derive(Default)]
struct Room {
    devices: FakeDevices,
    talking: AtomicBool,
    noisy: AtomicBool,
    stop: AtomicBool,
    /// O que a caixa tocou agora há pouco, vezes 1.000: a voz e o som da tela.
    voice: AtomicU32,
    screen: AtomicU32,
}

impl Room {
    fn open() -> Arc<Self> {
        let room = Arc::new(Self::default());
        room.devices.plug(Direction::Input, "mic");
        room.devices.plug(Direction::Output, "caixa");
        let theirs = room.clone();
        std::thread::spawn(move || theirs.live());
        room
    }

    /// De 10 em 10 ms, como uma placa de som.
    fn live(&self) {
        let mut due = Instant::now();
        for turn in 0_usize.. {
            if self.stop.load(SeqCst) {
                return;
            }
            due += Duration::from_millis(10);
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            // Com o PC cheio, o som atrasado se perde, como num microfone de verdade: mandar tudo
            // de uma vez parece abuso pra quem recebe, que fecha a conexão.
            if due.elapsed() > LATE {
                due = Instant::now();
            }
            let at = SystemClock.now();
            let talking = self.talking.load(SeqCst);
            let said: Vec<f32> = (0..BLOCK)
                .map(|i| if talking { tone(VOICE, i) } else { 0.0 })
                .collect();
            self.devices.speak("mic", &said, at);
            let heard = self.devices.listen("caixa", BLOCK, at);
            for (hz, kept) in [(VOICE, &self.voice), (NOISE, &self.screen)] {
                kept.store((strength(&heard, hz) * 1_000.0) as u32, SeqCst);
            }
            if turn % 2 == 0 && self.noisy.load(SeqCst) {
                let chunk: Vec<i16> = (0..CHUNK_FRAMES)
                    .flat_map(|i| [(tone(NOISE, i) * 32_767.0) as i16; 2])
                    .collect();
                self.devices.screen(&chunk, at);
            }
        }
    }

    fn hears(&self, hz: usize) -> bool {
        let kept = match hz {
            VOICE => &self.voice,
            _ => &self.screen,
        };
        kept.load(SeqCst) as f32 / 1_000.0 > QUIET * 4.0
    }
}

/// Uma câmera e uma tela que não existem.
#[derive(Default)]
struct Sights {
    /// Câmeras abertas agora, e o máximo de uma vez.
    cameras: Arc<AtomicU32>,
    most: Arc<AtomicU32>,
    broken: Arc<AtomicBool>,
    /// Quantas vezes uma câmera ou tela já abriu.
    opened: Arc<AtomicU32>,
    /// Quanto o Windows demora pra listar as câmeras, em ms, e quantas vezes já pediram.
    slow: AtomicU64,
    lists: AtomicU32,
}

struct Lens {
    due: Instant,
    fps: u32,
    step: u32,
    camera: Option<Arc<AtomicU32>>,
    open: bool,
    most: Arc<AtomicU32>,
    broken: Arc<AtomicBool>,
    opened: Arc<AtomicU32>,
}

fn picture(step: u32) -> Arc<Pixels> {
    static READY: OnceLock<Vec<Arc<Pixels>>> = OnceLock::new();
    let make = |step| Arc::new(bars(Size::new(320, 180), step));
    let ready = READY.get_or_init(|| (0..6).map(make).collect());
    ready[step as usize % ready.len()].clone()
}

impl Source for Lens {
    fn open(&mut self, _: &Gpu) -> Result<(), VideoError> {
        if self.broken.load(SeqCst) {
            return Err(VideoError::CameraBusy);
        }
        if let Some(open) = &self.camera {
            self.most.fetch_max(open.fetch_add(1, SeqCst) + 1, SeqCst);
        }
        self.open = true;
        self.opened.fetch_add(1, SeqCst);
        Ok(())
    }

    fn tune(&mut self, _: Size, fps: u32) {
        self.fps = fps.max(1);
    }

    fn next(&mut self, patience: Duration) -> Result<Next, VideoError> {
        let left = self.due.saturating_duration_since(Instant::now());
        std::thread::sleep(left.min(patience));
        if left > patience {
            return Ok(Next::Same);
        }
        self.due = Instant::now() + Duration::from_secs(1) / self.fps;
        self.step += 1;
        Ok(Next::Frame(Frame {
            image: Image::Memory(picture(self.step)),
            time_us: now_us(),
        }))
    }
}

impl Drop for Lens {
    fn drop(&mut self) {
        if let Some(open) = self.camera.as_ref().filter(|_| self.open) {
            // Uma câmera de verdade demora pra soltar.
            std::thread::sleep(Duration::from_millis(200));
            open.fetch_sub(1, SeqCst);
        }
    }
}

impl Sights {
    fn lens(&self, camera: bool) -> Box<dyn Source> {
        Box::new(Lens {
            due: Instant::now(),
            fps: 30,
            step: 0,
            open: false,
            camera: camera.then(|| self.cameras.clone()),
            most: self.most.clone(),
            broken: self.broken.clone(),
            opened: self.opened.clone(),
        })
    }
}

impl Eyes for Sights {
    fn cameras(&self) -> Result<Vec<Device>, String> {
        self.lists.fetch_add(1, SeqCst);
        std::thread::sleep(Duration::from_millis(self.slow.load(SeqCst)));
        Ok(vec![Device {
            id: "cam".into(),
            name: "Câmera de mentira".into(),
        }])
    }

    fn camera(&self, _: Option<String>) -> Box<dyn Source> {
        self.lens(true)
    }

    fn sights(&self) -> Result<Vec<Sight>, String> {
        Ok(vec![Sight {
            name: "Tela inteira".into(),
            target: Target::Monitor(1),
        }])
    }

    fn screen(&self, _: Target) -> Box<dyn Source> {
        self.lens(false)
    }

    fn thumbnail(&self, _: &Graphics, _: Target) -> Option<Photo> {
        Photo::new(1, 1, vec![9; 4])
    }
}

/// Um Windows que só anota o que pediram.
#[derive(Default)]
struct FakePc {
    broken: AtomicBool,
    copied: Mutex<Vec<String>>,
    exported: Mutex<Vec<(String, Vec<String>)>>,
    key: Arc<Mutex<Option<OnKey>>>,
}

impl FakePc {
    fn answer(&self) -> Result<(), String> {
        match self.broken.load(SeqCst) {
            true => Err("quebrado de propósito".into()),
            false => Ok(()),
        }
    }
}

struct FakeBoard(Arc<Mutex<Option<OnKey>>>);

impl Board for FakeBoard {
    fn hold(&self, _: &str) -> Result<(), KeyError> {
        Ok(())
    }

    fn release(&self) -> Result<(), String> {
        Ok(())
    }

    fn check(&self) {
        if let Some(say) = &*self.0.lock().unwrap() {
            say(true);
        }
    }
}

impl Pc for FakePc {
    fn copy(&self, text: &str) -> Result<(), String> {
        self.copied.lock().unwrap().push(text.into());
        self.answer()
    }

    fn pick_photo(&self) -> Result<Option<(String, Photo, Option<Blob>)>, PhotoTrouble> {
        self.answer()
            .map(|()| None)
            .map_err(|_| PhotoTrouble::TooBig)
    }

    fn pick_banner(&self) -> Result<Option<(String, Photo)>, PhotoTrouble> {
        self.pick_photo().map(|_| None)
    }

    fn pick_sound(&self) -> Result<Option<Blob>, SoundTrouble> {
        self.answer()
            .map(|()| None)
            .map_err(|_| SoundTrouble::Silent)
    }

    fn open_logs(&self, _: &Path) -> Result<(), String> {
        self.answer()
    }

    fn open_page(&self, _: WindowsPage) -> Result<(), String> {
        self.answer()
    }

    fn export(&self, _: &Path, summary: &str, secrets: &[&str]) -> Result<String, String> {
        let secrets = secrets.iter().map(|s| (*s).to_owned()).collect();
        self.exported
            .lock()
            .unwrap()
            .push((summary.into(), secrets));
        self.answer().map(|()| "diagnostico.zip".into())
    }

    fn board(&self, on_key: OnKey) -> Result<Box<dyn Board>, KeyError> {
        self.answer().map_err(|_| KeyError::Taken)?;
        *self.key.lock().unwrap() = Some(on_key);
        Ok(Box::new(FakeBoard(self.key.clone())))
    }
}

fn dial(lab: &Lab) -> Dial {
    let lab = lab.clone();
    Arc::new(move |config| {
        let lab = lab.clone();
        Box::pin(async move { lab.start(config).await.map_err(|e| e.to_string()) })
    })
}

/// Um PC inteiro, com o programa aberto.
struct Desk {
    program: Option<Program>,
    room: Arc<Room>,
    sights: Arc<Sights>,
    pc: Arc<FakePc>,
    rung: Arc<AtomicU64>,
    seen: u64,
    orders: Vec<Order>,
    id: String,
}

impl Drop for Desk {
    fn drop(&mut self) {
        self.room.stop.store(true, SeqCst);
        // Um teste que falhou não precisa esperar a despedida.
        if let Some(program) = self.program.take() {
            program.vanish();
        }
    }
}

impl Desk {
    fn open(dir: &Path, dial: Dial, back: Option<Back>) -> Self {
        // Pra investigar uma falha: `JAMBO_LOG=1` com `--nocapture`.
        static LOG: OnceLock<Option<jambo_pc::logs::LogGuard>> = OnceLock::new();
        if std::env::var_os("JAMBO_LOG").is_some() {
            LOG.get_or_init(|| jambo_pc::logs::init(dir));
        }
        let room = Room::open();
        let sights = Arc::new(Sights::default());
        let pc = Arc::new(FakePc::default());
        let rung = Arc::new(AtomicU64::new(1));
        let ring = rung.clone();
        let (mail, inbox) = mail(move || {
            ring.fetch_add(1, SeqCst);
        });
        let (store, loaded) = Store::open(dir, &dir.join("sem-webview"));
        let setup = Setup {
            version: "9.9.9",
            data_dir: PathBuf::from(dir),
            store,
            loaded,
            dial,
            kit: Kit {
                devices: Arc::new(room.devices.clone()),
                codec: Arc::new(FakeCodec),
                clock: Arc::new(SystemClock),
                steps: Steps::default,
            },
            eyes: sights.clone(),
            graphics: Arc::new(Graphics::new()),
            engine: Engine::Processor,
            pc: pc.clone(),
            updater: Err("sem atualização nos testes".into()),
            problems: Vec::new(),
            back,
        };
        Self {
            program: Some(Program::start(setup, mail, inbox).unwrap()),
            room,
            sights,
            pc,
            rung,
            seen: 0,
            orders: Vec::new(),
            id: String::new(),
        }
    }

    fn program(&mut self) -> &mut Program {
        self.program.as_mut().unwrap()
    }

    fn app(&self) -> &jambo_app::App {
        &self.program.as_ref().unwrap().app
    }

    /// Faz a vez da thread das telas.
    fn turn(&mut self) {
        let rung = self.rung.load(SeqCst);
        if std::mem::replace(&mut self.seen, rung) != rung {
            let program = self.program();
            program.collect();
            drop(program.take_tasks());
            let orders = std::mem::take(&mut program.orders);
            self.orders.extend(orders);
        }
        if self.id.is_empty() {
            self.id = self.app().profile.id.clone();
        }
    }

    fn act(&mut self, action: Action) {
        self.program().act(action);
        // Como na janela: cada mensagem termina com as telas acertadas.
        self.program().collect();
    }

    fn has_picture(&mut self, of: &str, kind: Video) -> bool {
        self.app().call.has_picture(of, kind) && !self.program().ui.slot(of, kind).is_empty()
    }
}

/// Anda os programas até isto valer.
fn until<const N: usize>(
    what: &str,
    mut desks: [&mut Desk; N],
    mut done: impl FnMut(&mut [&mut Desk; N]) -> bool,
) {
    let limit = Instant::now() + PATIENCE;
    loop {
        for desk in &mut desks {
            desk.turn();
        }
        if done(&mut desks) {
            return;
        }
        if Instant::now() > limit {
            for desk in &desks {
                let app = desk.app();
                eprintln!(
                    "{}: {:?} {:?} {:?} {:?} câmera {:?} tela {:?} {:?} avisos {:?}",
                    desk.id,
                    app.phase,
                    app.form,
                    app.call.channel,
                    app.call.error,
                    app.call.cam,
                    app.call.screen,
                    app.call.links,
                    app.alerts()
                );
            }
            panic!("não aconteceu: {what}");
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Passa um tempo com tudo andando, e isto valendo o tempo todo.
fn during<const N: usize>(
    what: &str,
    time: Duration,
    desks: [&mut Desk; N],
    mut holds: impl FnMut(&mut [&mut Desk; N]) -> bool,
) {
    let end = Instant::now() + time;
    until(what, desks, |desks| {
        assert!(holds(desks), "não durou: {what}");
        Instant::now() >= end
    });
}

/// O som cala logo e continua calado. Um silêncio curto não conta: com o PC cheio, a voz tem
/// buracos, e a que já estava a caminho chega depois do pedido.
fn hush<const N: usize>(
    what: &str,
    desks: [&mut Desk; N],
    mut heard: impl FnMut(&mut [&mut Desk; N]) -> bool,
) {
    let asked = Instant::now();
    let mut last = asked;
    until(what, desks, |desks| {
        if heard(desks) {
            last = Instant::now();
        }
        let late = last - asked;
        assert!(late < SOON, "ainda se ouve depois de {late:?}: {what}");
        last.elapsed() >= HUSH
    });
    eprintln!("{what}: calou em {:?}", last - asked);
}

fn start(desk: &mut Desk, name: &str) {
    until("ligar a rede", [desk], |[desk]| !desk.id.is_empty());
    desk.act(Action::Start {
        name: name.into(),
        avatar: None,
        motion: None,
        code: CODE.into(),
    });
    // Depois do código vem o teste da conexão.
    until("entrar no grupo", [desk], |[desk]| {
        desk.app().screen() == Screen::Diagnostics
    });
    desk.act(Action::Show(View::Channels));
}

fn is_linked(desk: &Desk, to: &str) -> bool {
    let link = desk.app().call.links.get(to);
    link.is_some_and(|link| link.is_up())
}

/// Dois PCs no mesmo canal, ligados um no outro.
fn two(dirs: [&Path; 2], lab: &Lab) -> (Desk, Desk) {
    let mut ana = Desk::open(dirs[0], dial(lab), None);
    let mut bia = Desk::open(dirs[1], dial(lab), None);
    start(&mut ana, "Ana");
    start(&mut bia, "Bia");
    ana.act(Action::Join(GENERAL_ID.into()));
    bia.act(Action::Join(GENERAL_ID.into()));
    let (a, b) = (ana.id.clone(), bia.id.clone());
    until("um achar o outro", [&mut ana, &mut bia], |[ana, bia]| {
        is_linked(ana, &b) && is_linked(bia, &a)
    });
    (ana, bia)
}
