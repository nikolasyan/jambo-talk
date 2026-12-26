//! O que vai pra cada um, ligações, versões e gente demais.

use std::collections::BTreeMap;

use super::world::*;
use crate::{
    problems::ProblemId,
    settings::{Prefs, Quality},
    *,
};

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
fn quando_o_atrasado_sou_eu_o_aviso_e_pra_mim() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana"), here("bia")]);
    w.up(&["ana"]);
    w.link("bia", LinkState::MineIsOld);
    assert!(w.app.call.old.is_empty());
    assert_eq!(w.alerts(), [ProblemId::MyOldVersion]);
    w.link("bia", LinkState::Direct);
    assert!(w.alerts().is_empty());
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
fn tirar_o_ruido_de_uma_pessoa_fica_salvo_e_vale_quando_ela_volta() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana"), live("bia")]);
    w.up(&["ana", "bia"]);
    assert!(w.cleaned.is_empty(), "já vem desligado: nada a dizer");
    w.act(Action::ToggleClean("ana".into()));
    assert_eq!(w.cleaned, BTreeMap::from([("ana".into(), true)]));
    w.run(1000);
    assert!(w.saved.as_ref().unwrap().cleaned.contains("ana"));
    // Saiu do canal e entrou de novo: a voz dela é outra, e o pedido vai de novo.
    w.cleaned.clear();
    w.act(Action::Leave);
    w.run(1000);
    w.enter();
    w.presence(vec![live("ana"), live("bia")]);
    w.up(&["ana", "bia"]);
    assert_eq!(w.cleaned.get("ana"), Some(&true));
    w.act(Action::ToggleClean("ana".into()));
    assert_eq!(w.cleaned.get("ana"), Some(&false));
    w.run(1000);
    assert!(w.saved.as_ref().unwrap().cleaned.is_empty());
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

/// Só a tela, em 1080p, pra ana, com a internet que cada segundo disser.
pub fn screen_to_ana() -> World {
    let mut w = World::with(Prefs {
        screen_quality: Quality::Alta,
        ..Prefs::default()
    });
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.tells("ana", false, &[]);
    w.share();
    w
}

/// Passa esses segundos com essa banda, sem fila nem perda. Devolve quantas vezes o aviso de
/// menos qualidade apareceu, contando se ele já estava na tela.
fn seconds(w: &mut World, mbps: f64, secs: u32) -> u32 {
    let shown = |w: &World| w.alerts().contains(&ProblemId::VideoReduced);
    let mut times = 0;
    for _ in 0..secs {
        let before = shown(w);
        let measure = Measure {
            up_bps: Some((mbps * 1e6) as u64),
            rtt_ms: Some(40.0),
            queue_ms: Some(1.0),
            loss: Some(0.0),
            ..Measure::default()
        };
        w.on(Event::Measure {
            id: "ana".into(),
            measure,
            numbers: links::LinkNumbers::default(),
        });
        w.run(1000);
        let new = !before && shown(w);
        assert!(!new || w.app.call.plans["ana"].visible, "avisou já boa");
        times += u32::from(new);
    }
    times
}

/// A banda que o registro da primeira chamada anotou, de 10 em 10 s, das 14:15:36 às 14:20:46.
/// Nem fila nem perda, e a tela seguiu a 30 quadros por segundo. O app avisou 4 vezes até aí.
const FIRST_CALL: [f64; 32] = [
    2.28, 4.16, 10.13, 10.13, 11.54, 11.54, 11.54, 12.09, 3.85, 10.62, 14.30, 14.30, 14.92, 14.92,
    14.92, 9.59, 10.90, 11.36, 2.24, 5.70, 11.33, 12.36, 4.97, 9.40, 1.79, 3.71, 4.91, 5.77, 6.00,
    9.11, 2.01, 3.96,
];

#[test]
fn a_internet_da_primeira_chamada_nao_repete_o_aviso() {
    let mut w = screen_to_ana();
    seconds(&mut w, 2.0, 40);
    let mut times = Vec::new();
    for mbps in FIRST_CALL {
        times.push(seconds(&mut w, mbps, 10));
        println!("{mbps} {:?} {}", w.encode[&Video::Screen], w.alerts().len());
    }
    assert!(times.iter().sum::<u32>() <= 1, "{times:?}");
}

#[test]
fn queda_longa_avisa_uma_vez_e_o_aviso_sai_quando_a_imagem_volta() {
    let mut w = screen_to_ana();
    seconds(&mut w, 20.0, 60);
    assert!(w.alerts().is_empty());
    assert_eq!(seconds(&mut w, 1.0, 10), 0, "ainda pode ser um soluço");
    assert_eq!(seconds(&mut w, 1.0, 20), 1);
    assert_eq!(seconds(&mut w, 1.0, 300), 0, "fica na tela, sem repetir");
    assert_eq!(w.alerts(), [ProblemId::VideoReduced]);
    seconds(&mut w, 20.0, 60);
    assert!(w.alerts().is_empty());
}

#[test]
fn oscilacao_nao_avisa_e_depois_de_um_aviso_so_uma_queda_longa_avisa_de_novo() {
    let mut w = screen_to_ana();
    seconds(&mut w, 20.0, 60);
    for _ in 0..10 {
        assert_eq!(seconds(&mut w, 1.5, 5), 0);
        assert_eq!(seconds(&mut w, 20.0, 40), 0);
    }
    assert_eq!(seconds(&mut w, 1.0, 40), 1);
    seconds(&mut w, 20.0, 90);
    assert!(w.alerts().is_empty());
    // Já foi dito há pouco: mais uma queda parecida não repete.
    assert_eq!(seconds(&mut w, 1.0, 40), 0);
    seconds(&mut w, 20.0, 90);
    // Mas uma séria e longa nunca fica calada.
    assert_eq!(seconds(&mut w, 1.0, 90), 1);
}

/// O caminho mudou, e o `jambo-core` começa a medir a banda de novo. Nos registros isso se repete
/// de minuto em minuto, com a banda voltando em uns 20 s (2,2, 5,7 e 11,3 Mbps, de 10 em 10 s).
#[test]
fn medir_a_banda_de_novo_a_cada_minuto_nao_avisa() {
    let mut w = screen_to_ana();
    seconds(&mut w, 12.0, 60);
    for minute in 0..15 {
        let times = [(2.2, 10), (5.7, 10), (11.3, 40)].map(|(mbps, s)| seconds(&mut w, mbps, s));
        assert_eq!(times, [0; 3], "{minute}");
    }
}

/// A ligação com a ana cai de tempos em tempos, por esses ms. Devolve quantas vezes avisou e por
/// quantos segundos o aviso ficou na tela, em 30 minutos.
fn dropping(mbps: f64, every: u32, gone_ms: u64) -> (u32, u32) {
    let mut w = screen_to_ana();
    let (mut times, mut on_screen) = (0, 0);
    for _ in 0..1800 / every {
        for _ in 0..every {
            times += seconds(&mut w, mbps, 1);
            on_screen += u32::from(w.alerts().contains(&ProblemId::VideoReduced));
        }
        w.link("ana", LinkState::Reconnecting);
        let before = w.alerts().contains(&ProblemId::VideoReduced);
        w.run(gone_ms);
        times += u32::from(!before && w.alerts().contains(&ProblemId::VideoReduced));
        w.up(&["ana"]);
        w.run(100);
        w.tells("ana", false, &[]);
    }
    (times, on_screen)
}

#[test]
fn ligacao_que_cai_toda_hora_nao_cala_o_aviso_nem_o_repete() {
    // Cai por 2 s, e por 8 s, quando o app já esqueceu o que a pessoa queria ver.
    for (mbps, gone_ms) in [(1.5, 2000), (1.5, 8000), (0.8, 2000), (0.8, 8000)] {
        for every in [20, 75] {
            let (times, on_screen) = dropping(mbps, every, gone_ms);
            assert!((1..=2).contains(&times), "{mbps}, {every} s: {times}");
            assert!(on_screen > 1500, "{mbps}, {every} s: {on_screen}");
        }
    }
    // Com internet boa, a imagem se refaz a cada queda e não há o que dizer.
    for every in [20, 75] {
        assert_eq!(dropping(20.0, every, 2000), (0, 0), "{every} s");
    }
}

#[test]
fn ligacao_que_nao_volta_tira_o_aviso() {
    let mut w = screen_to_ana();
    seconds(&mut w, 1.0, 90);
    assert_eq!(w.alerts(), [ProblemId::VideoReduced]);
    w.link("ana", LinkState::Reconnecting);
    w.run(20_000);
    assert_eq!(w.alerts(), [ProblemId::VideoReduced], "ainda pode voltar");
    w.run(45_000);
    assert!(!w.alerts().contains(&ProblemId::VideoReduced));
}

#[test]
fn todo_480p_longo_que_ninguem_escolheu_tem_motivo_e_aviso() {
    let long = |w: &mut World, mbps: f64, how: &str| {
        assert_eq!(seconds(w, mbps, 120), 1, "{how}, {mbps} Mbps");
        assert_eq!(w.sends["ana"].screen, Level::Light, "{how}, {mbps} Mbps");
        let why = w.app.limited("ana", Video::Screen);
        assert_eq!(why, Some(links::Limit::Internet), "{how}, {mbps} Mbps");
    };
    // Desde o começo.
    for mbps in [0.8, 0.9, 1.0] {
        long(&mut screen_to_ana(), mbps, "desde o começo");
    }
    // Fechou a tela por 45 s e abriu de novo, com a internet na mesma.
    let mut w = screen_to_ana();
    seconds(&mut w, 1.0, 200);
    assert_eq!(w.alerts(), [ProblemId::VideoReduced]);
    let state = PeerState::default();
    w.on(Event::Peer {
        id: "ana".into(),
        state,
    });
    seconds(&mut w, 1.0, 45);
    assert!(w.alerts().is_empty());
    w.tells("ana", false, &[]);
    long(&mut w, 1.0, "reabriu");
    // Saiu do canal e entrou de novo.
    w.act(Action::Leave);
    w.run(3000);
    w.enter_noisy();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.tells("ana", false, &[]);
    w.share();
    long(&mut w, 1.0, "voltou pro canal");
}

#[test]
fn preso_na_leve_sem_saber_da_internet_diz_que_nao_sabe() {
    let mut w = screen_to_ana();
    for _ in 0..60 {
        let measure = Measure {
            queue_ms: Some(1.0),
            loss: Some(0.0),
            ..Measure::default()
        };
        w.on(Event::Measure {
            id: "ana".into(),
            measure,
            numbers: Default::default(),
        });
        w.run(1000);
    }
    assert_eq!(w.sends["ana"].screen, Level::Light);
    let why = w.app.limited("ana", Video::Screen);
    assert_eq!(why, Some(links::Limit::Held));
    // A imagem está chegando: não é o aviso de vídeo que não chega.
    assert_eq!(w.alerts(), [ProblemId::VideoReduced]);
}

#[test]
fn em_1080p_com_menos_de_metade_da_taxa_tambem_avisa() {
    let mut w = screen_to_ana();
    seconds(&mut w, 20.0, 60);
    assert_eq!(seconds(&mut w, 1.9, 120), 1);
    assert_eq!(w.sends["ana"].screen, Level::Good);
}

#[test]
fn quem_fecha_a_tela_leva_a_conta_junto() {
    let mut w = screen_to_ana();
    seconds(&mut w, 20.0, 60);
    let state = PeerState::default();
    for _ in 0..5 {
        // Quase deu pra avisar, e ela fechou.
        assert_eq!(seconds(&mut w, 1.0, 17), 0);
        let (id, state) = ("ana".into(), state.clone());
        w.on(Event::Peer { id, state });
        w.run(1000);
        w.tells("ana", false, &[]);
        assert_eq!(seconds(&mut w, 20.0, 20), 0);
    }
}

#[test]
fn conta_antiga_nao_vira_aviso_com_a_imagem_ja_boa() {
    let mut w = screen_to_ana();
    seconds(&mut w, 20.0, 60);
    assert_eq!(seconds(&mut w, 1.0, 40), 1);
    let mut good = 0;
    while !w.alerts().is_empty() {
        seconds(&mut w, 20.0, 1);
        good += 1;
        assert!(good < 60);
    }
    // Faltando pouco pros 10 minutos, uma queda que quase avisa.
    seconds(&mut w, 20.0, 545);
    assert_eq!(seconds(&mut w, 1.0, 45), 0);
    assert_eq!(seconds(&mut w, 20.0, 120), 0);
    // Seja qual for o tamanho da queda, `seconds` confere que o aviso não chega depois dela.
    for secs in 10..40 {
        let mut w = screen_to_ana();
        seconds(&mut w, 20.0, 60);
        seconds(&mut w, 1.0, secs);
        seconds(&mut w, 20.0, 60);
    }
}

#[test]
fn com_varias_pessoas_basta_uma_mal_e_e_um_aviso_so() {
    let mut w = sharing(3);
    assert!(w.alerts().is_empty());
    let count = |w: &mut World, secs: u32| {
        let shown = |w: &World| w.alerts().contains(&ProblemId::VideoReduced);
        let mut times = 0;
        for _ in 0..secs {
            let before = shown(w);
            w.run(1000);
            times += u32::from(!before && shown(w));
        }
        times
    };
    w.internet("bia", 1.5, false);
    assert_eq!(count(&mut w, 60), 1, "só a Bia mal");
    w.internet("ana", 1.5, false);
    assert_eq!(count(&mut w, 60), 0, "a Ana também: o aviso já está lá");
    // A Bia melhora, e a Ana continua mal.
    w.internet("bia", 100.0, false);
    assert_eq!(count(&mut w, 60), 0);
    assert_eq!(w.alerts(), [ProblemId::VideoReduced]);
    // A Ana sai: quem ficou recebe bem.
    w.presence(vec![here("bia"), here("caio")]);
    w.run(15_000);
    assert!(w.alerts().is_empty());
}

#[test]
fn piora_que_ninguem_nota_nao_avisa_e_ver_numeros_segue_dizendo() {
    let mut w = screen_to_ana();
    seconds(&mut w, 20.0, 60);
    // Cabe quase tudo: a imagem segue em 1080p, com um pouco menos de taxa.
    assert_eq!(seconds(&mut w, 3.2, 300), 0);
    assert_eq!(w.sends["ana"].screen, Level::Good);
    assert_eq!(
        w.app.limited("ana", Video::Screen),
        Some(links::Limit::Internet)
    );
}

#[test]
fn abrir_a_tela_de_novo_depois_de_uma_queda_antiga_nao_e_internet_ruim() {
    let mut w = screen_to_ana();
    seconds(&mut w, 20.0, 60);
    seconds(&mut w, 1.0, 5);
    seconds(&mut w, 20.0, 90);
    let state = PeerState::default();
    w.on(Event::Peer {
        id: "ana".into(),
        state,
    });
    seconds(&mut w, 20.0, 10);
    w.tells("ana", false, &[]);
    seconds(&mut w, 20.0, 4);
    assert_eq!(w.sends["ana"].screen, Level::Light, "está só começando");
    assert_eq!(w.app.limited("ana", Video::Screen), None);
}
