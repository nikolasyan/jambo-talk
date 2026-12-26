//! O que o segundo crítico achou: cada caso já foi uma falha de verdade. As sequências ao
//! acaso dele estão em `cruel.rs`, e as de banda em `banda.rs`.

use jambo_core::ProfileView;

use super::world::*;
use crate::{
    problems::ProblemId,
    settings::{Devices, Listed, Prefs, Quality, VoiceMode},
    storage::Loaded,
    *,
};

fn hold_to_talk() -> World {
    World::with(Prefs {
        voice_mode: VoiceMode::Apertar,
        ..Prefs::default()
    })
}

fn has(w: &World, effect: &Effect) -> bool {
    w.effects.contains(effect)
}

fn with_cam() -> (World, Ticket) {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleCam);
    w.run(100);
    let ticket = w.app.call.cam.live.unwrap();
    (w, ticket)
}

fn with_screen() -> (World, Ticket) {
    let mut w = World::new();
    w.enter();
    w.share();
    let ticket = w.app.call.screen.live.unwrap();
    w.forget();
    (w, ticket)
}

// ——— Quem se liga antes da lista do canal ———

#[test]
fn tudo_de_quem_chega_antes_da_lista_fica_guardado() {
    let mut w = World::new();
    w.enter();
    w.up(&["ana"]);
    let id = || "ana".to_owned();
    let sending = Sending {
        screen: true,
        screen_sound: true,
        cam: false,
    };
    w.on(Event::Sending { id: id(), sending });
    let (kind, on) = (Video::Screen, true);
    w.on(Event::Video { id: id(), kind, on });
    let measure = Measure {
        rtt_ms: Some(42.0),
        ..Measure::default()
    };
    let numbers = links::LinkNumbers {
        up_kbps: Some(7),
        ..links::LinkNumbers::default()
    };
    w.on(Event::Measure {
        id: id(),
        measure,
        numbers: numbers.clone(),
    });
    assert_eq!(w.visible(), ["eu"]);
    w.presence(vec![live("ana")]);
    w.run(5000);
    assert!(w.app.call.has_picture("ana", Video::Screen));
    assert!(w.app.call.has_screen_sound("ana"));
    assert_eq!(w.app.link_sample("ana").unwrap().rtt_ms, Some(42.0));
    assert_eq!(w.app.call.links["ana"].numbers, numbers);
    assert!(w.app.tiles()[0].picture);
}

#[test]
fn ensurdecido_ninguem_toca_nem_quem_chega_antes_da_lista() {
    let mut w = World::new();
    w.app.cx.saved.volumes.insert("ana".into(), 0.5);
    w.enter();
    w.act(Action::ToggleDeafen);
    assert!(has(&w, &Effect::Silence(true)));
    w.up(&["ana"]);
    // `World` confere o silêncio a cada passo. O volume dela já vale antes da lista.
    assert_eq!(w.gains[&("ana".to_owned(), SoundOf::Voice)], 0.5);
    w.act(Action::ToggleDeafen);
    assert!(!w.silent);
}

// ——— O núcleo que para ———

#[test]
fn nucleo_que_para_na_chamada_cala_fecha_tudo_e_deixa_tentar_de_novo() {
    let (mut w, _) = with_cam();
    w.share();
    w.act(Action::TestMic {
        device: None,
        tune: w.app.prefs().mic_tune(),
    });
    assert!(w.heard());
    w.on(Event::NodeFailed("a rede parou".into()));
    assert_eq!(w.app.screen(), Screen::Fatal);
    assert!(!w.heard() && w.mic.open.is_none() && w.out.open.is_none());
    assert!(w.captures.is_empty() && w.tests.is_empty());
    assert!(w.app.call.channel.is_none() && !w.app.transmitting());
    assert!(w.is_logged("núcleo sai"));

    w.act(Action::Restart);
    assert!(has(&w, &Effect::StartNode));
    assert_eq!(w.app.screen(), Screen::Loading);
    w.run(16_000);
    assert_eq!(w.app.screen(), Screen::Fatal, "também tem prazo");
    w.act(Action::Restart);
    w.on(Event::NodeReady {
        profile: w.profile.clone(),
        group: group(&["geral", "jogos"]),
        members: vec![person("eu", None)],
        report: report(),
    });
    assert_eq!(w.app.screen(), Screen::Channels);
    w.enter();
    assert!(w.heard());
}

#[test]
fn nucleo_que_para_no_meio_da_entrada_nao_abre_o_microfone() {
    for ms in [0, 1, 300, 705] {
        let mut w = World::new();
        w.ms.join = Some(300);
        w.act(Action::Join("geral".into()));
        w.run(ms);
        w.on(Event::NodeFailed("a rede parou".into()));
        w.run(20_000);
        assert!(w.mic.open.is_none() && w.app.call.joining.is_none(), "{ms}");
    }
}

#[test]
fn fechar_sai_de_tudo_grava_e_so_entao_fecha() {
    let (mut w, _) = with_cam();
    w.forget();
    w.act(Action::ToggleMembers);
    assert!(w.saved.is_none(), "ainda esperando parar de mexer");
    w.act(Action::Quit);
    assert!(!w.heard() && w.mic.open.is_none() && w.captures.is_empty());
    assert!(!w.saved.as_ref().unwrap().members_open);
    assert!(w.is_logged("núcleo sai"));
    assert_eq!(w.effects.last(), Some(&Effect::Quit));
}

#[test]
fn da_pra_fechar_na_tela_de_erro() {
    let new = ProfileView {
        id: String::new(),
        name: None,
        avatar: None,
        banner: None,
        motion: None,
        group_code: None,
        groups: Vec::new(),
    };
    let mut w = World::closed(Loaded::default(), new);
    w.on(Event::NodeFailed("a porta está ocupada".into()));
    w.act(Action::Quit);
    assert_eq!(w.effects.last(), Some(&Effect::Quit));
}

// ——— Respostas que nunca vêm ———

#[test]
fn nucleo_que_nao_responde_a_entrada_avisa_e_da_pra_tentar_de_novo() {
    let mut w = World::new();
    w.ms.join = None;
    w.act(Action::Join("geral".into()));
    w.run(19_000);
    assert!(w.app.call.joining.is_some());
    w.run(2000);
    assert!(w.app.call.joining.is_none());
    assert!(w.error().contains("não respondeu"), "{}", w.error());
    assert_eq!(w.mic.open, None);
    assert!(w.is_logged("núcleo sai"), "ele pode ter entrado sem contar");
    w.ms.join = Some(1);
    w.enter();
}

#[test]
fn formulario_sem_resposta_solta_o_botao_e_a_resposta_atrasada_ainda_vale() {
    let mut w = World::new();
    w.app.profile.name = Some("antes".into());
    w.act(Action::SaveProfile {
        name: "depois".into(),
        avatar: None,
        banner: None,
        motion: None,
    });
    let ticket = w.effects.iter().find_map(|e| match e {
        Effect::Node { ticket, .. } => Some(*ticket),
        _ => None,
    });
    let (mut lost, first) = App::new(Loaded::default(), "1.0.0", Default::default());
    drop(first);
    let now = std::time::Duration::from_secs(1);
    let ready = Event::NodeReady {
        profile: w.profile.clone(),
        group: group(&["geral"]),
        members: vec![person("eu", None)],
        report: report(),
    };
    lost.on(ready, now);
    let asked = lost.act(Action::RenameGroup("novo".into()), now);
    let is_node = |e: &Effect| matches!(e, Effect::Node { .. });
    assert!(asked.iter().any(is_node) && lost.form.busy);
    lost.tick(now * 21);
    assert!(!lost.form.busy);
    let error = lost.form.error.as_ref().unwrap();
    assert!(error.contains("não respondeu") && error.contains("Tente de novo"));

    // O perfil que chega fora do prazo é o que o núcleo tem.
    let profile = ProfileView {
        name: Some("tarde".into()),
        ..w.profile.clone()
    };
    let result = Ok(NodeReply::Profile(profile));
    let ticket = ticket.unwrap() + 1000;
    lost.on(Event::NodeDone { ticket, result }, now * 22);
    assert_eq!(lost.profile.name.as_deref(), Some("tarde"));
}

#[test]
fn resposta_repetida_do_nucleo_nao_responde_ao_comando_seguinte() {
    let mut w = World::new();
    w.act(Action::Join("geral".into()));
    let ticket = w.effects.iter().find_map(|e| match e {
        Effect::Node { ticket, .. } => Some(*ticket),
        _ => None,
    });
    let ticket = ticket.unwrap();
    w.run(100);
    w.ms.join = Some(5000);
    w.act(Action::Join("jogos".into()));
    w.run(100);
    let result = Ok(NodeReply::Done);
    w.on(Event::NodeDone { ticket, result });
    assert_eq!(w.app.call.channel, None);
    assert!(w.app.call.joining.is_some());
    w.run(6000);
    assert_eq!(w.app.call.channel.as_deref(), Some("jogos"));
}

#[test]
fn tecla_sem_resposta_avisa_solta_os_ajustes_e_devolve_a_tecla() {
    let mut w = World::new();
    w.enter();
    w.ms.key = None;
    let next = Prefs {
        voice_mode: VoiceMode::Apertar,
        ..Prefs::default()
    };
    w.act(Action::Apply(Box::new(next)));
    assert!(w.app.panel.applying);
    w.run(6000);
    assert!(!w.app.panel.applying);
    assert!(w.app.panel.errors[&Field::PttKey].contains("não respondeu"));
    assert_eq!(w.key, None, "o Windows pode ter dado a tecla sem contar");

    let mut w = hold_to_talk();
    w.ms.key = None;
    w.enter_noisy();
    w.run(6000);
    assert!(w.error().contains("O Windows não respondeu"));
}

#[test]
fn soltar_a_tecla_sem_resposta_avisa() {
    let mut w = hold_to_talk();
    w.enter();
    w.ms.key = None;
    w.act(Action::Leave);
    w.run(6000);
    assert_eq!(w.alerts(), [ProblemId::PttStuck]);
}

#[test]
fn som_sem_resposta_tem_prazo() {
    let mut w = World::new();
    w.ms.chime = None;
    w.act(Action::TestSound(None));
    w.run(11_000);
    assert!(!w.app.sound_test.playing() && w.app.sound_test.error.is_some());
    assert!(w.alerts().is_empty(), "o motivo já está na janela");
    w.act(Action::Join("geral".into()));
    w.run(11_000);
    assert_eq!(w.alerts(), [ProblemId::Sounds]);
}

#[test]
fn gravacao_lista_de_aparelhos_e_exportacao_sem_resposta_avisam() {
    let mut w = World::new();
    w.fail.mute = true;
    w.act(Action::OpenSettings);
    w.act(Action::ToggleMembers);
    w.act(Action::ExportDiagnostics);
    w.run(12_000);
    let mut alerts = w.alerts().to_vec();
    alerts.sort_unstable();
    assert_eq!(alerts, [ProblemId::SettingsUnsaved, ProblemId::DeviceList]);
    assert!(w.app.export.busy());
    w.run(60_000);
    assert!(!w.app.export.busy() && w.app.export.result.as_ref().unwrap().is_err());
}

#[test]
fn lista_de_telas_sem_resposta_fecha_a_escolha_e_avisa() {
    let mut w = World::new();
    w.enter();
    let mut effects = w.app.act(Action::ToggleScreen, w.now());
    effects.retain(|e| *e != Effect::ListScreens);
    w.run(11_000);
    assert!(w.app.call.picker.is_none());
    assert_eq!(w.alerts(), [ProblemId::Screen]);
}

#[test]
fn aparelho_de_som_que_nunca_responde_tem_prazo() {
    let mut w = World::new();
    w.ms.mic = 10_000_000;
    w.fail.out_silent = true;
    w.act(Action::Join("geral".into()));
    w.run(5000);
    assert!(w.app.call.mic.opening());
    w.run(20_000);
    assert!(w.app.call.mic.missing && !w.app.call.mic.opening());
    assert!(w.error().contains("O microfone não respondeu"));
    assert!(w.error().contains("Você não está ouvindo ninguém"));
    assert!(w.alerts().contains(&ProblemId::SpeakerNone));
}

// ——— Câmera e tela ———

#[test]
fn a_tela_que_para_diz_o_motivo_de_cada_um() {
    for (error, alert) in [
        (CaptureError::WindowClosed, None),
        (CaptureError::MonitorGone, Some(ProblemId::ScreenGone)),
        (CaptureError::NoCodec, Some(ProblemId::ScreenBroke)),
        (
            CaptureError::Other("?".into()),
            Some(ProblemId::ScreenBroke),
        ),
    ] {
        let (mut w, ticket) = with_screen();
        w.lose_capture(ticket, error);
        assert!(w.app.call.screen.live.is_none());
        assert_eq!(w.alerts(), alert.as_slice());
        let note = w.app.call.screen_note;
        assert_eq!(note.is_some_and(|t| t.contains("fechou")), alert.is_none());
        // Compartilhar de novo tira o aviso.
        w.share();
        assert!(w.alerts().is_empty() && w.app.call.screen_note.is_none());
    }
}

#[test]
fn a_camera_que_para_ou_nao_abre_diz_o_motivo_de_cada_um() {
    for (error, alert, says) in [
        (CaptureError::CameraGone, ProblemId::CameraGone, "conectada"),
        (
            CaptureError::CameraBusy,
            ProblemId::CameraTaken,
            "Outro programa",
        ),
        (
            CaptureError::CameraBlocked,
            ProblemId::CameraBlocked,
            "Privacidade",
        ),
        (
            CaptureError::CameraFormat,
            ProblemId::CameraBroke,
            "não entende",
        ),
    ] {
        let (mut w, ticket) = with_cam();
        w.lose_capture(ticket, error.clone());
        assert_eq!(w.alerts(), [alert]);
        w.fail.cam = Some(error);
        w.act(Action::ToggleCam);
        w.run(100);
        assert!(w.alerts().is_empty());
        assert!(w.error().contains(says), "{}", w.error());
    }
}

#[test]
fn tela_que_nao_da_pra_comecar_diz_por_que() {
    for (error, alert) in [
        (CaptureError::WindowClosed, ProblemId::ScreenClosed),
        (CaptureError::Minimized, ProblemId::ScreenStartMinimized),
        (CaptureError::NoAnswer, ProblemId::Screen),
    ] {
        let mut w = World::new();
        w.enter();
        w.fail.screen = Some(error);
        w.share();
        assert_eq!(w.alerts(), [alert]);
    }
}

#[test]
fn a_camera_velha_cai_no_meio_da_troca_e_a_nova_segue() {
    let (mut w, old) = with_cam();
    w.ms.capture = Some(3000);
    let next = Prefs {
        cam_id: Some("outra".into()),
        ..Prefs::default()
    };
    w.act(Action::Apply(Box::new(next.clone())));
    w.run(500);
    w.lose_capture(old, CaptureError::CameraGone);
    assert!(w.alerts().is_empty() && w.app.panel.applying);
    w.run(5000);
    assert!(w.app.call.cam.live.is_some_and(|new| new != old));
    assert_eq!(w.app.prefs().cam_id.as_deref(), Some("outra"));

    // E se a nova também não abrir, conta que ficou sem câmera.
    let old = w.app.call.cam.live.unwrap();
    w.fail.cam = Some(CaptureError::CameraBusy);
    let next = Prefs {
        cam_id: None,
        ..next
    };
    w.act(Action::Apply(Box::new(next)));
    w.lose_capture(old, CaptureError::CameraGone);
    w.run(5000);
    assert!(w.app.panel.errors.contains_key(&Field::Cam));
    assert!(w.error().contains("Outro programa está usando a câmera"));
}

#[test]
fn clicar_de_novo_com_a_camera_ou_a_tela_abrindo_desiste() {
    let mut w = World::new();
    w.enter();
    w.ms.capture = Some(6000);
    w.act(Action::ToggleCam);
    w.share();
    w.act(Action::ToggleCam);
    w.act(Action::ToggleScreen);
    w.run(8000);
    assert!(w.app.call.cam.live.is_none() && w.app.call.screen.live.is_none());
    assert!(w.captures.is_empty() && w.app.call.picker.is_none());
    assert!(w.alerts().is_empty() && w.error().is_empty());
}

#[test]
fn captura_repetida_ou_que_cai_antes_de_abrir_nao_deixa_a_tela_mentindo() {
    let (mut w, ticket) = with_cam();
    let silence = None;
    w.on(Event::CaptureOpened { ticket, silence });
    assert_eq!(w.app.call.cam.live, Some(ticket));
    assert!(w.captures.contains(&ticket), "a que está ligada continua");

    w.act(Action::ToggleCam);
    w.ms.capture = None;
    w.act(Action::ToggleCam);
    let open = w.effects.iter().rev().find_map(|e| match e {
        Effect::OpenCam { ticket, .. } => Some(*ticket),
        _ => None,
    });
    let ticket = open.unwrap();
    w.lose_capture(ticket, CaptureError::CameraGone);
    assert!(w.error().contains("Não achei a câmera"));
    w.on(Event::CaptureOpened { ticket, silence });
    assert!(w.app.call.cam.live.is_none());
    assert_eq!(w.effects.last(), Some(&Effect::CloseCapture(ticket)));
}

#[test]
fn janela_minimizada_ou_jogo_em_tela_cheia_avisa_ate_voltar() {
    for (why, alert) in [
        (Pause::Minimized, ProblemId::ScreenMinimized),
        (Pause::ExclusiveGame, ProblemId::ScreenExclusive),
        (Pause::Blocked, ProblemId::ScreenBlocked),
    ] {
        let (mut w, ticket) = with_screen();
        w.on(Event::CapturePaused { ticket, why });
        assert_eq!(w.alerts(), [alert]);
        assert_eq!(w.app.call.screen.paused(), Some(why));
        w.on(Event::CaptureResumed(ticket));
        assert!(w.alerts().is_empty());
        w.on(Event::CapturePaused { ticket, why });
        w.act(Action::ToggleScreen);
        assert!(w.alerts().is_empty());
        w.on(Event::CapturePaused { ticket, why }); // Atrasado.
        assert!(w.alerts().is_empty());
    }
}

/// Compartilhando nesta qualidade com a ana, que tem internet de sobra.
fn sharing(quality: Quality) -> (World, Ticket) {
    let mut w = World::new();
    w.app.cx.saved.prefs.screen_quality = quality;
    w.enter();
    w.presence(vec![here("ana")]);
    w.internet("ana", 100.0, false);
    w.tells("ana", false, &[]);
    w.share();
    let ticket = w.app.call.screen.live.unwrap();
    w.run(60_000);
    (w, ticket)
}

fn good(w: &World) -> (u32, u32, u32) {
    let good = w.encode[&Video::Screen].0.unwrap();
    (good.height, good.fps, good.bitrate)
}

#[test]
fn sem_placa_a_imagem_vai_em_720p_a_30_com_aviso() {
    let (mut w, ticket) = sharing(Quality::Fluida);
    assert_eq!(good(&w), (1080, 60, 6_000_000));
    let encoder = |on_card| Event::Encoder { ticket, on_card };
    w.on(encoder(false));
    assert_eq!(good(&w), (720, 30, 2_000_000));
    assert_eq!(w.alerts(), [ProblemId::VideoNoCard]);
    w.on(encoder(true));
    assert!(w.alerts().is_empty());

    // Na média já é isso: não há o que avisar.
    let (mut w, ticket) = sharing(Quality::Media);
    let on_card = false;
    w.on(Event::Encoder { ticket, on_card });
    assert_eq!(good(&w), (720, 30, 2_000_000));
    assert!(w.alerts().is_empty());
}

#[test]
fn o_motor_que_responde_antes_da_captura_abrir_nao_se_perde() {
    let mut w = World::new();
    w.app.cx.saved.prefs.screen_quality = Quality::Alta;
    w.enter();
    w.ms.capture = Some(500);
    w.act(Action::ToggleScreen);
    w.run(10);
    let (source, sound) = (1, true);
    w.act(Action::ShareScreen { source, sound });
    let ticket = w.effects.iter().find_map(|e| match e {
        Effect::OpenScreen { ticket, .. } => Some(*ticket),
        _ => None,
    });
    let (ticket, on_card) = (ticket.unwrap(), false);
    w.on(Event::Encoder { ticket, on_card });
    w.run(1000);
    assert_eq!(w.alerts(), [ProblemId::VideoNoCard]);
}

#[test]
fn pc_que_nao_da_conta_baixa_aos_poucos_e_so_volta_abrindo_de_novo() {
    let (mut w, ticket) = sharing(Quality::Media);
    let frames = |w: &mut World, came, sent, times| {
        for _ in 0..times {
            w.on(Event::Frames { ticket, came, sent });
            w.run(1000);
        }
    };
    frames(&mut w, 2.0, 2.0, 20); // Tela parada: vêm poucos, e saem todos.
    frames(&mut w, 60.0, 29.0, 20); // O monitor dá 60, e a escolha é 30.
    frames(&mut w, 30.0, 10.0, 4); // Um tropeço.
    frames(&mut w, 30.0, 30.0, 1);
    assert_eq!(good(&w).1, 30);
    assert!(w.alerts().is_empty());

    frames(&mut w, 30.0, 18.0, 5);
    assert_eq!(good(&w), (720, 15, 1_200_000));
    assert_eq!(w.alerts(), [ProblemId::VideoSlow]);
    frames(&mut w, 30.0, 15.0, 20);
    assert_eq!(good(&w).0, 720, "agora dá conta");
    frames(&mut w, 30.0, 8.0, 5);
    assert_eq!(good(&w), (480, 15, 800_000));
    frames(&mut w, 30.0, 8.0, 20);
    assert_eq!(good(&w), (480, 15, 800_000), "é o mínimo");

    w.act(Action::ToggleScreen);
    assert!(w.alerts().is_empty());
    w.share();
    w.run(60_000);
    assert_eq!(good(&w), (720, 30, 2_000_000));
}

#[test]
fn sem_ninguem_vendo_nao_sair_quadro_nao_e_lentidao() {
    let (mut w, ticket) = with_screen();
    for _ in 0..20 {
        let (came, sent) = (30.0, 0.0);
        w.on(Event::Frames { ticket, came, sent });
        w.run(1000);
    }
    assert!(w.alerts().is_empty());
}

#[test]
fn imagem_que_nao_abre_avisa_ate_abrir_ou_a_pessoa_sair() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana")]);
    w.up(&["ana"]);
    let tell = |w: &mut World, on| {
        let (id, kind) = ("ana".into(), Video::Screen);
        w.on(Event::Unreadable { id, kind, on });
    };
    tell(&mut w, true);
    assert_eq!(w.alerts(), [ProblemId::PictureUnreadable]);
    assert!(w.app.call.is_unreadable("ana", Video::Screen));
    tell(&mut w, false);
    assert!(w.alerts().is_empty());
    tell(&mut w, true);
    w.presence(vec![]);
    assert!(w.alerts().is_empty());
}

// ——— Ligações ———

#[test]
fn dado_estragado_avisa_uma_vez() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    let bad = LinkState::Failed(LinkFailure::BadData);
    w.link("ana", bad);
    assert_eq!(w.alerts(), [ProblemId::BadPeer]);
    w.act(Action::CloseAlert(ProblemId::BadPeer));
    w.link("ana", bad);
    assert!(w.alerts().is_empty());
}

#[test]
fn perfil_de_alguem_em_dois_pcs_avisa_enquanto_durar() {
    let mut w = World::new();
    w.enter();
    w.on(Event::OpenTwice("ana".into()));
    assert!(w.alerts().is_empty(), "nem está no canal");
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    for _ in 0..5 {
        w.on(Event::OpenTwice("ana".into()));
        w.run(30_000);
        assert_eq!(w.alerts(), [ProblemId::OpenTwice]);
    }
    w.run(61_000);
    assert!(w.alerts().is_empty(), "o outro PC desistiu");

    w.on(Event::OpenTwice("ana".into()));
    w.act(Action::CloseAlert(ProblemId::OpenTwice));
    w.on(Event::OpenTwice("ana".into()));
    assert!(w.alerts().is_empty(), "fechado, dá um tempo");
    w.presence(vec![]);
    w.run(1000);
    assert!(w.alerts().is_empty());
}

#[test]
fn o_meu_perfil_em_outro_pc_avisa_pela_ligacao_ou_pelo_programa() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    let elsewhere = LinkState::Failed(LinkFailure::OpenElsewhere);
    w.link("ana", LinkState::Direct);
    w.link("ana", elsewhere);
    assert_eq!(w.alerts(), [ProblemId::SelfTwice]);
    w.link("ana", LinkState::Direct);
    assert!(w.alerts().is_empty());

    // O programa conta por fora: a chamada não apaga, e só ele resolve.
    w.on(Event::Problem(ProblemId::SelfTwice));
    w.run(5000);
    assert_eq!(w.alerts(), [ProblemId::SelfTwice]);
    w.on(Event::Solved(ProblemId::SelfTwice));
    assert!(w.alerts().is_empty());
}

#[test]
fn o_que_as_telas_contam_vira_aviso_e_nao_se_repete_sem_parar() {
    for id in ProblemId::ALL.iter().copied() {
        let mut w = World::new();
        w.enter();
        for _ in 0..100 {
            w.on(Event::Problem(id));
            w.run(16);
        }
        assert_eq!(w.alerts(), [id], "nenhum some sozinho nem vira dois");
        w.act(Action::CloseAlert(id));
        for _ in 0..100 {
            w.on(Event::Problem(id));
            w.run(16);
        }
        // Só a resposta de um clique volta na hora.
        let clicked = matches!(id, ProblemId::LogsFolder | ProblemId::WindowsSettings);
        assert_eq!(!w.alerts().is_empty(), clicked, "{id:?}");
        w.run(10 * 60_000);
        w.on(Event::Problem(id));
        assert_eq!(w.alerts(), [id], "depois de um tempo, avisa de novo");
    }
}

#[test]
fn quem_se_reabriu_sozinho_conta_o_que_houve_mesmo_antes_de_a_rede_ligar() {
    for (id, exports) in [(ProblemId::CameBack, false), (ProblemId::CameBackOut, true)] {
        let mut w = World::closed(Loaded::default(), World::new().app.profile.clone());
        w.on(Event::Problem(id));
        w.run(5000);
        assert_eq!(w.alerts(), [id]);
        assert_eq!(id.text().report, exports);
    }
}

/// Como a v0.1.3 deixou: escolhas com o id do navegador, que não dá pra reconhecer aqui.
fn with_old_devices() -> World {
    let old = legacy::OldDevices {
        mic: Some("mic-antigo".into()),
        cam: Some("cam-antiga".into()),
        ..legacy::OldDevices::default()
    };
    let mut loaded = Loaded::default();
    loaded.saved.old_devices = Some(old);
    World::from(loaded)
}

#[test]
fn lista_que_falhou_nao_gasta_a_escolha_da_versao_antiga() {
    let mut w = with_old_devices();
    let old = |w: &World| w.app.cx.saved.old_devices.clone();
    w.on(Event::Devices(Listed {
        cams: Some(vec![device("webcam")]),
        speakers: Some(vec![device("caixa")]),
        mics: None,
    }));
    let left = old(&w).unwrap();
    assert_eq!((left.mic.as_deref(), left.cam), (Some("mic-antigo"), None));
    let mut alerts = w.alerts().to_vec();
    alerts.sort_unstable();
    let mut expected = [ProblemId::DeviceList, ProblemId::DevicesLost];
    expected.sort_unstable();
    assert_eq!(alerts, expected);
    w.run(1000);
    assert_eq!(w.saved.as_ref().unwrap().old_devices, old(&w), "gravado");

    let all = Devices {
        mics: vec![device("mesa")],
        cams: vec![device("webcam")],
        speakers: vec![device("caixa")],
    };
    w.on(Event::Devices(all.into()));
    assert_eq!(old(&w), None);
    assert!(!w.alerts().contains(&ProblemId::DeviceList));
}

#[test]
fn quem_escolhe_em_ajustes_larga_a_escolha_da_versao_antiga() {
    let mut w = with_old_devices();
    let next = Prefs {
        cam_id: Some("webcam".into()),
        ..w.app.prefs().clone()
    };
    w.act(Action::Apply(Box::new(next)));
    let left = w.app.cx.saved.old_devices.clone().unwrap();
    assert_eq!((left.mic.is_some(), left.cam), (true, None));
}

#[test]
fn a_lista_de_aparelhos_se_refaz_sozinha_sem_mexer_na_edicao() {
    let mut w = World::with(Prefs {
        speaker_id: Some("caixa".into()),
        ..Prefs::default()
    });
    w.enter();
    let plugged = |ids: &[&str]| {
        let speakers = ids.iter().map(|id| device(id)).collect();
        Event::Devices(Listed {
            speakers: Some(speakers),
            ..Devices::default().into()
        })
    };
    w.on(plugged(&["fone"]));
    assert!(w.app.speaker_missing());
    w.act(Action::OpenSettings);
    w.run(100);
    let before = w.app.prefs().clone();
    w.app.panel.errors.insert(Field::Cam, "motivo".into());
    w.on(plugged(&["fone", "caixa"]));
    assert!(!w.app.speaker_missing(), "voltou, com Ajustes aberto");
    assert_eq!(w.app.devices().speakers.len(), 2);
    assert_eq!(*w.app.prefs(), before);
    assert!(w.app.panel.errors.contains_key(&Field::Cam));

    // Uma lista que falha deixa a de antes, e o aviso fechado não volta a cada tentativa.
    w.on(Event::Devices(Listed::default()));
    assert_eq!(w.app.devices().speakers.len(), 2);
    assert_eq!(w.alerts(), [ProblemId::DeviceList]);
    w.act(Action::CloseAlert(ProblemId::DeviceList));
    w.on(Event::Devices(Listed::default()));
    assert!(w.alerts().is_empty());
}

#[test]
fn cada_motivo_da_tecla_tem_o_seu_texto() {
    let mut seen = std::collections::BTreeSet::new();
    for error in [
        KeyError::Taken,
        KeyError::Unknown,
        KeyError::NoAnswer,
        KeyError::Other("erro 5".into()),
    ] {
        let mut w = World::with(Prefs {
            voice_mode: VoiceMode::Apertar,
            ..Prefs::default()
        });
        w.fail.key = Some(error.clone());
        w.enter();
        w.run(100);
        let text = w.error().to_owned();
        assert!(text.contains("tecla F8") && !text.contains("erro 5"));
        assert_eq!(text.contains("outro app"), error == KeyError::Taken);
        assert!(seen.insert(text), "{error:?}");
    }
}

#[test]
fn ver_numeros_diz_o_que_segura_a_qualidade() {
    let numbers = links::LinkNumbers {
        outgoing: vec![links::VideoNumbers {
            screen: true,
            // O que vem de fora não vale: quem sabe é o app.
            limited: Some(links::Limit::Internet),
            ..links::VideoNumbers::default()
        }],
        ..links::LinkNumbers::default()
    };
    let limit = |w: &mut World| {
        let measure = w.app.call.links["ana"].measure;
        w.on(Event::Measure {
            id: "ana".into(),
            measure,
            numbers: numbers.clone(),
        });
        w.app.call.links["ana"].numbers.outgoing[0].limited
    };
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.tells("ana", false, &[]);
    w.on(Event::Peer {
        id: "ana".into(),
        state: PeerState {
            wants_screen: true,
            ..PeerState::default()
        },
    });
    w.share();
    w.internet("ana", 50.0, false);
    w.run(60_000);
    assert_eq!(limit(&mut w), None);
    w.internet("ana", 50.0, true);
    w.run(10_000);
    assert_eq!(limit(&mut w), Some(links::Limit::Relay));
    w.internet("ana", 50.0, false);
    w.run(60_000);
    assert_eq!(limit(&mut w), None);
    w.internet("ana", 1.0, false);
    w.run(20_000);
    assert_eq!(limit(&mut w), Some(links::Limit::Internet));
    w.act(Action::ToggleScreen);
    assert_eq!(limit(&mut w), None, "nada sai");

    let mut w = World::with(Prefs {
        screen_quality: Quality::Alta,
        ..Prefs::default()
    });
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.on(Event::Peer {
        id: "ana".into(),
        state: PeerState {
            wants_screen: true,
            ..PeerState::default()
        },
    });
    w.share();
    w.internet("ana", 100.0, false);
    let ticket = w.app.call.screen.live.unwrap();
    let on_card = false;
    w.on(Event::Encoder { ticket, on_card });
    w.run(60_000);
    assert_eq!(limit(&mut w), Some(links::Limit::Processor));
}

#[test]
fn a_tela_de_erro_diz_se_foi_ao_abrir_ou_no_meio_do_uso_sem_o_detalhe_tecnico() {
    let mut w = World::new();
    assert_eq!(w.app.failure(), None);
    w.enter();
    w.on(Event::NodeFailed("os error 10054 (quinn)".into()));
    let using = w.app.failure().unwrap();
    assert_eq!(using.at, FailedAt::Using);
    w.act(Action::Restart);
    assert_eq!(w.app.failure(), None);
    w.run(16_000);
    let silent = w.app.failure().unwrap();
    assert_eq!(silent.at, FailedAt::Using, "o app já tinha funcionado");
    assert!(silent.why.contains("internet"));

    let (mut app, _) = App::new(Loaded::default(), "1.0.0", Default::default());
    let now = std::time::Duration::from_secs(1);
    app.on(Event::NodeFailed("os error 10048 (quinn)".into()), now);
    let opening = app.failure().unwrap();
    assert_eq!(opening.at, FailedAt::Opening);
    assert_ne!(opening.title, using.title);
    for failure in [using, silent, opening] {
        let all = format!("{} {} {}", failure.title, failure.why, failure.fix);
        assert!(!all.contains("os error"));
        assert!(failure.fix.contains("Tentar de novo"));
    }
}

#[test]
fn quem_o_nucleo_solta_e_ainda_esta_na_lista_comeca_do_zero() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.tells("ana", true, &[]);
    w.on(Event::LinkGone("ana".into()));
    assert_eq!(w.visible(), ["eu", "ana"]);
    assert!(!w.app.call.links["ana"].is_up() && w.app.call.speaking.is_empty());
    w.forget();
    w.up(&["ana"]);
    let sent = |e: &&Effect| matches!(e, Effect::Tell { .. } | Effect::Send { .. });
    assert_eq!(w.effects.iter().filter(sent).count(), 2);
}

// ——— Tecla presa ———

#[test]
fn tecla_que_soltou_sem_avisar_cala_em_ate_um_segundo() {
    let mut w = hold_to_talk();
    w.enter();
    w.on(Event::Key { down: true });
    w.run(9500);
    assert!(w.heard(), "o dedo continua nela");
    w.finger = false; // E o aviso se perdeu.
    w.run(1100);
    assert!(!w.heard() && !w.app.transmitting());
    w.forget();
    w.run(5000);
    assert!(!has(&w, &Effect::CheckKey), "solta, não há o que conferir");
}

// ——— Ajustes ———

#[test]
fn arrastar_o_volume_grava_uma_vez_quando_para() {
    let mut w = World::new();
    let saves = |w: &World| {
        let is = |e: &&Effect| matches!(e, Effect::SaveSettings(_));
        w.effects.iter().filter(is).count()
    };
    for step in 0..80_u8 {
        w.act(Action::SetVolume {
            id: "ana".into(),
            of: SoundOf::Voice,
            volume: f32::from(step) * 0.05,
        });
        w.run(16);
    }
    assert_eq!(saves(&w), 0);
    w.run(500);
    assert_eq!(saves(&w), 1);
    let volume = w.saved.as_ref().unwrap().volumes["ana"];
    assert!((volume - 3.95).abs() < 0.01);
    w.run(60_000);
    assert_eq!(saves(&w), 1);
}

#[test]
fn qualidade_trocada_pelo_menu_nao_volta_ao_aplicar() {
    let mut w = World::new();
    w.act(Action::OpenSettings);
    let mut copy = w.app.prefs().clone();
    w.act(Action::SetCamQuality(Quality::Leve));
    w.act(Action::SetScreenQuality(Quality::Fluida));
    copy.touch_sounds = false;
    for _ in 0..2 {
        w.act(Action::Apply(Box::new(copy.clone())));
        assert_eq!(w.app.prefs().cam_quality, Quality::Leve);
        assert_eq!(w.app.prefs().screen_quality, Quality::Fluida);
        assert!(!w.app.prefs().touch_sounds);
    }
    // Quem escolhe outra na janela leva a dela.
    copy.cam_quality = Quality::Media;
    w.act(Action::Apply(Box::new(copy)));
    assert_eq!(w.app.prefs().cam_quality, Quality::Media);
}
