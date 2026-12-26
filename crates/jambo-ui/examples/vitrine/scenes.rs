//! As telas da vitrine, cada uma com o `App` no estado que ela mostra.

use iced::Point;
use jambo_app::{
    problems::ProblemId,
    settings::{Prefs, VoiceMode},
    *,
};
use jambo_core::{
    sounds::{SoundPick, SoundsView, Which},
    Blob, CoreEvent, MemberView, NetStatus,
};
use jambo_ui::{
    Answer, Change, Dialog, GroupStep, Hand, Local, Menu, Message, NameForm, Naming, OtherStep,
    Person, PhotoTrouble, SoundTrouble, Tab,
};

use super::world::{group, person, profile, report, World};

type Scene = (&'static str, fn() -> World);

/// Você no Geral com mais `n` pessoas: `p00`, `p01`...
#[allow(dead_code)] // Só os testes usam.
pub fn crowd(n: usize, prefs: Prefs) -> World {
    let mut all = vec![person("eu", "Nikolas", None)];
    all.extend((0..n).map(|i| {
        let (id, name) = (format!("p{i:02}"), format!("Pessoa {i:02}"));
        person(&id, &name, Some("geral"))
    }));
    let me = profile(Some("Nikolas"), Some("codigo-de-exemplo"));
    let mut w = World::ready(prefs, me, group(&[("geral", "Geral")]), all);
    w.act(Action::Select("geral".into()));
    w.enter("geral");
    w
}

pub const ALL: &[Scene] = &[
    ("carregando", || World::closed(still())),
    ("erro-fatal", || {
        let mut w = World::closed(still());
        w.on(Event::NodeFailed("acesso negado (os error 5)".into()));
        w
    }),
    ("erro-fatal-no-meio", || {
        let mut w = call();
        w.on(Event::NodeFailed("a rede do app parou".into()));
        w.act(Action::ExportDiagnostics);
        w.on(Event::Exported(Ok("jambo-talk-diagnostico.txt".into())));
        w
    }),
    ("erro-fatal-sem-exportar", || {
        let mut w = World::closed(still());
        w.on(Event::NodeFailed("acesso negado (os error 5)".into()));
        w.act(Action::ExportDiagnostics);
        w.on(Event::Exported(Err(
            "O Windows não deixou gravar o arquivo".into(),
        )));
        w
    }),
    ("avisos-de-dois-pcs", || {
        let mut w = call();
        w.link_state("leo", LinkState::Failed(LinkFailure::OpenElsewhere));
        w.on(Event::Problem(ProblemId::OpenTwice));
        w.on(Event::Problem(ProblemId::SelfTwice));
        w
    }),
    ("avisos-de-volta", || {
        let mut w = call();
        w.on(Event::Problem(ProblemId::CameBack));
        w.on(Event::Problem(ProblemId::CameBackOut));
        w
    }),
    ("entrada", || start(None, None)),
    ("entrada-criada", || {
        let mut w = start(None, None);
        w.send(Local::Name("Nikolas".into()));
        w.send(Local::AskCode);
        w
    }),
    ("diagnostico", || {
        let mut w = lobby();
        w.act(Action::Show(View::Diagnostics));
        w
    }),
    ("diagnostico-porem", || {
        let mut w = lobby();
        let mut slow = report(NetStatus::Searching);
        (slow.dht, slow.dht_nodes) = (jambo_core::CheckState::Failed, 0);
        slow.neighbors = 0;
        w.on(Event::Core(CoreEvent::Report(slow)));
        w.act(Action::Show(View::Diagnostics));
        w
    }),
    ("diagnostico-ruim", || {
        let mut w = lobby();
        let mut bad = report(NetStatus::Offline);
        bad.relay = jambo_core::CheckState::Failed;
        bad.dht = jambo_core::CheckState::Failed;
        bad.dht_nodes = 0;
        bad.neighbors = 0;
        bad.retry_in_secs = Some(12);
        bad.last_error = Some("timed out".into());
        w.on(Event::Core(CoreEvent::Report(bad)));
        w.act(Action::Show(View::Diagnostics));
        w
    }),
    ("canais", lobby),
    ("canais-vazio", || {
        let mut w = lobby();
        w.act(Action::Select("filmes".into()));
        w
    }),
    ("canais-membros-fechados", || {
        let mut w = lobby();
        w.act(Action::ToggleMembers);
        w
    }),
    ("chamada", call),
    ("chamada-sozinho", || {
        let mut w = lobby();
        w.enter("filmes");
        w
    }),
    ("chamada-ligando", || {
        let mut w = call();
        w.link("bia", LinkState::Connecting, 0);
        w.link_fails("leo");
        w.act(Action::ToggleMute);
        w
    }),
    ("chamada-versao-velha-aqui", || {
        let mut w = call();
        w.link("leo", LinkState::MineIsOld, 0);
        w
    }),
    ("chamada-versao-velha", || {
        let mut w = call();
        w.link("leo", LinkState::NeedsUpdate, 0);
        w.people(|all| all.iter_mut().for_each(|m| m.screen = m.id == "bia"));
        w.run(500);
        w.on(Event::Unreadable {
            id: "bia".into(),
            kind: Video::Screen,
            on: true,
        });
        w
    }),
    ("chamada-carregador", || {
        let mut prefs = still();
        prefs.fancy_loader = true;
        let mut w = call_with(prefs);
        w.link("bia", LinkState::Connecting, 0);
        w.link("leo", LinkState::Connecting, 3);
        w
    }),
    ("chamada-videos", videos),
    ("expandido", || {
        let mut w = videos();
        open(&mut w, "bia", Video::Screen);
        w
    }),
    ("expandido-sem-faixa", || {
        let mut w = videos();
        open(&mut w, "bia", Video::Screen);
        w.act(Action::ToggleStrip);
        w
    }),
    ("expandido-cesta", || basket_over(true)),
    ("expandido-cesta-sem-faixa", || basket_over(false)),
    ("dividido", || {
        let mut w = videos();
        open(&mut w, "bia", Video::Screen);
        if !w.app.divided() {
            w.act(Action::ToggleDivided);
        }
        w
    }),
    ("ver-ao-clicar", || {
        let mut prefs = still();
        prefs.video_on_click = true;
        let mut w = call_with(prefs);
        w.people(sharing);
        w.run(500);
        w
    }),
    ("apertar-pra-falar", || {
        let mut prefs = still();
        prefs.voice_mode = VoiceMode::Apertar;
        let mut w = call_with(prefs);
        w.act(Action::ToggleScreen);
        w.send(Local::Share(1));
        w.run(500);
        w
    }),
    ("tela-parada", || {
        let mut w = call();
        w.act(Action::ToggleScreen);
        w.send(Local::Share(1));
        w.people(|all| all.iter_mut().for_each(|m| m.screen = m.is_me));
        w.run(500);
        let (ticket, why) = (w.capture.unwrap(), Pause::Minimized);
        w.on(Event::CapturePaused { ticket, why });
        w
    }),
    ("qualidade", || {
        let mut w = call();
        w.act(Action::ToggleCam);
        w.send(Local::Menu(Menu::CamQuality));
        w
    }),
    ("volume", || {
        let mut w = call();
        w.act(Action::SetVolume {
            id: "bia".into(),
            of: SoundOf::Voice,
            volume: 1.6,
        });
        w.send(Local::Menu(Menu::Volume {
            id: "bia".into(),
            name: "Bia".into(),
            of: SoundOf::Voice,
            at: Point::new(420.0, 260.0),
        }));
        w
    }),
    ("compartilhar", || {
        let mut w = call();
        w.act(Action::ToggleScreen);
        w.send(Local::Pick(3));
        w
    }),
    ("compartilhar-procurando", || {
        let mut w = call();
        w.hold = |e| matches!(e, Effect::ListScreens);
        w.act(Action::ToggleScreen);
        w
    }),
    ("conexoes", || {
        let mut w = call();
        w.link_fails("leo");
        w.send(Local::Open(Dialog::Links { numbers: false }));
        w
    }),
    ("conexoes-numeros", || {
        let mut w = call();
        w.link_fails("leo");
        w.send(Local::Open(Dialog::Links { numbers: false }));
        w.send(Local::ToggleNumbers);
        w
    }),
    ("canal-novo", || name(Naming::NewChannel, "")),
    ("canal-editar", || {
        let mut w = name(Naming::Channel("jogos".into()), "Jogos");
        w.send(Local::AskDelete);
        w
    }),
    ("perfil", || {
        let mut w = lobby();
        w.send(Local::Open(Dialog::Profile(Person {
            name: "Nikolas".into(),
            avatar: Some("foto:2".into()),
            banner: Some("banner:2".into()),
            motion: None,
            error: None,
        })));
        w.send(Message::Answer(Answer::PhotoFailed(
            PhotoTrouble::NotAnImage,
        )));
        w
    }),
    ("perfil-de-alguem", || see("bia")),
    ("perfil-sem-banner", || see("gui")),
    ("perfil-meu", || see("eu")),
    ("ajustes-grupo", || settings(Tab::Group)),
    ("ajustes-grupo-sons", || {
        let mut w = settings(Tab::Group);
        let pick = |by: &str, data: Option<Vec<u8>>| {
            Some(SoundPick {
                by: by.into(),
                data: data.map(Blob::from),
            })
        };
        w.on(Event::Core(CoreEvent::Sounds(SoundsView {
            enter: pick("bia", Some(vec![1])),
            leave: pick("gui", None),
        })));
        w.send(Local::PickSound(Whose::Mine, Which::Enter));
        w.send(Message::Answer(Answer::PickedSound(
            Whose::Group,
            Which::Leave,
            Err(SoundTrouble::NotASound),
        )));
        w
    }),
    ("ajustes-grupo-outros", || {
        let mut w = settings(Tab::Group);
        let other = |code: &str, name: &str, channels: &[&str]| jambo_core::OtherGroup {
            code: code.into(),
            name: name.into(),
            channels: channels.iter().map(|&c| c.into()).collect(),
        };
        w.app.profile.groups = vec![
            other("codigo-da-familia", "Família", &["Geral"]),
            other(
                "codigo-do-trabalho",
                "Trabalho",
                &["Geral", "Reunião", "Café"],
            ),
        ];
        w.send(Local::Other(Some((
            "codigo-do-trabalho".into(),
            OtherStep::Forget,
        ))));
        w
    }),
    ("ajustes-grupo-entrar", || {
        let mut w = settings(Tab::Group);
        w.send(Local::ShowCode(true));
        w.send(Local::Group(Some(GroupStep::Join)));
        w
    }),
    ("ajustes-grupo-criar", || {
        let mut w = settings(Tab::Group);
        w.send(Local::Group(Some(GroupStep::Create)));
        w
    }),
    ("ajustes-audio", || {
        let mut w = settings(Tab::Audio);
        let tune = w.app.prefs().mic_tune();
        w.act(Action::TestMic { device: None, tune });
        w.on(Event::MicTestLevel(-32.0));
        w
    }),
    ("ajustes-audio-lista", || {
        let mut w = settings(Tab::Audio);
        w.send(Local::Menu(Menu::Select(jambo_ui::Select::Mic)));
        w
    }),
    ("ajustes-audio-tecla", || {
        let mut w = settings(Tab::Audio);
        w.send(Local::Change(Change::CutQuiet(true)));
        w.send(Local::Change(Change::Voice(VoiceMode::Apertar)));
        w.send(Local::Record(true));
        w
    }),
    ("ajustes-video", || settings(Tab::Video)),
    ("ajustes-interface", || {
        let mut w = settings(Tab::Interface);
        w.send(Local::Change(Change::Jambos(false)));
        w.send(Local::CloseSettings);
        w
    }),
    ("ajustes-sobre", || settings(Tab::About)),
    ("avisos", || {
        let mut w = call();
        for problem in [ProblemId::NotSaving, ProblemId::VideoCard] {
            w.on(Event::Problem(problem));
        }
        w.on(Event::Internet(false));
        w.run(60_000);
        w
    }),
    ("sem-internet", || {
        let mut w = lobby();
        let mut alone = report(NetStatus::Searching);
        alone.neighbors = 0;
        w.on(Event::Core(CoreEvent::Report(alone)));
        w.people(|all| all.iter_mut().for_each(|m| m.online = m.is_me));
        w.on(Event::Internet(false));
        w.run(60_000);
        w
    }),
    ("ajustes-sem-lista", || {
        let mut w = find("ajustes-audio");
        w.on(Event::Devices(settings::Listed {
            mics: Some(Vec::new()),
            ..settings::Listed::default()
        }));
        w.send(Local::Change(Change::Mic(Some("m1".into()))));
        w
    }),
    ("tecla-recusada", || {
        let mut w = find("ajustes-audio");
        w.send(Local::Change(Change::Voice(VoiceMode::Apertar)));
        w.send(Local::Record(true));
        w.send(Local::KeyRefused);
        w
    }),
    ("atualizacao", || {
        let mut w = lobby();
        w.hold = |e| matches!(e, Effect::CheckUpdate | Effect::DownloadUpdate);
        w.act(Action::CheckUpdate);
        w.on(Event::UpdateFound(Ok(Some("0.2.1".into()))));
        w.run(100);
        w.on(Event::UpdateDownloaded(Ok(())));
        w
    }),
    ("atualizacao-erro", || {
        let mut w = find("atualizacao");
        w.on(Event::InstallFailed("o Windows não deu permissão".into()));
        w
    }),
    ("fundo-animado", || lobby_with(Prefs::default(), members())),
    ("cesta", || {
        let mut prefs = still();
        prefs.jambos = true;
        let mut w = call_with(prefs);
        w.act(Action::ToggleBasket);
        w
    }),
    ("jambos", || {
        let mut prefs = still();
        prefs.jambos = true;
        let mut w = call_with(prefs);
        w.act(Action::ToggleBasket);
        w.send(Local::Hand(Hand::Grab(Point::new(1080.0, 600.0))));
        w.send(Local::Hand(Hand::Move(Point::new(900.0, 430.0))));
        w
    }),
    ("nomes-longos", long),
    ("nomes-longos-videos", || {
        let mut w = long();
        w.people(|all| all.iter_mut().for_each(|m| m.screen = m.id == "bia"));
        w.run(500);
        w.video("bia", Video::Screen, (1920, 1080));
        w.screen_sound("bia");
        w
    }),
];

fn see(id: &str) -> World {
    let mut w = lobby();
    w.send(Local::Open(Dialog::Member(id.into())));
    w
}

/// Sem fundo nem carregador animados: o retrato sai sempre igual.
fn find(name: &str) -> World {
    let found = ALL.iter().find(|(n, _)| *n == name);
    found.expect("a tela existe").1()
}

pub fn still() -> Prefs {
    Prefs {
        animated_background: false,
        fancy_loader: false,
        ..Prefs::default()
    }
}

fn start(name: Option<&str>, code: Option<&str>) -> World {
    let (profile, group) = (profile(name, code), group(&[("geral", "Geral")]));
    World::ready(still(), profile, group, Vec::new())
}

pub fn members() -> Vec<MemberView> {
    let mut bia = person("bia", "Bia", Some("geral"));
    bia.avatar = Some("foto:1".into());
    bia.banner = Some("banner:1".into());
    let mut leo = person("leo", "Léo", Some("geral"));
    leo.mic = false;
    let mut gui = person("gui", "Gui", None);
    gui.online = false;
    let mut duda = person("duda", "Duda Conceição", None);
    duda.online = false;
    vec![
        person("eu", "Nikolas", None),
        bia,
        leo,
        person("caua", "Cauã", Some("jogos")),
        person("jo", "Joana", None),
        gui,
        duda,
    ]
}

pub fn lobby_with(prefs: Prefs, members: Vec<MemberView>) -> World {
    let group = group(&[("geral", "Geral"), ("jogos", "Jogos"), ("filmes", "Filmes")]);
    let profile = profile(Some("Nikolas"), Some("codigo-de-exemplo"));
    World::ready(prefs, profile, group, members)
}

fn lobby() -> World {
    lobby_with(still(), members())
}

fn call_with(prefs: Prefs) -> World {
    let mut w = lobby_with(prefs, members());
    w.act(Action::Select("geral".into()));
    w.enter("geral");
    w.on(Event::Levels(vec![("bia".into(), -20.0)]));
    w
}

fn call() -> World {
    call_with(still())
}

/// Bia mostra a tela, Léo a câmera.
fn sharing(all: &mut Vec<MemberView>) {
    for m in all {
        m.screen |= m.id == "bia";
        m.cam |= m.id == "leo";
    }
}

fn videos() -> World {
    videos_with(still())
}

/// A tela da bia expandida, com a cesta de jambos aberta.
fn basket_over(strip: bool) -> World {
    let mut prefs = still();
    prefs.jambos = true;
    let mut w = videos_with(prefs);
    open(&mut w, "bia", Video::Screen);
    if !strip {
        w.act(Action::ToggleStrip);
    }
    w.act(Action::ToggleBasket);
    w
}

fn videos_with(prefs: Prefs) -> World {
    let mut w = call_with(prefs);
    w.people(|all| {
        sharing(all);
        if let Some(m) = all.iter_mut().find(|m| m.id == "jo") {
            (m.channel, m.screen) = (Some("geral".into()), true);
        }
    });
    w.run(500);
    w.link("jo", LinkState::Direct, 0);
    w.video("bia", Video::Screen, (1920, 1080));
    w.screen_sound("bia");
    w.video("leo", Video::Cam, (641, 481));
    w.video("jo", Video::Screen, (1280, 1024));
    let state = PeerState {
        talking: false,
        viewing: vec!["bia".into()],
        wants_cam: true,
        wants_screen: true,
    };
    w.on(Event::Peer {
        id: "leo".into(),
        state,
    });
    w.run(500);
    w
}

fn open(w: &mut World, id: &str, kind: Video) {
    let tiles = w.app.tiles();
    let tile = tiles.iter().find(|t| t.key.id == id && t.key.kind == kind);
    let key = tile.expect("o quadro existe").key.clone();
    w.act(Action::OpenTile(key));
}

fn name(of: Naming, name: &str) -> World {
    let mut w = lobby();
    w.send(Local::Open(Dialog::Name(NameForm {
        of,
        name: name.into(),
        deleting: false,
    })));
    w
}

fn settings(tab: Tab) -> World {
    let mut w = lobby();
    w.act(Action::OpenSettings);
    w.send(Local::Tab(tab));
    w
}

fn long() -> World {
    let mut all = members();
    all[1].name = "Maria Fernanda de Albuquerque 🎧🔥".into();
    all[2].name = "👨‍👩‍👧‍👦 família".into();
    all[3].name = "Łukasz Şahin 中文".into();
    all[4].name = "ZoëWWWWWWWWWWWWWWWWWWWWWWWWWWWWW".into();
    let mut group = group(&[
        ("geral", "Geral"),
        ("jogos", "Campeonato de futebol de domingo à tarde"),
    ]);
    group.name = "A galera mais barulhenta do bairro inteiro".into();
    let profile = profile(Some("Nikolas"), Some("codigo-de-exemplo"));
    let mut w = World::ready(still(), profile, group, all);
    w.act(Action::Select("geral".into()));
    w.enter("geral");
    w
}
