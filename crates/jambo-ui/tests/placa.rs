//! A placa de vídeo que se perde com o programa aberto. Fica num arquivo só dela porque o
//! aviso é do programa inteiro, e cada arquivo daqui é um programa.

use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        Arc,
    },
};

use iced::{
    advanced::{
        layout, mouse, renderer,
        widget::{Tree, Widget},
        Layout,
    },
    wgpu,
    widget::{shader, stack},
    Element, Length, Rectangle, Size, Theme,
};
use iced_wgpu::primitive::Renderer as _;

#[allow(dead_code)]
#[path = "../examples/vitrine/scenes.rs"]
mod scenes;
#[allow(dead_code)]
#[path = "../examples/vitrine/stage.rs"]
mod stage;
#[allow(dead_code)]
#[path = "../examples/vitrine/world.rs"]
mod world;

use self::stage::Stage;

static BREAK: AtomicBool = AtomicBool::new(false);

/// Derruba a placa por dentro, na hora em que tudo está sendo preparado.
struct Breaker;

#[derive(Debug)]
struct Break;

struct Nothing;

impl shader::Pipeline for Nothing {
    fn new(_: &wgpu::Device, _: &wgpu::Queue, _: wgpu::TextureFormat) -> Self {
        Self
    }
}

impl shader::Primitive for Break {
    type Pipeline = Nothing;

    fn prepare(
        &self,
        _: &mut Nothing,
        device: &wgpu::Device,
        _: &wgpu::Queue,
        _: &Rectangle,
        _: &shader::Viewport,
    ) {
        if BREAK.swap(false, Relaxed) {
            device.destroy();
            // Numa perda de verdade o `wgpu` avisa ao mandar o desenho; nesta, só aqui.
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
        }
    }
}

impl<Message> Widget<Message, Theme, iced::Renderer> for Breaker {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, Length::Fill)
    }

    fn layout(
        &mut self,
        _: &mut Tree,
        _: &iced::Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        layout::Node::new(limits.max())
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut iced::Renderer,
        _: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        renderer.draw_primitive(layout.bounds(), Break);
    }
}

fn with_breaker(view: Element<'_, jambo_ui::Message>) -> Element<'_, jambo_ui::Message> {
    stack![view, Element::new(Breaker)].into()
}

#[test]
fn a_placa_perdida_e_contada_na_hora_uma_vez_e_fechar_nao_conta() {
    let (_, scene) = scenes::ALL.iter().find(|(n, _)| *n == "chamada").unwrap();
    let told = Arc::new(AtomicU32::new(0));
    let tell = || {
        let told = Arc::clone(&told);
        move || {
            told.fetch_add(1, Relaxed);
        }
    };
    jambo_ui::on_lost(tell());

    // Fechar o programa solta a placa, e isso não é perder.
    let mut stage = Stage::new(jambo_ui::theme::WINDOW).expect("uma placa de vídeo");
    stage.snap(&scene(), 1.0);
    drop(stage);
    assert!(!jambo_ui::is_lost());

    let mut stage = Stage::new(jambo_ui::theme::WINDOW).expect("uma placa de vídeo");
    stage.wrap = with_breaker;
    stage.snap(&scene(), 1.0);
    assert_eq!(told.load(Relaxed), 0);
    BREAK.store(true, Relaxed);
    // Sem placa não há imagem pra devolver, e o `wgpu` entra em pânico depois de avisar.
    let _ = catch_unwind(AssertUnwindSafe(|| stage.snap(&scene(), 1.0)));
    assert!(jambo_ui::is_lost());
    assert_eq!(told.load(Relaxed), 1);

    // Quem chega depois fica sabendo na hora.
    jambo_ui::on_lost(tell());
    assert_eq!(told.load(Relaxed), 2);
    std::mem::forget(stage);
}
