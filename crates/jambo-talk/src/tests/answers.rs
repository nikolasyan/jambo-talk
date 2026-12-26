//! Cada pedido das regras e das telas recebe a resposta dele, com o mesmo número.

use jambo_app::{
    problems::ProblemId, settings::VideoPreset, CallState, CaptureError, DeviceError, DeviceEvent,
    Effect, Event, LogMoment, MicTune, NodeCmd, NodeReply, Silence, Sound, SoundOf, Ticket, Whose,
};
use jambo_core::sounds::Which;
use jambo_ui::{Answer, Ask};
use tempfile::tempdir;

use super::*;
use crate::mail::Note;

/// Um programa que não escuta as próprias respostas: quem lê é o teste.
struct Bench {
    desk: Desk,
    notes: Vec<Note>,
}

impl Bench {
    fn open(dir: &Path) -> Self {
        let mut desk = Desk::open(dir, dial(&Lab::default()), None);
        start(&mut desk, "Ana");
        // As respostas do começo não contam.
        during("assentar", Duration::from_millis(300), [&mut desk], |_| {
            true
        });
        let notes = Vec::new();
        Self { desk, notes }
    }

    fn ask(&mut self, effect: Effect) {
        self.desk.program().exec(effect);
    }

    /// Espera uma resposta que sirva. As outras ficam guardadas.
    fn wait(&mut self, what: &str, fits: impl Fn(&Note) -> bool) -> Note {
        let limit = Instant::now() + PATIENCE;
        loop {
            if let Some(at) = self.notes.iter().position(&fits) {
                return self.notes.remove(at);
            }
            assert!(Instant::now() < limit, "sem resposta: {what}");
            let inbox = self.desk.program().inbox();
            inbox.open();
            while let Some(note) = inbox.next() {
                self.notes.push(note);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn event(&mut self, what: &str, fits: impl Fn(&Event) -> bool) -> Event {
        match self.wait(what, |note| matches!(note, Note::Event(e) if fits(e))) {
            Note::Event(event) => event,
            _ => unreachable!(),
        }
    }

    fn answer(&mut self, what: &str, ask: Ask, fits: impl Fn(&Answer) -> bool) {
        self.desk.program().answer(ask);
        self.wait(what, |note| matches!(note, Note::Answer(a) if fits(a)));
    }
}

const TUNE: MicTune = MicTune {
    volume: 1.0,
    noise: None,
    gate: None,
    echo: jambo_app::settings::Echo::Nunca,
};

fn preset() -> VideoPreset {
    jambo_app::settings::Quality::Leve.cam()
}

#[test]
fn som_e_rede_respondem_com_o_mesmo_numero() {
    let dir = tempdir().unwrap();
    let mut bench = Bench::open(dir.path());

    bench.ask(Effect::Node {
        ticket: 900,
        cmd: NodeCmd::CreateChannel("Jogos".into()),
    });
    bench.event("criar canal", |e| {
        matches!(
            e,
            Event::NodeDone {
                ticket: 900,
                result: Ok(NodeReply::Channel(_))
            }
        )
    });
    bench.ask(Effect::Node {
        ticket: 901,
        cmd: NodeCmd::Join("nao-existe".into()),
    });
    bench.event("canal que não existe", |e| {
        matches!(
            e,
            Event::NodeDone {
                ticket: 901,
                result: Err(_)
            }
        )
    });

    bench.ask(Effect::OpenMic {
        ask: 70,
        device: None,
    });
    bench.event("abrir o microfone", |e| {
        matches!(e, Event::Mic(DeviceEvent::Opened { ask: 70, .. }))
    });
    bench.ask(Effect::OpenSpeaker {
        ask: 71,
        device: None,
    });
    bench.event("abrir a saída", |e| {
        matches!(e, Event::Speaker(DeviceEvent::Opened { ask: 71, .. }))
    });
    bench.event("altura das vozes", |e| matches!(e, Event::Levels(_)));
    let busy = jambo_media::device::DeviceError::Busy;
    bench.desk.room.devices.plug(Direction::Input, "outro");
    bench.desk.room.devices.refuse("outro", Some(busy));
    bench.ask(Effect::OpenMic {
        ask: 72,
        device: Some("outro".into()),
    });
    bench.event("microfone ocupado", |e| {
        matches!(
            e,
            Event::Mic(DeviceEvent::Refused {
                ask: 72,
                error: DeviceError::Busy,
                ..
            })
        )
    });

    // Um aviso não corta um toque, e o do mesmo grupo corta: os três respondem.
    for (ticket, sound) in [(80, Sound::On), (81, Sound::Entered), (82, Sound::Left)] {
        bench.ask(Effect::Play {
            ticket,
            sound,
            speaker: None,
            volume: 1.0,
        });
    }
    for ticket in [81, 80, 82] {
        bench.event(
            "som curto",
            |e| matches!(e, Event::SoundDone { ticket: t, result: Ok(()) } if *t == ticket),
        );
    }
    // Fechar a saída no meio não engole a resposta.
    bench.ask(Effect::Play {
        ticket: 83,
        sound: Sound::Test,
        speaker: None,
        volume: 1.0,
    });
    bench.ask(Effect::CloseSpeaker { ask: 73 });
    bench.event("som com a saída fechando", |e| {
        matches!(
            e,
            Event::SoundDone {
                ticket: 83,
                result: Ok(())
            }
        )
    });
    bench.ask(Effect::CloseMic { ask: 74 });

    bench.ask(Effect::OpenMicTest {
        ticket: 90,
        device: Some("outro".into()),
        tune: TUNE,
    });
    bench.event("teste recusado", |e| {
        matches!(
            e,
            Event::MicTestOpened {
                ticket: 90,
                result: Err(DeviceError::Busy)
            }
        )
    });
    bench.ask(Effect::OpenMicTest {
        ticket: 91,
        device: None,
        tune: TUNE,
    });
    bench.event("teste aberto", |e| {
        matches!(
            e,
            Event::MicTestOpened {
                ticket: 91,
                result: Ok(_)
            }
        )
    });
    bench.event("nível do teste", |e| matches!(e, Event::MicTestLevel(_)));
    bench.desk.room.devices.unplug("mic");
    bench.event("teste perdido", |e| {
        matches!(e, Event::MicTestLost { ticket: 91, .. })
    });
    bench.ask(Effect::CloseMicTest(91));

    // Os que não respondem só não podem quebrar, nem com gente que não existe.
    for effect in [
        Effect::TuneMic(TUNE),
        Effect::Transmit(true),
        Effect::ResumeMic,
        Effect::Silence(true),
        Effect::Silence(false),
        Effect::TuneMicTest {
            ticket: 1,
            tune: TUNE,
        },
        Effect::Reconnect("ninguem".into()),
        Effect::Gain {
            id: "ninguem".into(),
            of: SoundOf::Voice,
            gain: 0.5,
        },
        Effect::Clean {
            id: "ninguem".into(),
            on: true,
        },
        Effect::Send {
            to: "ninguem".into(),
            sends: jambo_app::Sends::default(),
        },
        Effect::Tell {
            to: "ninguem".into(),
            state: jambo_app::PeerState::default(),
        },
    ] {
        bench.ask(effect);
    }
}

#[test]
fn capturas_respondem_com_o_mesmo_numero() {
    let dir = tempdir().unwrap();
    let mut bench = Bench::open(dir.path());
    let open_cam = |ticket| Effect::OpenCam {
        ticket,
        device: None,
        preset: preset(),
    };
    let opened = |ticket: Ticket| move |e: &Event| matches!(e, Event::CaptureOpened { ticket: t, .. } if *t == ticket);

    bench.ask(open_cam(10));
    bench.ask(Effect::Encode {
        ticket: 10,
        kind: Video::Cam,
        good: None,
        light: None,
    });
    bench.event("abrir a câmera", opened(10));
    bench.ask(Effect::CloseCapture(10));
    // A mesma, antes de a anterior soltar.
    bench.ask(open_cam(11));
    bench.event("abrir de novo", opened(11));
    assert_eq!(bench.desk.sights.most.load(SeqCst), 1);
    bench.ask(Effect::CloseCapture(11));
    bench.desk.sights.broken.store(true, SeqCst);
    bench.ask(open_cam(12));
    bench.event("câmera ocupada", |e| {
        matches!(
            e,
            Event::CaptureFailed {
                ticket: 12,
                error: CaptureError::CameraBusy
            }
        )
    });
    bench.desk.sights.broken.store(false, SeqCst);

    let screens = |bench: &mut Bench| {
        bench.ask(Effect::ListScreens);
        let event = bench.event("lista de telas", |e| matches!(e, Event::Screens(Ok(_))));
        match event {
            Event::Screens(Ok(list)) => list[0].id,
            _ => unreachable!(),
        }
    };
    let open_screen = |ticket, source, sound| Effect::OpenScreen {
        ticket,
        source,
        sound,
        preset: preset(),
    };
    let old = screens(&mut bench);
    bench.wait(
        "miniatura",
        |note| matches!(note, Note::Answer(Answer::Thumb(id, _)) if *id == old),
    );
    let new = screens(&mut bench);
    assert_ne!(old, new);
    bench.ask(open_screen(20, old, false));
    bench.event("número velho", |e| {
        matches!(e, Event::CaptureFailed { ticket: 20, .. })
    });
    let silence = |ticket: Ticket, wanted: Option<Silence>| move |e: &Event| matches!(e, Event::CaptureOpened { ticket: t, silence } if *t == ticket && *silence == wanted);
    bench.ask(open_screen(21, new, false));
    bench.event("tela sem som", silence(21, Some(Silence::NotAsked)));
    bench.ask(Effect::CloseCapture(21));
    let new = screens(&mut bench);
    bench.ask(open_screen(22, new, true));
    bench.event("tela com som", silence(22, None));
    bench.ask(Effect::CloseCapture(22));
    let refused = Some("não separa".to_owned());
    bench.desk.room.devices.refuse_screen(refused);
    let new = screens(&mut bench);
    bench.ask(open_screen(23, new, true));
    bench.event("som recusado", silence(23, Some(Silence::NotSplit)));
}

#[test]
fn o_resto_do_programa_responde_dando_certo_e_dando_errado() {
    let dir = tempdir().unwrap();
    let mut bench = Bench::open(dir.path());
    let page = WindowsPage::Clock;

    // Com o Windows quebrado, cada um conta a falha.
    bench.desk.pc.broken.store(true, SeqCst);
    let problem = |id: ProblemId| move |e: &Event| matches!(e, Event::Problem(p) if *p == id);
    bench.ask(Effect::HoldKey {
        ticket: 1,
        key: "F8".into(),
    });
    bench.event("tecla recusada", |e| {
        matches!(
            e,
            Event::KeyHeld {
                ticket: 1,
                result: Err(_)
            }
        )
    });
    bench.ask(Effect::OpenLogs);
    bench.event("pasta dos logs", problem(ProblemId::LogsFolder));
    bench.ask(Effect::OpenWindows(page));
    bench.event("ajustes do Windows", problem(ProblemId::WindowsSettings));
    bench.ask(Effect::Export("resumo".into()));
    bench.event("diagnóstico", |e| matches!(e, Event::Exported(Err(_))));
    bench.answer("copiar", Ask::Copy("oi".into()), |a| {
        matches!(a, Answer::Copied(false))
    });
    bench.answer("escolher foto", Ask::PickPhoto, |a| {
        matches!(a, Answer::PhotoFailed(PhotoTrouble::TooBig))
    });
    bench.answer("escolher banner", Ask::PickBanner, |a| {
        matches!(a, Answer::PhotoFailed(PhotoTrouble::TooBig))
    });

    bench.answer(
        "escolher som",
        Ask::PickSound(Whose::Group, Which::Enter),
        |a| {
            matches!(
                a,
                Answer::PickedSound(Whose::Group, Which::Enter, Err(SoundTrouble::Silent))
            )
        },
    );

    bench.desk.pc.broken.store(false, SeqCst);
    bench.ask(Effect::HoldKey {
        ticket: 2,
        key: "F8".into(),
    });
    bench.event("tecla", |e| {
        matches!(
            e,
            Event::KeyHeld {
                ticket: 2,
                result: Ok(())
            }
        )
    });
    bench.ask(Effect::CheckKey);
    bench.event("como está a tecla", |e| {
        matches!(e, Event::Key { down: true })
    });
    bench.ask(Effect::ReleaseKey(3));
    bench.event("soltar a tecla", |e| {
        matches!(
            e,
            Event::KeyReleased {
                ticket: 3,
                result: Ok(())
            }
        )
    });
    bench.answer("copiar", Ask::Copy("oi".into()), |a| {
        matches!(a, Answer::Copied(true))
    });
    bench.answer("desistir da foto", Ask::PickPhoto, |a| {
        matches!(a, Answer::Picked(Ok(None)))
    });
    bench.answer("desistir do banner", Ask::PickBanner, |a| {
        matches!(a, Answer::PickedBanner(Ok(None)))
    });
    bench.answer(
        "desistir do som",
        Ask::PickSound(Whose::Mine, Which::Leave),
        |a| matches!(a, Answer::PickedSound(Whose::Mine, Which::Leave, Ok(None))),
    );
    bench.answer(
        "foto que se mexe estragada",
        Ask::OpenMotion(Blob::from(vec![1])),
        |a| matches!(a, Answer::Moving(_, None)),
    );
    bench.answer(
        "banner estragado",
        Ask::OpenBanner("ruim".into()),
        |a| matches!(a, Answer::Opened(url, None) if url == "ruim"),
    );
    bench.answer("sortear", Ask::Random, |a| {
        matches!(a, Answer::Random(Some(_)))
    });
    bench.answer(
        "foto estragada",
        Ask::OpenPhoto("nada".into()),
        |a| matches!(a, Answer::Opened(url, None) if url == "nada"),
    );
    bench.answer("uso do PC", Ask::Usage(true), |a| {
        matches!(a, Answer::Usage(_))
    });
    bench.desk.program().answer(Ask::Usage(false));

    bench.ask(Effect::Export("resumo das regras".into()));
    bench.event(
        "diagnóstico pronto",
        |e| matches!(e, Event::Exported(Ok(name)) if name == "diagnostico.zip"),
    );
    {
        let exported = bench.desk.pc.exported.lock().unwrap();
        let (summary, secrets) = exported.last().unwrap();
        for part in [
            "Jambo Talk 9.9.9",
            "Windows ",
            "Placa de vídeo: ",
            "resumo das regras",
        ] {
            assert!(summary.contains(part), "{summary}");
        }
        assert_eq!(secrets, &[CODE]);
        assert!(!summary.contains(CODE));
    }

    let saved = Box::new(bench.desk.app().saved().clone());
    bench.ask(Effect::SaveSettings(saved));
    bench.event("gravar", |e| matches!(e, Event::SettingsSaved(Ok(()))));
    bench.ask(Effect::ListDevices);
    bench.event(
        "aparelhos",
        |e| matches!(e, Event::Devices(d) if d.is_whole()),
    );
    // Plugou um: a lista vai sem ninguém pedir. De novo, sem mudança, não vai nada.
    bench.desk.room.devices.plug(Direction::Input, "novo");
    bench.desk.program().take_note(Note::Devices { cams: true });
    bench.event(
        "aparelho novo",
        |e| matches!(e, Event::Devices(d) if d.mics.as_ref().is_some_and(|mics| mics.len() == 2)),
    );
    // Sem internet nos testes, a atualização sempre falha, e sempre responde.
    bench.ask(Effect::CheckUpdate);
    bench.event("procurar versão", |e| {
        matches!(e, Event::UpdateFound(Err(_)))
    });
    bench.ask(Effect::DownloadUpdate);
    bench.event("baixar versão", |e| {
        matches!(e, Event::UpdateDownloaded(Err(_)))
    });
    bench.ask(Effect::InstallUpdate);
    bench.event("instalar", |e| matches!(e, Event::InstallFailed(_)));

    let state = CallState {
        mic: true,
        cam: false,
        screen: false,
        voice: jambo_app::settings::VoiceMode::Aberto,
    };
    bench.ask(Effect::LogCall(LogMoment::Joined, state));
    bench.ask(Effect::Quit);
    bench.wait("fechar", |note| matches!(note, Note::Closed));
    let logs = std::fs::read_dir(jambo_pc::logs::dir(dir.path())).unwrap();
    let mut names = logs.map(|f| f.unwrap().file_name().into_string().unwrap());
    assert!(names.any(|name| name.starts_with("desempenho.")));
}

#[test]
fn um_disco_que_nao_grava_avisa() {
    let dir = tempdir().unwrap();
    let mut bench = Bench::open(dir.path());
    // A pasta some no meio do uso, e um arquivo toma o lugar dela.
    let gone = dir.path().join("outra");
    std::fs::write(&gone, "não sou uma pasta").unwrap();
    let (store, _) = Store::open(&gone, &gone);
    bench.desk.program().use_store(store);
    let saved = Box::new(bench.desk.app().saved().clone());
    bench.ask(Effect::SaveSettings(saved));
    bench.event("falha ao gravar", |e| {
        matches!(e, Event::SettingsSaved(Err(_)))
    });
}
