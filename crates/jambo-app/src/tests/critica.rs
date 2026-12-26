//! O que um crítico sem viés achou: cada caso já foi uma falha de verdade.

use std::{collections::BTreeSet, mem::ManuallyDrop, time::Duration};

use jambo_core::CoreEvent;

use super::world::*;
use crate::{
    mic::TEST_WAIT,
    problems::ProblemId,
    settings::{Devices, Echo, Prefs, VoiceMode},
    *,
};

fn pick_mic(w: &mut World, id: &str) {
    let next = Prefs {
        mic_id: Some(id.into()),
        ..w.app.prefs().clone()
    };
    w.act(Action::Apply(Box::new(next)));
}

fn pick_speaker(w: &mut World, id: Option<&str>) {
    let next = Prefs {
        speaker_id: id.map(Into::into),
        ..w.app.prefs().clone()
    };
    w.act(Action::Apply(Box::new(next)));
}

fn sends(w: &World) -> Vec<Sends> {
    let sends = w.effects.iter().filter_map(|e| match e {
        Effect::Send { sends, .. } => Some(*sends),
        _ => None,
    });
    sends.collect()
}

// ——— Microfone ———

#[test]
fn antes_de_abrir_diz_se_a_voz_pode_sair() {
    // `World` confere que todo `OpenMic` vem depois de um `Transmit`.
    let mut w = World::new();
    w.act(Action::ToggleMute);
    w.act(Action::Join("geral".into()));
    w.run(5000);
    assert!(w.app.call.muted() && w.mic.open.is_some());
    assert!(w.effects.contains(&Effect::Transmit(false)));
    assert!(!w.effects.contains(&Effect::Transmit(true)));
    // No ar, trocar de microfone não corta a voz.
    w.act(Action::ToggleMute);
    w.forget();
    pick_mic(&mut w, "mesa");
    w.run(100);
    assert!(w.heard() && !w.effects.contains(&Effect::Transmit(false)));
}

#[test]
fn a_resposta_de_uma_tentativa_antiga_nao_vale_pro_pedido_de_agora() {
    let mut w = World::with(Prefs {
        mic_id: Some("headset".into()),
        ..Prefs::default()
    });
    w.mic.plugged.clear();
    w.act(Action::Join("geral".into()));
    w.run(5000);
    assert!(w.app.call.mic.missing && w.app.call.muted());

    // Escolhe a mesa, que demora; antes dela, a tentativa antiga abre o notebook.
    w.ms.mic = 8000;
    pick_mic(&mut w, "mesa");
    w.mic.plugged = vec!["notebook".into()];
    w.run(4000);
    assert_eq!(w.mic.open.as_deref(), Some("notebook"));
    assert!(w.app.panel.applying && w.app.call.muted() && !w.heard());

    // E a mesa não abre: continua no notebook, mudo e dizendo por quê.
    w.run(5000);
    assert!(w.app.panel.errors.contains_key(&Field::Mic));
    assert_eq!(w.app.prefs().mic_id.as_deref(), Some("headset"));
    assert!(!w.app.call.mic.missing && w.app.call.muted() && !w.heard());
    assert!(w.error().contains("clique no botão do microfone"));
    w.act(Action::ToggleMute);
    assert!(w.heard());
}

#[test]
fn o_que_esta_no_ar_cai_com_outro_pedido_a_caminho() {
    let mut w = World::new();
    w.enter();
    w.ms.mic = 1000;
    pick_mic(&mut w, "mesa");
    w.lose_mic(); // Ainda com o número do pedido de antes.
    assert!(!w.app.transmitting() && w.app.call.mic.button(false).off);
    w.run(3000);
    assert_eq!(w.mic.open.as_deref(), Some("mesa"));
    assert!(w.app.transmitting() && w.heard(), "a pessoa escolheu este");
}

#[test]
fn recusa_velha_nao_esconde_que_ha_um_microfone_aberto() {
    let mut w = World::new();
    w.act(Action::Join("geral".into()));
    w.run(5000);
    w.act(Action::Leave);
    w.run(5000);
    w.ms.mic = 500;
    w.act(Action::Join("geral".into()));
    w.run(1000);
    let (ask, by, error) = (1, OpenedBy::DefaultMoved, DeviceError::Busy);
    w.on(Event::Mic(DeviceEvent::Refused { ask, by, error }));
    w.run(5000);
    assert!(w.app.call.mic.on && w.heard());
    w.act(Action::Leave);
    w.run(5000);
    assert!(w.mic.open.is_none());
}

#[test]
fn escolher_e_entrar_logo_ja_entra_com_o_escolhido() {
    let mut w = World::new();
    w.ms.mic = 3000;
    pick_mic(&mut w, "mesa");
    w.run(10);
    w.act(Action::Join("geral".into()));
    w.run(20_000);
    assert_eq!(w.mic.open.as_deref(), Some("mesa"));
    assert_eq!(w.app.prefs().mic_id.as_deref(), Some("mesa"));
    assert!(w.tests.is_empty() && !w.app.panel.applying);
}

#[test]
fn microfone_a_parte_que_nunca_responde_tem_prazo() {
    let mut w = World::new();
    w.fail.test_stuck = true;
    let tune = w.app.prefs().mic_tune();
    pick_mic(&mut w, "mesa");
    w.act(Action::TestMic { device: None, tune });
    w.act(Action::Show(View::Diagnostics));
    assert_eq!(w.tests.len(), 3);
    w.run(TEST_WAIT.as_millis() as u64 - 1);
    assert!(w.app.panel.applying && w.app.mic_test.running());
    w.run(1);
    assert!(!w.app.panel.applying && !w.app.mic_test.running());
    let picked = &w.app.panel.errors[&Field::Mic];
    let tested = w.app.mic_test.error.as_ref().unwrap();
    for text in [picked, tested] {
        assert!(text.contains("não respondeu"), "{text}");
    }
    let mic = w.app.diagnostics().pop().unwrap();
    assert_eq!(mic.state, net::StepState::Failed);
    assert_eq!(w.app.prefs().mic_id, None);
    assert!(w.tests.is_empty());
}

#[test]
fn mexer_no_tratamento_vale_na_hora_no_teste() {
    let mut w = World::new();
    let tune = w.app.prefs().mic_tune();
    w.act(Action::TuneMicTest(tune)); // Sem teste, não há o que mudar.
    w.act(Action::TestMic { device: None, tune });
    w.run(100);
    let gate = Some(-30.0);
    let tune = MicTune {
        noise: false,
        gate,
        ..tune
    };
    w.act(Action::TuneMicTest(tune));
    let tuned = w.effects.iter().filter_map(|e| match e {
        Effect::TuneMicTest { tune, .. } => Some(*tune),
        _ => None,
    });
    assert_eq!(tuned.collect::<Vec<_>>(), [tune]);
    assert!(w.app.mic_test.running(), "sem reabrir");
    w.act(Action::StopMicTest);
}

#[test]
fn tirar_o_eco_vale_na_chamada_na_hora_e_cada_chamada_diz_tudo_de_novo() {
    let mut w = World::new();
    w.enter();
    let next = Prefs {
        echo: Echo::Sempre,
        ..w.app.prefs().clone()
    };
    w.act(Action::Apply(Box::new(next)));
    let tuned = |w: &World| {
        let is = |e: &&Effect| matches!(e, Effect::TuneMic(t) if t.echo == Echo::Sempre);
        w.effects.iter().filter(is).count()
    };
    assert_eq!(tuned(&w), 1);
    w.run(1000);
    assert_eq!(w.saved.as_ref().unwrap().prefs.echo, Echo::Sempre);
    w.act(Action::Leave);
    w.run(5000);
    w.forget();
    w.enter_noisy();
    assert_eq!(tuned(&w), 1);
}

// ——— Saída de som ———

#[test]
fn saida_escolhida_so_vale_depois_de_abrir() {
    let mut w = World::new();
    w.enter();
    let speakers = ["alto-falante", "caixa"].map(device).to_vec();
    w.on(Event::Devices(
        Devices {
            speakers,
            ..Devices::default()
        }
        .into(),
    ));
    w.fail.out = Some(DeviceError::Busy);
    pick_speaker(&mut w, Some("caixa"));
    assert!(w.app.panel.applying);
    w.run(100);
    assert!(w.app.panel.errors[&Field::Speaker].contains("Outro programa"));
    assert_eq!(w.app.prefs().speaker_id, None);
    assert_eq!(w.out.open.as_deref(), Some("alto-falante"));
    assert!(w.alerts().is_empty(), "o motivo já está na janela");

    w.fail.out = None;
    w.forget();
    pick_speaker(&mut w, Some("caixa"));
    w.run(1000);
    assert!(w.app.panel.errors.is_empty() && !w.app.panel.applying);
    assert_eq!(w.app.prefs().speaker_id.as_deref(), Some("caixa"));
    assert_eq!(w.saved.as_ref().unwrap().prefs, *w.app.prefs());
    let is_open = |e: &&Effect| matches!(e, Effect::OpenSpeaker { .. });
    assert_eq!(w.effects.iter().filter(is_open).count(), 1);

    // Saindo antes da resposta, vale: ela está conectada.
    pick_speaker(&mut w, None);
    w.act(Action::Leave);
    w.run(5000);
    assert!(!w.app.panel.applying && w.app.panel.errors.is_empty());
    assert_eq!(w.app.prefs().speaker_id, None);
}

#[test]
fn sem_nenhuma_saida_avisa_que_nao_ouve_ninguem() {
    let mut w = World::new();
    w.enter();
    w.plug_out(&[]);
    assert_eq!(w.alerts(), [ProblemId::SpeakerNone]);
    let text = ProblemId::SpeakerNone.text();
    assert_eq!(text.title, "Você não está ouvindo ninguém");
    assert!(w.error().contains("Você não está ouvindo ninguém"));
    assert!(w.error().contains("Conecte um fone"));
    w.plug_out(&["fone"]);
    assert!(w.out.open.is_some());
    assert!(w.alerts().is_empty() && w.error().is_empty());
    // Saindo do canal, o aviso não faz mais sentido.
    w.plug_out(&[]);
    w.act(Action::Leave);
    w.run(5000);
    assert!(w.alerts().is_empty());
}

// ——— Ligações ———

/// Você no canal com a ana, que tem esta internet e quer ver tudo.
fn with_ana(mbps: f64) -> World {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.tells("ana", false, &[]);
    w.internet("ana", mbps, false);
    w
}

#[test]
fn o_primeiro_envio_de_cada_ligacao_sai_mesmo_desligado() {
    let mut w = with_ana(0.1);
    assert_eq!(sends(&w), [Sends::default()]);
    w.share();
    w.run(6000);
    assert_eq!(w.app.call.plans["ana"].sends.screen, Level::Off);
    assert_eq!(sends(&w).last().unwrap().screen, Level::Off);
}

#[test]
fn a_ligacao_que_volta_recebe_o_estado_de_novo() {
    let mut w = with_ana(100.0);
    w.share();
    w.run(60_000);
    assert_eq!(w.app.call.plans["ana"].sends.screen, Level::Good);
    w.link("ana", LinkState::Reconnecting);
    w.forget();
    w.link("ana", LinkState::Direct);
    assert_eq!(sends(&w).len(), 1);
    // Repetir o estado, ou trocar de caminho sem cair, não reenvia nada.
    w.forget();
    for _ in 0..10 {
        w.link("ana", LinkState::Direct);
        w.run(1000);
    }
    let again = |e: &&Effect| matches!(e, Effect::Tell { .. } | Effect::Gain { .. });
    assert_eq!(w.effects.iter().filter(again).count(), 0);
    w.internet("ana", 0.1, false);
    w.tells("ana", false, &[]);
    // Cai pela metade a cada segundo, e já tinha voltado pra uma imagem boa.
    w.run(8000);
    assert_eq!(sends(&w).last().unwrap().screen, Level::Off);
}

#[test]
fn quem_se_liga_antes_da_lista_do_canal_nao_se_perde() {
    let mut w = World::new();
    w.enter();
    w.up(&["ana", "bia"]);
    w.tells("ana", true, &["eu"]);
    w.link("bia", LinkState::Reconnecting);
    let off = Sends::default();
    assert!(sends(&w).iter().all(|sends| *sends == off), "só a voz");
    assert!(w.told.is_empty() && w.app.call.speaking.is_empty());
    assert_eq!(w.visible(), ["eu"]);
    w.presence(vec![here("ana"), here("bia")]);
    assert!(w.app.call.links["ana"].is_up());
    assert!(!w.app.call.links["bia"].is_up());
    assert!(w.app.call.speaking.contains("ana"));
    assert!(w.told.contains_key("ana"));
    assert_eq!(w.sends["ana"], off);
}

// ——— Tudo ao acaso ———

/// Acontecimentos crus, com números velhos, repetidos e fora de ordem. O estado do aparelho
/// é coerente; quem responde a quê, não.
#[test]
fn aviso_nenhum_poe_alguem_no_ar_sem_pedir() {
    for seed in 1..=1500_u64 {
        chaos(seed);
    }
}

fn chaos(seed: u64) {
    let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut pick = move |n: u64| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state % n
    };
    // As regras sem o mundo: quem responde é o acaso.
    let mut w = ManuallyDrop::new(World::new());
    let mut now = Duration::from_secs(1100);
    let (mut on_air, mut told) = (false, false);
    let (mut mic, mut speaker) = (None, None);
    let mut tests = BTreeSet::new();
    for step in 0..=120 {
        now += Duration::from_millis([0, 1, 700, 4000, 16_000][pick(5) as usize]);
        let mut device = |last: Option<u32>| {
            let ask = last.unwrap_or(0).saturating_sub(pick(3) as u32);
            let (name, error) = ("x".to_owned(), DeviceError::Busy);
            let by = [OpenedBy::Asked, OpenedBy::Fallback, OpenedBy::DefaultMoved];
            let by = by[pick(3) as usize];
            match pick(4) {
                0 => DeviceEvent::Refused { ask, by, error },
                1 => DeviceEvent::Lost { ask, name, error },
                2 => DeviceEvent::Missing { ask, error },
                _ => DeviceEvent::Opened { ask, name, by },
            }
        };
        let (of_mic, of_speaker) = (device(mic), device(speaker));
        let ticket = pick(40);
        let ids = [None, Some("a".to_owned()), Some("b".to_owned())];
        let effects = match if step == 120 { 2 } else { pick(26) } {
            0 => w.app.act(Action::Join("geral".into()), now),
            1 => w.app.act(Action::Join("jogos".into()), now),
            2 => w.app.act(Action::Leave, now),
            3 => w.app.act(Action::ToggleMute, now),
            4 => w.app.act(Action::ToggleDeafen, now),
            5 | 6 => {
                let next = Prefs {
                    mic_id: ids[pick(3) as usize].clone(),
                    speaker_id: ids[pick(3) as usize].clone(),
                    voice_mode: [VoiceMode::Aberto, VoiceMode::Apertar][pick(2) as usize],
                    ..w.app.prefs().clone()
                };
                w.app.act(Action::Apply(Box::new(next)), now)
            }
            7 => {
                let tune = w.app.prefs().mic_tune();
                w.app.act(Action::TestMic { device: None, tune }, now)
            }
            8 => w.app.act(Action::CloseSettings, now),
            9..=12 => {
                let result =
                    [Err("sem rede".into()), Ok(NodeReply::Done)][pick(2) as usize].clone();
                w.app.on(Event::NodeDone { ticket, result }, now)
            }
            13..=17 => w.app.on(Event::Mic(of_mic), now),
            18 | 19 => w.app.on(Event::Speaker(of_speaker), now),
            20 => {
                let result = Ok(());
                w.app.on(Event::SoundDone { ticket, result }, now)
            }
            21 => {
                let result = Ok("m".into());
                w.app.on(Event::MicTestOpened { ticket, result }, now)
            }
            22 => {
                let result = Ok(());
                w.app.on(Event::KeyHeld { ticket, result }, now)
            }
            23 => {
                let result = Ok(());
                w.app.on(Event::KeyReleased { ticket, result }, now)
            }
            24 => w.app.on(Event::Key { down: true }, now),
            _ => {
                let list = vec![person("eu", None), here("ana")];
                w.app.on(Event::Core(CoreEvent::Presence(list)), now)
            }
        };
        for effect in effects {
            match effect {
                Effect::Transmit(on) => (on_air, told) = (on, true),
                Effect::OpenMic { ask, .. } => {
                    assert!(std::mem::take(&mut told), "{seed}: abriu sem dizer se cala");
                    mic = Some(ask);
                }
                Effect::CloseMic { .. } => mic = None,
                Effect::OpenSpeaker { ask, .. } => speaker = Some(ask),
                Effect::CloseSpeaker { .. } => speaker = None,
                Effect::OpenMicTest { ticket, .. } => drop(tests.insert(ticket)),
                Effect::CloseMicTest(ticket) => drop(tests.remove(&ticket)),
                _ => {}
            }
        }
        let call = &w.app.call;
        let holds = w.app.prefs().voice_mode == VoiceMode::Aberto || call.ptt_down;
        let may = call.channel.is_some() && !call.muted() && mic.is_some() && holds;
        assert!(may || !on_air, "{seed}: no ar sem pedir");
    }
    w.app.act(Action::CloseSettings, now);
    for _ in 0..3 {
        now += Duration::from_secs(60);
        for effect in w.app.tick(now) {
            match effect {
                Effect::CloseMic { .. } => mic = None,
                Effect::CloseSpeaker { .. } => speaker = None,
                _ => {}
            }
        }
    }
    assert_eq!((mic, speaker, on_air), (None, None, false), "{seed}");
    assert!(!w.app.panel.applying, "{seed}: Ajustes presos em Aplicando");
}
