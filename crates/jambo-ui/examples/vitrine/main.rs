//! Mostra as telas com um `App` de mentira.
//!
//! ```text
//! vitrine                              a lista das telas
//! vitrine canais                       abre numa janela
//! vitrine canais --retrato foto.png    grava a imagem, sem abrir janela
//! vitrine --todas pasta                grava todas
//! ```
//!
//! No retrato, `--rolar 600` desce a lista do meio e `--jambo bia` arremessa um no quadro
//! dessa pessoa. Com `--tamanho 960x560`, `--escala 1.5` e, na janela, `--parado 8`: ela fica fora da vista
//! por esses segundos e fecha, pra medir a memória e o processador. Com `--refazer 100`, a tela é
//! refeita até esse tanto de vezes por segundo, com a altura das vozes mudando: numa chamada são 10.

mod scenes;
// Os testes usam mais dela.
#[allow(dead_code)]
mod stage;
mod world;

use std::{
    error::Error,
    path::{Path, PathBuf},
    time::Duration,
};

use iced::{window, Point, Size, Subscription, Task};
use jambo_app::{Event, Hit, Video};
use jambo_ui::{theme, Local, Message};

use self::{stage::Stage, world::World};

struct Args {
    scene: Option<String>,
    portrait: Option<PathBuf>,
    all: Option<PathBuf>,
    size: Size,
    scale: f32,
    scroll: f32,
    jambo: Option<String>,
    idle: Option<u64>,
    again: Option<u64>,
}

fn args() -> Result<Args, Box<dyn Error>> {
    let mut args = Args {
        scene: None,
        portrait: None,
        all: None,
        size: theme::WINDOW,
        scale: 1.0,
        scroll: 0.0,
        jambo: None,
        idle: None,
        again: None,
    };
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        let mut value = || words.next().ok_or(format!("falta o valor de {word}"));
        match word.as_str() {
            "--retrato" => args.portrait = Some(value()?.into()),
            "--todas" => args.all = Some(value()?.into()),
            "--escala" => args.scale = value()?.parse()?,
            "--rolar" => args.scroll = value()?.parse()?,
            "--jambo" => args.jambo = Some(value()?),
            "--parado" => args.idle = Some(value()?.parse()?),
            "--refazer" => args.again = Some(value()?.parse()?),
            "--tamanho" => {
                let text = value()?;
                let (w, h) = text.split_once('x').ok_or("use --tamanho 960x560")?;
                args.size = Size::new(w.parse()?, h.parse()?);
            }
            name => args.scene = Some(name.into()),
        }
    }
    Ok(args)
}

fn find(name: &str) -> Result<fn() -> World, String> {
    let scene = scenes::ALL.iter().find(|(n, _)| *n == name);
    let scene = scene.ok_or(format!("não existe a tela {name}"))?;
    Ok(scene.1)
}

fn save(world: &mut World, args: &Args, path: &Path) -> Result<(), Box<dyn Error>> {
    let mut stage = Stage::new(args.size).ok_or("sem placa de vídeo que sirva")?;
    if args.scroll > 0.0 {
        stage.scroll(world, args.scroll);
    }
    if let Some(at) = args.jambo.clone() {
        // Pra saber onde está o quadro, ele já tem que ter sido desenhado.
        stage.picture(world, args.scale);
        let (kind, x, y) = (Video::Cam, 0.5, 0.45);
        let hit = Hit { at, kind, x, y };
        let from = "leo".into();
        world.on(Event::Jambo { from, hit });
    }
    let (size, rgba) = stage.picture(world, args.scale);
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut png = png::Encoder::new(file, size.width, size.height);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    png.write_header()?.write_image_data(&rgba)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args = args()?;
    if let Some(folder) = &args.all {
        std::fs::create_dir_all(folder)?;
        for (name, scene) in scenes::ALL {
            save(&mut scene(), &args, &folder.join(format!("{name}.png")))?;
        }
        return Ok(());
    }
    let Some(name) = &args.scene else {
        scenes::ALL.iter().for_each(|(name, _)| println!("{name}"));
        return Ok(());
    };
    let scene = find(name)?;
    if let Some(path) = &args.portrait {
        return save(&mut scene(), &args, path);
    }
    open(scene, &args)?;
    Ok(())
}

fn open(scene: fn() -> World, args: &Args) -> iced::Result {
    let (idle, again) = (args.idle, args.again);
    let position = match idle {
        Some(_) => window::Position::Specific(Point::new(-8000.0, -8000.0)),
        None => window::Position::Centered,
    };
    let window = window::Settings {
        size: args.size,
        min_size: Some(theme::WINDOW_MIN),
        position,
        // Pra medir, nasce escondida: quem mede mostra ela sem tirar o foco de ninguém.
        visible: idle.is_none(),
        ..window::Settings::default()
    };
    let boot = move || {
        let mut world = scene();
        let task = world.ui.boot();
        (world, task)
    };
    let mut app = iced::application(boot, update, view)
        .title("Jambo Talk (vitrine)")
        .theme(|_: &World| theme::theme())
        .default_font(theme::BODY)
        .window(window)
        .antialiasing(false)
        .subscription(move |world| {
            let end = idle.map(|secs| {
                iced::time::every(Duration::from_secs(secs)).map(|_| std::process::exit(0))
            });
            // `Alarm` não muda nada: quem mexe na tela é o `update`.
            let again = again.map(|per_sec| {
                iced::time::every(Duration::from_micros(1_000_000 / per_sec.max(1)))
                    .map(|_| Local::Alarm.into())
            });
            let extra = Subscription::batch(end.into_iter().chain(again));
            Subscription::batch([world.ui.subscription(), extra])
        });
    for font in theme::fonts() {
        app = app.font(font);
    }
    app.run()
}

fn view(world: &World) -> iced::Element<'_, Message> {
    world.ui.view(&world.app)
}

fn update(world: &mut World, message: Message) -> Task<Message> {
    if message == Message::Local(Local::Alarm) {
        world.voices();
    }
    world.send(message);
    Task::batch(world.tasks.drain(..))
}
