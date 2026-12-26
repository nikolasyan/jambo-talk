//! Quem está assistindo a tela de quem.
//!
//! Cada PC conta pros outros que telas vê, e aqui isso vira a lista de espectadores de cada
//! tela e o som de quando alguém começa ou para de ver a sua. Daqui sai também o som de quando
//! acaba a que você via. Assistir é receber a imagem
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

/// Uma tela que acaba espera isto pelo som: ela pode voltar, como quem troca de janela, ou ser a
/// pessoa saindo do canal, que já tem o som dela. Junta também as que acabam quase ao mesmo tempo.
const MAY_RETURN: Duration = Duration::from_secs(1);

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
    /// As telas que você via mesmo, com imagem, pelo id do dono.
    seen: BTreeSet<PeerId>,
    /// As que acabaram e ainda não tocaram, e quando tocar.
    over: BTreeSet<PeerId>,
    over_at: Option<Duration>,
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

    /// Confere as telas dos outros. Devolve o som, se acabou uma que você via. `viewing` são as
    /// que você vê agora, com ou sem imagem; `live`, todas as que estão no ar no canal.
    pub fn ended(
        &mut self,
        viewing: &[PeerId],
        has_picture: impl Fn(&str) -> bool,
        live: &BTreeSet<PeerId>,
        here: &BTreeSet<PeerId>,
        now: Duration,
    ) -> Option<Sound> {
        // Saiu do canal: só toca o aviso de saída. Voltou: não acabou.
        self.over
            .retain(|id| here.contains(id) && !live.contains(id));
        for id in std::mem::take(&mut self.seen) {
            if viewing.contains(&id) {
                self.seen.insert(id);
            } else if here.contains(&id) && !live.contains(&id) {
                self.over.insert(id);
            }
        }
        let arrived = viewing.iter().filter(|id| has_picture(id));
        self.seen.extend(arrived.cloned());
        if self.over.is_empty() {
            self.over_at = None;
            return None;
        }
        if now < *self.over_at.get_or_insert(now + MAY_RETURN) {
            return None;
        }
        self.over.clear();
        self.over_at = None;
        Some(Sound::ScreenEnded)
    }

    /// Tocou o aviso de saída: o som de uma tela que estava pra tocar cairia em cima dele.
    pub fn give_way(&mut self) {
        self.over.clear();
        self.over_at = None;
    }

    /// Você saiu do canal.
    pub fn leave(&mut self) {
        self.viewing.clear();
        self.seen.clear();
        self.give_way();
    }

    pub fn wakes(&self) -> impl Iterator<Item = Duration> {
        let all = [self.hidden_at, self.count_at, self.over_at];
        all.into_iter().flatten()
    }
}
