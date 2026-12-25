//! O app inteiro numa chamada, com a janela de verdade e tudo o mais de mentira: dois programas neste PC,
//! ligados só por 127.0.0.1, sem abrir microfone, caixa de som, câmera nem captura de tela. Serve pra
//! medir a memória e o processador de uma chamada longa.
//!
//! ```text
//! chamada_muda                 ligados, ninguém fala
//! chamada_muda --voz           o amigo fala sem parar
//! chamada_muda --tela-dele     o amigo compartilha uma tela 1080p gerada
//! chamada_muda --tela-minha    você compartilha
//! ```
//!
//! A janela nasce escondida e fora da vista. Quem mede mostra ela lá mesmo, como faz o
//! `testes/janela/conferir.ps1`: escondida, ela não desenha, e a medida não vale.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    imp::main();
}

#[cfg(windows)]
mod imp {
    use std::{
        f32::consts::TAU,
        path::Path,
        sync::Arc,
        time::{Duration, Instant},
    };

    use jambo_app::{
        net::WindowsPage, settings::Device, storage::Store, Action, KeyError, Screen, View,
    };
    use jambo_core::{channels::GENERAL_ID, lab::Lab, Blob};
    use jambo_desktop::{
        capture::{Eyes, Sight},
        outside::{Board, OnKey, Pc, Windows},
        program::{Program, Setup},
        sound::{self, Kit},
        window::{self, Bell, Settings},
    };
    use jambo_media::{
        clock::{Clock, SystemClock},
        device::Direction,
        fake::FakeDevices,
        pcm::{BLOCK, RATE},
    };
    use jambo_ui::{Photo, PhotoTrouble, SoundTrouble};
    use jambo_video::{
        now_us, pattern::bars, Converter, Engine, Format, Frame, Gpu, Graphics, Next, Size, Source,
        Target, VideoError,
    };

    const PATIENCE: Duration = Duration::from_secs(60);
    const FHD: Size = Size::new(1920, 1080);

    /// Uma tela gerada, já na placa, como a que o Windows entrega.
    struct Lens {
        shots: Vec<Frame>,
        due: Instant,
        fps: u32,
        step: usize,
    }

    impl Source for Lens {
        fn open(&mut self, gpu: &Gpu) -> Result<(), VideoError> {
            let mut up = Converter::new(Some(gpu));
            let up = |step| up.convert(&Frame::in_memory(bars(FHD, step), 0), FHD, Format::Bgra);
            // Três, como as da captura de verdade.
            self.shots = (0..3).map(up).collect::<Result<_, _>>()?;
            Ok(())
        }

        fn tune(&mut self, _: Size, fps: u32) {
            self.fps = fps.max(1);
        }

        fn next(&mut self, patience: Duration) -> Result<Next, VideoError> {
            let left = self.due.saturating_duration_since(Instant::now());
            std::thread::sleep(left.min(patience));
            if left > patience {
                return Ok(Next::Same);
            }
            self.due = Instant::now() + Duration::from_secs(1) / self.fps;
            self.step += 1;
            let mut frame = self.shots[self.step % self.shots.len()].clone();
            frame.time_us = now_us();
            Ok(Next::Frame(frame))
        }
    }

    struct Sights;

    impl Eyes for Sights {
        fn cameras(&self) -> Result<Vec<Device>, String> {
            Ok(Vec::new())
        }

        fn camera(&self, _: Option<String>) -> Box<dyn Source> {
            self.screen(Target::Monitor(1))
        }

        fn sights(&self) -> Result<Vec<Sight>, String> {
            Ok(vec![Sight {
                name: "Tela inteira".into(),
                target: Target::Monitor(1),
            }])
        }

        fn screen(&self, _: Target) -> Box<dyn Source> {
            Box::new(Lens {
                shots: Vec::new(),
                due: Instant::now(),
                fps: 30,
                step: 0,
            })
        }

        fn thumbnail(&self, _: &Graphics, _: Target) -> Option<Photo> {
            None
        }
    }

    /// Um Windows que não faz nada.
    struct NoPc;

    struct NoBoard;

    impl Board for NoBoard {
        fn hold(&self, _: &str) -> Result<(), KeyError> {
            Ok(())
        }

        fn release(&self) -> Result<(), String> {
            Ok(())
        }

        fn check(&self) {}
    }

    impl Pc for NoPc {
        fn copy(&self, _: &str) -> Result<(), String> {
            Ok(())
        }

        fn pick_photo(&self) -> Result<Option<(String, Photo, Option<Blob>)>, PhotoTrouble> {
            Ok(None)
        }

        fn pick_sound(&self) -> Result<Option<Blob>, SoundTrouble> {
            Ok(None)
        }

        fn pick_banner(&self) -> Result<Option<(String, Photo)>, PhotoTrouble> {
            Ok(None)
        }

        fn open_logs(&self, _: &Path) -> Result<(), String> {
            Ok(())
        }

        fn open_page(&self, _: WindowsPage) -> Result<(), String> {
            Ok(())
        }

        fn export(&self, _: &Path, _: &str, _: &[&str]) -> Result<String, String> {
            Err("de mentira".into())
        }

        fn board(&self, _: OnKey) -> Result<Box<dyn Board>, KeyError> {
            Ok(Box::new(NoBoard))
        }
    }

    /// Aparelhos que não existem. Com `talks`, alguém fala neles.
    fn room(talks: bool) -> FakeDevices {
        let devices = FakeDevices::default();
        devices.plug(Direction::Input, "mic");
        devices.plug(Direction::Output, "caixa");
        let theirs = devices.clone();
        std::thread::spawn(move || {
            let mut due = Instant::now();
            for turn in 0_usize..=usize::MAX {
                due += Duration::from_millis(10);
                std::thread::sleep(due.saturating_duration_since(Instant::now()));
                let at = SystemClock.now();
                // Um tom que sobe e desce, com pausas: parecido com fala pra quem mede a altura.
                let said: Vec<f32> = (0..BLOCK)
                    .map(|i| {
                        let secs = (turn * BLOCK + i) as f32 / RATE as f32;
                        let loud = (TAU * 0.7 * secs).sin().max(0.0);
                        match talks {
                            true => 0.2 * loud * (TAU * 220.0 * secs).sin(),
                            false => 0.0,
                        }
                    })
                    .collect();
                theirs.speak("mic", &said, at);
                theirs.listen("caixa", BLOCK, at);
            }
        });
        devices
    }

    fn open(dir: &Path, lab: &Lab, talks: bool) -> (Program, Bell) {
        let (mail, inbox, bell) = window::connect();
        let (store, loaded) = Store::open(dir, &dir.join("sem-webview"));
        let lab = lab.clone();
        let setup = Setup {
            version: "9.9.9",
            data_dir: dir.into(),
            store,
            loaded,
            dial: Arc::new(move |config| {
                let lab = lab.clone();
                Box::pin(async move { lab.start(config).await.map_err(|e| e.to_string()) })
            }),
            kit: Kit {
                devices: Arc::new(room(talks)),
                ..sound::windows()
            },
            eyes: Arc::new(Sights),
            graphics: Arc::new(Graphics::new()),
            engine: Engine::Auto,
            pc: Arc::new(NoPc),
            updater: Err("sem atualização aqui".into()),
            problems: Vec::new(),
            back: None,
        };
        let program = Program::start(setup, mail, inbox).expect("abrir o programa");
        (program, bell)
    }

    /// Anda o programa até isto valer.
    fn until(what: &str, program: &mut Program, done: impl Fn(&Program) -> bool) {
        let limit = Instant::now() + PATIENCE;
        while !done(program) {
            assert!(Instant::now() < limit, "não aconteceu: {what}");
            program.collect();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn join(program: &mut Program, name: &str) {
        until("ligar a rede", program, |p| !p.app.profile.id.is_empty());
        program.act(Action::Start {
            name: name.into(),
            avatar: None,
            motion: None,
            code: "codigo-de-mentira-da-medida".into(),
        });
        until("entrar no grupo", program, |p| {
            p.app.screen() == Screen::Diagnostics
        });
        program.act(Action::Show(View::Channels));
        program.act(Action::Join(GENERAL_ID.into()));
        until("achar o outro", program, |p| {
            p.app.call.links.values().any(|link| link.is_up())
        });
    }

    fn share(program: &mut Program) {
        program.act(Action::ToggleScreen);
        let sources = |p: &Program| {
            let picker = p.app.call.picker.as_ref()?;
            Some(picker.sources.as_ref()?.first()?.id)
        };
        until("a lista de telas", program, |p| sources(p).is_some());
        let source = sources(program).expect("acabou de aparecer");
        program.act(Action::ShareScreen {
            source,
            sound: false,
        });
    }

    pub fn main() {
        std::env::set_var("WGPU_BACKEND", "dx12");
        let asked = |what: &str| std::env::args().any(|arg| arg == what);
        let (voice, theirs, mine) = (asked("--voz"), asked("--tela-dele"), asked("--tela-minha"));
        let dirs = [(); 2].map(|()| tempfile::tempdir().expect("uma pasta temporária"));
        let lab = Lab::default();
        let (friend_dir, friend_lab) = (dirs[1].path().to_owned(), lab.clone());
        std::thread::spawn(move || {
            let (mut friend, _bell) = open(&friend_dir, &friend_lab, voice);
            join(&mut friend, "Bia");
            if theirs {
                // Só com a janela já aberta: criar o D3D11 enquanto ela cria o D3D12 derruba o
                // driver da Intel (30.0.101.2079).
                let opened = Instant::now() + Duration::from_secs(6);
                while Instant::now() < opened {
                    friend.collect();
                    std::thread::sleep(Duration::from_millis(5));
                }
                share(&mut friend);
            }
            loop {
                friend.collect();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let (mut me, bell) = open(dirs[0].path(), &lab, false);
        join(&mut me, "Ana");
        if mine {
            share(&mut me);
        }
        let settings = Settings {
            windows: Arc::new(Windows::default()),
            icon: None,
            tray: false,
            hidden: false,
            apart: true,
            door: None,
        };
        window::run(me, bell, settings).expect("abrir a janela");
    }
}
