//! Quem está assistindo a tela de quem.
//!
//! Cada PC conta pros outros que telas vê, e aqui isso vira a lista de espectadores de cada
//! tela e o som de quando alguém começa ou para de ver a sua. Assistir é receber a imagem
//! com o Jambo à vista.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use crate::io::{PeerId, Sound};

/// Janela escondida por mais que isto deixa de contar como "assistindo". Uma olhada em
/// outra janela não faz a pessoa sair e voltar da plateia.
const VIEW_GRACE: Duration = Duration::from_secs(30);

/// Junta quem entra ou sai da plateia quase ao mesmo tempo num som só.
const TOGETHER: Duration = Duration::from_millis(500);

/// Quem já estava no canal quando a transmissão começa chega sem som: seriam vários de uma
/// vez, e ninguém "entrou".
const QUIET: Duration = Duration::from_secs(3);

#[derive(Debug, Default)]
pub(crate) struct Audience {
    /// De quem cada pessoa está vendo a tela, pelo id de quem assiste.
    pub viewing: BTreeMap<PeerId, Vec<PeerId>>,
    /// A janela sumiu, e a partir de quando isso conta.
    hidden_at: Option<Duration>,
    /// Desde quando você compartilha a tela.
    sharing: Option<Duration>,
    /// Quem estava vendo a sua tela no último som.
    counted: BTreeSet<PeerId>,
    count_at: Option<Duration>,
}

impl Audience {
    /// O Jambo está à vista, ou esteve há pouco.
    pub fn looking(&self, now: Duration) -> bool {
        self.hidden_at.is_none_or(|at| now < at)
    }

    pub fn window_shown(&mut self, shown: bool, now: Duration) {
        self.hidden_at = match (shown, self.hidden_at) {
            (true, _) => None,
            (false, None) => Some(now + VIEW_GRACE),
            (false, already) => already,
        };
    }

    /// Você começou ou parou de compartilhar a tela.
    pub fn share(&mut self, on: bool, now: Duration) {
        self.sharing = on.then_some(now);
        self.count_at = None;
        self.counted.clear();
    }

    /// Confere quem vê a sua tela agora. Devolve o som, se alguém entrou ou saiu.
    pub fn count(
        &mut self,
        viewers: BTreeSet<PeerId>,
        here: &BTreeSet<PeerId>,
        now: Duration,
    ) -> Option<Sound> {
        let since = self.sharing?;
        if viewers == self.counted {
            self.count_at = None;
            return None;
        }
        if now < *self.count_at.get_or_insert(now + TOGETHER) {
            return None;
        }
        self.count_at = None;
        let before = std::mem::replace(&mut self.counted, viewers);
        if now < since + QUIET {
            return None;
        }
        // Quem saiu do canal já tocou o aviso de saída.
        let left = before.difference(&self.counted).any(|id| here.contains(id));
        if self.counted.difference(&before).next().is_some() {
            Some(Sound::ViewerCame)
        } else {
            left.then_some(Sound::ViewerLeft)
        }
    }

    pub fn wakes(&self) -> impl Iterator<Item = Duration> {
        [self.hidden_at, self.count_at].into_iter().flatten()
    }
}
