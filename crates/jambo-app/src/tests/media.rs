//! O que vai pra cada um, ligações, versões e gente demais.

use super::world::*;
use crate::{problems::ProblemId, settings::Quality, *};

const NAMES: [&str; 7] = ["ana", "bia", "caio", "davi", "edu", "fabi", "gui"];

/// Você com a câmera e a tela ligadas, e essa gente toda querendo ver.
fn sharing(people: usize) -> World {
    let mut w = World::new();
    w.enter();
    let names = &NAMES[..people];
    w.presence(names.iter().map(|id| here(id)).collect());
    w.up(names);
    for id in names {
        w.tells(id, false, &[]);
        w.internet(id, 100.0, false);
    }
    w.act(Action::ToggleCam);
    w.share();
    w.run(60_000);
    w
}

#[test]
fn manda_so_o_que_cada_um_quer_e_liga_so_as_compressoes_em_uso() {
    let mut w = sharing(2);
    let all = Sends {
        cam: Level::Good,
        screen: Level::Good,
        screen_sound: true,
    };
    assert_eq!((w.sends["ana"], w.sends["bia"]), (all, all));
    let (good, light) = w.encode[&Video::Cam];
    assert!(good.is_some() && light.is_none());

    let state = PeerState::default(); // Não quer ver nada.
    for id in ["ana", "bia"] {
        let (id, state) = (id.into(), state.clone());
        w.on(Event::Peer { id, state });
    }
    assert_eq!(w.sends["ana"], Sends::default());
    assert_eq!(w.encode[&Video::Cam], (None, None));
}

#[test]
fn internet_fraca_de_um_so_liga_a_leve_so_pra_ele_e_avisa_se_durar() {
    for people in [2, 5, 7] {
        let mut w = sharing(people);
        assert!(w.alerts().is_empty());
        w.internet("ana", 1.5, false);
        w.run(4000);
        assert!(w.alerts().is_empty(), "ainda pode ser um soluço");
        for _ in 0..30 {
            w.run(1000);
            println!(
                "{people} {:?} {} {:?}",
                w.sends["ana"],
                w.cost("ana"),
                w.encode[&Video::Screen]
            );
        }
        assert_eq!(w.sends["ana"].screen, Level::Light, "{people}");
        assert_eq!(w.sends["bia"].screen, Level::Good, "{people}");
        let (good, light) = w.encode[&Video::Screen];
        assert!(good.is_some() && light.is_some());
        assert!(w.alerts().contains(&ProblemId::VideoReduced), "{people}");
        // Fechou: não volta na hora, mesmo continuando.
        w.act(Action::CloseAlert(ProblemId::VideoReduced));
        w.run(60_000);
        assert!(w.alerts().is_empty());
    }
}

#[test]
fn pelo_intermediario_vai_a_leve_com_o_motivo_e_o_aviso_some_quando_melhora() {
    let mut w = sharing(2);
    w.internet("ana", 50.0, true);
    assert_eq!(w.sends["ana"].screen, Level::Light);
    assert_eq!(w.sends["ana"].cam, Level::Light);
    w.run(10_000);
    assert_eq!(w.app.call.plans["ana"].cut, Some(CutReason::Relay));
    assert_eq!(w.alerts(), [ProblemId::VideoRelay]);
    w.internet("ana", 50.0, false);
    w.run(60_000);
    assert_eq!(w.sends["ana"].screen, Level::Good);
    assert!(w.alerts().is_empty());
}

#[test]
fn video_parado_e_o_pior_aviso() {
    let mut w = sharing(5);
    w.internet("ana", 1.5, false);
    w.internet("bia", 0.2, false);
    w.run(10_000);
    assert_eq!(w.sends["bia"], Sends::default());
    assert_eq!(w.alerts(), [ProblemId::VideoStopped]);
    w.act(Action::ToggleScreen);
    w.act(Action::ToggleCam);
    assert!(w.alerts().is_empty(), "sem vídeo não há o que cortar");
}

#[test]
fn camera_parada_pra_alguem_avisa_em_5_segundos_e_ver_numeros_diz_por_que() {
    let numbers = |w: &mut World| {
        w.on(Event::Measure {
            id: "ana".into(),
            measure: w.app.call.links["ana"].measure,
            numbers: links::LinkNumbers::default(),
        });
        links::describe_numbers(&w.app.call.links["ana"].numbers)
    };
    let row = |what: &'static str, why: &str| (what, format!("não está indo: {why}"));
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.tells("ana", false, &[]);
    w.act(Action::ToggleCam);
    w.run(3000);
    assert!(w.alerts().is_empty(), "ainda está começando");
    assert!(numbers(&mut w).is_empty());
    // Sem medida nenhuma, ninguém pode culpar a internet.
    w.run(4000);
    assert_eq!(w.alerts(), [ProblemId::VideoHeld]);
    let held = "o app ainda não sabe se cabe sem atrasar a voz";
    assert_eq!(numbers(&mut w), [row("Sua câmera", held)]);
    w.internet("ana", 100.0, false);
    w.run(10_000);
    assert!(w.alerts().is_empty() && numbers(&mut w).is_empty());

    // Aqui é a internet: as duas não cabem.
    w.share();
    w.internet("ana", 0.42, false);
    let internet = row("Sua câmera", "internet no limite");
    let (mut told, mut shown) = (false, false);
    for _ in 0..60 {
        w.run(1000);
        assert!(!w.alerts().contains(&ProblemId::VideoHeld));
        told |= w.alerts().contains(&ProblemId::VideoStopped);
        shown |= numbers(&mut w).contains(&internet);
    }
    assert!(told && shown);
    w.act(Action::ToggleCam);
    assert!(!w.alerts().contains(&ProblemId::VideoStopped));
}

#[test]
fn oito_pessoas_funcionam_com_qualidade_menor() {
    let mut w = sharing(7);
    for id in NAMES {
        w.internet(id, 3.0, false);
    }
    w.run(30_000);
    assert!(w.sends.values().any(|s| s.screen != Level::Good));
    assert_eq!(w.app.call.links.len(), 7);
    assert!(w.app.call.links.values().all(Link::is_up));
}

#[test]
fn mais_de_3_cameras_a_alta_vira_media_e_volta() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleCam);
    w.run(100);
    let cam = |id: &str| jambo_core::MemberView {
        cam: true,
        ..here(id)
    };
    w.presence(["ana", "bia", "caio"].map(cam).to_vec());
    // A sua presença não conta a câmera neste mundo: falta uma pessoa.
    assert_eq!(w.app.cam_quality_in_use(), Quality::Alta);
    w.forget();
    w.presence(["ana", "bia", "caio", "davi"].map(cam).to_vec());
    assert_eq!(w.app.cam_quality_in_use(), Quality::Media);
    w.presence(vec![cam("ana")]);
    assert_eq!(w.app.cam_quality_in_use(), Quality::Alta);
}

#[test]
fn camera_que_nunca_abre_vira_aviso_e_o_botao_volta_a_funcionar() {
    let mut w = World::new();
    w.enter();
    w.ms.capture = None;
    w.act(Action::ToggleCam);
    w.run(11_000);
    assert!(w.error().contains("câmera"));
    w.ms.capture = Some(5);
    w.act(Action::ToggleCam);
    w.run(100);
    assert!(w.app.call.cam.live.is_some());
}

#[test]
fn quem_precisa_atualizar_aparece_com_o_aviso_ate_atualizar() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana"), here("bia")]);
    w.up(&["ana"]);
    w.link("bia", LinkState::NeedsUpdate);
    assert_eq!(w.app.call.old.iter().collect::<Vec<_>>(), ["bia"]);
    assert_eq!(w.alerts(), [ProblemId::OldVersion]);
    // Fechou o aviso: ele não volta na mesma hora.
    w.act(Action::CloseAlert(ProblemId::OldVersion));
    w.run(1000);
    assert!(w.alerts().is_empty());
    w.link("bia", LinkState::Direct); // Atualizou.
    assert!(w.app.call.old.is_empty());
}

#[test]
fn a_ligacao_que_volta_fica_sabendo_de_tudo_de_novo() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana")]);
    w.up(&["ana"]);
    w.told.clear();
    w.link("ana", LinkState::Reconnecting);
    assert!(w.told.is_empty());
    w.link("ana", LinkState::Direct);
    assert_eq!(w.told["ana"].viewing, ["ana"]);
}

#[test]
fn volumes_vao_de_0_a_400_e_silenciar_a_tela_lembra_o_de_antes() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana")]);
    w.up(&["ana"]);
    let set = |of, volume| Action::SetVolume {
        id: "ana".into(),
        of,
        volume,
    };
    let gain = |w: &World, of| w.gains[&("ana".to_owned(), of)];
    w.act(set(SoundOf::Voice, 9.0));
    assert_eq!(gain(&w, SoundOf::Voice), 4.0);
    w.act(set(SoundOf::Voice, 1.0));
    w.run(1000);
    assert!(w.saved.as_ref().unwrap().volumes.is_empty());

    w.act(set(SoundOf::Screen, 2.5));
    w.act(Action::ToggleScreenMute("ana".into()));
    assert_eq!(gain(&w, SoundOf::Screen), 0.0);
    w.act(Action::ToggleScreenMute("ana".into()));
    assert_eq!(gain(&w, SoundOf::Screen), 2.5);
    // Arrastou até zero: volta pro que era quando pegou no controle.
    w.act(Action::GrabVolume("ana".into()));
    w.act(set(SoundOf::Screen, 0.5));
    w.act(set(SoundOf::Screen, 0.0));
    w.act(Action::ToggleScreenMute("ana".into()));
    assert_eq!(gain(&w, SoundOf::Screen), 2.5);

    // Desligar o áudio cala todos de uma vez, e os volumes ficam.
    w.act(Action::ToggleDeafen);
    assert!(w.silent);
    assert_eq!(gain(&w, SoundOf::Screen), 2.5);
    w.act(Action::ToggleDeafen);
    assert!(!w.silent);
}

#[test]
fn jambo_so_de_quem_esta_no_canal_com_ponto_valido_e_sem_enxurrada() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    let hit = |x| Hit {
        at: "eu".into(),
        kind: Video::Cam,
        x,
        y: 0.5,
    };
    let shown = |w: &World| {
        let is_jambo = |e: &&Effect| matches!(e, Effect::ShowJambo { .. });
        w.effects.iter().filter(is_jambo).count()
    };
    let throw = |w: &mut World, from: &str, x| {
        let (from, hit) = (from.into(), hit(x));
        w.on(Event::Jambo { from, hit });
    };
    throw(&mut w, "estranho", 0.5);
    for x in [f32::NAN, -0.1, 1.1] {
        throw(&mut w, "ana", x);
        w.act(Action::Throw(hit(x)));
    }
    assert_eq!(shown(&w), 0);
    for _ in 0..30 {
        throw(&mut w, "ana", 0.5);
    }
    assert_eq!(shown(&w), 10);
    w.run(5000);
    throw(&mut w, "ana", 0.5);
    assert_eq!(shown(&w), 11);
    w.on(Event::WindowShown(false));
    throw(&mut w, "ana", 0.5);
    assert_eq!(shown(&w), 11);

    w.act(Action::Throw(hit(0.5)));
    let tossed = |e: &&Effect| matches!(e, Effect::Toss(_));
    let count = w.effects.iter().filter(tossed).count();
    assert_eq!(count, 1, "um só, pra todo mundo");
}
