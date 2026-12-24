//! As telas da vitrine por inteiro: desenhadas, clicadas e usadas pelo teclado, sem abrir
//! janela. Precisa de uma placa de vídeo; o Windows traz uma por software.

#[allow(dead_code)]
#[path = "../examples/vitrine/scenes.rs"]
mod scenes;
#[allow(dead_code)]
#[path = "../examples/vitrine/stage.rs"]
mod stage;
#[allow(dead_code)]
#[path = "../examples/vitrine/world.rs"]
mod world;

use std::time::Duration;

use iced::{keyboard::key::Named, Point, Size};
use iced_runtime::core::window::RedrawRequest;
use jambo_app::{settings::Prefs, Action, Event, Screen, Video, View};
use jambo_ui::{theme, Dialog, Local, Menu, Tab};

use self::{stage::Stage, world::World};

fn scene(name: &str) -> World {
    let found = scenes::ALL.iter().find(|(n, _)| *n == name);
    found.unwrap_or_else(|| panic!("não existe {name}")).1()
}

fn stage(size: Size) -> Stage {
    Stage::new(size).expect("uma placa de vídeo, nem que seja por software")
}

/// Dá tempo de o que estava entrando em cena acabar, e diz quando a tela quer ser desenhada
/// de novo. O mais demorado é o "Sem som", que espera 2 s.
fn settled(stage: &mut Stage, world: &mut World) -> RedrawRequest {
    for _ in 0..30 {
        if stage.frame(world) == RedrawRequest::Wait {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // E continua parada.
    stage.frame(world)
}

#[test]
fn todas_as_telas_aguentam_qualquer_tamanho_e_o_teclado() {
    let sizes = [
        theme::WINDOW,
        theme::WINDOW_MIN,
        // Menor do que a janela deixa, como na hora de minimizar.
        Size::new(160.0, 28.0),
        Size::new(1.0, 1.0),
    ];
    for size in sizes {
        let mut stage = stage(size);
        for (_, scene) in scenes::ALL {
            let mut world = scene();
            stage.forget();
            stage.frame(&mut world);
            stage.tab(&mut world, false);
            stage.tab(&mut world, true);
            stage.click(&mut world, Point::new(size.width / 2.0, size.height / 2.0));
            stage.frame(&mut world);
        }
    }
}

#[test]
fn parada_a_tela_nao_se_redesenha() {
    let mut stage = stage(theme::WINDOW);
    let still = [
        "erro-fatal",
        "entrada",
        "diagnostico",
        "canais",
        "chamada",
        "expandido",
        "ajustes-audio",
        "compartilhar",
        "conexoes",
        "avisos",
        "cesta",
        "nomes-longos",
    ];
    for name in still {
        stage.forget();
        let redraw = settled(&mut stage, &mut scene(name));
        assert_eq!(redraw, RedrawRequest::Wait, "{name}");
    }
}

#[test]
fn o_fundo_animado_para_com_a_janela_escondida_ou_sem_movimento() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scenes::lobby_with(Prefs::default(), scenes::members());
    assert!(world.app.prefs().animated_background);
    let redraw = settled(&mut stage, &mut world);
    assert_ne!(redraw, RedrawRequest::Wait, "o fundo se mexe");
    world.ui.set_shown(false);
    assert_eq!(settled(&mut stage, &mut world), RedrawRequest::Wait);
    world.ui.set_shown(true);
    world.ui.set_reduce_motion(true);
    assert_eq!(settled(&mut stage, &mut world), RedrawRequest::Wait);
}

#[test]
fn um_clique_no_meio_entra_no_canal() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("canais");
    stage.frame(&mut world);
    stage.click(&mut world, Point::new(616.0, 530.0));
    assert_eq!(world.app.call.channel.as_deref(), Some("geral"));
}

#[test]
fn o_tab_anda_pelos_botoes_e_o_enter_aperta() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("canal-editar");
    stage.frame(&mut world);
    // Atrás da janelinha nada recebe o foco: fechar, nome, apagar, cancelar.
    for _ in 0..4 {
        stage.tab(&mut world, false);
    }
    stage.key(&mut world, Named::Enter);
    assert!(world.ui.dialog().is_none(), "o quarto é o Cancelar");

    // E pra trás dá a volta: o último é o Salvar.
    let mut world = scene("canal-editar");
    stage.forget();
    stage.frame(&mut world);
    stage.tab(&mut world, true);
    stage.key(&mut world, Named::Enter);
    assert!(world.ui.dialog().is_none(), "salvou e fechou");
}

#[test]
fn com_o_menu_aberto_o_tab_fica_nele() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("qualidade");
    let before = world.app.prefs().cam_quality;
    stage.frame(&mut world);
    stage.tab(&mut world, false);
    stage.key(&mut world, Named::Enter);
    assert_ne!(world.app.prefs().cam_quality, before, "a primeira opção");
    assert!(world.ui.menu().is_none(), "escolheu, fechou");
}

#[test]
fn o_esc_fecha_so_o_que_esta_por_cima() {
    let mut world = scene("expandido");
    world.send(Local::Open(Dialog::Links { numbers: false }));
    world.act(Action::OpenSettings);
    world.send(Local::Tab(Tab::Audio));
    world.send(Local::Menu(Menu::Select(jambo_ui::Select::Mic)));

    world.send(Local::Escape);
    assert!(world.ui.menu().is_none());
    assert!(world.app.panel.open, "Ajustes continua");
    world.send(Local::Escape);
    assert!(!world.app.panel.open);
    assert!(world.ui.dialog().is_some(), "Conexões continua");
    world.send(Local::Escape);
    assert!(world.ui.dialog().is_none());
    assert!(world.app.expanded(), "o modo expandido continua");
    world.send(Local::Escape);
    assert!(!world.app.expanded());
    world.send(Local::Escape);
    assert!(world.app.call.channel.is_some(), "Esc nunca sai da chamada");
}

#[test]
fn fechar_com_mudanca_pergunta_e_aplicar_e_fechar_fecha() {
    let mut world = scene("ajustes-interface");
    assert!(world.app.panel.open, "tentou fechar, e perguntou");
    world.send(Local::ApplyAndClose);
    assert!(!world.app.panel.open);
    assert!(!world.app.prefs().jambos, "aplicou");
}

#[test]
fn gravando_a_tecla_ela_vai_pro_ajuste_e_nao_pros_botoes() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("ajustes-audio");
    world.send(Local::Change(jambo_ui::Change::Voice(
        jambo_app::settings::VoiceMode::Apertar,
    )));
    stage.frame(&mut world);
    world.send(Local::Record(true));
    // O volume do teclado não dá pra segurar: diz isso e espera outra.
    stage.key(&mut world, Named::AudioVolumeUp);
    let refused = |stage: &mut Stage, world: &World| {
        let all = stage.texts(world);
        all.iter().any(|t| t.contains("Essa tecla não serve"))
    };
    assert!(refused(&mut stage, &world));
    stage.key(&mut world, Named::F9);
    assert!(!refused(&mut stage, &world));
    world.send(Local::ApplyAndClose);
    world.run(1000);
    assert_eq!(world.app.prefs().ptt_key, "F9");
}

#[test]
fn a_escolha_da_tela_some_quando_compartilha() {
    let mut world = scene("compartilhar");
    assert!(world.app.call.picker.is_some());
    world.send(Local::Share(3));
    assert!(world.app.call.picker.is_none());
    assert!(world.app.call.screen.live.is_some());
}

#[test]
fn o_video_de_quem_parou_nao_volta() {
    let mut stage = stage(theme::WINDOW);
    let mut world = scene("chamada-videos");
    stage.frame(&mut world);
    world.on(Event::Video {
        id: "bia".into(),
        kind: Video::Screen,
        on: false,
    });
    assert!(world.ui.slot("bia", Video::Screen).is_empty());
    assert!(!world.ui.slot("jo", Video::Screen).is_empty());
}

#[test]
fn sair_de_ajustes_pro_diagnostico() {
    let mut world = scene("ajustes-sobre");
    world.send(Local::Go(View::Diagnostics));
    assert!(!world.app.panel.open);
    assert_eq!(world.app.screen(), Screen::Diagnostics);
}
