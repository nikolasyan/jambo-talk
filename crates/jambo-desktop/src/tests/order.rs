//! O que tem que valer na hora, mesmo com o Windows, o disco ou a rede presos.

use tempfile::tempdir;

use super::*;
use crate::{
    comeback::{plan, History, Place},
    mail::Note,
};

/// Parar vale já. A folga é pra um PC cheio, e fica longe do tempo que os testes prendem.
const AT_ONCE: Duration = Duration::from_millis(1_500);
const STUCK_MS: u64 = 6_000;

fn share(desks: [&mut Desk; 2]) {
    let [ana, bia] = desks;
    ana.room.noisy.store(true, SeqCst);
    ana.act(Action::ToggleScreen);
    until("a lista de telas", [ana, bia], |[ana, _]| {
        let picker = ana.app().call.picker.as_ref();
        picker.is_some_and(|picker| picker.sources.is_some())
    });
    let picker = ana.app().call.picker.as_ref().unwrap();
    let source = picker.sources.as_ref().unwrap()[0].id;
    ana.act(Action::ShareScreen {
        source,
        sound: true,
    });
    let a = ana.id.clone();
    until("a tela com som", [ana, bia], |[_, bia]| {
        bia.has_picture(&a, Video::Screen) && bia.room.hears(NOISE)
    });
}

#[test]
fn parar_a_tela_vale_na_hora_com_a_lista_de_cameras_presa() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    share([&mut ana, &mut bia]);
    ana.sights.slow.store(STUCK_MS, SeqCst);
    ana.act(Action::ToggleCam);
    ana.act(Action::ToggleScreen);
    let at = Instant::now();
    until("a tela parar", [&mut ana, &mut bia], |[ana, bia]| {
        ana.room.devices.screen_source().is_none() && !bia.room.hears(NOISE)
    });
    assert!(at.elapsed() < AT_ONCE, "parou em {:?}", at.elapsed());
}

#[test]
fn sair_do_canal_solta_tudo_na_hora_e_o_que_esperava_nao_abre() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();
    ana.act(Action::ToggleCam);
    until("a câmera", [&mut ana, &mut bia], |[_, bia]| {
        bia.has_picture(&a, Video::Cam)
    });
    share([&mut ana, &mut bia]);
    ana.sights.slow.store(STUCK_MS, SeqCst);
    // Desliga e liga: a que vai abrir fica presa na lista.
    ana.act(Action::ToggleCam);
    ana.act(Action::ToggleCam);
    ana.act(Action::Leave);
    let at = Instant::now();
    until("soltar tudo", [&mut ana, &mut bia], |[ana, _]| {
        ana.sights.cameras.load(SeqCst) == 0 && ana.room.devices.screen_source().is_none()
    });
    assert!(at.elapsed() < AT_ONCE, "soltou em {:?}", at.elapsed());
    let opened = ana.sights.opened.load(SeqCst);
    let wait = Duration::from_millis(STUCK_MS + 1_000);
    during("nada abre depois", wait, [&mut ana, &mut bia], |[ana, _]| {
        ana.sights.opened.load(SeqCst) == opened
    });
}

#[test]
fn segunda_queda_antes_da_rede_guarda_o_lugar() {
    let dir = tempdir().unwrap();
    let place = Place {
        channel: Some(GENERAL_ID.into()),
        muted: true,
        deafened: true,
        hidden: false,
    };
    let back = plan(place.clone(), &History::default(), true, 1).unwrap();
    let never: Dial = Arc::new(|_| Box::pin(std::future::pending()));
    let mut ana = Desk::open(dir.path(), never, Some(back));
    during(
        "esperar a rede",
        Duration::from_millis(300),
        [&mut ana],
        |_| true,
    );
    let again = ana.program().rescue().prepare(true, 2).unwrap().unwrap();
    assert_eq!(again.place, place);
}

/// Na terceira queda ele volta fora do canal: quem estava no mudo continua no mudo.
#[test]
fn voltar_fora_do_canal_guarda_o_mudo() {
    let (dir, lab) = (tempdir().unwrap(), Lab::default());
    let mut ana = Desk::open(dir.path(), dial(&lab), None);
    start(&mut ana, "Ana");
    ana.program.take().unwrap().vanish();
    drop(ana);
    let place = Place {
        muted: true,
        ..Place::default()
    };
    let back = plan(place, &History::default(), true, 1).unwrap();
    let mut ana = Desk::open(dir.path(), dial(&lab), Some(back));
    until("ligar a rede", [&mut ana], |[ana]| !ana.id.is_empty());
    assert!(ana.app().call.mic.muted());
    assert_eq!(ana.app().call.channel, None);
}

#[test]
fn caindo_solta_microfone_camera_e_tela() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();
    ana.act(Action::ToggleCam);
    until("a câmera", [&mut ana, &mut bia], |[_, bia]| {
        bia.has_picture(&a, Video::Cam)
    });
    share([&mut ana, &mut bia]);
    assert!(!ana.room.devices.open().is_empty());
    // Daqui em diante a thread das telas da Ana não anda mais, como atrás da caixa de aviso.
    let rescue = ana.program().rescue();
    assert!(rescue.prepare(false, 1).is_some());
    let at = Instant::now();
    until("soltar tudo", [&mut bia], |_| {
        ana.room.devices.open().is_empty()
            && ana.sights.cameras.load(SeqCst) == 0
            && ana.room.devices.screen_source().is_none()
    });
    assert!(at.elapsed() < AT_ONCE, "soltou em {:?}", at.elapsed());
}

#[test]
fn muitos_avisos_de_aparelho_viram_uma_olhada_e_nao_seguram_a_saida() {
    let (dir, lab) = (tempdir().unwrap(), Lab::default());
    let mut ana = Desk::open(dir.path(), dial(&lab), None);
    start(&mut ana, "Ana");
    during("assentar", Duration::from_secs(1), [&mut ana], |_| true);
    let before = ana.sights.lists.load(SeqCst);
    for _ in 0..30 {
        ana.program().take_note(Note::Devices { cams: true });
    }
    ana.room.devices.plug(Direction::Input, "novo");
    until("o novo aparecer", [&mut ana], |[ana]| {
        let mut mics = ana.app().devices().mics.iter();
        mics.any(|mic| mic.id == "novo")
    });
    assert_eq!(ana.sights.lists.load(SeqCst), before + 1);

    ana.sights.slow.store(60_000, SeqCst);
    ana.program().take_note(Note::Devices { cams: true });
    during("prender", Duration::from_secs(1), [&mut ana], |_| true);
    ana.act(Action::Quit);
    let at = Instant::now();
    until("fechar", [&mut ana], |[ana]| {
        ana.orders.contains(&Order::Close)
    });
    // Sem isto seriam os 5 s do prazo.
    assert!(at.elapsed() < Duration::from_secs(4), "{:?}", at.elapsed());
}

#[test]
fn um_desligou_atrasado_nao_apaga_a_imagem_nova() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();
    ana.act(Action::ToggleCam);
    until("a câmera", [&mut ana, &mut bia], |[_, bia]| {
        bia.has_picture(&a, Video::Cam)
    });
    let incoming = bia.program().incoming().unwrap();
    incoming.sending(&a, jambo_app::Sending::default());
    until("a imagem sumir", [&mut bia], |[bia]| {
        !bia.app().call.has_picture(&a, Video::Cam)
    });
    let on = jambo_app::Sending {
        cam: true,
        ..Default::default()
    };
    incoming.sending(&a, on);
    until("a imagem voltar", [&mut ana, &mut bia], |[_, bia]| {
        bia.app().call.has_picture(&a, Video::Cam)
    });
}

#[test]
fn com_o_disco_preso_o_grupo_fica_sabendo_da_saida() {
    let (one, other, lab) = (tempdir().unwrap(), tempdir().unwrap(), Lab::default());
    let (mut ana, mut bia) = two([one.path(), other.path()], &lab);
    let a = ana.id.clone();
    let store = ana.program().store().unwrap();
    let held = store.lock().unwrap();
    ana.act(Action::ToggleMembers);
    ana.act(Action::Quit);
    until("a Bia saber", [&mut ana, &mut bia], |[_, bia]| {
        !bia.app().members.iter().any(|m| m.id == a && m.online)
    });
    drop(held);
}
