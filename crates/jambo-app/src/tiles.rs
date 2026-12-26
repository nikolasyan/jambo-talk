//! Que tela está aberta e que quadros aparecem na chamada.
//!
//! Clicar num quadro abre o modo expandido: as colunas somem e o quadro escolhido fica
//! grande, com os outros numa faixa embaixo. Minimizada, a faixa some e fica só a foto de
//! cada um. Com duas telas ou mais, "Dividir telas" põe todas do mesmo tamanho.

use jambo_core::MemberView;

use crate::{
    app::App,
    call::Link,
    io::{LinkState, PeerId, Video, View},
    links::LinkTone,
};

/// Um quadro: a pessoa (com a câmera, se estiver ligada) ou a tela dela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileKey {
    pub id: PeerId,
    pub kind: Video,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    pub key: TileKey,
    pub is_me: bool,
    /// Tem vídeo, mas você ainda não clicou pra ver (opção em Ajustes).
    pub held: bool,
    /// Tem imagem pra mostrar agora.
    pub picture: bool,
    /// É o quadro que mostra se a pessoa fala ou está muda: o da câmera ou, com ele
    /// escondido, o da tela.
    pub voice: bool,
}

#[derive(Debug)]
pub struct Ui {
    pub view: View,
    /// O canal escolhido na barra, mesmo sem entrar nele.
    pub(crate) picked: Option<String>,
    /// Esconde as colunas pra ver vídeo e tela maiores.
    pub(crate) expanded: bool,
    /// Quem está em destaque no modo expandido.
    pub(crate) focus: Option<TileKey>,
    /// No modo expandido, todas as telas do mesmo tamanho em vez de uma em destaque.
    pub(crate) divided: bool,
    /// Cesta de jambos à mostra. Começa escondida toda vez que o app abre.
    pub basket_open: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            view: View::Channels,
            picked: None,
            expanded: false,
            focus: None,
            divided: false,
            basket_open: false,
        }
    }
}

impl Ui {
    fn expand(&mut self, focus: Option<TileKey>) {
        (self.expanded, self.divided, self.focus) = (true, false, focus);
    }

    fn divide(&mut self) {
        (self.expanded, self.divided, self.focus) = (true, true, None);
    }

    pub(crate) fn collapse(&mut self) {
        (self.expanded, self.divided, self.focus) = (false, false, None);
    }
}

impl App {
    /// O canal no centro da tela: o escolhido, o em que você está ou o primeiro.
    pub fn selected(&self) -> &str {
        let picked = self.ui.picked.as_ref().filter(|c| self.has_channel(c));
        let current = picked.or(self.call.channel.as_ref());
        let first = || self.group.channels.first().map(|c| &c.id);
        current.or_else(first).map_or("geral", String::as_str)
    }

    /// As colunas estão escondidas.
    pub fn expanded(&self) -> bool {
        self.ui.expanded && self.call.channel.as_deref() == Some(self.selected())
    }

    fn call_people(&self) -> Vec<&MemberView> {
        let channel = self.call.channel.as_deref();
        channel.map(|c| self.in_channel(c)).unwrap_or_default()
    }

    /// Dá pra esconder quem não compartilha nada: há alguém assim, e alguém que não.
    pub fn can_hide_idle(&self) -> bool {
        let people = self.call_people();
        let idle = people.iter().filter(|m| !m.cam && !m.screen).count();
        idle > 0 && idle < people.len()
    }

    fn hiding_idle(&self) -> bool {
        self.cx.saved.only_sharing && self.can_hide_idle()
    }

    /// Todos os quadros. As telas vêm primeiro: costumam ser o que todo mundo quer ver.
    pub fn tiles(&self) -> Vec<Tile> {
        let people = self.call_people();
        let hiding = self.hiding_idle();
        let tile = |m: &MemberView, kind: Video, on: bool, voice: bool| {
            let held = on && !m.is_me && !self.watching(&m.id, kind);
            Tile {
                key: TileKey {
                    id: m.id.clone(),
                    kind,
                },
                is_me: m.is_me,
                held,
                picture: on && !held && (m.is_me || self.call.has_picture(&m.id, kind)),
                voice,
            }
        };
        let screens = people.iter().filter(|m| m.screen);
        let screens = screens.map(|m| tile(m, Video::Screen, true, hiding && !m.cam));
        // Quem só compartilha a tela já tem o quadro dela.
        let cams = people.iter().filter(|m| m.cam || !hiding);
        let cams = cams.map(|m| tile(m, Video::Cam, m.cam, true));
        screens.chain(cams).collect()
    }

    /// O que ocupa o espaço grande no modo expandido: um quadro ou todas as telas.
    pub fn stage(&self) -> Vec<Tile> {
        if !self.ui.expanded {
            return Vec::new();
        }
        let mut tiles = self.tiles();
        if self.divided() {
            tiles.retain(|t| t.key.kind == Video::Screen);
        } else {
            let focus = self.ui.focus.as_ref();
            let at = tiles.iter().position(|t| Some(&t.key) == focus);
            tiles = tiles.into_iter().skip(at.unwrap_or(0)).take(1).collect();
        }
        tiles
    }

    /// Os outros, na faixa de baixo.
    pub fn strip(&self) -> Vec<Tile> {
        let stage = self.stage();
        let mut tiles = self.tiles();
        tiles.retain(|t| !stage.contains(t));
        tiles
    }

    /// Fotos por cima da imagem: todo mundo com a faixa minimizada, ou só quem ficou sem
    /// quadro.
    pub fn photos(&self) -> Vec<&MemberView> {
        let mut people = self.call_people();
        if self.cx.saved.strip_open && !self.strip().is_empty() {
            let hiding = self.hiding_idle();
            people.retain(|m| hiding && !m.cam && !m.screen);
        }
        people
    }

    fn screens_shared(&self) -> usize {
        self.call_people().iter().filter(|m| m.screen).count()
    }

    /// Há telas pra dividir o espaço.
    pub fn can_divide(&self) -> bool {
        self.screens_shared() > 1
    }

    pub fn divided(&self) -> bool {
        self.ui.expanded && self.ui.divided && self.can_divide()
    }

    pub(crate) fn toggle_divided(&mut self) {
        if self.divided() {
            let first = self.tiles().into_iter().next();
            self.ui.expand(first.map(|t| t.key));
        } else if self.can_divide() {
            self.ui.divide();
        }
    }

    pub(crate) fn toggle_expanded(&mut self) {
        if self.ui.expanded {
            self.ui.collapse();
        } else if self.can_divide() {
            self.ui.divide();
        } else {
            let first = self.tiles().into_iter().next();
            self.ui.expand(first.map(|t| t.key));
        }
    }

    pub(crate) fn open_tile(&mut self, key: TileKey) {
        let Some(tile) = self.tiles().into_iter().find(|t| t.key == key) else {
            return; // Sumiu enquanto a pessoa clicava.
        };
        let focused = self.ui.expanded && self.ui.focus.as_ref() == Some(&key);
        if tile.held {
            let divided = self.divided();
            self.watch(key.id.clone(), key.kind, true);
            // Fora do modo expandido, o primeiro clique só liga o vídeo ali mesmo. Com as
            // telas divididas também: ela começa ali, no lugar dela.
            if !self.ui.expanded || divided || focused {
                return;
            }
        }
        if focused {
            self.ui.collapse();
            return;
        }
        // Só expandir não toca nada: o som é de começar a ver, no `watch`.
        self.ui.expand(Some(key));
    }

    /// Pela foto, abre a tela da pessoa; sem tela, o quadro dela.
    pub(crate) fn open_person(&mut self, id: &str) {
        if let Some(tile) = self.strip().into_iter().find(|t| t.key.id == id) {
            self.open_tile(tile.key);
        }
    }

    /// A cesta está à mostra. Ela mora na coluna da direita e, no modo expandido, que não tem
    /// colunas, no canto de baixo da chamada.
    pub fn basket_shown(&self) -> bool {
        let room = self.expanded() || self.cx.saved.members_open;
        self.prefs().jambos && self.call.channel.is_some() && self.ui.basket_open && room
    }

    /// O jambo do logo, ou o dos controles no modo expandido, mostra e esconde a cesta.
    pub(crate) fn toggle_basket(&mut self) {
        let showing = self.basket_shown();
        self.ui.basket_open = !showing;
        if !showing && !self.expanded() && !self.cx.saved.members_open {
            self.cx.saved.members_open = true;
            self.cx.unsaved = true;
        }
    }

    /// Cor do botão de Conexões: boa com todos, conectando ou insistindo.
    pub fn links_tone(&self) -> LinkTone {
        let mut links = self.call.links.values().filter(|l| l.listed);
        let bad = |l: &Link| {
            let stuck = matches!(
                l.state,
                LinkState::Failed(_) | LinkState::NeedsUpdate | LinkState::MineIsOld
            );
            l.attempts > 0 || stuck
        };
        if links.clone().any(bad) {
            LinkTone::Bad
        } else if links.all(Link::is_up) {
            LinkTone::Good
        } else {
            LinkTone::Warn
        }
    }
}

/// O tamanho de cada tela dividida: a arrumação em que um vídeo 16:9 fica maior.
pub fn cell_size(count: usize, width: f32, height: f32, gap: f32) -> (f32, f32) {
    let mut best = (width, height, 0.0);
    for cols in 1..=count {
        let rows = count.div_ceil(cols);
        let w = ((width - gap * (cols - 1) as f32) / cols as f32).floor();
        let h = ((height - gap * (rows - 1) as f32) / rows as f32).floor();
        let video = w.min(h * 16.0 / 9.0);
        if video > best.2 {
            best = (w, h, video);
        }
    }
    (best.0, best.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telas_divididas_ficam_do_maior_tamanho_que_cabe() {
        assert_eq!(cell_size(1, 1600.0, 900.0, 12.0), (1600.0, 900.0));
        // Numa janela larga, lado a lado; numa alta, uma em cima da outra.
        assert_eq!(cell_size(2, 2000.0, 500.0, 12.0), (994.0, 500.0));
        assert_eq!(cell_size(2, 800.0, 1012.0, 12.0), (800.0, 500.0));
        assert_eq!(cell_size(4, 1612.0, 912.0, 12.0), (800.0, 450.0));
    }
}
