//! O que a pessoa faz com o mouse e o teclado, onde o erro só aparece com a tela montada:
//! clique que atravessa, lista rolada, menu preso.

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
    cell::RefCell,
    sync::{Arc, Mutex},
    time::Duration,
};

use iced::{
    advanced::{
        mouse,
        widget::{
            operation::{Focusable, Operation, Scrollable},
            Id,
        },
    },
    keyboard::{key::Named, Modifiers},
    Point, Rectangle, Size, Vector,
};
use jambo_app::{
    problems::ProblemId,
    settings::{Device, Listed, Prefs},
    tiles::TileKey,
    Action, Effect, Event, SoundOf, Video, Whose,
};
use jambo_core::{sounds::Which, Blob, CoreEvent, MemberView};
use jambo_ui::{
    theme, Answer, Ask, Change, Dialog, Hand, Local, Menu, Message, NameForm, Naming, OtherStep,
    SoundTrouble,
};

use self::{
    scenes::{crowd, still},
    stage::Stage,
    world::{group, person, Fake, World},
};

fn scene(name: &str) -> World {
    let found = scenes::ALL.iter().find(|(n, _)| *n == name);
    found.unwrap_or_else(|| panic!("não existe {name}")).1()
}

fn stage(size: Size) -> Stage {
    Stage::new(size).expect("uma placa de vídeo, nem que seja por software")
}

fn cam(id: &str) -> TileKey {
    TileKey {
        id: id.into(),
        kind: Video::Cam,
    }
}

// ——— Grupos ———

#[test]
fn na_lista_de_grupos_apagar_e_sair_da_chamada_pedem_confirmacao() {
    let (family, work) = ("codigo-da-familia", "codigo-do-trabalho");
    let mut world = scene("ajustes-grupo-outros");
    let codes = |w: &World| w.app.profile.codes().join(" ");
    let before = codes(&world);
    // A confirmação aberta é a do outro: nada some.
    world.send(Local::ForgetOther(family.into()));
    assert_eq!(codes(&world), before);
    world.send(Local::ForgetOther(work.into()));
    assert!(!codes(&world).contains(work));
    assert!(codes(&world).contains(family));
    assert!(world.app.form.message.is_some());

    world.act(Action::Join("geral".into()));
    assert!(world.app.call.channel.is_some());
    world.send(Local::EnterOther(family.into()));
    assert!(world.app.call.channel.is_some(), "saiu sem perguntar");
    assert_ne!(world.app.profile.group_code.as_deref(), Some(family));
    world.send(Local::Other(Some((family.into(), OtherStep::Enter))));
    world.send(Local::EnterOther(family.into()));
    assert!(world.app.call.channel.is_none());
    assert_eq!(world.app.profile.group_code.as_deref(), Some(family));
}

// ——— Avisos ———

#[test]
fn clicar_num_aviso_nao_fecha_a_janelinha_de_tras() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("canais");
    world.on(Event::Problem(ProblemId::NotSaving));
    world.send(Local::Open(Dialog::Name(NameForm {
        of: Naming::NewChannel,
        name: "Um nome já digitado".into(),
        deleting: false,
    })));
    stage.frame(&mut world);
    // O texto do cartão, que com uma janelinha aberta fica no pé, à esquerda.
    stage.click(&mut world, Point::new(180.0, 660.0));
    assert!(world.ui.dialog().is_some());
    // Fora do cartão, continua fechando.
    stage.click(&mut world, Point::new(180.0, 300.0));
    assert!(world.ui.dialog().is_none());
}

#[test]
fn clicar_num_aviso_nao_clica_no_quadro_de_tras() {
    let mut stage = stage(theme::WINDOW);
    let mut world = crowd(8, still());
    let at = Point::new(870.0, 130.0);
    world.on(Event::Problem(ProblemId::NotSaving));
    stage.frame(&mut world);
    stage.click(&mut world, at);
    assert!(!world.app.expanded());
    // Sem o aviso, ali tem mesmo um quadro.
    world.act(Action::CloseAlert(ProblemId::NotSaving));
    stage.frame(&mut world);
    stage.click(&mut world, at);
    assert!(world.app.expanded());
}

#[test]
fn clicar_no_aviso_da_rede_nao_clica_no_que_esta_atras() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("sem-internet");
    assert!(world.app.net.notice().is_some());
    world.enter("geral");
    world.people(|all| all.extend((0..8).map(|i| person(&format!("p{i}"), "Ana", Some("geral")))));
    world.run(100);
    stage.frame(&mut world);
    // Nas letras do cartão, com um quadro atrás.
    let at = Point::new(500.0, 110.0);
    stage.click(&mut world, at);
    assert!(!world.app.expanded());
    world.act(Action::DismissNotice);
    stage.frame(&mut world);
    stage.click(&mut world, at);
    assert!(world.app.expanded(), "sem o aviso, ali tem um quadro");
}

// ——— Menus ———

#[test]
fn o_menu_some_com_a_tela_dona_dele() {
    let quality = || {
        let mut world = scene("chamada");
        world.send(Local::Menu(Menu::CamQuality));
        assert!(world.ui.menu().is_some());
        world
    };
    let mut world = quality();
    world.act(Action::Leave);
    assert!(world.ui.menu().is_none(), "saiu da chamada");
    world.enter("geral");
    assert!(world.ui.menu().is_none(), "e não reabre na volta");

    let mut world = quality();
    let left = group(&[("jogos", "Jogos")]);
    world.on(Event::Core(CoreEvent::Group(left)));
    world.run(5000);
    assert!(world.ui.menu().is_none(), "apagaram o canal");
}

fn volume_at(world: &World) -> Option<(String, Point)> {
    match world.ui.menu() {
        Some(Menu::Volume { id, at, .. }) => Some((id.clone(), *at)),
        _ => None,
    }
}

#[test]
fn da_pra_abrir_o_volume_de_alguem_pelo_teclado() {
    let keys = [
        (Named::ContextMenu, Modifiers::empty()),
        (Named::F10, Modifiers::SHIFT),
    ];
    for (key, held) in keys {
        let mut stage = stage(theme::WINDOW);
        let mut world = crowd(2, still());
        stage.frame(&mut world);
        let mut opened = std::collections::BTreeSet::new();
        for _ in 0..focusable(&mut stage, &world).len() {
            stage.tab(&mut world, false);
            stage.key_with(&mut world, key, held);
            if let Some((id, at)) = volume_at(&world) {
                let place = focusable(&mut stage, &world);
                let place = place.iter().find(|f| f.on).expect("alguém com foco").place;
                assert!(
                    place.contains(at),
                    "abriu em {at:?}, e o foco está em {place:?}"
                );
                opened.insert(id);
                world.send(Local::CloseMenu);
            }
        }
        assert!(opened.contains("p00") && opened.contains("p01"));
        assert!(!opened.contains("eu"), "você não tem volume");
    }
    // F10 sozinho não é a tecla de menu.
    let mut stage = stage(theme::WINDOW);
    let mut world = crowd(2, still());
    stage.frame(&mut world);
    for _ in 0..40 {
        stage.tab(&mut world, false);
        stage.key(&mut world, Named::F10);
        assert_eq!(volume_at(&world), None);
    }
}

#[test]
fn com_a_lista_rolada_o_volume_abre_onde_o_mouse_esta() {
    let mut stage = stage(theme::WINDOW);
    let mut world = crowd(19, still());
    stage.frame(&mut world);
    let at = Point::new(1070.0, 400.0);
    stage.scroll_at(&mut world, at, Vector::new(0.0, 300.0));
    stage.frame(&mut world);
    stage.click_with(&mut world, at, mouse::Button::Right);
    assert_eq!(volume_at(&world).map(|(_, at)| at), Some(at));
}

/// Pedido da primeira chamada de verdade: nada de controle de volume em cima do vídeo.
#[test]
fn o_volume_da_tela_fica_so_no_botao_direito() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("chamada-videos");
    assert!(world.app.call.has_screen_sound("bia"));
    stage.frame(&mut world);
    let has = |stage: &mut Stage, world: &World, text: &str| {
        stage.texts(world).iter().any(|t| t.contains(text))
    };
    assert!(!has(&mut stage, &world, "%"), "sobrou volume no quadro");
    assert!(!has(&mut stage, &world, "Silenciada"));

    let placed = stage.placed(&world);
    let name = placed.iter().find(|(_, t)| t == "Tela de Bia");
    let (name, _) = name.expect("a tela da Bia");
    // Acima do nome é o vídeo.
    let video = Point::new(name.center_x(), name.y - 60.0);
    stage.click_with(&mut world, video, mouse::Button::Right);
    let screen = SoundOf::Screen;
    assert!(
        matches!(world.ui.menu(), Some(Menu::Volume { id, of, .. }) if id == "bia" && *of == screen)
    );
    stage.frame(&mut world);
    assert!(has(&mut stage, &world, "Som da tela de Bia"));

    // Silenciada, a marca fica no quadro, e o menu religa no volume de antes.
    world.act(Action::SetVolume {
        id: "bia".into(),
        of: screen,
        volume: 2.5,
    });
    for (button, volume) in [("Silenciar", 0.0), ("Ligar o som", 2.5)] {
        stage.frame(&mut world);
        let placed = stage.placed(&world);
        let (at, _) = placed.iter().find(|(_, t)| t == button).expect(button);
        stage.click(&mut world, at.center());
        assert_eq!(world.app.saved().live_volume_of("bia"), volume);
        stage.frame(&mut world);
        assert_eq!(has(&mut stage, &world, "Silenciada"), volume == 0.0);
    }
}

#[test]
fn da_pra_tirar_o_ruido_de_alguem_pelo_menu_do_volume() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("volume");
    for on in [true, false] {
        stage.frame(&mut world);
        let placed = stage.placed(&world);
        let wanted = "Tirar o ruído desta pessoa";
        let (at, _) = placed.iter().find(|(_, t)| t == wanted).expect(wanted);
        stage.click(&mut world, at.center());
        assert_eq!(world.app.saved().cleaned.contains("bia"), on);
        assert!(
            matches!(world.ui.menu(), Some(Menu::Volume { .. })),
            "o menu fica"
        );
    }
}

#[test]
fn da_pra_parar_de_ver_uma_tela_que_abriu_sozinha() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("chamada-videos");
    assert!(!world.app.prefs().video_on_click);
    stage.frame(&mut world);
    let find = |stage: &mut Stage, world: &World, text: &str| {
        let placed = stage.placed(world).into_iter();
        placed.filter(|(_, t)| t == text).map(|(at, _)| at).next()
    };
    let name = find(&mut stage, &world, "Tela de Bia").expect("a tela da Bia");
    let video = Point::new(name.center_x(), name.y - 60.0);
    let moved = mouse::Event::CursorMoved { position: video };
    stage.mouse(&mut world, video, &[moved]);
    stage.frame(&mut world);
    let stop = find(&mut stage, &world, "Parar de ver").expect("o botão no quadro");
    stage.click(&mut world, stop.center());
    assert!(!world.app.watching("bia", Video::Screen));
    assert!(world.app.watching("jo", Video::Screen), "a outra continua");
    stage.frame(&mut world);
    assert!(find(&mut stage, &world, "Clique pra ver a tela").is_some());
    stage.click(&mut world, video);
    assert!(world.app.watching("bia", Video::Screen));
}

// ——— Teclado ———

/// Quem pode receber o foco: o lugar na janela, se tem o foco e se dá pra ver.
#[derive(Debug, Clone)]
struct Seen {
    place: Rectangle,
    on: bool,
    visible: bool,
}

struct Look {
    all: Arc<Mutex<Vec<Seen>>>,
    clip: Rectangle,
    shift: Vector,
    next: Option<(Rectangle, Vector)>,
}

impl Operation for Look {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        let before = (self.clip, self.shift);
        (self.clip, self.shift) = self.next.take().unwrap_or(before);
        operate(self);
        (self.clip, self.shift) = before;
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        let bounds = bounds - self.shift;
        let clip = bounds.intersection(&self.clip).unwrap_or_default();
        self.next = Some((clip, self.shift + translation));
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        let place = bounds - self.shift;
        let seen = place.intersection(&self.clip).unwrap_or_default();
        self.all.lock().unwrap().push(Seen {
            place,
            on: state.is_focused(),
            visible: seen.area() >= 0.9 * place.area(),
        });
    }
}

fn focusable(stage: &mut Stage, world: &World) -> Vec<Seen> {
    let all = Arc::default();
    let look = Look {
        all: Arc::clone(&all),
        clip: Rectangle::with_size(stage.size),
        shift: Vector::ZERO,
        next: None,
    };
    stage.operate(world, Box::new(look));
    let all = all.lock().unwrap();
    all.clone()
}

#[test]
fn na_faixa_de_baixo_e_nas_listas_o_tab_sempre_mostra_onde_esta() {
    let mut stage = stage(theme::WINDOW);
    let mut world = crowd(19, still());
    for expanded in [false, true] {
        if expanded {
            world.act(Action::ToggleExpanded);
            assert!(world.app.expanded());
        }
        stage.frame(&mut world);
        for back in [false, true] {
            for i in 0..focusable(&mut stage, &world).len() {
                stage.tab(&mut world, back);
                stage.frame(&mut world);
                let all = focusable(&mut stage, &world);
                let on: Vec<_> = all.iter().filter(|f| f.on).collect();
                assert_eq!(on.len(), 1, "expandido {expanded}, Tab {i}");
                assert!(on[0].visible, "expandido {expanded}, Tab {i}: {:?}", on[0]);
            }
        }
    }
}

// ——— Jambos ———

fn with_jambos() -> Prefs {
    Prefs {
        jambos: true,
        ..still()
    }
}

thread_local!(static THROWN: RefCell<Option<String>> = const { RefCell::new(None) });

/// Guarda quem levou o jambo.
fn thrown(effect: &Effect) -> bool {
    let text = format!("{effect:?}");
    if let Some((_, hit)) = text.split_once("Hit { at: \"") {
        let who = hit.split('"').next().unwrap_or_default().to_owned();
        THROWN.with(|t| *t.borrow_mut() = Some(who));
    }
    false
}

/// Solta um jambo neste ponto e diz em quem caiu.
fn drop_at(world: &mut World, at: Point) -> Option<String> {
    THROWN.with(|t| *t.borrow_mut() = None);
    world.send(Local::Hand(Hand::Grab(at)));
    std::thread::sleep(Duration::from_millis(120));
    world.send(Local::Hand(Hand::Release(at, false)));
    std::thread::sleep(Duration::from_millis(260));
    world.send(Local::Alarm);
    THROWN.with(|t| t.borrow_mut().take())
}

#[test]
fn com_a_lista_rolada_o_jambo_acerta_quem_esta_embaixo_dele() {
    let mut stage = stage(theme::WINDOW);
    let mut world = crowd(19, with_jambos());
    world.hold = thrown;
    stage.picture(&mut world, 1.0);
    let at = Point::new(460.0, 300.0);
    let mut hits = Vec::new();
    // Duas pessoas por linha, e cada linha tem 211 de altura.
    for _ in 0..4 {
        hits.push(drop_at(&mut world, at).expect("tem alguém ali"));
        stage.scroll(&mut world, 422.0);
        stage.picture(&mut world, 1.0);
    }
    assert_eq!(hits, ["p01", "p05", "p09", "p13"]);
}

#[test]
fn na_faixa_rolada_pro_lado_o_jambo_acerta_quem_esta_embaixo_dele() {
    let mut stage = stage(theme::WINDOW);
    let mut world = crowd(19, with_jambos());
    world.hold = thrown;
    world.act(Action::OpenTile(cam("p00")));
    stage.picture(&mut world, 1.0);
    let at = Point::new(500.0, 575.0);
    let first = drop_at(&mut world, at).expect("tem alguém ali");
    // Um quadro e o vão: 185 + 12.
    stage.scroll_at(&mut world, at, Vector::new(197.0 * 6.0, 0.0));
    stage.picture(&mut world, 1.0);
    let second = drop_at(&mut world, at).expect("tem alguém ali");
    let number = |id: &str| id[1..].parse::<u32>().unwrap();
    assert_eq!(number(&second), number(&first) + 6);
}

#[test]
fn com_a_tela_de_alguem_expandida_da_pra_abrir_a_cesta_e_acertar_ela() {
    for size in [theme::WINDOW, Size::new(960.0, 560.0)] {
        let mut stage = stage(size);
        let mut world = scene("expandido-cesta-sem-faixa");
        world.hold = thrown;
        let basket = Point::new(size.width - 82.0, size.height - 40.0);
        let middle = Point::new(size.width / 2.0, size.height * 0.4);
        let left = mouse::Button::Left;
        let mut toss = |world: &mut World| {
            THROWN.with(|t| *t.borrow_mut() = None);
            stage.picture(world, 1.0);
            stage.mouse(world, basket, &[mouse::Event::ButtonPressed(left)]);
            stage.mouse(world, middle, &[]);
            // Parado um instante, ele só cai ali.
            std::thread::sleep(Duration::from_millis(150));
            stage.mouse(world, middle, &[mouse::Event::ButtonReleased(left)]);
            std::thread::sleep(Duration::from_millis(260));
            world.send(Local::Alarm);
            THROWN.with(|t| t.borrow_mut().take())
        };
        assert_eq!(toss(&mut world).as_deref(), Some("bia"), "{size:?}");
        assert!(world.app.expanded(), "arremessar não fecha a tela");
        world.act(Action::ToggleBasket);
        assert_eq!(toss(&mut world), None, "a cesta está fechada");
    }
}

#[test]
fn o_jambo_na_mao_cai_se_uma_janelinha_abre() {
    let mut stage = stage(theme::WINDOW);
    let mut world = crowd(2, with_jambos());
    world.act(Action::ToggleBasket);
    stage.picture(&mut world, 1.0);
    let (basket, away) = (Point::new(1080.0, 660.0), Point::new(700.0, 400.0));
    let left = mouse::Button::Left;
    stage.mouse(&mut world, basket, &[mouse::Event::ButtonPressed(left)]);
    stage.mouse(&mut world, away, &[]);
    world.act(Action::OpenSettings);
    stage.frame(&mut world);
    stage.mouse(&mut world, away, &[mouse::Event::ButtonReleased(left)]);
    world.act(Action::CloseSettings);
    stage.frame(&mut world);
    // Com o jambo ainda na mão, o primeiro Esc seria dele.
    stage.mouse(&mut world, Point::new(460.0, 230.0), &[]);
    world.act(Action::ToggleExpanded);
    world.send(Local::Escape);
    assert!(!world.app.expanded());
    // E dá pra pegar outro.
    stage.frame(&mut world);
    stage.mouse(&mut world, basket, &[mouse::Event::ButtonPressed(left)]);
    world.act(Action::ToggleExpanded);
    world.send(Local::Escape);
    assert!(world.app.expanded(), "este Esc soltou o jambo");
    // Com o botão ainda apertado, a cesta não fica com os movimentos do mouse pra ela.
    world.act(Action::ToggleExpanded);
    stage.frame(&mut world);
    let position = Point::new(480.0, 240.0);
    let moved = iced::Event::Mouse(mouse::Event::CursorMoved { position });
    let (messages, _) = stage.events(&world, &[moved]);
    assert_eq!(messages, []);
}

// ——— Vídeo e textos ———

#[test]
fn o_quadro_que_chega_depois_do_fim_nao_fica_guardado() {
    let mut world = scene("chamada-videos");
    let slot = world.ui.slot("bia", Video::Screen);
    world.people(|all| {
        for m in all.iter_mut().filter(|m| m.id == "bia") {
            m.screen = false;
        }
    });
    world.run(100);
    assert!(slot.is_empty());
    let late = Arc::new(Fake::new((64, 36)));
    assert!(slot.show(late.clone()), "não é um quadro estragado");
    assert_eq!(Arc::strong_count(&late), 1);

    // O primeiro pode chegar antes de o `App` saber que chegou: esse fica.
    world.people(|all| {
        for m in all.iter_mut().filter(|m| m.id == "bia") {
            m.screen = true;
        }
    });
    world.run(100);
    slot.show(late.clone());
    world.run(100);
    assert!(!slot.is_empty());
    world.act(Action::Leave);
    assert!(slot.is_empty());
}

#[test]
fn o_primeiro_quadro_vale_antes_de_o_grupo_contar_que_a_pessoa_ligou() {
    let mut world = scene("chamada");
    // Numa tela parada, ele pode ser o único por um bom tempo.
    for kind in [Video::Cam, Video::Screen] {
        let slot = world.ui.slot("bia", kind);
        world.run(100);
        slot.show(Arc::new(Fake::new((64, 36))));
        world.run(100);
        assert!(!slot.is_empty(), "{kind:?}");
    }
}

#[test]
fn o_seu_quadro_vale_antes_de_voce_aparecer_na_lista() {
    let mut world = scene("chamada");
    let slot = world.ui.slot("eu", Video::Screen);
    world.run(100);
    slot.show(Arc::new(Fake::new((64, 36))));
    world.run(100);
    assert!(!slot.is_empty());
}

/// Quantos pontos quase brancos há na bolinha desta pessoa, na lista da esquerda.
fn letter(stage: &mut Stage, name: &str) -> usize {
    let mut all = scenes::members();
    all.truncate(1);
    all.push(person("x", name, Some("geral")));
    let mut world = scenes::lobby_with(still(), all);
    stage.forget();
    let (size, rgba) = stage.picture(&mut world, 1.0);
    let row = |y: u32| (54..71).map(move |x| ((y * size.width + x) * 4) as usize);
    let points = (234..251).flat_map(row);
    points
        .filter(|i| rgba[*i..i + 3].iter().all(|c| *c > 200))
        .count()
}

#[test]
fn a_inicial_aparece_em_qualquer_alfabeto() {
    let mut stage = stage(theme::WINDOW);
    for name in ["Nico", "مرحبا", "שלום", "名前"] {
        assert!(letter(&mut stage, name) > 3, "{name}");
    }
}

#[test]
fn um_texto_enorme_no_codigo_e_cortado_sem_virar_um_codigo_que_vale() {
    let mut world = scene("entrada");
    world.send(Local::Name("Ana".into()));
    world.send(Local::Code("abcd".repeat(50_000)));
    world.hold = |effect| {
        let text = format!("{effect:?}");
        assert!(text.len() < 1000, "{} letras", text.len());
        let max = jambo_core::config::MAX_GROUP_CODE_CHARS;
        for code in text.split('"').filter(|part| part.starts_with("abcd")) {
            assert!(code.len() > max, "um código cortado não pode valer");
        }
        false
    };
    world.send(Local::Submit);
}

#[test]
fn a_foto_escolhida_que_nao_veio_diz_por_que_e_o_que_fazer() {
    use jambo_ui::PhotoTrouble::{NotAnImage, TooBig, Unreadable, Window};
    let mut stage = stage(theme::WINDOW);
    let answers = [
        (Answer::PhotoFailed(Window), "O Windows não abriu a janela"),
        (Answer::PhotoFailed(NotAnImage), "JPG ou PNG"),
        (Answer::PhotoFailed(TooBig), "grande demais"),
        (
            Answer::PhotoFailed(Unreadable),
            "não deixou ler esse arquivo",
        ),
        (
            Answer::Picked(Err("0x80004005".into())),
            "A foto escolhida não veio",
        ),
    ];
    // Em seu perfil e na entrada.
    for start in [false, true] {
        for (answer, words) in &answers {
            let mut world = scene(if start { "entrada" } else { "canais" });
            if !start {
                world.send(Local::Open(Dialog::Profile(jambo_ui::Person::default())));
            }
            world.send(Message::Answer(answer.clone()));
            stage.forget();
            stage.frame(&mut world);
            let all = stage.texts(&world).join("\n");
            assert!(all.contains(words), "{answer:?}: {all}");
            assert!(!all.contains("0x"), "o código do erro só vai pro registro");
        }
    }
}

#[test]
fn clicar_em_alguem_abre_o_perfil_e_esc_fecha() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("canais");
    for (id, words) in [
        ("bia", "em Geral"),
        ("gui", "Offline"),
        ("eu", "Editar perfil"),
    ] {
        world.send(Local::Open(Dialog::Member(id.into())));
        stage.forget();
        stage.frame(&mut world);
        let all = stage.texts(&world);
        assert!(all.iter().any(|t| t == words), "{id}: {all:?}");
        world.send(Local::Escape);
        assert!(world.ui.dialog().is_none());
    }
    // Quem saiu da lista leva o perfil aberto junto.
    world.send(Local::Open(Dialog::Member("bia".into())));
    world.people(|all| all.retain(|m| m.id != "bia"));
    world.run(100);
    assert!(world.ui.dialog().is_none());
}

#[test]
fn a_foto_so_se_mexe_enquanto_a_pessoa_fala() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("chamada");
    world.people(|all| {
        for m in all.iter_mut().filter(|m| m.id == "bia") {
            m.motion = Some(Blob::from(vec![7]));
        }
    });
    let speak = |world: &mut World, db: f32| {
        world.on(Event::Levels([("bia".into(), db)].into()));
        world.run(3000);
        world.on(Event::Levels([("bia".into(), db)].into()));
    };
    speak(&mut world, -90.0);
    stage.forget();
    let still = stage.picture(&mut world, 1.0).1;
    // Três cores, 100 ms cada: em 350 ms passam todas.
    let moves = |stage: &mut Stage, world: &mut World| {
        let mut seen = Vec::<Vec<u8>>::new();
        for _ in 0..8 {
            stage.frame(world);
            let now = stage.snap(world, 1.0).1;
            if !seen.contains(&now) {
                seen.push(now);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        seen.len()
    };
    assert_eq!(moves(&mut stage, &mut world), 1, "calada, fica parada");
    speak(&mut world, -15.0);
    assert!(world.app.call.speaking.contains("bia"));
    assert!(moves(&mut stage, &mut world) >= 3);
    // Quem pediu menos movimento ao Windows vê só o anel.
    world.ui.set_reduce_motion(true);
    assert_eq!(moves(&mut stage, &mut world), 1);
    world.ui.set_reduce_motion(false);
    speak(&mut world, -90.0);
    assert!(!world.app.call.speaking.contains("bia"));
    stage.frame(&mut world);
    let (size, end) = stage.picture(&mut world, 1.0);
    let other = (0..end.len() / 4).filter(|i| end[i * 4..i * 4 + 4] != still[i * 4..i * 4 + 4]);
    let other: Vec<_> = other
        .map(|i| (i as u32 % size.width, i as u32 / size.width))
        .collect();
    let (first, last) = (other.first(), other.last());
    assert!(other.is_empty(), "não voltou à foto: {first:?} a {last:?}");
}

#[test]
fn os_quadros_so_abrem_pra_quem_esta_por_perto() {
    let opened = |world: &mut World| {
        let output = world.ui.sync(&world.app);
        let asks = output.asks.into_iter();
        asks.filter(|ask| matches!(ask, Ask::OpenMotion(_))).count()
    };
    // Bia está no Geral, e você ainda não entrou.
    let mut world = scene("canais");
    let bia = |m: &mut MemberView| m.motion = (m.id == "bia").then(|| Blob::from(vec![7]));
    world.app.members.iter_mut().for_each(bia);
    assert_eq!(opened(&mut world), 0);
    let mut world = scene("chamada");
    world.app.members.iter_mut().for_each(bia);
    assert_eq!(opened(&mut world), 1);
    assert_eq!(opened(&mut world), 0, "uma vez só");
    // O perfil aberto mostra a de qualquer um.
    let mut world = scene("perfil-de-alguem");
    world.app.members.iter_mut().for_each(bia);
    assert_eq!(opened(&mut world), 1);
}

#[test]
fn a_foto_que_se_mexe_vai_junto_ao_salvar_e_sai_com_a_foto() {
    let mut world = scene("canais");
    world.send(Local::Open(Dialog::Profile(jambo_ui::Person {
        name: "Nikolas".into(),
        ..Default::default()
    })));
    world.send(Local::PickPhoto);
    world.send(Local::Submit);
    assert_eq!(world.app.profile.motion, Some(Blob::from(vec![3])));
    let me = &world.app;
    let form = jambo_ui::Person {
        name: "Nikolas".into(),
        avatar: me.profile.avatar.clone(),
        motion: me.profile.motion.clone(),
        ..Default::default()
    };
    world.send(Local::Open(Dialog::Profile(form)));
    world.send(Local::DropPhoto);
    world.send(Local::Submit);
    assert!(world.app.profile.motion.is_none() && world.app.profile.avatar.is_none());
}

#[test]
fn os_sons_do_grupo_se_trocam_e_voltam_em_ajustes() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("ajustes-grupo");
    let texts = |stage: &mut Stage, world: &mut World| {
        stage.forget();
        stage.frame(world);
        stage.texts(world).join("\n")
    };
    let all = texts(&mut stage, &mut world);
    assert!(
        all.contains("Som do app") && !all.contains("Voltar ao do app"),
        "{all}"
    );
    world.send(Local::PickSound(Whose::Group, Which::Enter));
    assert!(world.app.sounds.enter.is_some() && world.app.sounds.leave.is_none());
    let all = texts(&mut stage, &mut world);
    assert!(
        all.contains("Escolhido por você") && all.contains("Voltar ao do app"),
        "{all}"
    );
    // Um arquivo ruim não mexe no que vale, e diz o que fazer.
    let bad = Answer::PickedSound(Whose::Group, Which::Enter, Err(SoundTrouble::NotASound));
    world.send(Message::Answer(bad));
    assert!(world.app.sounds.enter.is_some());
    let all = texts(&mut stage, &mut world);
    assert!(all.contains("Escolha um em MP3, WAV ou M4A"), "{all}");
    world.send(Local::DropSound(Whose::Group, Which::Enter));
    assert!(world.app.sounds.enter.is_none());
    assert!(!texts(&mut stage, &mut world).contains("Escolha um em MP3"));
    // Fechou Ajustes com a janela de escolher aberta: não troca o som de todos.
    let mut world = scene("canais");
    for whose in [Whose::Group, Whose::Mine] {
        let late = Answer::PickedSound(whose, Which::Enter, Ok(Some(Blob::from(vec![1]))));
        world.send(Message::Answer(late));
    }
    assert!(world.app.sounds.enter.is_none());
    assert!(world.app.saved().my_sounds.enter.is_none());
}

#[test]
fn o_som_so_seu_se_escolhe_e_se_tira_sem_mexer_no_do_grupo() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("ajustes-grupo");
    let texts = |stage: &mut Stage, world: &mut World| {
        stage.forget();
        stage.frame(world);
        stage.texts(world).join("\n")
    };
    let all = texts(&mut stage, &mut world);
    assert!(
        all.contains("Só pra mim") && all.contains("Pro grupo todo") && !all.contains("Tirar"),
        "{all}"
    );
    world.send(Local::PickSound(Whose::Mine, Which::Enter));
    let mine = |world: &World| world.app.saved().my_sounds.enter.is_some();
    assert!(mine(&world) && world.app.sounds.enter.is_none());
    let all = texts(&mut stage, &mut world);
    assert!(all.contains("Um som seu") && all.contains("Tirar"), "{all}");
    world.send(Local::DropSound(Whose::Mine, Which::Enter));
    assert!(!mine(&world));
    assert!(!texts(&mut stage, &mut world).contains("Um som seu"));
}

#[test]
fn a_foto_do_perfil_aparece_inteira_embaixo_do_banner() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("perfil-de-alguem");
    let (size, rgba) = stage.picture(&mut world, 1.0);
    let at = |x: u32, y: u32| {
        let i = (y * size.width + x) as usize * 4;
        &rgba[i..i + 3]
    };
    // A foto de mentira tem um círculo cor de pele no meio: mede a altura e a largura dele.
    let skin = |p: &[u8]| p[0] > 235 && p[1].abs_diff(226) < 12 && p[2].abs_diff(190) < 16;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for y in 150..600 {
        for x in 372..500 {
            if skin(at(x, y)) {
                xs.push(x);
                ys.push(y);
            }
        }
    }
    let span = |all: &[u32]| all.iter().max().unwrap() - all.iter().min().unwrap();
    let (wide, tall) = (span(&xs), span(&ys));
    assert!(wide > 40 && wide.abs_diff(tall) <= 2, "{wide} x {tall}");
}

#[test]
fn a_sua_foto_que_nao_abre_tem_explicacao_em_seu_perfil() {
    let mut stage = stage(theme::WINDOW);
    let looks = |stage: &mut Stage, avatar: &str| {
        let mut world = scene("canais");
        world.send(Local::Open(Dialog::Profile(jambo_ui::Person {
            name: "Nikolas".into(),
            avatar: Some(avatar.into()),
            banner: None,
            motion: None,
            error: None,
        })));
        stage.forget();
        stage.frame(&mut world);
        stage.texts(&world)
    };
    let said = |all: &[String]| {
        all.iter()
            .any(|t| t.contains("Não consegui abrir a sua foto"))
    };
    assert!(said(&looks(&mut stage, "estragada")));
    assert!(!said(&looks(&mut stage, "foto:4")));
}

#[test]
fn a_tela_de_erro_diz_se_foi_ao_abrir_ou_no_meio_do_uso() {
    let mut stage = stage(theme::WINDOW);
    let failed = |stage: &mut Stage, mut world: World| {
        world.on(Event::NodeFailed("acesso negado (os error 5)".into()));
        stage.forget();
        stage.frame(&mut world);
        stage.texts(&world).join("\n")
    };
    let opening = failed(&mut stage, World::closed(still()));
    assert!(opening.contains("não conseguiu abrir"), "{opening}");
    let using = failed(&mut stage, scene("chamada"));
    assert!(using.contains("parou de funcionar"), "{using}");
    for all in [opening, using] {
        assert!(
            !all.contains("os error"),
            "o detalhe técnico só vai pro registro"
        );
        assert!(all.contains("Tentar de novo") && all.contains("Fechar"));
    }
}

/// O contraste entre duas cores, de 1 a 21, pela conta da WCAG.
fn contrast(a: &[u8], b: &[u8]) -> f32 {
    let light = |c: &[u8]| {
        let part = |c: u8| {
            let c = f32::from(c) / 255.0;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(c[0]) + 0.7152 * part(c[1]) + 0.0722 * part(c[2])
    };
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

#[test]
fn o_erro_da_atualizacao_da_pra_ler() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("atualizacao-erro");
    let error = world.app.updates.error.clone().expect("um erro na faixa");
    let (size, rgba) = stage.picture(&mut world, 1.0);
    let all = stage.placed(&world);
    let found = all.iter().find(|(_, t)| *t == error);
    let (place, _) = found.unwrap_or_else(|| panic!("falta {error:?} em {all:?}"));
    let at = |x: u32, y: u32| {
        let i = ((y * size.width + x) * 4) as usize;
        &rgba[i..i + 3]
    };
    let (left, top) = (place.x as u32, place.y as u32);
    let back = at(left - 4, top);
    let columns = left..left + place.width as u32;
    let points = columns.flat_map(|x| (top..top + place.height as u32).map(move |y| (x, y)));
    // O ponto mais forte é o meio de uma letra, onde a cor é a do texto.
    let best = points
        .map(|(x, y)| contrast(at(x, y), back))
        .fold(1.0, f32::max);
    assert!(best >= 4.5, "contraste {best:.2}");
}

#[test]
fn os_avisos_cabem_na_menor_janela() {
    let mut stage = stage(theme::WINDOW_MIN);
    for id in ProblemId::ALL {
        let mut world = scene("chamada");
        world.on(Event::Problem(*id));
        stage.forget();
        stage.frame(&mut world);
        let words = id.text();
        let all = stage.placed(&world);
        for part in [words.title, words.why, words.fix] {
            let (place, _) = all
                .iter()
                .find(|(_, t)| t == part)
                .expect("o texto do aviso");
            let window = Rectangle::with_size(stage.size);
            assert!(place.is_within(&window), "{id:?}: {place:?}");
        }
    }
}

#[test]
fn so_diz_que_o_aparelho_sumiu_com_uma_lista_na_mao() {
    let mut stage = stage(theme::WINDOW);
    let mut look = |mics: Vec<Device>| {
        let mut world = scene("ajustes-audio");
        world.on(Event::Devices(Listed {
            mics: Some(mics),
            ..Listed::default()
        }));
        world.send(Local::Change(Change::Mic(Some("sumido".into()))));
        stage.forget();
        stage.frame(&mut world);
        stage.texts(&world).join("\n")
    };
    let gone = "o aparelho escolhido não está conectado";
    let other = Device {
        id: "m1".into(),
        name: "Outro".into(),
    };
    // Pra tela, a que não chegou e a que falhou são assim: vazias.
    let empty = look(Vec::new());
    assert!(!empty.contains(gone));
    assert!(empty.contains("não sei se está conectado"), "{empty}");
    assert!(look(vec![other]).contains(gone));
}

#[test]
fn quem_fala_com_o_seu_outro_pc_nao_aparece_como_tentando_de_novo() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("avisos-de-dois-pcs");
    stage.frame(&mut world);
    let all = stage.texts(&world);
    assert!(all.iter().any(|t| t == "No seu outro PC"), "{all:?}");
}

#[test]
fn os_numeros_separam_a_variacao_da_rede_da_espera_antes_de_tocar() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("chamada");
    world.send(Local::Open(Dialog::Links { numbers: true }));
    stage.frame(&mut world);
    let all = stage.texts(&world).join("\n");
    assert!(all.contains("variação da rede de 4 ms"), "{all}");
    assert!(all.contains("espera de 40 ms antes de tocar"), "{all}");
}

// ——— O mouse, como no inventário da v0.1.3 ———

#[test]
fn com_entrar_no_clique_desligado_so_o_duplo_clique_entra() {
    let mut stage = stage(theme::WINDOW);
    let prefs = Prefs {
        join_on_click: false,
        ..still()
    };
    let mut world = scenes::lobby_with(prefs, scenes::members());
    stage.frame(&mut world);
    let games = Point::new(110.0, 327.0);
    stage.click(&mut world, games);
    world.run(100);
    assert_eq!(world.app.selected(), "jogos");
    assert_eq!(world.app.call.channel, None);
    stage.click(&mut world, games);
    world.run(3000);
    assert_eq!(world.app.call.channel.as_deref(), Some("jogos"));
}

#[test]
fn o_botao_direito_abre_o_volume_dos_outros_e_nao_o_seu() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("chamada");
    stage.frame(&mut world);
    // Você e outra pessoa, na lista da esquerda e na da direita.
    let rows = [((100.0, 242.0), false), ((100.0, 276.0), true)];
    let members = [((1070.0, 68.0), false), ((1070.0, 130.0), true)];
    for (at, opens) in rows.into_iter().chain(members) {
        stage.click_with(&mut world, at.into(), mouse::Button::Right);
        assert_eq!(volume_at(&world).is_some(), opens, "{at:?}");
        world.send(Local::CloseMenu);
        stage.frame(&mut world);
    }
}

#[test]
fn a_janelinha_so_fecha_com_o_clique_inteiro_fora_dela() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("canal-editar");
    stage.frame(&mut world);
    let left = mouse::Button::Left;
    let (inside, outside) = (Point::new(500.0, 357.0), Point::new(100.0, 357.0));
    // Selecionar o texto do campo e soltar fora não pode perder o que foi digitado.
    stage.mouse(&mut world, inside, &[mouse::Event::ButtonPressed(left)]);
    stage.mouse(&mut world, outside, &[mouse::Event::ButtonReleased(left)]);
    assert!(world.ui.dialog().is_some());
    stage.click(&mut world, Point::new(480.0, 300.0));
    assert!(world.ui.dialog().is_some());
    let channel = world.app.call.channel.clone();
    stage.click(&mut world, Point::new(616.0, 530.0));
    assert!(world.ui.dialog().is_none());
    world.run(1000);
    assert_eq!(
        world.app.call.channel, channel,
        "clicou no que estava atrás"
    );
}
