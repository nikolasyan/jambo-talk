//! Os casos de `call.test.ts`, um por um, com o mesmo nome quando dá.

use std::time::Duration;

use jambo_core::{
    sounds::{SoundPick, SoundsView, Which},
    Blob, CoreEvent, MemberView,
};

use super::world::*;
use crate::{problems::ProblemId, settings::Prefs, settings::VoiceMode, *};

fn hold_to_talk() -> World {
    World::with(Prefs {
        voice_mode: VoiceMode::Apertar,
        ..Prefs::default()
    })
}

// ——— Presença que cai com a voz de pé ———

fn links(w: &World) -> Vec<&str> {
    w.app.call.links.keys().map(String::as_str).collect()
}

fn with_two() -> World {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana"), here("bia")]);
    w.up(&["ana", "bia"]);
    w.run(2000);
    w.forget();
    w
}

#[test]
fn todos_offline_de_uma_vez_e_de_volta_ninguem_some_cai_ou_apita() {
    let mut w = with_two();
    w.presence(vec![offline("ana"), offline("bia")]);
    assert_eq!(w.visible(), ["eu", "ana", "bia"]);
    assert_eq!(w.app.offline().count(), 0);
    w.run(8000);
    assert_eq!(w.visible(), ["eu", "ana", "bia"]);
    w.presence(vec![here("ana"), here("bia")]);
    w.run(1000);
    assert_eq!(w.visible(), ["eu", "ana", "bia"]);
    w.log.retain(|line| !line.starts_with("registro"));
    assert_eq!(w.log, [""; 0]);
}

#[test]
fn a_voz_do_segurado_cai_some_da_tela_e_da_malha_juntos_com_um_aviso() {
    let mut w = with_two();
    w.presence(vec![offline("ana"), offline("bia")]);
    w.run(1000);
    w.link("ana", LinkState::Reconnecting); // E nenhuma presença nova chega pra contar.
    w.run(4000);
    assert_eq!(w.visible(), ["eu", "ana", "bia"], "queda curta não conta");
    // Quem decide que acabou é o `jambo-core`.
    w.on(Event::LinkGone("ana".into()));
    assert_eq!(w.visible(), ["eu", "bia"]);
    assert_eq!(links(&w), ["bia"]);
    assert_eq!(w.logged("toca"), ["toca Left"]);
}

#[test]
fn alguem_entra_no_canal_no_meio_da_queda_dos_outros() {
    let mut w = with_two();
    w.presence(vec![offline("ana"), offline("bia")]);
    w.presence(vec![offline("ana"), offline("bia"), here("caio")]);
    w.run(2000);
    assert_eq!(w.visible(), ["eu", "ana", "bia", "caio"]);
    assert_eq!(w.logged("toca"), ["toca Entered"]);
}

#[test]
fn foi_pra_outro_canal_sai_na_hora_mesmo_com_a_voz_de_pe() {
    let mut w = with_two();
    w.presence(vec![person("ana", Some("jogos")), here("bia")]);
    assert_eq!(w.visible(), ["eu", "bia"]);
    assert_eq!(links(&w), ["bia"]);
    assert_eq!(w.logged("toca"), ["toca Left"]);
}

#[test]
fn do_segurado_a_camera_vale_pelo_que_ele_conta_e_o_microfone_nao_se_sabe() {
    let mut w = with_two();
    let ana = |w: &World| w.app.in_channel("geral")[1].clone();
    let sends = |w: &mut World, cam, screen| {
        let sending = Sending {
            cam,
            screen,
            screen_sound: false,
        };
        let id = "ana".into();
        w.on(Event::Sending { id, sending });
    };
    let with_cam = MemberView {
        cam: true,
        mic: false,
        ..here("ana")
    };
    w.presence(vec![with_cam, here("bia")]);
    sends(&mut w, true, false);
    w.presence(vec![offline("ana"), offline("bia")]);
    assert!(ana(&w).cam && ana(&w).mic, "`mic: true` não mostra sinal");
    sends(&mut w, false, false); // Desligou, e a presença não chegou.
    assert!(!ana(&w).cam);
    sends(&mut w, false, true);
    assert!(ana(&w).screen);
}

#[test]
fn sair_do_canal_larga_os_segurados() {
    let mut w = with_two();
    w.presence(vec![offline("ana"), offline("bia")]);
    w.act(Action::Leave);
    w.run(1000);
    let offline: Vec<_> = w.app.offline().map(|m| m.id.as_str()).collect();
    assert_eq!(offline, ["ana", "bia"]);
}

// ——— O aviso do canal e o microfone ———

#[test]
fn entrando_ja_no_canal_toca_e_so_entao_abre() {
    let mut w = World::new();
    w.act(Action::Join("geral".into()));
    w.run(500);
    assert_eq!(w.app.call.channel.as_deref(), Some("geral"));
    assert!(!w.app.call.mic.on && w.app.call.mic.label.is_empty() && !w.app.transmitting());
    assert!(!w.is_logged("mic true"));
    w.run(1000);
    w.in_order(&[
        "mic false",
        "núcleo entra geral",
        "toca Entered",
        "tocou",
        "mic abrindo",
        "mic aberto",
        "mic true",
    ]);
    assert!(w.app.call.mic.on && w.heard());
    assert_eq!(w.app.call.mic.label, "padrão");
}

#[test]
fn saindo_desfaz_tudo_ja_e_fecha_o_microfone_so_no_fim_do_aviso() {
    let mut w = World::new();
    w.enter();
    w.act(Action::Leave);
    assert!(w.app.call.channel.is_none() && !w.app.call.mic.on && !w.heard());
    assert!(w.is_logged("toca Left"));
    w.run(600);
    assert!(w.is_logged("núcleo sai"));
    assert!(w.mic.open.is_some());
    w.run(200);
    w.in_order(&["tocou", "mic fecha"]);
    assert!(w.mic.open.is_none());
}

#[test]
fn aviso_que_usa_quase_o_prazo_inteiro_nao_e_atropelado() {
    let mut w = World::new();
    w.ms.chime = Some(3000);
    w.act(Action::Join("geral".into()));
    w.run(6000);
    w.in_order(&["tocou", "mic abrindo"]);
    w.forget();
    w.act(Action::Leave);
    w.run(6000);
    w.in_order(&["tocou", "mic fecha"]);
}

#[test]
fn o_som_do_grupo_nao_segura_o_microfone_ate_o_fim() {
    let long = SoundPick {
        by: "ana".into(),
        data: Some(Blob::from(vec![1])),
    };
    let sounds = SoundsView {
        enter: Some(long),
        leave: None,
    };
    let entering = |sounds: &SoundsView, on: bool| {
        let mut w = World::new();
        w.app.cx.saved.prefs.group_sounds = on;
        w.on(Event::Core(CoreEvent::Sounds(sounds.clone())));
        w.ms.chime = Some(3000);
        w.act(Action::Join("geral".into()));
        w.run(1500);
        w.app.call.mic.on
    };
    assert!(entering(&sounds, true));
    // Desligado, ou ainda chegando de um amigo, toca o do app: esse o microfone espera.
    assert!(!entering(&sounds, false));
    let mut coming = sounds;
    coming.enter.as_mut().unwrap().data = None;
    assert!(!entering(&coming, true));
    // O só seu também pode ser comprido.
    let mut w = World::new();
    w.app.cx.saved.my_sounds.enter = Some(Blob::from(vec![1]));
    w.ms.chime = Some(3000);
    w.act(Action::Join("geral".into()));
    w.run(1500);
    assert!(w.app.call.mic.on);
}

#[test]
fn aviso_que_nao_acaba_ou_que_da_erro_nao_segura_o_microfone() {
    let mut w = World::new();
    w.enter();
    w.ms.chime = None;
    w.act(Action::Leave);
    w.run(3200);
    assert!(w.mic.open.is_none());
    w.act(Action::Join("geral".into()));
    w.run(3200);
    assert!(w.app.call.mic.on);
    w.ms.chime = Some(100);
    w.fail.chime = true;
    w.act(Action::Leave);
    w.run(200);
    assert!(w.mic.open.is_none());
    assert_eq!(w.alerts(), [ProblemId::Sounds]);
}

#[test]
fn aviso_desligado_nao_toca_e_fecha_na_hora() {
    for deafen in [false, true] {
        let mut w = World::new();
        w.enter();
        if deafen {
            w.act(Action::ToggleDeafen);
        } else {
            w.app.cx.saved.prefs.channel_sounds = false;
        }
        w.act(Action::Leave);
        assert!(w.mic.open.is_none());
        w.run(1000);
        assert!(w.logged("toca").is_empty());
    }
}

#[test]
fn voltar_antes_do_fim_do_aviso_ou_trocar_de_canal_nao_fecha_nem_reabre() {
    let mut w = World::new();
    w.enter();
    w.act(Action::Leave);
    w.run(300);
    w.act(Action::Join("geral".into()));
    w.run(3000);
    let touched = |w: &World| w.is_logged("mic abrindo") || w.is_logged("mic fecha");
    assert!(!touched(&w));
    assert!(w.app.call.mic.on && w.mic.open.is_some() && w.heard());
    w.act(Action::Join("jogos".into()));
    w.run(3000);
    assert!(!touched(&w));
    assert_eq!(w.app.call.channel.as_deref(), Some("jogos"));
    assert!(w.app.call.mic.on);
}

#[test]
fn trocar_de_canal_ou_voltar_logo_so_solta_a_voz_depois_do_aviso() {
    let mut w = World::new();
    w.enter();
    w.act(Action::Join("jogos".into()));
    w.run(500);
    assert!(w.is_logged("toca Entered"));
    assert!(!w.app.call.mic.on && w.app.call.mic.opening() && !w.heard());
    w.run(500);
    assert!(w.app.call.mic.on && !w.app.call.mic.opening() && w.heard());
    w.act(Action::Leave);
    w.run(300);
    w.act(Action::Join("geral".into()));
    w.run(500);
    assert!(!w.heard());
    w.run(500);
    assert!(w.mic.open.is_some() && w.heard());
}

#[test]
fn voltar_com_outro_microfone_escolhido_e_ele_falhar_segue_pelo_de_antes() {
    let mut w = World::new();
    w.enter();
    w.app.cx.saved.prefs.mic_id = Some("headset".into());
    w.fail.mic = Some(DeviceError::Busy);
    w.act(Action::Join("jogos".into()));
    w.run(3000);
    let mic = &w.app.call.mic;
    assert!(mic.on && !mic.missing && w.heard());
    assert_eq!(mic.label, "padrão");
}

#[test]
fn trocar_de_canal_com_ele_por_abrir_ou_abrindo_aproveita_o_mesmo_pedido() {
    for ms in [300, 1200] {
        let mut w = World::new();
        w.ms.mic = 1000;
        w.act(Action::Join("geral".into()));
        w.run(ms);
        w.act(Action::Join("jogos".into()));
        w.run(4000);
        assert_eq!(w.logged("mic abrindo").len(), 1, "{ms}");
        assert_eq!(w.app.call.channel.as_deref(), Some("jogos"));
        assert!(w.app.call.mic.on && !w.app.call.mic.opening() && w.heard());
    }
}

#[test]
fn voltar_com_outro_microfone_escolhido_abre_o_novo() {
    let mut w = World::new();
    w.enter();
    w.act(Action::Leave);
    w.app.cx.saved.prefs.mic_id = Some("headset".into());
    w.run(300);
    w.act(Action::Join("geral".into()));
    w.run(3000);
    assert_eq!(w.app.call.mic.label, "headset");
}

#[test]
fn entrar_e_sair_logo_nao_deixa_microfone_aberto() {
    for ms in [0, 1, 100, 699, 701, 705, 715, 800] {
        let mut w = World::new();
        w.act(Action::Join("geral".into()));
        w.run(ms);
        let opened = w.mic.open.clone();
        w.act(Action::Leave);
        assert!(!w.heard());
        w.run(50);
        // Ainda abrindo: desistiu na hora, e ele não acende depois.
        assert_eq!(w.mic.open, opened, "{ms}");
        w.run(5000);
        assert!(w.app.call.channel.is_none() && w.mic.open.is_none(), "{ms}");
    }
}

// ——— O que a galera ouve ———

#[test]
fn mudo_cala_na_hora_e_tirar_o_mudo_solta() {
    let mut w = World::new();
    w.enter();
    assert!(w.heard());
    w.act(Action::ToggleMute);
    assert!(!w.heard() && w.app.call.muted());
    assert_eq!(w.log, ["mic false"]);
    w.run(5);
    w.act(Action::ToggleMute);
    assert!(w.heard() && !w.app.call.muted());
    assert_eq!(w.log, ["mic false", "mic true"]);
}

#[test]
fn entrar_ja_no_mudo_nao_solta_nem_por_um_instante() {
    let mut w = World::new();
    w.act(Action::ToggleMute);
    w.act(Action::Join("geral".into()));
    w.run(1500); // `World::exec` confere o mudo a cada passo.
    assert!(w.app.call.mic.on && w.app.call.muted());
    assert!(!w.effects.contains(&Effect::Transmit(true)));
}

#[test]
fn desligar_o_audio_cala_e_ligar_de_novo_volta_pra_escolha_de_antes() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleDeafen);
    assert!(w.app.call.muted() && !w.heard());
    w.act(Action::ToggleDeafen);
    assert!(!w.app.call.muted() && w.heard());
    w.act(Action::ToggleMute);
    w.act(Action::ToggleDeafen);
    w.act(Action::ToggleDeafen);
    assert!(w.app.call.muted() && !w.heard());
}

#[test]
fn apertar_pra_falar_so_com_a_tecla_e_nunca_no_mudo() {
    let mut w = hold_to_talk();
    w.enter();
    let is_on = |w: &World| (w.heard(), w.app.transmitting());
    assert_eq!(is_on(&w), (false, false));
    w.on(Event::Key { down: true });
    assert_eq!(is_on(&w), (true, true));
    w.on(Event::Key { down: false });
    assert_eq!(is_on(&w), (false, false));
    w.act(Action::ToggleMute);
    w.on(Event::Key { down: true });
    assert_eq!(is_on(&w), (false, false));
}

#[test]
fn sair_com_a_tecla_apertada_cala_e_ela_nao_solta_o_proximo() {
    let mut w = hold_to_talk();
    w.enter();
    w.on(Event::Key { down: true });
    w.act(Action::Leave);
    assert!(!w.heard());
    w.on(Event::Key { down: true });
    assert!(!w.heard());
    w.run(2000);
    w.enter();
    assert!(!w.heard());
}

#[test]
fn sair_fecha_a_camera_e_a_tela() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleCam);
    w.share();
    assert!(w.app.call.cam.live.is_some() && w.app.call.screen.live.is_some());
    assert_eq!(w.captures.len(), 2);
    w.act(Action::Leave);
    assert!(w.app.call.cam.live.is_none() && w.app.call.screen.live.is_none());
    assert_eq!(w.captures.len(), 0);
}

// ——— Sem microfone ———

fn without_mic() -> World {
    let mut w = World::new();
    w.fail.mic = Some(DeviceError::NoDevice);
    w.act(Action::Join("geral".into()));
    w.run(2000);
    w
}

#[test]
fn sem_microfone_entra_ouvindo_e_pelo_botao_liga_depois() {
    let mut w = without_mic();
    assert_eq!(w.app.call.channel.as_deref(), Some("geral"));
    assert!(w.app.call.mic.missing && w.app.call.muted() && !w.app.call.mic.on);
    assert!(w.error().contains("só ouvindo"));
    assert!(!w.is_logged("mic true"));
    w.act(Action::ToggleMute);
    w.run(100);
    assert!(w.app.call.mic.missing && w.app.call.muted());
    w.fail.mic = None;
    w.act(Action::ToggleMute);
    w.run(100);
    assert!(!w.app.call.mic.missing && !w.app.call.muted() && w.app.call.mic.on);
    assert!(w.heard());
    assert_eq!(w.error(), "");
    assert_eq!(w.log.last().unwrap(), "mic true");
}

#[test]
fn microfone_que_nunca_responde_avisa_e_se_responder_depois_vem_no_mudo() {
    let mut w = World::new();
    w.fail.mic = Some(DeviceError::NoAnswer); // O `jambo-media` desiste em 8 s.
    w.ms.mic = 8000;
    w.act(Action::Join("geral".into()));
    w.run(5000);
    assert!(w.app.call.mic.opening() && w.error().is_empty());
    w.run(5000);
    assert!(w.app.call.channel.is_some() && w.app.call.mic.missing);
    assert!(w.error().contains("não respondeu"));
    w.fail.mic = None;
    w.run(2000);
    assert!(!w.app.call.mic.missing && w.app.call.muted() && !w.heard());
    w.act(Action::ToggleMute);
    w.run(10);
    assert!(w.heard());
    assert!(w.effects.contains(&Effect::ResumeMic));
}

#[test]
fn so_ouvindo_e_trocando_de_canal_se_o_microfone_abrir_vem_no_mudo() {
    let mut w = without_mic();
    w.act(Action::Join("jogos".into()));
    w.fail.mic = None;
    w.run(3000);
    assert_eq!(w.app.call.channel.as_deref(), Some("jogos"));
    assert!(!w.app.call.mic.missing && w.app.call.mic.on && w.app.call.muted() && !w.heard());
    assert!(w.error().contains("clique no botão"));
    w.act(Action::ToggleMute);
    assert!(!w.app.call.muted() && w.heard());
    assert_eq!(w.error(), "");
}

#[test]
fn sair_e_entrar_de_novo_e_pedir_pra_falar() {
    let mut w = without_mic();
    w.act(Action::Leave);
    w.run(3000);
    w.fail.mic = None;
    w.enter();
    assert!(!w.app.call.muted() && w.heard());
}

#[test]
fn desligar_e_ligar_o_audio_nao_finge_que_ha_microfone() {
    let mut w = without_mic();
    w.act(Action::ToggleDeafen);
    w.act(Action::ToggleDeafen);
    assert!(w.app.call.muted() && w.app.call.mic.missing);
}

#[test]
fn desconectado_na_chamada_abre_o_padrao_no_mudo_e_so_um_clique_solta() {
    let mut w = World::with(Prefs {
        mic_id: Some("headset".into()),
        ..Prefs::default()
    });
    w.enter();
    w.lose_mic();
    assert!(w.app.call.muted() && w.app.call.mic.opening());
    w.run(100);
    assert_eq!(w.app.call.mic.label, "padrão");
    assert!(w.app.call.mic.on && !w.app.call.mic.missing && w.app.call.muted() && !w.heard());
    for part in ["headset", "desconectado", "clique no botão"] {
        assert!(w.error().contains(part), "{}", w.error());
    }
    assert_eq!(w.app.prefs().mic_id.as_deref(), Some("headset"));
    assert!(!w.is_logged("mic true"));
    // Trocar de canal não sai atrás do que sumiu, nem solta a voz.
    w.forget();
    w.act(Action::Join("jogos".into()));
    w.run(3000);
    assert!(!w.is_logged("mic abrindo") && !w.heard());
    w.act(Action::ToggleMute);
    assert!(!w.app.call.muted() && w.heard());
    assert_eq!(w.error(), "");
}

#[test]
fn escolher_outro_em_ajustes_depois_de_perder_o_de_antes_volta_a_falar() {
    let mut w = World::new();
    w.enter();
    w.lose_mic();
    w.run(100);
    let next = Prefs {
        mic_id: Some("mesa".into()),
        ..w.app.prefs().clone()
    };
    w.act(Action::Apply(Box::new(next)));
    w.run(100);
    assert!(w.app.panel.applied && w.app.panel.errors.is_empty());
    assert_eq!(w.app.call.mic.label, "mesa");
    assert!(!w.app.call.muted() && w.heard());
}

#[test]
fn desconectado_e_sem_nenhum_outro_fica_ouvindo() {
    let mut w = World::new();
    w.enter();
    w.fail.mic = Some(DeviceError::NoDevice);
    w.lose_mic();
    w.run(2000);
    assert!(w.app.call.channel.is_some() && w.app.call.mic.missing);
    assert!(
        !w.is_logged("mic abrindo"),
        "quem insiste é o `jambo-media`"
    );
    assert_eq!(w.logged("mic false").len(), 1);
}

// ——— Entradas e saídas que se cruzam ———

#[test]
fn sair_enquanto_o_nucleo_ainda_entra_termina_fora_sem_tocar() {
    let mut w = World::new();
    w.ms.join = Some(500);
    w.act(Action::Join("geral".into()));
    w.run(100);
    assert!(w.app.call.joining.is_some());
    w.act(Action::Leave);
    assert!(w.app.call.joining.is_none());
    w.run(3000);
    assert!(w.app.call.channel.is_none());
    assert_eq!(w.logged("núcleo"), ["núcleo entra geral", "núcleo sai"]);
    assert!(w.logged("toca").is_empty());
}

#[test]
fn sair_com_a_tecla_sendo_registrada_solta_ela_e_entrar_registra_uma_vez() {
    let mut w = hold_to_talk();
    w.ms.key = Some(500);
    w.act(Action::Join("geral".into()));
    w.run(100);
    w.act(Action::Leave);
    w.run(3000);
    assert_eq!(w.key, None);
    w.act(Action::Join("geral".into()));
    w.run(100);
    w.act(Action::Leave);
    w.act(Action::Join("geral".into()));
    w.run(3000);
    assert_eq!(w.key.as_deref(), Some("F8"));
    assert_eq!(w.error(), "");
}

#[test]
fn sair_entrar_e_sair_seguidos_o_ultimo_vale() {
    let mut w = World::new();
    w.enter();
    w.act(Action::Leave);
    w.act(Action::Join("jogos".into()));
    w.act(Action::Leave);
    w.run(5000);
    assert!(w.app.call.channel.is_none() && w.app.call.joining.is_none());
    assert_eq!(w.logged("núcleo").last(), Some(&"núcleo sai"));
}

#[test]
fn trocar_pra_um_canal_que_nao_existe_mais_fica_onde_estava() {
    let mut w = World::new();
    w.enter();
    w.act(Action::Join("apagado".into()));
    assert_eq!(w.app.call.channel.as_deref(), Some("geral"));
    assert!(w.app.call.joining.is_none());
    assert_eq!(w.error(), "Esse canal não existe mais.");
    assert_eq!(w.log, [""; 0]);
}

#[test]
fn troca_que_falha_no_nucleo_fora_de_tudo_com_o_motivo_e_da_pra_entrar_de_novo() {
    let mut w = World::new();
    w.enter();
    w.fail.join = Some("sem rede");
    w.act(Action::Join("jogos".into()));
    w.run(100);
    let call = &w.app.call;
    assert!(call.channel.is_none() && call.joining.is_none() && !call.mic.on);
    assert!(w.mic.open.is_none());
    assert!(w.error().contains("sem rede. Tente de novo"));
    assert_eq!(w.logged("núcleo").last(), Some(&"núcleo sai"));
    w.fail.join = None;
    w.enter();
}

#[test]
fn canal_apagado_por_alguem_sai_dele() {
    let mut w = World::new();
    w.enter();
    w.on(Event::Core(CoreEvent::Group(group(&["jogos"]))));
    w.run(2000);
    assert_eq!(w.app.call.channel, None);
}

// ——— Borda ———

fn speaking(w: &World) -> Vec<&str> {
    w.app.call.speaking.iter().map(String::as_str).collect()
}

#[test]
fn a_minha_borda_acende_com_a_tecla_mesmo_em_silencio_e_conta_pros_outros() {
    let mut w = hold_to_talk();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.on(Event::Key { down: true });
    assert!(speaking(&w) == ["eu"] && w.told["ana"].talking);
    w.on(Event::Key { down: false });
    assert!(speaking(&w).is_empty() && !w.told["ana"].talking);
    w.act(Action::ToggleMute);
    w.on(Event::Key { down: true });
    assert!(speaking(&w).is_empty() && !w.told["ana"].talking);
}

#[test]
fn com_microfone_aberto_silencio_nao_acende_e_som_acende_por_um_instante() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.on(Event::Levels(vec![
        ("eu".into(), -60.0),
        ("ana".into(), -100.0),
    ]));
    assert!(w.heard() && speaking(&w).is_empty() && !w.told["ana"].talking);
    w.on(Event::Levels(vec![
        ("eu".into(), -20.0),
        ("ana".into(), -20.0),
    ]));
    assert_eq!(speaking(&w), ["ana", "eu"]);
    w.run(300);
    assert_eq!(speaking(&w), ["ana", "eu"]);
    w.run(100);
    assert!(speaking(&w).is_empty());
}

#[test]
fn a_minha_borda_so_acende_com_o_que_sai_de_verdade() {
    let mut w = World::with(Prefs {
        cut_quiet: true,
        gate_threshold: -30.0,
        ..Prefs::default()
    });
    w.enter();
    let lights = |w: &mut World, level| {
        w.run(1000);
        w.on(Event::Levels(vec![("eu".into(), level)]));
        !w.app.call.speaking.is_empty()
    };
    assert!(!lights(&mut w, -32.0), "o corte não deixa passar");
    assert!(lights(&mut w, -25.0));
    w.app.cx.saved.prefs.mic_volume = 0.0;
    assert!(!lights(&mut w, -25.0));
    w.app.cx.saved.prefs.mic_volume = 1.0;
    w.act(Action::ToggleMute); // O nível continua chegando no mudo.
    assert!(!lights(&mut w, -5.0));
}

#[test]
fn quem_esta_no_mudo_nao_manda_nada_e_isso_nao_e_problema() {
    let mut w = with_two();
    let measure = Measure {
        silent_secs: Some(20),
        ..Measure::default()
    };
    let id = "ana".to_owned();
    w.on(Event::Measure {
        id,
        measure,
        numbers: links::LinkNumbers::default(),
    });
    let silent = |w: &World| w.app.link_sample("ana").unwrap().silent_secs;
    assert_eq!(silent(&w), Some(20));
    let muted = MemberView {
        mic: false,
        ..here("ana")
    };
    w.presence(vec![muted, here("bia")]);
    assert_eq!(silent(&w), None);
}

#[test]
fn a_borda_do_outro_acende_e_apaga_pelo_aviso_dele() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.up(&["ana"]);
    w.tells("ana", true, &[]);
    assert_eq!(speaking(&w), ["ana"]);
    w.tells("ana", false, &[]);
    assert!(speaking(&w).is_empty());
    w.tells("ana", true, &[]);
    w.presence(vec![]); // Saiu com a tecla apertada.
    assert!(speaking(&w).is_empty());
}

// ——— Quem está assistindo ———

fn watchers(w: &World, id: &str) -> Vec<String> {
    let viewers = w.app.viewers_of(id);
    viewers.iter().map(|m| m.id.clone()).collect()
}

#[test]
fn conta_a_tela_que_eu_recebo_e_para_30_s_depois_de_esconder_a_janela() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana"), here("bia")]);
    w.up(&["ana", "bia"]);
    assert_eq!(w.told["bia"].viewing, ["ana"]);
    assert_eq!(watchers(&w, "ana"), ["eu"]);
    w.on(Event::WindowShown(false));
    w.run(20_000);
    w.on(Event::WindowShown(true)); // Só uma olhada em outra janela.
    w.run(60_000);
    assert_eq!(w.told["bia"].viewing, ["ana"]);
    w.on(Event::WindowShown(false));
    w.run(31_000);
    assert!(w.told["bia"].viewing.is_empty() && watchers(&w, "ana").is_empty());
    w.on(Event::WindowShown(true));
    assert_eq!(w.told["bia"].viewing, ["ana"]);
    w.presence(vec![here("ana"), here("bia")]);
    assert!(w.told["bia"].viewing.is_empty());
}

#[test]
fn com_ver_so_ao_clicar_so_depois_do_clique() {
    let mut w = World::with(Prefs {
        video_on_click: true,
        ..Prefs::default()
    });
    w.enter();
    w.presence(vec![live("ana")]);
    w.up(&["ana"]);
    let watch = |on| Action::Watch {
        id: "ana".into(),
        kind: Video::Screen,
        on,
    };
    let told = |w: &World| (w.told["ana"].wants_screen, w.told["ana"].viewing.len());
    assert_eq!(told(&w), (false, 0));
    w.act(watch(true));
    assert_eq!(told(&w), (true, 1));
    w.act(watch(false));
    assert_eq!(told(&w), (false, 0));
    assert_eq!(w.touches, [Sound::Watch, Sound::Off]);
    // Parou e voltou a compartilhar: precisa de outro clique.
    w.act(watch(true));
    w.presence(vec![here("ana")]);
    w.presence(vec![live("ana")]);
    assert_eq!(told(&w), (false, 0));
}

/// Pedido da primeira chamada de verdade: antes, sem "ver só ao clicar" não dava pra fechar.
#[test]
fn da_pra_parar_de_ver_o_que_abriu_sozinho() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana"), live("bia")]);
    w.up(&["ana", "bia"]);
    let watch = |on| Action::Watch {
        id: "ana".into(),
        kind: Video::Screen,
        on,
    };
    let told = |w: &World, id: &str| (w.told[id].wants_screen, w.told[id].viewing.clone());
    let both = vec!["ana".to_owned(), "bia".to_owned()];
    assert_eq!(told(&w, "ana"), (true, both.clone()));
    w.act(watch(false));
    assert_eq!(told(&w, "ana"), (false, vec!["bia".to_owned()]));
    assert!(told(&w, "bia").0, "a da Bia continua");
    assert!(w.app.tiles()[0].held);
    // O clique no quadro traz de volta.
    w.act(Action::OpenTile(w.app.tiles()[0].key.clone()));
    assert_eq!(told(&w, "ana"), (true, both));
    assert_eq!(w.touches, [Sound::Off, Sound::Watch]);
    // Fechou, e a Ana parou e compartilhou de novo: é outra transmissão, abre sozinha.
    w.act(watch(false));
    w.presence(vec![here("ana"), live("bia")]);
    w.presence(vec![live("ana"), live("bia")]);
    assert!(told(&w, "ana").0);
}

#[test]
fn na_minha_tela_som_quando_entra_e_sai_menos_quem_ja_estava_ou_saiu_do_canal() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana"), here("bia")]);
    w.up(&["ana", "bia"]);
    w.share();
    w.touches.clear();
    w.tells("ana", false, &["eu"]);
    w.run(4000);
    assert_eq!(watchers(&w, "eu"), ["ana"]);
    assert!(w.touches.is_empty());
    w.tells("bia", false, &["eu"]);
    w.run(1000);
    assert_eq!(watchers(&w, "eu"), ["ana", "bia"]);
    assert_eq!(w.touches, [Sound::ViewerCame]);
    w.tells("bia", false, &[]);
    w.run(1000);
    assert_eq!(w.touches, [Sound::ViewerCame, Sound::ViewerLeft]);
    w.presence(vec![here("bia")]);
    w.run(1000);
    assert!(watchers(&w, "eu").is_empty());
    assert_eq!(w.touches.len(), 2);
    // Voltou sem abrir a tela: não conta o que via antes de sair.
    w.presence(vec![here("ana"), here("bia")]);
    w.run(1000);
    assert!(watchers(&w, "eu").is_empty());
}

// ——— Avisos da chamada ———

#[test]
fn o_aviso_da_camera_some_quando_ela_abre() {
    let mut w = World::new();
    w.enter();
    w.fail.cam = Some(CaptureError::CameraBusy);
    w.act(Action::ToggleCam);
    w.run(100);
    assert!(w.app.call.cam.live.is_none() && w.error().contains("câmera"));
    w.fail.cam = None;
    w.act(Action::ToggleCam);
    w.run(100);
    assert!(w.app.call.cam.live.is_some());
    assert_eq!(w.error(), "");
}

#[test]
fn clicar_num_canal_que_sumiu_nao_apaga_o_aviso_do_microfone() {
    let mut w = without_mic();
    w.act(Action::Join("apagado".into()));
    assert_eq!(w.error(), "Esse canal não existe mais.");
    w.fail.mic = None;
    w.act(Action::ToggleMute);
    w.run(1000);
    assert!(!w.app.call.mic.missing);
    assert_eq!(w.error(), "");
}

#[test]
fn avisos_nao_continuam_depois_de_sair_do_canal() {
    let mut w = without_mic();
    assert_ne!(w.error(), "");
    w.act(Action::Leave);
    w.run(1000);
    assert_eq!(w.error(), "");
}

#[test]
fn a_tela_nao_abriu_avisa_menos_quando_a_pessoa_cancelou() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleScreen);
    w.run(100);
    assert_eq!(
        w.app
            .call
            .picker
            .as_ref()
            .unwrap()
            .sources
            .as_ref()
            .unwrap()
            .len(),
        1
    );
    w.act(Action::CancelPicker);
    w.run(100);
    assert!(w.app.call.picker.is_none() && w.alerts().is_empty());
    w.fail.screen = Some(CaptureError::NoAnswer);
    w.share();
    assert!(w.app.call.screen.live.is_none());
    assert_eq!(w.alerts(), [ProblemId::Screen]);
    w.fail.screen = None;
    w.share();
    assert!(w.app.call.screen.live.is_some() && w.alerts().is_empty());
}

#[test]
fn a_camera_desconectada_desliga_e_avisa_e_o_botao_nao_avisa() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleCam);
    w.run(100);
    w.act(Action::ToggleCam);
    assert!(w.alerts().is_empty());
    w.act(Action::ToggleCam);
    w.run(100);
    let ticket = w.app.call.cam.live.unwrap();
    w.lose_capture(ticket, CaptureError::CameraGone);
    assert!(w.app.call.cam.live.is_none());
    assert_eq!(w.captures.len(), 0);
    assert_eq!(w.alerts(), [ProblemId::CameraGone]);
}

#[test]
fn o_som_da_tela_caiu_no_meio_a_tela_continua_com_o_aviso() {
    let mut w = World::new();
    w.enter();
    w.share();
    assert!(w.app.call.my_screen_has_sound() && w.app.call.screen_note.is_none());
    let ticket = w.app.call.screen.live.unwrap();
    let why = Silence::Stopped;
    w.on(Event::ScreenSilenced { ticket, why });
    assert!(w.app.call.screen.live.is_some() && !w.app.call.my_screen_has_sound());
    assert!(w.app.call.screen_note.unwrap().contains("parou"));
    w.act(Action::ToggleScreen);
    w.on(Event::ScreenSilenced { ticket, why }); // Atrasado: a tela já fechou.
    assert_eq!(w.app.call.screen_note, None);
}

#[test]
fn o_canal_nao_soube_do_mudo_avisa_e_tenta_ate_conseguir() {
    let mut w = World::new();
    w.enter();
    w.fail.media = true;
    w.act(Action::ToggleMute);
    w.run(10);
    assert_eq!(w.alerts(), [ProblemId::StateUnsent]);
    w.fail.media = false;
    w.run(11_000);
    assert!(w.alerts().is_empty(), "tentou de novo sozinho");
    assert_eq!(w.logged("mic").last(), Some(&"mic false"));
}

#[test]
fn tela_sem_som_diz_o_motivo_ate_fechar_ou_parar() {
    let mut w = World::new();
    w.enter();
    w.silence = Some(Silence::OwnWindow);
    w.share();
    w.run(60_000);
    let says = |w: &World| {
        w.app
            .call
            .screen_note
            .is_some_and(|t| t.contains("voz da galera"))
    };
    assert!(says(&w));
    w.act(Action::DismissScreenNote);
    assert!(!says(&w));
    w.act(Action::ToggleScreen);
    w.share();
    assert!(says(&w));
    w.act(Action::ToggleScreen);
    assert!(!says(&w));

    for (why, id) in [
        (Silence::NotSplit, ProblemId::NoSoundSplit),
        (Silence::Broken, ProblemId::ScreenSoundBroke),
        (Silence::Leaking, ProblemId::ScreenSoundLeak),
    ] {
        w.silence = Some(why);
        w.share();
        assert_eq!(w.alerts(), [id]);
        assert!(!w.app.call.my_screen_has_sound());
        w.act(Action::ToggleScreen);
        assert!(w.alerts().is_empty());
    }
}

#[test]
fn opcao_de_som_nao_marcada_so_uma_dica_que_some() {
    let mut w = World::new();
    w.enter();
    w.silence = Some(Silence::NotAsked);
    w.share();
    assert!(w.app.call.screen_note.unwrap().contains("opção de áudio"));
    w.run(15_000);
    assert_eq!(w.app.call.screen_note, None);
}

// ——— Aparelhos que mudam no meio da chamada ———

fn with_headset() -> World {
    let mut w = World::with(Prefs {
        mic_id: Some("headset".into()),
        ..Prefs::default()
    });
    w.enter();
    w
}

#[test]
fn no_padrao_do_windows_vai_atras_do_novo_sem_mexer_no_mudo() {
    let mut w = World::new();
    w.enter();
    w.plug(&["mesa", "padrão"]);
    assert_eq!(w.app.call.mic.label, "mesa");
    assert!(w.app.call.mic.on && !w.app.call.muted() && w.heard());
    w.act(Action::ToggleMute);
    w.plug(&["padrão", "mesa"]);
    assert_eq!(w.app.call.mic.label, "padrão");
    assert!(w.app.call.muted() && !w.heard());
    assert!(!w.is_logged("mic abrindo"), "quem troca é o `jambo-media`");
}

#[test]
fn com_outro_escolhido_o_padrao_pode_mudar_a_vontade() {
    let mut w = with_headset();
    w.plug(&["mesa", "headset"]);
    assert_eq!(w.app.call.mic.label, "headset");
}

#[test]
fn o_escolhido_sumiu_e_voltou_volta_pra_ele_no_mudo_ate_clicar() {
    let mut w = with_headset();
    w.lose_mic();
    w.run(100);
    assert_eq!(w.app.call.mic.label, "padrão");
    w.plug(&["padrão", "headset"]);
    assert_eq!(w.app.call.mic.label, "headset");
    assert!(w.app.call.muted() && !w.heard());
    w.act(Action::ToggleMute);
    assert!(w.heard());
}

#[test]
fn o_padrao_novo_nao_abre_segue_falando_pelo_de_antes_e_avisa() {
    let mut w = World::new();
    w.enter();
    w.fail.mic = Some(DeviceError::Busy);
    w.plug(&["mesa", "padrão"]);
    assert!(w.app.call.mic.on && !w.app.call.mic.opening() && w.heard());
    assert_eq!(w.alerts(), [ProblemId::MicSwitch]);
}

#[test]
fn fora_da_chamada_nao_abre_nada() {
    let mut w = World::new();
    let devices = settings::Devices {
        mics: vec![device("headset")],
        ..settings::Devices::default()
    };
    w.on(Event::Devices(devices.into()));
    // Um acontecimento atrasado, de antes de fechar.
    w.on(Event::Mic(DeviceEvent::Opened {
        ask: 0,
        name: "headset".into(),
        by: OpenedBy::Asked,
    }));
    w.run(100);
    assert!(!w.is_logged("mic abrindo") && !w.app.call.mic.on);
}

#[test]
fn saida_desconectada_usa_a_padrao_avisa_e_volta_sozinha() {
    let mut w = World::with(Prefs {
        speaker_id: Some("caixa".into()),
        ..Prefs::default()
    });
    w.enter();
    let out = |w: &World| w.out.open.clone().unwrap();
    assert_eq!((out(&w).as_str(), w.error()), ("caixa", ""));
    w.plug_out(&["fone"]);
    assert_eq!(out(&w), "fone");
    assert!(w.error().contains("padrão do Windows"));
    w.plug_out(&["alto-falante", "fone"]); // Outro padrão: continua sem a escolhida.
    assert!(w.error().contains("padrão do Windows"));
    w.plug_out(&["fone", "caixa"]);
    assert_eq!((out(&w).as_str(), w.error()), ("caixa", ""));
    w.on(Event::Speaker(DeviceEvent::Refused {
        ask: 1,
        by: OpenedBy::Back,
        error: DeviceError::Busy,
    }));
    assert_eq!(w.alerts(), [ProblemId::Speaker]);
}

#[test]
fn a_saida_fica_aberta_ate_o_fim_do_aviso_de_saida() {
    let mut w = World::new();
    w.enter();
    w.act(Action::Leave);
    w.run(600);
    assert!(w.out.open.is_some());
    w.run(200);
    assert!(w.out.open.is_none());
}

// ——— Sons de interação e registro ———

/// No canal com essa gente, todos com a tela ligada e a imagem chegando.
fn seeing(ids: &[&str], prefs: Prefs) -> World {
    let mut w = World::with(prefs);
    w.enter();
    w.presence(ids.iter().map(|id| live(id)).collect());
    w.up(ids);
    for id in ids {
        picture(&mut w, id, true);
    }
    w.run(2000);
    w.forget();
    w
}

fn picture(w: &mut World, id: &str, on: bool) {
    w.on(Event::Video {
        id: id.into(),
        kind: Video::Screen,
        on,
    });
}

/// A pessoa desligou a tela: a imagem para, e a lista do canal conta logo depois.
fn ends(w: &mut World, id: &str, others: Vec<MemberView>) {
    picture(w, id, false);
    w.run(100);
    w.presence(others);
}

fn watch_screen(id: &str, on: bool) -> Action {
    Action::Watch {
        id: id.into(),
        kind: Video::Screen,
        on,
    }
}

#[test]
fn a_tela_que_eu_via_acabou_toca_um_som_so_mesmo_se_forem_varias() {
    let mut w = seeing(&["ana"], Prefs::default());
    ends(&mut w, "ana", vec![here("ana")]);
    w.run(3000);
    assert_eq!(w.touches, [Sound::ScreenEnded]);
    w.run(60_000);
    assert_eq!(w.touches.len(), 1, "não repete");

    let mut w = seeing(&["ana", "bia", "caio"], Prefs::default());
    ends(&mut w, "ana", vec![here("ana"), live("bia"), live("caio")]);
    w.run(300);
    ends(&mut w, "bia", vec![here("ana"), here("bia"), live("caio")]);
    w.run(3000);
    assert_eq!(w.touches, [Sound::ScreenEnded]);
    // A que sobrou, depois, toca a vez dela.
    ends(&mut w, "caio", vec![here("ana"), here("bia"), here("caio")]);
    w.run(3000);
    assert_eq!(w.touches, [Sound::ScreenEnded; 2]);
}

#[test]
fn a_tela_que_eu_nao_via_acaba_calada() {
    let all = || vec![here("ana")];
    // Parei de ver.
    let mut w = seeing(&["ana"], Prefs::default());
    w.act(watch_screen("ana", false));
    ends(&mut w, "ana", all());
    w.run(3000);
    assert_eq!(w.touches, [Sound::Off], "só o clique");
    // Nunca abri.
    let on_click = Prefs {
        video_on_click: true,
        ..Prefs::default()
    };
    let mut w = seeing(&["ana"], on_click.clone());
    ends(&mut w, "ana", all());
    w.run(3000);
    assert!(w.touches.is_empty());
    // Abri, e aí vale.
    let mut w = seeing(&["ana"], on_click);
    w.act(watch_screen("ana", true));
    ends(&mut w, "ana", all());
    w.run(3000);
    assert_eq!(w.touches, [Sound::Watch, Sound::ScreenEnded]);
    // A imagem nunca chegou.
    let mut w = World::new();
    w.enter();
    w.presence(vec![live("ana")]);
    w.up(&["ana"]);
    w.run(2000);
    w.presence(all());
    w.run(3000);
    assert!(w.touches.is_empty());
}

#[test]
fn a_camera_que_acaba_nao_toca() {
    let mut w = World::new();
    w.enter();
    let with_cam = MemberView {
        cam: true,
        ..here("ana")
    };
    w.presence(vec![with_cam]);
    w.up(&["ana"]);
    for on in [true, false] {
        w.on(Event::Video {
            id: "ana".into(),
            kind: Video::Cam,
            on,
        });
        w.run(1000);
    }
    w.presence(vec![here("ana")]);
    w.run(3000);
    assert!(w.touches.is_empty());
}

#[test]
fn quem_sai_do_canal_ou_cai_com_a_tela_ligada_toca_so_a_saida() {
    let elsewhere = || person("ana", None);
    // Sai de uma vez; desliga a tela e sai logo em seguida; cai, e a ligação some.
    for how in 0..3 {
        let mut w = seeing(&["ana"], Prefs::default());
        match how {
            0 => ends(&mut w, "ana", vec![elsewhere()]),
            1 => {
                ends(&mut w, "ana", vec![here("ana")]);
                w.run(500);
                w.presence(vec![elsewhere()]);
            }
            _ => {
                w.link("ana", LinkState::Reconnecting);
                picture(&mut w, "ana", false);
                w.presence(vec![offline("ana")]);
                w.run(8000);
                assert!(w.touches.is_empty(), "ainda pode voltar");
                w.on(Event::LinkGone("ana".into()));
            }
        }
        w.run(5000);
        assert!(w.touches.is_empty(), "{how}: {:?}", w.touches);
        assert_eq!(w.logged("toca"), ["toca Left"], "{how}");
    }
}

#[test]
fn quando_sou_eu_que_saio_ou_troco_de_canal_a_tela_nao_toca() {
    let mut w = seeing(&["ana"], Prefs::default());
    w.act(Action::Leave);
    picture(&mut w, "ana", false);
    w.run(5000);
    w.presence(vec![here("ana")]);
    w.run(5000);
    assert!(w.touches.is_empty());

    let mut w = seeing(&["ana"], Prefs::default());
    w.act(Action::Join("jogos".into()));
    w.run(5000);
    w.presence(vec![here("ana")]);
    w.run(5000);
    assert_eq!(w.app.call.channel.as_deref(), Some("jogos"));
    assert!(w.touches.is_empty());
    // Acabou, e saí antes de o som tocar.
    let mut w = seeing(&["ana"], Prefs::default());
    ends(&mut w, "ana", vec![here("ana")]);
    w.act(Action::Leave);
    w.run(5000);
    assert!(w.touches.is_empty());
}

#[test]
fn queda_curta_em_que_a_tela_volta_nao_toca() {
    // A ligação cai e volta, com a presença certa o tempo todo, e com ela falhando junto.
    for offline_too in [false, true] {
        let mut w = seeing(&["ana"], Prefs::default());
        let sending = |screen| Event::Sending {
            id: "ana".into(),
            sending: Sending {
                screen,
                ..Sending::default()
            },
        };
        w.on(sending(true));
        w.link("ana", LinkState::Reconnecting);
        picture(&mut w, "ana", false);
        if offline_too {
            w.presence(vec![offline("ana")]);
        }
        w.run(7000);
        // Do outro lado ela começa do zero: conta que não manda nada, e logo depois que manda.
        w.up(&["ana"]);
        w.on(sending(false));
        w.run(200);
        w.on(sending(true));
        picture(&mut w, "ana", true);
        w.run(500);
        w.presence(vec![live("ana")]);
        w.run(5000);
        assert!(w.touches.is_empty(), "{offline_too}");
        // E continua valendo pra quando acabar de verdade.
        ends(&mut w, "ana", vec![here("ana")]);
        w.run(3000);
        assert_eq!(w.touches, [Sound::ScreenEnded], "{offline_too}");
    }
    // Trocou de janela: parou e voltou logo.
    let mut w = seeing(&["ana"], Prefs::default());
    ends(&mut w, "ana", vec![here("ana")]);
    w.run(600);
    w.presence(vec![live("ana")]);
    picture(&mut w, "ana", true);
    w.run(5000);
    assert!(w.touches.is_empty());
}

#[test]
fn a_saida_ganha_do_som_da_tela_nunca_os_dois_juntos() {
    // A tela da Ana acaba, e a Bia sai um pouco antes ou na hora em que o som tocaria.
    for wait in [100, 500, 900, 1000] {
        let mut w = seeing(&["ana", "bia"], Prefs::default());
        ends(&mut w, "ana", vec![here("ana"), live("bia")]);
        w.run(wait - 1);
        w.presence(vec![here("ana")]);
        w.run(5000);
        assert_eq!(w.logged("toca"), ["toca Left"], "{wait}");
        assert!(w.touches.is_empty(), "{wait}: {:?}", w.touches);
    }
    // Bem depois, cada um tem a sua vez.
    let mut w = seeing(&["ana", "bia"], Prefs::default());
    w.presence(vec![live("ana")]);
    w.run(2000);
    ends(&mut w, "ana", vec![here("ana")]);
    w.run(3000);
    assert_eq!(w.touches, [Sound::ScreenEnded]);
}

#[test]
fn sair_e_entrar_de_novo_nao_traz_o_som_de_uma_tela_de_antes() {
    // Via a tela; ou ela acabou de acabar.
    for over in [false, true] {
        let mut w = seeing(&["ana"], Prefs::default());
        if over {
            ends(&mut w, "ana", vec![here("ana")]);
        }
        w.act(Action::Leave);
        w.presence(vec![here("ana")]);
        w.act(Action::Join("geral".into()));
        w.run(8000);
        assert_eq!(w.app.call.channel.as_deref(), Some("geral"));
        assert!(w.touches.is_empty(), "{over}: {:?}", w.touches);
    }
}

#[test]
fn alguem_comeca_a_compartilhar_e_toca_um_som_so() {
    // Mesmo com a tela esperando um clique pra abrir.
    for video_on_click in [false, true] {
        let mut w = World::with(Prefs {
            video_on_click,
            ..Prefs::default()
        });
        w.enter();
        w.presence(vec![here("ana"), here("bia"), here("caio")]);
        w.up(&["ana", "bia", "caio"]);
        w.run(2000);
        assert!(w.touches.is_empty());
        w.presence(vec![live("ana"), here("bia"), here("caio")]);
        assert_eq!(w.touches, [Sound::ScreenStarted], "toca na hora");
        // Outra logo em seguida entra no mesmo som, e nada repete depois.
        w.run(300);
        w.presence(vec![live("ana"), live("bia"), here("caio")]);
        w.run(60_000);
        assert_eq!(w.touches, [Sound::ScreenStarted]);
        w.presence(vec![live("ana"), live("bia"), live("caio")]);
        w.run(3000);
        assert_eq!(w.touches, [Sound::ScreenStarted; 2]);
    }
}

#[test]
fn quem_para_e_compartilha_de_novo_toca_outra_vez() {
    let mut w = seeing(&["ana"], Prefs::default());
    ends(&mut w, "ana", vec![here("ana")]);
    w.run(5000);
    w.presence(vec![live("ana")]);
    w.run(5000);
    assert_eq!(w.touches, [Sound::ScreenEnded, Sound::ScreenStarted]);
}

#[test]
fn tela_que_ja_estava_no_ar_nao_toca_o_som_de_comecar() {
    // Eu entro e ela já compartilha; e a lista chega antes ou depois de eu entrar.
    for before in [false, true] {
        let mut w = World::new();
        if before {
            w.presence(vec![live("ana")]);
        }
        w.enter();
        w.presence(vec![live("ana")]);
        w.up(&["ana"]);
        w.run(3000);
        // A Bia chega no canal já com a tela ligada: toca só a entrada.
        w.presence(vec![live("ana"), live("bia")]);
        w.run(3000);
        assert!(w.touches.is_empty(), "{before}: {:?}", w.touches);
    }
    // Saí e voltei: nada de antes conta.
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana")]);
    w.run(2000);
    w.act(Action::Leave);
    w.presence(vec![live("ana")]);
    w.run(2000);
    w.act(Action::Join("geral".into()));
    w.run(5000);
    assert!(w.touches.is_empty(), "{:?}", w.touches);
}

#[test]
fn tela_noutro_canal_e_camera_nao_tocam_o_som_de_comecar() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana"), person("bia", Some("jogos"))]);
    w.run(2000);
    let cam = MemberView {
        cam: true,
        ..here("ana")
    };
    let away = MemberView {
        screen: true,
        ..person("bia", Some("jogos"))
    };
    w.presence(vec![cam, away]);
    w.run(3000);
    assert!(w.touches.is_empty(), "{:?}", w.touches);
}

#[test]
fn o_som_de_comecar_segue_os_sons_de_interacao_e_o_audio_desligado() {
    for deafen in [false, true] {
        let mut w = World::with(Prefs {
            touch_sounds: deafen,
            ..Prefs::default()
        });
        w.enter();
        w.presence(vec![here("ana")]);
        w.run(2000);
        if deafen {
            w.act(Action::ToggleDeafen);
        }
        w.forget();
        w.presence(vec![live("ana")]);
        w.run(3000);
        assert!(w.touches.is_empty(), "{deafen}");
    }
}

#[test]
fn o_volume_da_entrada_e_da_saida_e_so_delas() {
    let at = |channel_volume| Prefs {
        channel_volume,
        ..Prefs::default()
    };
    let mut w = World::with(at(0.4));
    w.enter();
    w.presence(vec![here("ana")]);
    w.run(2000);
    w.presence(vec![live("ana")]);
    w.run(2000);
    w.presence(vec![]);
    w.run(8000);
    let volume = |sound| {
        let mut of = w.played.iter().filter(|(s, _)| *s == sound);
        of.next().map(|(_, volume)| *volume)
    };
    assert_eq!(volume(Sound::Entered), Some(0.4));
    assert_eq!(volume(Sound::Left), Some(0.4));
    assert_eq!(volume(Sound::ScreenStarted), Some(1.0));

    // "Ouvir" toca no volume da barra, antes de aplicar.
    w.forget();
    for from in [Some(Whose::Mine), Some(Whose::Group), None] {
        w.act(Action::HearSound {
            which: Which::Leave,
            from,
            volume: 0.7,
        });
        let sound = Sound::Hear(from, Which::Leave);
        assert_eq!(w.played.last(), Some(&(sound, 0.7)));
    }

    // No zero não toca, e o microfone não fica esperando um aviso mudo.
    let mut w = World::with(at(0.0));
    w.enter();
    w.presence(vec![here("ana")]);
    w.run(2000);
    w.act(Action::Leave);
    w.run(2000);
    assert!(w.played.is_empty(), "{:?}", w.played);
}

#[test]
fn com_o_volume_do_microfone_no_zero_o_registro_fica_vazio() {
    let mut w = World::with(Prefs {
        mic_volume: 0.0,
        ..Prefs::default()
    });
    w.enter();
    for _ in 0..150 {
        w.on(Event::Levels(vec![("eu".into(), -10.0)]));
        w.run(100);
    }
    assert!(w.is_logged("registro Measure"));
    assert!(!w.app.call.talks.contains_key("eu"));
}

#[test]
fn o_que_se_ouviu_numa_chamada_nao_entra_na_seguinte() {
    let mut w = World::new();
    w.enter();
    for _ in 0..20 {
        w.on(Event::Levels(vec![("eu".into(), -10.0)]));
        w.run(100);
    }
    w.act(Action::Leave);
    assert_eq!(w.app.call.talks["eu"].peak, -10.0, "a linha da saída conta");
    w.run(3000);
    w.act(Action::Join("geral".into()));
    w.run(3000);
    assert!(w.app.call.talks.is_empty());
}

#[test]
fn o_som_da_tela_que_acaba_segue_os_sons_de_interacao_e_o_audio_desligado() {
    let quiet = Prefs {
        touch_sounds: false,
        ..Prefs::default()
    };
    let mut w = seeing(&["ana"], quiet);
    ends(&mut w, "ana", vec![here("ana")]);
    w.run(3000);
    assert!(w.touches.is_empty());

    let mut w = seeing(&["ana"], Prefs::default());
    w.act(Action::ToggleDeafen);
    w.forget();
    ends(&mut w, "ana", vec![here("ana")]);
    w.run(3000);
    assert!(w.touches.is_empty());
}

#[test]
fn ligar_e_desligar_tocam_menos_desligados_ou_com_o_audio_desligado() {
    let mut w = World::new();
    w.enter();
    w.act(Action::ToggleMute);
    w.act(Action::ToggleMute);
    w.act(Action::ToggleDeafen);
    w.act(Action::Watch {
        id: "ana".into(),
        kind: Video::Cam,
        on: true,
    });
    w.act(Action::ToggleDeafen);
    let expected = [Sound::Off, Sound::On, Sound::Off, Sound::On];
    assert_eq!(w.touches, expected);
    w.app.cx.saved.prefs.touch_sounds = false;
    w.act(Action::ToggleMute);
    w.act(Action::ToggleMute);
    assert_eq!(w.touches, expected);
}

#[test]
fn uma_linha_ao_entrar_uma_a_cada_10_s_e_uma_ao_sair() {
    let mut w = World::new();
    w.act(Action::Join("geral".into()));
    w.run(25_000);
    w.act(Action::Leave);
    w.run(30_000);
    let expected = ["Joined", "Measure", "Measure", "Left"].map(|m| format!("registro {m}"));
    assert_eq!(w.logged("registro"), expected);
}

#[test]
fn a_linha_do_registro_diz_quem_falou_no_trecho_inteiro() {
    let mut w = World::new();
    w.enter();
    w.presence(vec![here("ana"), here("bia")]);
    w.up(&["ana", "bia"]);
    let hear = |w: &mut World, ana: f32, me: f32, tenths: u32| {
        for _ in 0..tenths {
            let levels = [("ana", ana), ("bia", -80.0), ("eu", me)];
            let levels = levels.map(|(id, level)| (id.to_owned(), level)).to_vec();
            w.on(Event::Levels(levels));
            w.run(100);
        }
    };
    let lines = |w: &World| w.logged("registro Measure").len();
    // Até a primeira linha, e daí um trecho inteiro.
    while lines(&w) == 0 {
        hear(&mut w, -80.0, -80.0, 1);
    }
    hear(&mut w, -80.0, -80.0, 10);
    hear(&mut w, -12.0, -20.0, 20);
    w.act(Action::ToggleMute);
    hear(&mut w, -25.0, -5.0, 10);
    // Cala bem antes da linha: a média daquela hora não diria nada.
    hear(&mut w, -80.0, -80.0, 70);
    assert_eq!(lines(&w), 2);
    let talks = &w.app.call.talks;
    let secs = |id: &str| talks[id].time.as_secs_f32();
    assert_eq!(talks["ana"].peak, -12.0);
    assert!((3.0..3.6).contains(&secs("ana")), "{}", secs("ana"));
    assert_eq!((talks["bia"].peak, secs("bia")), (-80.0, 0.0));
    // O que falei no mudo ninguém ouviu.
    assert_eq!(talks["eu"].peak, -20.0);
    assert!((1.9..2.6).contains(&secs("eu")), "{}", secs("eu"));
    // Um PC que dormiu não falou esse tempo todo.
    hear(&mut w, -12.0, -80.0, 1);
    w.run(5000);
    hear(&mut w, -12.0, -80.0, 1);
    while lines(&w) == 2 {
        w.run(100);
    }
    assert!(w.app.call.talks["ana"].time < Duration::from_secs(1));
}

// ——— Tudo cruzado ———

/// Cliques e acontecimentos ao acaso, com demoras e falhas ao acaso. `World` confere a cada
/// passo que ninguém está no ar sem saber e, no fim, que nada ficou aberto.
#[test]
fn qualquer_ordem_termina_sem_deixar_rastro() {
    for seed in 1..=400_u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut pick = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut w = if seed % 2 == 0 {
            World::new()
        } else {
            hold_to_talk()
        };
        for _ in 0..60 {
            w.ms.join = Some([1, 50, 900][pick(3) as usize]);
            w.ms.mic = [10, 600, 8000][pick(3) as usize];
            w.ms.chime = [Some(700), Some(3500), None][pick(3) as usize];
            w.ms.key = Some([1, 400][pick(2) as usize]);
            w.ms.capture = [Some(5), Some(2000), None][pick(3) as usize];
            w.fail.mic = [
                None,
                None,
                Some(DeviceError::NoDevice),
                Some(DeviceError::Busy),
            ][pick(4) as usize]
                .clone();
            w.fail.join = (pick(6) == 0).then_some("sem rede");
            w.fail.media = pick(6) == 0;
            w.fail.cam = (pick(4) == 0).then_some(CaptureError::CameraBusy);
            w.fail.key = (pick(6) == 0).then_some(KeyError::Taken);
            match pick(20) {
                0..=2 => w.act(Action::Join("geral".into())),
                3 | 4 => w.act(Action::Join("jogos".into())),
                5 | 6 => w.act(Action::Leave),
                7 => w.act(Action::ToggleMute),
                8 => w.act(Action::ToggleDeafen),
                9 => w.act(Action::ToggleCam),
                10 => w.act(Action::ToggleScreen),
                11 => w.act(Action::ShareScreen {
                    source: 1,
                    sound: true,
                }),
                12 => w.presence(vec![live("ana"), here("bia")]),
                13 => w.presence(vec![offline("ana"), offline("bia")]),
                14 => w.up(&["ana", "bia"]),
                15 => w.link("ana", LinkState::Reconnecting),
                16 => w.on(Event::Key { down: true }),
                17 if w.mic.open.is_some() => w.lose_mic(),
                17 | 18 => {
                    w.plug([&["mesa", "padrão"][..], &["padrão", "headset"]][pick(2) as usize])
                }
                _ => {
                    let mic = [None, Some("headset".to_owned())][pick(2) as usize].clone();
                    let next = Prefs {
                        mic_id: mic,
                        cam_id: [None, Some("webcam".to_owned())][pick(2) as usize].clone(),
                        ..w.app.prefs().clone()
                    };
                    w.act(Action::Apply(Box::new(next)));
                }
            }
            w.run([0, 5, 300, 1500, 9000][pick(5) as usize]);
        }
        w.act(Action::Leave);
        w.run(40_000);
        assert!(
            !w.app.panel.applying,
            "Ajustes presos em Aplicando ({seed})"
        );
        assert!(w.mic.open.is_none(), "{seed}");
    }
}
