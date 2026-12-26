//! O vídeo desenhado de verdade: a cor, as medidas estranhas e a imagem que não cabe.

#[allow(dead_code)]
#[path = "../examples/vitrine/scenes.rs"]
mod scenes;
#[allow(dead_code)]
#[path = "../examples/vitrine/stage.rs"]
mod stage;
#[allow(dead_code)]
#[path = "../examples/vitrine/world.rs"]
mod world;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use iced::futures::{FutureExt, StreamExt};
use jambo_app::{problems::ProblemId, tiles::TileKey, Action, Video};
use jambo_ui::{theme, Nv12, Plane};

use self::{
    scenes::{crowd, still},
    stage::Stage,
    world::World,
};

/// Uma imagem de uma cor só, com sobra no fim de cada linha.
struct Flat {
    size: (u32, u32),
    strides: (usize, usize),
    luma: Vec<u8>,
    chroma: Vec<u8>,
}

impl Flat {
    fn new((w, h): (u32, u32), extra: usize, (y, u, v): (u8, u8, u8)) -> Self {
        let (half, rows) = (w.div_ceil(2) as usize, h.div_ceil(2) as usize);
        let strides = (w as usize + extra, half * 2 + extra);
        // A sobra é lixo: se aparecer, a cor muda.
        let line = |good: Vec<u8>, stride: usize| {
            let mut line = good;
            line.resize(stride, 255);
            line
        };
        Self {
            size: (w, h),
            strides,
            luma: line(vec![y; w as usize], strides.0).repeat(h as usize),
            chroma: line([u, v].repeat(half), strides.1).repeat(rows),
        }
    }
}

impl Nv12 for Flat {
    fn size(&self) -> (u32, u32) {
        self.size
    }

    fn luma(&self) -> Plane<'_> {
        Plane {
            data: &self.luma,
            stride: self.strides.0,
        }
    }

    fn chroma(&self) -> Plane<'_> {
        Plane {
            data: &self.chroma,
            stride: self.strides.1,
        }
    }
}

/// A conta do BT.709 de faixa limitada, com os números da norma.
fn bt709((y, u, v): (u8, u8, u8)) -> [f32; 3] {
    let y = (f32::from(y) - 16.0) / 219.0;
    let [u, v] = [u, v].map(|c| (f32::from(c) - 128.0) / 224.0);
    let rgb = [
        y + 1.5748 * v,
        y - 0.187_324 * u - 0.468_124 * v,
        y + 1.8556 * u,
    ];
    rgb.map(|c| c.clamp(0.0, 1.0) * 255.0)
}

/// A pessoa `p00` com a tela dela em destaque.
fn watching() -> World {
    let mut world = crowd(1, still());
    world.people(|all| all[1].screen = true);
    world.run(500);
    world.video("p00", Video::Screen, (64, 36));
    let (id, kind) = ("p00".into(), Video::Screen);
    world.act(Action::OpenTile(TileKey { id, kind }));
    world
}

#[test]
fn a_cor_do_video_e_a_do_bt709_em_qualquer_medida_e_passo() {
    let mut stage = Stage::new(theme::WINDOW).expect("uma placa de vídeo");
    let colors = [
        (16, 128, 128),
        (235, 128, 128),
        (81, 90, 240),
        (145, 54, 34),
        (41, 240, 110),
        (126, 60, 180),
        (100, 200, 90),
    ];
    let mut world = watching();
    let slot = world.ui.slot("p00", Video::Screen);
    for size in [(1920, 1080), (641, 481), (3, 5), (1, 1), (64, 2000)] {
        for (extra, color) in [0, 7, 30].into_iter().flat_map(|e| colors.map(|c| (e, c))) {
            assert!(slot.show(Arc::new(Flat::new(size, extra, color))));
            stage.frame(&mut world);
            let (window, rgba) = stage.snap(&world, 1.0);
            // O meio do quadro em destaque.
            let at = ((280 * window.width + 600) * 4) as usize;
            let (got, want) = (&rgba[at..at + 3], bt709(color));
            let close = got
                .iter()
                .zip(want)
                .all(|(g, w)| (f32::from(*g) - w).abs() < 2.0);
            assert!(
                close,
                "{size:?} sobra {extra} {color:?}: {got:?}, devia ser {want:?}"
            );
        }
    }
}

#[test]
fn imagem_maior_do_que_a_placa_aceita_avisa_a_pessoa() {
    let mut stage = Stage::new(theme::WINDOW).expect("uma placa de vídeo");
    let mut world = watching();
    // O que a janela roda por fora: é por onde o desenho fala com a tela.
    let mut boot = iced_runtime::task::into_stream(world.ui.boot()).expect("a tarefa da tela");
    let slot = world.ui.slot("p00", Video::Screen);
    slot.show(Arc::new(Flat::new((40_000, 2), 0, (180, 128, 128))));
    stage.frame(&mut world);
    stage.snap(&world, 1.0);
    // Uma olhada só não basta: a tarefa junta várias, e nem sempre a que tem algo vem primeiro.
    let end = Instant::now() + Duration::from_secs(3);
    while world.app.alerts().list().is_empty() && Instant::now() < end {
        match boot.next().now_or_never() {
            Some(Some(iced_runtime::Action::Output(message))) => world.send(message),
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert_eq!(world.app.alerts().list(), [ProblemId::PictureUnreadable]);
}
