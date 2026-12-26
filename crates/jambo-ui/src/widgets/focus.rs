//! O foco do teclado. Clicar põe o foco sem marcar nada; chegar com o Tab mostra o contorno
//! e rola a lista até a pessoa ver onde está.

use iced::{
    advanced::widget::{
        operation::{scrollable::AbsoluteOffset, Focusable, Operation, Outcome, Scrollable},
        Id,
    },
    Point, Rectangle, Vector,
};

/// Se este controle tem o foco, e se ele veio do teclado.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Focus {
    pub on: bool,
    pub ring: bool,
}

impl Focus {
    pub fn by_mouse() -> Self {
        Self {
            on: true,
            ring: false,
        }
    }
}

impl Focusable for Focus {
    fn is_focused(&self) -> bool {
        self.on
    }

    fn focus(&mut self) {
        (self.on, self.ring) = (true, true);
    }

    fn unfocus(&mut self) {
        (self.on, self.ring) = (false, false);
    }
}

/// O que está dentro de um menu aberto. Enquanto houver um, o Tab só anda nele.
pub(crate) const MENU: &str = "menu";

/// Quem pode receber o foco, na ordem da tela, e onde cada um está.
#[derive(Debug, Default)]
struct Found {
    /// Se cada um está dentro de um menu, e se tem o foco.
    all: Vec<(bool, bool)>,
    entering: bool,
    inside: bool,
}

/// Passa o foco pro próximo (ou pro anterior), dando a volta no fim.
pub fn step(back: bool) -> impl Operation<()> {
    Step {
        back,
        found: Found::default(),
    }
}

struct Step {
    back: bool,
    found: Found,
}

/// Quem recebe o foco. Sem ninguém marcado, começa pela ponta.
fn target(all: &[(bool, bool)], back: bool) -> Option<usize> {
    let menu = all.iter().any(|(menu, _)| *menu);
    let open: Vec<usize> = (0..all.len()).filter(|i| !menu || all[*i].0).collect();
    let now = open.iter().position(|i| all[*i].1);
    let next = match (now, back) {
        (Some(at), false) => (at + 1) % open.len(),
        (Some(at), true) => (at + open.len() - 1) % open.len(),
        (None, false) => 0,
        (None, true) => open.len().checked_sub(1)?,
    };
    open.get(next).copied()
}

impl Operation<()> for Step {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        let before = self.found.inside;
        self.found.inside |= std::mem::take(&mut self.found.entering);
        operate(self);
        self.found.inside = before;
    }

    fn container(&mut self, id: Option<&Id>, _: Rectangle) {
        self.found.entering = id == Some(&Id::new(MENU));
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        self.found.all.push((self.found.inside, state.is_focused()));
    }

    fn finish(&self) -> Outcome<()> {
        match target(&self.found.all, self.back) {
            Some(target) => Outcome::Chain(Box::new(Give {
                target,
                at: 0,
                place: None,
            })),
            None => Outcome::None,
        }
    }
}

/// Dá o foco a um e tira de todos os outros.
struct Give {
    target: usize,
    at: usize,
    place: Option<Rectangle>,
}

impl Operation<()> for Give {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        operate(self);
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if self.at == self.target {
            state.focus();
            self.place = Some(bounds);
        } else {
            state.unfocus();
        }
        self.at += 1;
    }

    fn finish(&self) -> Outcome<()> {
        match self.place {
            Some(place) => Outcome::Chain(Box::new(Reveal { place })),
            None => Outcome::None,
        }
    }
}

/// Rola as listas até este pedaço aparecer.
struct Reveal {
    place: Rectangle,
}

/// Quanto rolar pra `place` aparecer com uma folga, num dos sentidos: onde cada um começa e
/// quanto mede. `None` se já aparece.
fn scroll_for(place: (f32, f32), view: (f32, f32), scrolled: f32) -> Option<f32> {
    const ROOM: f32 = 12.0;
    let start = place.0 - ROOM - view.0;
    let end = place.0 + place.1 + ROOM - view.0 - view.1;
    if start < scrolled {
        Some(start.max(0.0))
    } else if end > scrolled {
        Some(end)
    } else {
        None
    }
}

impl Operation<()> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<()>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        let place = self.place;
        if !content.contains(place.center()) {
            return;
        }
        let across = ((place.x, place.width), (bounds.x, bounds.width));
        let down = ((place.y, place.height), (bounds.y, bounds.height));
        let x = (content.width > bounds.width)
            .then(|| scroll_for(across.0, across.1, translation.x))
            .flatten();
        let y = (content.height > bounds.height)
            .then(|| scroll_for(down.0, down.1, translation.y))
            .flatten();
        if x.is_some() || y.is_some() {
            state.scroll_to(AbsoluteOffset { x, y });
        }
    }
}

/// Acha na janela um ponto que quem tem o foco disse na medida dele: dentro de uma lista
/// rolada, os dois são diferentes.
pub fn locate(at: Point) -> impl Operation<Point> {
    Locate {
        at,
        shift: Vector::ZERO,
        inside: None,
        found: None,
    }
}

struct Locate {
    at: Point,
    /// Quanto rolaram as listas em volta do que está sendo visto.
    shift: Vector,
    /// O mesmo, com a lista em que se vai entrar.
    inside: Option<Vector>,
    found: Option<Point>,
}

impl Operation<Point> for Locate {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<Point>)) {
        let before = self.shift;
        self.shift = self.inside.take().unwrap_or(before);
        operate(self);
        self.shift = before;
    }

    fn scrollable(
        &mut self,
        _: Option<&Id>,
        _: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        self.inside = Some(self.shift + translation);
    }

    fn focusable(&mut self, _: Option<&Id>, _: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.found = Some(self.at - self.shift);
        }
    }

    fn finish(&self) -> Outcome<Point> {
        Outcome::Some(self.found.unwrap_or(self.at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_tab_da_a_volta_e_com_menu_aberto_so_anda_nele() {
        let plain = |focused: Option<usize>| -> Vec<(bool, bool)> {
            (0..3).map(|i| (false, Some(i) == focused)).collect()
        };
        assert_eq!(target(&plain(None), false), Some(0));
        assert_eq!(target(&plain(None), true), Some(2));
        assert_eq!(target(&plain(Some(2)), false), Some(0));
        assert_eq!(target(&plain(Some(0)), true), Some(2));
        assert_eq!(target(&[], false), None);
        assert_eq!(target(&[], true), None);
        // O foco estava no botão que abriu o menu: vai pro primeiro de dentro.
        let menu = [(false, true), (true, false), (true, false), (false, false)];
        assert_eq!(target(&menu, false), Some(1));
        let last = [(false, false), (true, false), (true, true)];
        assert_eq!(target(&last, false), Some(1));
    }

    #[test]
    fn rola_so_o_que_falta_pra_ver_quem_recebeu_o_foco() {
        let view = (100.0, 300.0);
        let at = |start: f32| (start, 40.0);
        assert_eq!(scroll_for(at(150.0), view, 0.0), None);
        assert_eq!(scroll_for(at(500.0), view, 0.0), Some(152.0));
        assert_eq!(scroll_for(at(500.0), view, 152.0), None);
        assert_eq!(scroll_for(at(100.0), view, 152.0), Some(0.0));
    }
}
