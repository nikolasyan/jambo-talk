//! Dois programas numa chamada.

use jambo_app::{problems::ProblemId, Sound};
use tempfile::tempdir;

use super::*;
use crate::comeback::{plan, History, Place};

#[test]
fn a_voz_chega_o_mudo_cala_e_da_pra_sair_e_voltar() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();
    ana.room.talking.store(true, SeqCst);

    until("a voz chegar", [&mut ana, &mut bia], |[_, bia]| {
        bia.room.hears(VOICE)
    });
    until("aparecer quem fala", [&mut ana, &mut bia], |[ana, bia]| {
        bia.app().call.speaking.contains(&a) && ana.app().call.speaking.contains(&a)
    });
    // Ninguém se ouve.
    assert!(!ana.room.hears(VOICE));

    ana.act(Action::ToggleMute);
    until("o mudo calar", [&mut ana, &mut bia], |[_, bia]| {
        !bia.room.hears(VOICE)
    });
    during(
        "o mudo segue calado",
        Duration::from_millis(500),
        [&mut ana, &mut bia],
        |[_, bia]| !bia.room.hears(VOICE),
    );
    until("o mudo aparecer", [&mut ana, &mut bia], |[_, bia]| {
        bia.app().members.iter().any(|m| m.id == a && !m.mic)
    });
    ana.act(Action::ToggleMute);
    until("a voz voltar", [&mut ana, &mut bia], |[_, bia]| {
        bia.room.hears(VOICE)
    });

    bia.act(Action::ToggleDeafen);
    until("ensurdecer calar", [&mut ana, &mut bia], |[_, bia]| {
        !bia.room.hears(VOICE)
    });
    bia.act(Action::ToggleDeafen);
    until("voltar a ouvir", [&mut ana, &mut bia], |[_, bia]| {
        bia.room.hears(VOICE)
    });

    // O volume de uma pessoa só muda pra quem mexe.
    bia.act(Action::SetVolume {
        id: a.clone(),
        of: jambo_app::SoundOf::Voice,
        volume: 0.0,
    });
    until("o volume zero calar", [&mut ana, &mut bia], |[_, bia]| {
        !bia.room.hears(VOICE)
    });
    bia.act(Action::SetVolume {
        id: a.clone(),
        of: jambo_app::SoundOf::Voice,
        volume: 1.0,
    });

    ana.act(Action::Leave);
    until("sair do canal", [&mut ana, &mut bia], |[ana, bia]| {
        ana.app().call.channel.is_none() && bia.app().call.links.is_empty()
    });
    until("soltar os aparelhos", [&mut ana, &mut bia], |[ana, _]| {
        ana.room.devices.open().is_empty()
    });
    ana.act(Action::Join(GENERAL_ID.into()));
    until("a voz voltar com quem voltou", [&mut ana, &mut bia], |[_, bia]| {
        bia.room.hears(VOICE)
    });
}

#[test]
fn camera_e_tela_chegam_no_quadro_e_a_tela_com_som() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();

    ana.act(Action::ToggleCam);
    until("a câmera chegar", [&mut ana, &mut bia], |[ana, bia]| {
        bia.has_picture(&a, Video::Cam) && !ana.program().ui.slot(&a, Video::Cam).is_empty()
    });

    ana.act(Action::ToggleScreen);
    until("a lista de telas", [&mut ana, &mut bia], |[ana, _]| {
        let picker = ana.app().call.picker.as_ref();
        picker.is_some_and(|picker| picker.sources.is_some())
    });
    let picker = ana.app().call.picker.as_ref().unwrap();
    let source = picker.sources.as_ref().unwrap()[0].id;
    ana.act(Action::ShareScreen {
        source,
        sound: true,
    });
    ana.room.noisy.store(true, SeqCst);
    until("a tela chegar", [&mut ana, &mut bia], |[_, bia]| {
        bia.has_picture(&a, Video::Screen)
    });
    until("o som da tela chegar", [&mut ana, &mut bia], |[ana, bia]| {
        bia.room.hears(NOISE) && ana.app().call.my_screen_has_sound()
    });

    // Desligar e ligar logo: a mesma câmera nunca abre duas vezes juntas.
    for _ in 0..4 {
        ana.act(Action::ToggleCam);
    }
    until("a câmera voltar", [&mut ana, &mut bia], |[_, bia]| {
        bia.has_picture(&a, Video::Cam)
    });
    assert_eq!(ana.sights.most.load(SeqCst), 1);

    // Com a janela na bandeja, a chamada segue. De volta, a imagem também.
    bia.program().set_shown(false);
    during(
        "a tela segue com som na bandeja",
        Duration::from_millis(500),
        [&mut ana, &mut bia],
        |[_, bia]| bia.app().call.channel.is_some(),
    );
    bia.program().set_shown(true);
    until("a imagem voltar", [&mut ana, &mut bia], |[_, bia]| {
        bia.has_picture(&a, Video::Cam) && bia.has_picture(&a, Video::Screen)
    });

    ana.act(Action::ToggleCam);
    ana.act(Action::ToggleScreen);
    until("tudo parar", [&mut ana, &mut bia], |[ana, bia]| {
        !bia.app().call.has_picture(&a, Video::Cam)
            && !bia.app().call.has_picture(&a, Video::Screen)
            && !bia.room.hears(NOISE)
            && ana.sights.cameras.load(SeqCst) == 0
            && ana.room.devices.screen_source().is_none()
    });
}

#[test]
fn quem_some_volta_sozinho_pro_canal_no_mudo_como_estava() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();
    bia.room.talking.store(true, SeqCst);
    until("a voz chegar", [&mut ana, &mut bia], |[ana, _]| {
        ana.room.hears(VOICE)
    });

    // O PC dela desliga sem avisar ninguém.
    ana.program.take().unwrap().vanish();
    drop(ana);
    until("notar que sumiu", [&mut bia], |[bia]| !is_linked(bia, &a));
    assert!(bia.app().call.channel.is_some());

    let place = Place {
        channel: Some(GENERAL_ID.into()),
        muted: true,
        ..Place::default()
    };
    let back = plan(place, &History::default(), true, 1).unwrap();
    let mut ana = Desk::open(one.path(), dial(&lab), Some(back));
    ana.room.talking.store(true, SeqCst);
    until("voltar pro canal", [&mut ana, &mut bia], |[ana, bia]| {
        ana.app().call.channel.as_deref() == Some(GENERAL_ID)
            && is_linked(bia, &a)
            && ana.room.hears(VOICE)
    });
    assert!(ana.app().call.mic.muted());
    // De volta, o resgate sabe o mesmo de antes.
    ana.act(Action::ToggleDeafen);
    assert!(ana.app().call.mic.muted());
    ana.act(Action::ToggleDeafen);
    assert!(ana.app().alerts().list().contains(&ProblemId::CameBack));
    during(
        "voltou calada",
        Duration::from_millis(500),
        [&mut ana, &mut bia],
        |[_, bia]| !bia.room.hears(VOICE),
    );
}

#[test]
fn sair_avisa_o_grupo_grava_e_so_entao_fecha() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();
    ana.act(Action::ToggleCam);
    until("a câmera chegar", [&mut ana, &mut bia], |[_, bia]| {
        bia.has_picture(&a, Video::Cam)
    });
    // Um ajuste de última hora também vai pro disco.
    ana.act(Action::ToggleMembers);
    let saved = ana.app().saved().clone();

    let started = Instant::now();
    ana.act(Action::Quit);
    until("a janela poder fechar", [&mut ana, &mut bia], |[ana, _]| {
        ana.orders.contains(&Order::Close)
    });
    assert!(started.elapsed() < Duration::from_secs(8));
    assert!(ana.room.devices.open().is_empty());
    assert_eq!(ana.sights.cameras.load(SeqCst), 0);
    until("a Bia saber", [&mut bia], |[bia]| {
        bia.app().call.links.is_empty()
            && !bia.app().members.iter().any(|m| m.id == a && m.online)
    });
    let (_, loaded) = Store::open(one.path(), &one.path().join("sem-webview"));
    assert_eq!(loaded.saved, saved);
    // Depois de fechar, nada mais acontece.
    ana.act(Action::Join(GENERAL_ID.into()));
    assert!(ana.program().is_closing());
}

#[test]
fn os_avisos_tocam_dentro_e_fora_da_chamada() {
    let (one, lab) = (tempdir().unwrap(), Lab::default());
    let mut ana = Desk::open(one.path(), dial(&lab), None);
    start(&mut ana, "Ana");
    ana.act(Action::TestSound(None));
    until("o som de teste acabar", [&mut ana], |[ana]| {
        !ana.app().sound_test.playing()
    });
    assert_eq!(ana.app().sound_test.error, None);
    // Sem saída nenhuma, o teste diz.
    ana.room.devices.unplug("caixa");
    ana.act(Action::TestSound(None));
    until("o teste falhar", [&mut ana], |[ana]| {
        ana.app().sound_test.error.is_some()
    });
    assert!(!crate::tones::render(Sound::Entered).is_empty());
}
