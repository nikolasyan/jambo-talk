//! Milhares de coisas ao acaso, na ordem que vierem: nada pode entrar em pânico, nada pode
//! ficar aberto sem ter como fechar, e nenhum menu pode sobrar sem a tela dona dele.
//!
//! Uma falha diz a semente e os últimos passos, e a mesma semente repete tudo.

#[allow(dead_code)]
#[path = "../examples/vitrine/scenes.rs"]
mod scenes;
#[allow(dead_code)]
#[path = "../examples/vitrine/stage.rs"]
mod stage;
#[allow(dead_code)]
#[path = "../examples/vitrine/world.rs"]
mod world;

use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::Arc,
};

use iced::{advanced::mouse::Button, Point};
use jambo_app::{
    problems::ProblemId,
    settings::{Quality, VoiceMode},
    tiles::TileKey,
    Action, Event, Hit, LinkFailure, LinkState, Screen, SoundOf, Video, View, Whose,
};
use jambo_core::{sounds::Which, Blob, CoreEvent};
use jambo_ui::{
    theme, Change, Dialog, GroupStep, Hand, Local, Menu, NameForm, Naming, OtherStep, Person,
    Select, Tab,
};

use self::{
    stage::Stage,
    world::{group, person, Fake, World},
};

/// Números ao acaso que se repetem com a mesma semente (xorshift).
struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }

    fn coin(&mut self) -> bool {
        self.below(2) == 0
    }

    fn pick<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
}

const IDS: [&str; 6] = ["eu", "bia", "leo", "caua", "jo", "ninguem"];
const NAMES: [&str; 8] = [
    "",
    "   ",
    "Ana",
    "👨‍👩‍👧‍👦👨‍👩‍👧‍👦👨‍👩‍👧‍👦",
    "مرحبا بالعالم هذا اسم طويل جدا",
    "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW",
    "a\nb\tc",
    "\u{202e}abc\u{200b}",
];

fn act(world: &mut World, action: Action) -> String {
    let what = format!("{action:?}");
    world.act(action);
    what
}

fn say(world: &mut World, local: Local) -> String {
    let what = format!("{local:?}");
    world.send(local);
    what
}

fn on(world: &mut World, event: Event) -> String {
    let what = format!("{event:?}");
    world.on(event);
    what
}

/// Faz uma coisa qualquer e diz qual foi.
fn step(w: &mut World, dice: &mut Dice) -> String {
    match dice.below(4) {
        0 => {
            let action = action(dice);
            act(w, action)
        }
        1 | 2 => {
            let local = local(dice);
            say(w, local)
        }
        _ => outside(w, dice),
    }
}

fn action(dice: &mut Dice) -> Action {
    let id = dice.pick(&IDS).to_owned();
    let channel = dice.pick(&["geral", "jogos", "filmes", "sumiu"]).to_owned();
    let kind = dice.pick(&[Video::Cam, Video::Screen]);
    let of = dice.pick(&[SoundOf::Voice, SoundOf::Screen]);
    match dice.below(24) {
        22 => Action::HearSound {
            which: dice.pick(&Which::ALL),
            from: dice.pick(&[Some(Whose::Mine), Some(Whose::Group), None]),
            volume: 1.0,
        },
        0 | 1 => Action::Join(channel),
        2 => Action::Leave,
        3 => Action::ToggleMute,
        4 => Action::ToggleDeafen,
        5 => Action::ToggleCam,
        6 => Action::ToggleScreen,
        7 => Action::Select(channel),
        8 => Action::ToggleExpanded,
        9 => Action::ToggleDivided,
        10 => Action::ToggleMembers,
        11 => Action::ToggleStrip,
        12 => Action::ToggleOnlySharing,
        13 => Action::ToggleBasket,
        14 => Action::OpenSettings,
        15 => Action::Show(dice.pick(&[View::Start, View::Diagnostics, View::Channels])),
        16 => Action::Watch {
            id,
            kind,
            on: dice.coin(),
        },
        17 => Action::OpenTile(TileKey { id, kind }),
        18 => Action::OpenPerson(id),
        19 => Action::SetVolume {
            id,
            of,
            volume: dice.pick(&[0.0, 1.0, 4.0, 99.0, -1.0]),
        },
        20 => Action::Restart,
        21 => Action::ToggleClean(id),
        _ => Action::ExportDiagnostics,
    }
}

fn local(dice: &mut Dice) -> Local {
    let id = dice.pick(&IDS).to_owned();
    let name = dice.pick(&NAMES).to_owned();
    let which = dice.pick(&Which::ALL);
    let whose = dice.pick(&[Whose::Group, Whose::Mine]);
    match dice.below(36) {
        33 => Local::PickSound(whose, which),
        34 => Local::DropSound(whose, which),
        35 => Local::PickPhoto,
        30 => Local::Open(Dialog::Member(id)),
        31 => Local::PickBanner,
        32 => Local::DropBanner,
        0 | 1 => Local::Escape,
        2 => Local::Step { back: dice.coin() },
        3 => Local::Blur,
        4 => Local::Alarm,
        5 => Local::Menu(menu(dice)),
        6 => Local::CloseMenu,
        7 => Local::Open(Dialog::Links {
            numbers: dice.coin(),
        }),
        8 => Local::Open(Dialog::Profile(Person {
            name,
            avatar: dice.coin().then(|| "foto:4".into()),
            banner: dice.coin().then(|| "banner:4".into()),
            motion: dice.coin().then(|| Blob::from(vec![4])),
            error: None,
        })),
        9 => Local::Open(Dialog::Name(NameForm {
            of: dice.pick(&[
                Naming::NewChannel,
                Naming::Group,
                Naming::Channel("jogos".into()),
            ]),
            name,
            deleting: dice.coin(),
        })),
        10 => Local::CloseDialog,
        11 => Local::CloseSettings,
        12 => Local::Name(name),
        13 => Local::Code(
            dice.pick(&["curto", "um-codigo-comprido-de-grupo", ""])
                .into(),
        ),
        14 => Local::AskCode,
        15 => Local::Submit,
        16 => Local::AskDelete,
        17 => Local::Delete,
        18 => Local::Retry(id),
        19 => Local::Tab(dice.pick(&Tab::ALL).0),
        20 => Local::Change(change(dice)),
        21 => Local::Record(dice.coin()),
        22 => dice.pick(&[Local::Apply, Local::ApplyAndClose]),
        23 => Local::Group(dice.pick(&[None, Some(GroupStep::Join), Some(GroupStep::Create)])),
        24 => Local::Go(dice.pick(&[View::Start, View::Diagnostics])),
        25 => Local::Share(dice.below(8) as u64),
        26 => Local::Other(
            dice.pick(&[None, Some(OtherStep::Code), Some(OtherStep::Forget)])
                .map(|s| ("codigo-guardado".into(), s)),
        ),
        27 => Local::EnterOther("codigo-guardado".into()),
        28 => Local::ForgetOther("codigo-guardado".into()),
        _ => Local::Hand(match dice.below(3) {
            0 => Hand::Grab(Point::new(1080.0, 650.0)),
            1 => Hand::Move(Point::new(600.0, 300.0)),
            _ => Hand::Release(Point::new(600.0, 300.0), dice.coin()),
        }),
    }
}

fn menu(dice: &mut Dice) -> Menu {
    match dice.below(4) {
        0 => Menu::CamQuality,
        1 => Menu::ScreenQuality,
        2 => Menu::Select(dice.pick(&[Select::Mic, Select::Speaker, Select::Cam])),
        _ => Menu::Volume {
            id: dice.pick(&IDS).into(),
            name: dice.pick(&NAMES).into(),
            of: dice.pick(&[SoundOf::Voice, SoundOf::Screen]),
            at: Point::new(500.0, 300.0),
        },
    }
}

fn change(dice: &mut Dice) -> Change {
    match dice.below(7) {
        6 => Change::GroupSounds(dice.coin()),
        0 => Change::Mic(dice.pick(&[None, Some("m1".to_owned()), Some("x".to_owned())])),
        1 => Change::Voice(VoiceMode::Apertar),
        2 => Change::Key("F9".into()),
        3 => Change::Jambos(dice.coin()),
        4 => Change::CamQuality(dice.pick(&Quality::ALL)),
        _ => Change::Noise(dice.coin()),
    }
}

/// O que vem de fora: a rede, as pessoas, os quadros e o tempo.
fn outside(w: &mut World, dice: &mut Dice) -> String {
    let id = dice.pick(&IDS).to_owned();
    let kind = dice.pick(&[Video::Cam, Video::Screen]);
    match dice.below(12) {
        0 => {
            let state = dice.pick(&[
                LinkState::Connecting,
                LinkState::Direct,
                LinkState::NeedsUpdate,
                LinkState::MineIsOld,
                LinkState::Failed(LinkFailure::Unreachable),
                LinkState::Failed(LinkFailure::OpenElsewhere),
            ]);
            let attempts = dice.below(4) as u32;
            on(
                w,
                Event::Link {
                    id,
                    state,
                    attempts,
                },
            )
        }
        1 => on(w, Event::LinkGone(id)),
        2 => {
            let on_now = dice.coin();
            on(
                w,
                Event::Video {
                    id,
                    kind,
                    on: on_now,
                },
            )
        }
        3 | 4 => people(w, dice),
        5 => {
            let hit = Hit {
                at: dice.pick(&IDS).into(),
                kind,
                x: dice.pick(&[0.2, 9.0, f32::NAN]),
                y: 0.4,
            };
            on(w, Event::Jambo { from: id, hit })
        }
        6 => {
            let size = dice.pick(&[(1, 1), (3, 5), (641, 481), (320, 180), (64, 2000)]);
            w.ui.slot(&id, kind).show(Arc::new(Fake::new(size)));
            format!("quadro de {id}, {kind:?}, {size:?}")
        }
        7 => {
            let id = dice.pick(ProblemId::ALL);
            on(w, Event::Problem(id))
        }
        8 if dice.below(6) == 0 => on(w, Event::NodeFailed("caiu".into())),
        8 => on(w, Event::Internet(dice.coin())),
        9 => {
            let all = [("geral", "Geral"), ("jogos", "Jogos"), ("filmes", "Filmes")];
            let few = 1 + dice.below(3);
            on(w, Event::Core(CoreEvent::Group(group(&all[..few]))))
        }
        10 => on(w, Event::WindowShown(dice.coin())),
        _ => {
            let ms = dice.pick(&[10, 600, 3000, 30_000]);
            w.run(ms);
            format!("passaram {ms} ms")
        }
    }
}

/// Gente que entra, sai, some e muda de canal.
fn people(w: &mut World, dice: &mut Dice) -> String {
    let id = dice.pick(&IDS);
    let (online, cam, screen) = (dice.coin(), dice.coin(), dice.coin());
    let channel = dice.pick(&[None, Some("geral"), Some("jogos")]);
    let gone = dice.below(10) == 0;
    w.people(|all| match all.iter().position(|m| m.id == id) {
        Some(at) if gone && !all[at].is_me => {
            all.remove(at);
        }
        Some(at) => {
            let who = &mut all[at];
            (who.cam, who.screen) = (cam, screen);
            if !who.is_me {
                who.online = online;
                who.channel = channel.map(str::to_owned);
            }
        }
        None => all.push(person(id, "Novo", channel)),
    });
    format!("{id} em {channel:?}, câmera {cam}, tela {screen}, foi embora {gone}")
}

/// O menu aberto, se não há mais onde ele apareça.
fn homeless(w: &World) -> Option<String> {
    let menu = w.ui.menu()?;
    let channels = w.app.screen() == Screen::Channels;
    let has_home = match menu {
        Menu::CamQuality | Menu::ScreenQuality => {
            channels && w.app.call.channel.as_deref() == Some(w.app.selected())
        }
        Menu::Select(_) => w.app.panel.open,
        Menu::Volume { .. } => channels,
    };
    (!has_home).then(|| format!("menu sem dono: {menu:?}"))
}

/// O que continua aberto depois de muito Esc.
fn stuck(w: &mut World) -> Option<String> {
    w.act(Action::Show(View::Channels));
    for _ in 0..12 {
        w.send(Local::Escape);
        if w.app.panel.open {
            // Com mudança nos Ajustes, o Esc pergunta: "Descartar".
            w.act(Action::CloseSettings);
        }
    }
    let open = [
        ("a janelinha", w.ui.dialog().is_some()),
        ("o menu", w.ui.menu().is_some()),
        ("os Ajustes", w.app.panel.open),
        ("a escolha da tela", w.app.call.picker.is_some()),
        ("o modo expandido", w.app.expanded()),
    ];
    let open: Vec<_> = open.iter().filter(|(_, on)| *on).map(|(n, _)| *n).collect();
    (!open.is_empty()).then(|| format!("não fecha: {}", open.join(", ")))
}

const STARTS: [&str; 7] = [
    "canais",
    "chamada-videos",
    "entrada",
    "ajustes-audio",
    "expandido",
    "expandido-cesta",
    "cesta",
];

fn play(seed: u64, steps: usize, mut stage: Option<&mut Stage>) {
    let mut dice = Dice::new(seed);
    let start = dice.pick(&STARTS);
    let found = scenes::ALL.iter().find(|(n, _)| *n == start);
    let mut w = found.expect("a cena existe").1();
    let mut log = vec![start.to_owned()];
    if let Some(stage) = &mut stage {
        stage.forget();
    }
    let fail = |log: &[String], what: &str| -> ! {
        let from = log.len().saturating_sub(12);
        panic!("semente {seed}: {what}\n{}", log[from..].join("\n"))
    };
    for i in 0..steps {
        match catch_unwind(AssertUnwindSafe(|| step(&mut w, &mut dice))) {
            Ok(what) => log.push(what),
            Err(_) => fail(&log, "pânico no passo seguinte a estes"),
        }
        if let Some(what) = homeless(&w) {
            fail(&log, &what);
        }
        match stage.as_mut().filter(|_| i % 3 == 0) {
            Some(stage) => {
                stage.frame(&mut w);
                stage.tasks(&mut w);
                if dice.below(4) == 0 {
                    let at = Point::new(dice.below(960) as f32, dice.below(560) as f32);
                    let button = dice.pick(&[Button::Left, Button::Left, Button::Right]);
                    stage.click_with(&mut w, at, button);
                    log.push(format!("{button:?} em {at:?}"));
                }
            }
            None => w.tasks.clear(),
        }
    }
    if let Some(stage) = &mut stage {
        stage.snap(&w, 1.0);
    }
    if let Some(what) = stuck(&mut w) {
        fail(&log, &what);
    }
}

#[test]
fn nada_fica_preso_por_mais_estranha_que_seja_a_ordem() {
    for seed in 1..200 {
        play(seed, 250, None);
    }
}

#[test]
fn desenhando_e_clicando_ao_acaso_tambem_nao() {
    let mut stage = Stage::new(theme::WINDOW_MIN).expect("uma placa de vídeo");
    for seed in 1000..1010 {
        play(seed, 150, Some(&mut stage));
    }
}
