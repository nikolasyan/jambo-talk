//! O que o que chega e o que sai de imagem têm em comum: a ponte pro desenho das telas e o
//! aviso da placa de vídeo que se perdeu.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex, PoisonError},
};

use jambo_app::{problems::ProblemId, Event};
use jambo_ui::{Nv12, Plane, VideoSlot};
use jambo_video::{Format, Frame, Pixels};

use crate::mail::Mail;

/// Os mesmos bytes que saíram do `jambo-video`, do jeito que as telas leem.
struct Shown(Arc<Pixels>);

impl Nv12 for Shown {
    fn size(&self) -> (u32, u32) {
        let size = self.0.size();
        (size.width, size.height)
    }

    fn luma(&self) -> Plane<'_> {
        Plane {
            data: self.0.planes().0,
            stride: self.0.size().width as usize,
        }
    }

    fn chroma(&self) -> Plane<'_> {
        Plane {
            data: self.0.planes().1,
            stride: self.0.size().width.div_ceil(2) as usize * 2,
        }
    }
}

/// Mostra o quadro. `false` se ele não serve.
pub fn show(slot: &VideoSlot, frame: &Frame) -> bool {
    match frame.to_memory() {
        Ok(pixels) if pixels.format() == Format::Nv12 => slot.show(Arc::new(Shown(pixels))),
        Ok(_) => false,
        Err(err) => {
            tracing::warn!("não consegui ler um quadro da placa: {err}");
            false
        }
    }
}

/// A placa se perde pra todos os vídeos de uma vez: um aviso só, até o último voltar.
#[derive(Clone)]
pub struct Card {
    mail: Mail,
    lost: Arc<Mutex<HashSet<u64>>>,
}

impl Card {
    pub fn new(mail: Mail) -> Self {
        Self {
            mail,
            lost: Arc::default(),
        }
    }

    /// Um número pra cada vídeo que usa a placa.
    pub fn number() -> u64 {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        NEXT.fetch_add(1, Ordering::Relaxed)
    }

    pub fn lost(&self, who: u64) {
        let mut lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
        if lost.is_empty() {
            self.mail.event(Event::Problem(ProblemId::VideoCard));
        }
        lost.insert(who);
    }

    /// Voltou, ou não usa mais.
    pub fn fine(&self, who: u64) {
        let mut lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
        if lost.remove(&who) && lost.is_empty() {
            self.mail.event(Event::Solved(ProblemId::VideoCard));
        }
    }
}
