//! Fora da chamada: entrada no grupo, telas, Ajustes, diagnóstico e a primeira abertura
//! depois da troca.

use jambo_core::{
    sounds::{SoundPick, SoundsView, Which},
    Blob, CoreEvent, ProfileView,
};

use super::world::*;
use crate::{
    problems::ProblemId,
    settings::{Denoise, Devices, Echo, MySounds, Prefs, Quality, VoiceMode},
    storage::Loaded,
    texts::people,
    tiles::TileKey,
    *,
};

#[test]
fn primeira_vez_codigo_nome_e_diagnostico_antes_dos_canais() {
    let new = ProfileView {
        id: "eu".into(),
        name: None,
        avatar: None,
        banner: None,
        motion: None,
        group_code: None,
        groups: Vec::new(),
    };
    let mut w = World::closed(Loaded::default(), new.clone());
    assert_eq!(w.app.screen(), Screen::Loading);
    w.on(Event::NodeReady {
        profile: new,
        group: group(&["geral"]),
        members: vec![person("eu", None)],
        report: report(),
    });
    assert_eq!(w.app.screen(), Screen::Start);
    let start = |code: &str| Action::Start {
        name: " Nome ".into(),
        avatar: None,
        motion: None,
        code: code.into(),
    };
    w.act(start("curto"));
    assert!(!w.app.form.busy, "código curto nem sai daqui");
    w.fail.form = Some("O disco está cheio.");
    w.act(start("codigo-bem-comprido"));
    assert!(w.app.form.busy);
    w.run(10);
    assert_eq!(w.app.form.error.as_deref(), Some("O disco está cheio."));
    w.fail.form = None;
    w.act(start("codigo-bem-comprido"));
    w.run(10);
    assert_eq!(w.app.profile.name.as_deref(), Some("Nome"));
    assert_eq!(w.app.screen(), Screen::Diagnostics);
    assert!(w.app.form.done);
    w.act(Action::Show(View::Channels));
    assert_eq!(w.app.screen(), Screen::Channels);
}

#[test]
fn o_nucleo_que_nao_liga_mostra_o_motivo_e_ainda_procura_atualizacao() {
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
    assert_eq!(w.app.screen(), Screen::Fatal);
    let failure = w.app.failure().unwrap();
    assert_eq!(failure.at, FailedAt::Opening);
    let Phase::Failed(text) = &w.app.phase else {
        panic!()
    };
    assert_eq!(*text, format!("{} {}", failure.why, failure.fix));
    assert!(
        !text.contains("porta"),
        "o detalhe técnico fica no registro"
    );
    assert!(w.effects.contains(&Effect::CheckUpdate));
}

#[test]
fn versao_nova_vai_de_um_app_pro_outro() {
    // Quem publicou procura, e o grupo fica sabendo.
    let mut w = World::new();
    w.act(Action::CheckUpdate);
    w.on(Event::UpdatePublished("2.0.0".into()));
    w.run(100);
    let tells = |e: &Effect| {
        let release = NodeCmd::TellRelease(2_000_000);
        matches!(e, Effect::Node { cmd, .. } if *cmd == release)
    };
    assert_eq!(w.effects.iter().filter(|e| tells(e)).count(), 1);

    // Do outro lado, o app aberto procura sem ninguém clicar.
    let mut w = World::new();
    w.run(5000);
    w.forget();
    w.on(Event::Core(CoreEvent::Release(2_000_000)));
    assert!(w.effects.contains(&Effect::CheckUpdate));
}

#[test]
fn nucleo_que_demora_vira_erro_com_o_que_fazer_e_se_ligar_depois_segue() {
    let profile = ProfileView {
        id: "eu".into(),
        name: Some("eu".into()),
        avatar: None,
        banner: None,
        motion: None,
        group_code: Some("codigo-do-grupo".into()),
        groups: Vec::new(),
    };
    let mut w = World::closed(Loaded::default(), profile.clone());
    w.run(14_000);
    assert_eq!(w.app.screen(), Screen::Loading);
    w.run(2_000);
    assert_eq!(w.app.screen(), Screen::Fatal);
    w.on(Event::NodeReady {
        profile,
        group: group(&["geral"]),
        members: vec![person("eu", None)],
        report: report(),
    });
    assert_eq!(w.app.screen(), Screen::Channels);
}

#[test]
fn trocar_de_grupo_sai_do_canal_e_o_mesmo_codigo_nao() {
    let mut w = World::new();
    w.enter();
    let code = |code: &str| Action::UseCode {
        code: code.into(),
        created: false,
    };
    w.act(code("codigo-do-grupo"));
    w.run(100);
    assert!(w
        .app
        .form
        .message
        .unwrap()
        .contains("já estava neste grupo"));
    assert!(w.app.call.channel.is_some());
    w.act(code("outro-codigo-qualquer"));
    w.run(100);
    assert!(w.app.form.message.unwrap().contains("procurando a galera"));
    assert!(w.app.call.channel.is_none());
    assert_eq!(
        w.app.profile.group_code.as_deref(),
        Some("outro-codigo-qualquer")
    );
}

#[test]
fn canal_criado_fica_escolhido_e_clicar_no_nome_entra_se_a_pessoa_quiser() {
    let mut w = World::new();
    w.act(Action::CreateChannel("  jogos ".into()));
    w.run(10);
    assert_eq!(w.app.selected(), "jogos");
    w.act(Action::Select("geral".into()));
    w.run(100);
    assert_eq!(w.app.call.channel.as_deref(), Some("geral"));
    w.app.cx.saved.prefs.join_on_click = false;
    w.act(Action::Select("jogos".into()));
    w.run(100);
    assert_eq!(w.app.call.channel.as_deref(), Some("geral"));
    assert_eq!(w.app.selected(), "jogos");
    // O escolhido foi apagado: mostra o em que você está.
    w.on(Event::Core(CoreEvent::Group(group(&["geral"]))));
    assert_eq!(w.app.selected(), "geral");
    assert_eq!(w.app.channel_name("jogos"), "canal apagado");
}

// ——— Quadros ———

fn key(id: &str, kind: Video) -> TileKey {
    TileKey {
        id: id.into(),
        kind,
    }
}

fn stage(w: &World) -> Vec<TileKey> {
    w.app.stage().into_iter().map(|t| t.key).collect()
}

#[test]
fn abrir_trocar_e_fechar_um_quadro() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana"), here("bia")]);
    let screen = key("ana", Video::Screen);
    let first = &w.app.tiles()[0];
    assert_eq!(first.key, screen, "as telas vêm primeiro");
    assert_eq!(w.app.tiles().len(), 4);
    w.act(Action::OpenTile(screen.clone()));
    assert!(w.app.expanded());
    assert_eq!(stage(&w), std::slice::from_ref(&screen));
    assert_eq!(w.app.strip().len(), 3);
    assert!(w.touches.is_empty(), "já estava vendo: expandir não toca");
    w.act(Action::OpenPerson("bia".into()));
    assert_eq!(stage(&w), [key("bia", Video::Cam)]);
    // Clicar no que já está grande fecha.
    w.act(Action::OpenTile(key("bia", Video::Cam)));
    assert!(!w.app.expanded() && stage(&w).is_empty());
    // Com a faixa minimizada, todo mundo vira foto.
    w.act(Action::OpenTile(screen));
    assert!(w.app.photos().is_empty());
    w.act(Action::ToggleStrip);
    assert_eq!(w.app.photos().len(), 3);
    w.run(1000);
    assert!(!w.saved.as_ref().unwrap().strip_open);
}

#[test]
fn com_ver_so_ao_clicar_o_primeiro_clique_so_liga_o_video() {
    let mut w = World::with(Prefs {
        video_on_click: true,
        ..Prefs::default()
    });
    w.enter();
    w.presence(vec![live("ana")]);
    let screen = key("ana", Video::Screen);
    assert!(w.app.tiles()[0].held);
    w.act(Action::OpenTile(screen.clone()));
    assert!(!w.app.expanded() && !w.app.tiles()[0].held);
    w.act(Action::OpenTile(screen));
    assert!(w.app.expanded());
    assert_eq!(w.touches, [Sound::Watch], "expandir não toca");
}

#[test]
fn duas_telas_dividem_o_espaco_e_uma_so_volta_ao_destaque() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana"), live("bia")]);
    w.act(Action::ToggleExpanded);
    assert!(w.app.divided());
    assert_eq!(
        stage(&w),
        [key("ana", Video::Screen), key("bia", Video::Screen)]
    );
    w.act(Action::ToggleDivided);
    assert!(!w.app.divided());
    assert_eq!(stage(&w).len(), 1);
    w.act(Action::ToggleDivided);
    w.presence(vec![live("ana"), here("bia")]);
    assert!(!w.app.divided());
    assert_eq!(stage(&w), [key("ana", Video::Screen)]);
}

#[test]
fn no_modo_expandido_a_cesta_abre_sem_mexer_na_coluna_da_direita() {
    let mut w = World::with(Prefs {
        jambos: true,
        ..Prefs::default()
    });
    w.enter();
    w.presence(vec![live("ana")]);
    w.act(Action::ToggleMembers);
    w.act(Action::ToggleExpanded);
    assert!(!w.app.basket_shown());
    w.act(Action::ToggleBasket);
    assert!(w.app.basket_shown() && !w.app.saved().members_open);
    w.act(Action::ToggleBasket);
    assert!(!w.app.basket_shown());
    // Fora dele ela mora na coluna, que abre junto.
    w.act(Action::ToggleExpanded);
    w.act(Action::ToggleBasket);
    assert!(w.app.basket_shown() && w.app.saved().members_open);
    // Aberta num modo, continua no outro.
    w.act(Action::ToggleExpanded);
    assert!(w.app.basket_shown());
}

#[test]
fn so_quem_compartilha_esconde_os_outros_se_houver_os_dois() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.act(Action::ToggleOnlySharing);
    assert!(!w.app.can_hide_idle());
    assert_eq!(
        w.app.tiles().len(),
        2,
        "sem ninguém compartilhando, mostra todos"
    );
    w.presence(vec![live("ana")]);
    let tiles = w.app.tiles();
    assert_eq!(tiles.len(), 1);
    assert!(
        tiles[0].voice,
        "sem o quadro da câmera, a borda vai pra tela"
    );
    assert_eq!(people(w.app.photos().len()), "1 pessoa");
}

// ——— Sons do grupo ———

#[test]
fn o_programa_sabe_dos_sons_do_grupo_uma_vez_a_cada_mudanca() {
    let mut app = World::new();
    let told = |effects: Vec<Effect>| -> Vec<(bool, bool)> {
        let sounds = effects.into_iter().filter_map(|effect| match effect {
            Effect::ChosenSounds {
                mine,
                enter,
                leave,
                on,
            } => {
                assert!(leave.is_none() && mine == MySounds::default());
                Some((enter.is_some(), on))
            }
            _ => None,
        });
        sounds.collect()
    };
    let now = app.app.cx.now;
    let pick = |data: Option<Vec<u8>>| {
        let data = data.map(Blob::from);
        let by = "ana".into();
        let enter = Some(SoundPick { by, data });
        Event::Core(CoreEvent::Sounds(SoundsView { enter, leave: None }))
    };
    let app = &mut app.app;
    assert_eq!(told(app.on(pick(None), now)), [(false, true)]);
    assert_eq!(told(app.on(pick(Some(vec![1])), now)), [(true, true)]);
    assert_eq!(told(app.on(pick(Some(vec![1])), now)), []);
    let off = Prefs {
        group_sounds: false,
        ..app.prefs().clone()
    };
    assert_eq!(
        told(app.act(Action::Apply(Box::new(off)), now)),
        [(true, false)]
    );
}

#[test]
fn o_som_so_seu_vale_mais_que_o_do_grupo_e_ninguem_fica_sabendo() {
    let mut w = World::new();
    let pick = SoundPick {
        by: "ana".into(),
        data: Some(vec![1].into()),
    };
    w.on(Event::Core(CoreEvent::Sounds(SoundsView {
        enter: Some(pick),
        leave: None,
    })));
    let from = |w: &World, group| Which::ALL.map(|which| w.app.sound_from(which, group));
    assert_eq!(from(&w, true), [Some(Whose::Group), None]);
    w.forget();
    let now = w.app.cx.now;
    let set = |data: Option<Blob>| Action::SetMySound {
        which: Which::Enter,
        data,
    };
    let effects = w.app.act(set(Some(vec![2].into())), now);
    let told = effects.iter().find_map(|effect| match effect {
        Effect::ChosenSounds { mine, enter, .. } => Some((mine.enter.clone(), enter.clone())),
        _ => None,
    });
    assert_eq!(told, Some((Some(vec![2].into()), Some(vec![1].into()))));
    assert!(!effects.iter().any(|e| matches!(e, Effect::Node { .. })));
    w.run(1000);
    let saved = w.saved.as_ref().map(|saved| saved.my_sounds.clone());
    assert_eq!(saved.unwrap().enter, Some(vec![2].into()), "fica no disco");
    // Desligar os do grupo não desliga o seu, e o seu some sem mexer no do grupo.
    assert_eq!(from(&w, false), [Some(Whose::Mine), None]);
    w.app.act(set(None), now);
    assert_eq!(from(&w, true), [Some(Whose::Group), None]);
}

#[test]
fn trocar_o_som_do_grupo_conta_o_que_deu_errado() {
    let mut w = World::new();
    let set = || Action::SetGroupSound {
        which: Which::Leave,
        data: None,
    };
    w.fail.form = Some("O disco está cheio.");
    w.act(set());
    w.run(100);
    assert_eq!(w.app.sounds_error.as_deref(), Some("O disco está cheio."));
    assert!(w.app.form.error.is_none(), "o erro é da caixa dos sons");
    w.fail.form = None;
    w.act(set());
    assert!(w.app.sounds_error.is_none());
    w.run(100);
    assert!(w.app.sounds_error.is_none());
}

// ——— Ajustes ———

#[test]
fn aplicar_grava_todos_os_campos() {
    let mut w = World::new();
    let before = w.app.prefs().clone();
    let next = Prefs {
        mic_id: Some("mesa".into()),
        cam_id: Some("webcam".into()),
        speaker_id: Some("caixa".into()),
        noise_suppression: false,
        denoise: Denoise::Forte,
        echo: Echo::Nunca,
        cut_quiet: true,
        gate_threshold: -30.0,
        cam_quality: Quality::Leve,
        screen_quality: Quality::Leve,
        video_on_click: true,
        voice_mode: VoiceMode::Apertar,
        ptt_key: "F9".into(),
        channel_sounds: false,
        channel_volume: 0.4,
        group_sounds: false,
        touch_sounds: false,
        join_on_click: false,
        animated_background: false,
        jambos: false,
        fancy_loader: false,
        mic_volume: 0.5,
    };
    w.act(Action::Apply(Box::new(next.clone())));
    assert!(w.app.panel.applying);
    w.run(1000);
    assert!(w.app.panel.errors.is_empty());
    assert_eq!(w.app.apply_text().unwrap(), "Aplicado. Microfone: mesa");
    assert_eq!(*w.app.prefs(), next);
    assert_eq!(w.saved.as_ref().unwrap().prefs, next);
    assert!(w.tests.is_empty(), "só conferiu");
    w.act(Action::Apply(Box::new(before.clone())));
    w.run(100);
    assert_eq!(*w.app.prefs(), before);
}

#[test]
fn o_que_falha_em_ajustes_continua_como_estava_com_o_motivo() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleCam);
    w.run(100);
    let cam = w.app.call.cam.live;
    let speakers = vec![device("fone")];
    w.on(Event::Devices(
        Devices {
            speakers,
            ..Devices::default()
        }
        .into(),
    ));
    w.fail.mic = Some(DeviceError::Busy);
    (w.fail.cam, w.fail.key) = (Some(CaptureError::CameraBusy), Some(KeyError::Taken));
    let before = w.app.prefs().clone();
    let next = Prefs {
        mic_id: Some("mesa".into()),
        cam_id: Some("webcam".into()),
        speaker_id: Some("caixa".into()),
        voice_mode: VoiceMode::Apertar,
        jambos: false,
        ..before.clone()
    };
    w.act(Action::Apply(Box::new(next.clone())));
    w.run(100);
    let fields: Vec<_> = w.app.panel.errors.keys().copied().collect();
    let expected = [Field::Mic, Field::Speaker, Field::Cam, Field::PttKey];
    assert_eq!(fields, expected);
    assert!(w.app.apply_text().unwrap().starts_with("4 mudanças"));
    let expected = Prefs {
        mic_id: None,
        cam_id: None,
        speaker_id: None,
        ..next
    };
    assert_eq!(*w.app.prefs(), expected);
    assert_eq!(w.app.call.cam.live, cam, "a câmera de antes continua");
    assert_eq!(w.app.call.mic.label, "padrão");
    assert!(w.app.call.mic.on);
}

#[test]
fn trocar_de_camera_so_fecha_a_de_antes_quando_a_nova_abre() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleCam);
    w.run(100);
    w.ms.capture = Some(500);
    let next = Prefs {
        cam_id: Some("webcam".into()),
        ..w.app.prefs().clone()
    };
    w.act(Action::Apply(Box::new(next)));
    w.run(100);
    assert_eq!(w.captures.len(), 1);
    assert!(w.app.panel.applying);
    w.run(500);
    assert_eq!(w.captures.len(), 1);
    assert_eq!(w.app.prefs().cam_id.as_deref(), Some("webcam"));
}

#[test]
fn qualidade_pelo_menu_vale_na_hora_e_fica_salva() {
    let mut w = World::new();
    w.enter();
    w.share();
    w.act(Action::SetScreenQuality(Quality::Alta));
    w.run(1000);
    assert_eq!(
        w.saved.as_ref().unwrap().prefs.screen_quality,
        Quality::Alta
    );
}

#[test]
fn a_tecla_que_nao_solta_avisa_e_a_que_nao_da_diz_qual() {
    let mut w = World::with(Prefs {
        voice_mode: VoiceMode::Apertar,
        ..Prefs::default()
    });
    w.fail.key = Some(KeyError::Taken);
    w.enter();
    assert!(w.error().contains("tecla F8") && w.error().contains("outro app"));
    let holds = |w: &World| {
        let is_hold = |e: &&Effect| matches!(e, Effect::HoldKey { .. });
        w.effects.iter().filter(is_hold).count()
    };
    w.run(5000);
    assert_eq!(holds(&w), 0, "não fica insistindo");
    w.fail.key = None;
    let next = Prefs {
        ptt_key: "Mouse4".into(),
        ..w.app.prefs().clone()
    };
    w.act(Action::Apply(Box::new(next)));
    w.run(100);
    assert_eq!((w.key.as_deref(), w.error()), (Some("Mouse4"), ""));
    w.fail.release = true;
    w.act(Action::Leave);
    w.run(100);
    assert_eq!(w.alerts(), [ProblemId::PttStuck]);
}

#[test]
fn teste_de_som_que_falha_diz_na_janela_e_nao_vira_aviso() {
    let mut w = World::new();
    w.fail.chime = true;
    w.act(Action::TestSound(None));
    assert!(w.app.sound_test.playing());
    w.run(1000);
    assert!(!w.app.sound_test.playing());
    assert!(w.app.sound_test.error.unwrap().contains("O som não saiu"));
    assert!(w.alerts().is_empty());
}

#[test]
fn teste_do_microfone_mostra_o_nivel_e_fecha_com_a_janela() {
    let mut w = World::new();
    w.act(Action::OpenSettings);
    w.act(Action::TestMic {
        device: None,
        tune: w.app.prefs().mic_tune(),
    });
    let opened = |e: &Effect| match e {
        Effect::OpenMicTest { ticket, .. } => Some(*ticket),
        _ => None,
    };
    let ticket = w.effects.iter().find_map(opened).unwrap();
    w.on(Event::MicTestOpened {
        ticket,
        result: Ok("mesa".into()),
    });
    w.on(Event::MicTestLevel(-20.0));
    w.on(Event::MicTestLevel(-70.0));
    assert_eq!(w.app.mic_test.level, -24.0, "o pico desce devagar");
    assert_eq!(MicTest::percent(-40.0), 50.0);
    w.act(Action::CloseSettings);
    assert!(!w.app.mic_test.running());
    assert!(w.effects.contains(&Effect::CloseMicTest(ticket)));

    // O que não abre vira motivo.
    w.fail.mic = Some(DeviceError::NoAnswer);
    w.act(Action::TestMic {
        device: None,
        tune: w.app.prefs().mic_tune(),
    });
    w.run(100);
    assert!(!w.app.mic_test.running());
    assert!(w
        .app
        .mic_test
        .error
        .as_ref()
        .unwrap()
        .contains("não respondeu"));
}

#[test]
fn testar_o_microfone_nao_mexe_no_da_chamada() {
    let mut w = World::new();
    w.enter();
    w.act(Action::TestMic {
        device: Some("mesa".into()),
        tune: w.app.prefs().mic_tune(),
    });
    w.run(100);
    assert_eq!(w.app.mic_test.label.as_deref(), Some("mesa"));
    assert!(w.heard() && w.app.call.mic.label == "padrão");
    let ticket = *w.tests.first().unwrap();
    let error = DeviceError::Gone;
    w.on(Event::MicTestLost { ticket, error });
    assert!(!w.app.mic_test.running() && w.app.mic_test.error.is_some());
    assert!(w.heard() && w.app.call.mic.on);
}

// ——— Diagnóstico ———

#[test]
fn o_diagnostico_confere_o_microfone_e_fecha_ele() {
    let mut w = World::new();
    w.act(Action::Show(View::Diagnostics));
    w.run(100);
    let mic = w.app.diagnostics().pop().unwrap();
    assert_eq!(
        (mic.state, mic.detail.as_str()),
        (net::StepState::Ok, "Usando: padrão")
    );
    assert!(w.tests.is_empty());
    w.fail.mic = Some(DeviceError::Blocked);
    w.act(Action::TestAgain);
    w.run(100);
    let mic = w.app.diagnostics().pop().unwrap();
    assert_eq!(mic.page, Some(net::WindowsPage::MicPrivacy));
    w.fail.mic = Some(DeviceError::NoAnswer);
    w.act(Action::TestAgain);
    w.run(100);
    let mic = w.app.diagnostics().pop().unwrap();
    assert!(mic.detail.contains("não respondeu"));
}

#[test]
fn exportar_conta_os_aparelhos_mas_nao_os_ids_nem_o_codigo() {
    let mut w = World::new();
    w.act(Action::ExportDiagnostics);
    w.on(Event::Devices(
        Devices {
            mics: vec![device("{segredo-1}")],
            ..Devices::default()
        }
        .into(),
    ));
    w.app.cx.saved.prefs.mic_id = Some("{segredo-1}".into());
    let text = w.app.export_text();
    assert!(text.contains("* nome de {segredo-1}"));
    let without_names = text.replace("nome de {segredo-1}", "");
    assert!(!without_names.contains("segredo") && !text.contains("codigo-do-grupo"));
    assert!(w.app.export.busy());
    w.on(Event::Exported(Err("sem espaço.".into())));
    assert!(!w.app.export.busy());
    // A frase em volta é da tela.
    assert_eq!(w.app.export.result, Some(Err("sem espaço".into())));
    w.on(Event::Exported(Ok("jambo.txt".into())));
    assert_eq!(w.app.export.result, Some(Ok("jambo.txt".into())));
}

#[test]
fn a_internet_voltou_procura_na_hora() {
    let mut w = World::new();
    let alone = jambo_core::NetReport {
        neighbors: 0,
        ..report()
    };
    w.on(Event::Core(CoreEvent::Report(alone)));
    w.on(Event::Internet(false));
    assert!(w.app.net.notice().is_some());
    w.forget();
    w.on(Event::Internet(true));
    let is = |e: &Effect| matches!(e, Effect::Node { cmd, .. } if *cmd == NodeCmd::Recheck);
    assert!(w.effects.iter().any(is));
}

// ——— Primeira abertura depois da troca ———

#[test]
fn ajustes_trazidos_da_versao_antiga_ficam_salvos() {
    let mut loaded = Loaded {
        unsaved: true,
        ..Loaded::default()
    };
    loaded.saved.volumes.insert("ana".into(), 2.0);
    let mut w = World::from(loaded);
    w.run(1000);
    assert_eq!(w.saved.as_ref().unwrap().volumes["ana"], 2.0);
}

#[test]
fn aparelho_que_nao_deu_pra_reconhecer_volta_ao_padrao_com_aviso() {
    let old = legacy::OldDevices {
        mic: Some("id-do-navegador".into()),
        ..legacy::OldDevices::default()
    };
    let mut loaded = Loaded {
        unsaved: true,
        ..Loaded::default()
    };
    loaded.saved.old_devices = Some(old.clone());
    let mut w = World::from(loaded);
    w.run(1000);
    let saved = |w: &World| w.saved.clone().unwrap().old_devices;
    assert_eq!(saved(&w), Some(old), "ainda não sabe dos aparelhos");
    w.on(Event::Devices(Devices::default().into()));
    assert!(w.alerts().is_empty());
    w.on(Event::Devices(
        Devices {
            mics: vec![device("mesa")],
            ..Devices::default()
        }
        .into(),
    ));
    assert_eq!(w.alerts(), [ProblemId::DevicesLost]);
    w.run(1000);
    assert_eq!(saved(&w), None);
    assert_eq!(w.saved.as_ref().unwrap().prefs.mic_id, None);
}
