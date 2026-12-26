//! O que fazer com cada evento do gossip e quem está conectado direto aqui.
//!
//! O gossip entrega os eventos por uma fila curta. Se este PC engasga, a fila
//! descarta os mais velhos e avisa do atraso: a conexão continua de pé, só
//! faltaram eventos. Entre os perdidos pode estar a saída de um vizinho, então
//! depois de um atraso a lista de vizinhos é relida inteira.

use std::{collections::HashSet, fmt::Display, mem::discriminant};

use iroh::PublicKey;
use iroh_gossip::{Event, Message};
use tokio::sync::broadcast::error::RecvError;

/// O que fazer com o que veio do gossip.
#[derive(Debug, PartialEq)]
pub(crate) enum Step {
    /// Tratar uma mensagem do grupo.
    Message(Message),
    /// Um vizinho conectou.
    Up(PublicKey),
    /// Um vizinho desconectou.
    Down(PublicKey),
    /// Alguns eventos se perderam: seguir ouvindo e reler os vizinhos.
    Resync,
    /// Nada a fazer.
    Ignore,
    /// O tópico caiu, com o motivo.
    Stop(String),
}

/// Decide o que fazer com o resultado de `GossipReceiver::next`. Só o canal
/// fechado é queda; atraso não é.
///
/// O erro é genérico porque o `distributed-topic-tracker` não exporta o
/// `ChannelError` dele. Como esse tipo nasce de um [`RecvError`], dá pra
/// reconhecer o atraso comparando com um criado aqui.
pub(crate) fn next_step<E>(event: Result<Event, E>) -> Step
where
    E: From<RecvError> + Display,
{
    match event {
        Ok(Event::Received(message)) => Step::Message(message),
        Ok(Event::NeighborUp(peer)) => Step::Up(peer),
        Ok(Event::NeighborDown(peer)) => Step::Down(peer),
        Ok(Event::Lagged) => Step::Resync,
        Ok(_) => Step::Ignore,
        Err(err) if discriminant(&err) == discriminant(&E::from(RecvError::Lagged(0))) => {
            Step::Resync
        }
        Err(err) => Step::Stop(format!("o gossip parou: {err}")),
    }
}

/// Quem está conectado direto a este PC. Guarda os ids em vez de somar e
/// subtrair: aviso repetido ou perdido não desanda a conta.
#[derive(Debug, Default)]
pub(crate) struct Neighbors(HashSet<PublicKey>);

impl Neighbors {
    pub(crate) fn up(&mut self, peer: PublicKey) {
        self.0.insert(peer);
    }

    pub(crate) fn down(&mut self, peer: &PublicKey) {
        self.0.remove(peer);
    }

    /// Troca a lista pela atual do gossip. Devolve se apareceu alguém cuja
    /// chegada se perdeu.
    pub(crate) fn resync(&mut self, current: HashSet<PublicKey>) -> bool {
        let someone_new = !current.is_subset(&self.0);
        self.0 = current;
        someone_new
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &PublicKey> {
        self.0.iter()
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;

    use distributed_topic_tracker::GossipReceiver;
    use iroh::SecretKey;

    use super::*;

    fn peer(n: u8) -> PublicKey {
        SecretKey::from_bytes(&[n; 32]).public()
    }

    /// Passa um erro por `next_step` no tipo que a biblioteca usa de verdade,
    /// tirado da assinatura do `next` dela.
    fn step_for<'a, F, Fut, E>(_next: F, err: RecvError) -> Step
    where
        F: FnOnce(&'a mut GossipReceiver) -> Fut,
        Fut: Future<Output = Result<Event, E>>,
        E: From<RecvError> + Display,
    {
        next_step(Err(E::from(err)))
    }

    #[test]
    fn atraso_nao_e_queda() {
        for n in [1, 64, 5000] {
            assert_eq!(
                step_for(GossipReceiver::next, RecvError::Lagged(n)),
                Step::Resync
            );
        }
        assert_eq!(next_step::<RecvError>(Ok(Event::Lagged)), Step::Resync);
    }

    #[test]
    fn canal_fechado_e_queda() {
        assert!(matches!(
            step_for(GossipReceiver::next, RecvError::Closed),
            Step::Stop(reason) if reason.contains("o gossip parou")
        ));
    }

    #[test]
    fn vizinho_que_chega_e_sai() {
        assert_eq!(
            next_step::<RecvError>(Ok(Event::NeighborUp(peer(1)))),
            Step::Up(peer(1))
        );
        assert_eq!(
            next_step::<RecvError>(Ok(Event::NeighborDown(peer(1)))),
            Step::Down(peer(1))
        );
    }

    #[test]
    fn saida_perdida_no_atraso_nao_prende_a_conta() {
        let mut neighbors = Neighbors::default();
        neighbors.up(peer(1));
        neighbors.up(peer(2));
        // As duas saídas se perderam; a lista do gossip já está vazia.
        assert!(!neighbors.resync(HashSet::new()));
        assert_eq!(neighbors.len(), 0);
    }

    #[test]
    fn chegada_perdida_no_atraso_e_percebida() {
        let mut neighbors = Neighbors::default();
        neighbors.up(peer(1));
        // Saiu um e entrou outro: a conta é a mesma, mas tem gente nova.
        assert!(neighbors.resync(HashSet::from([peer(2)])));
        assert_eq!(neighbors.len(), 1);
        assert!(!neighbors.resync(HashSet::from([peer(2)])));
    }

    #[test]
    fn aviso_repetido_nao_conta_duas_vezes() {
        let mut neighbors = Neighbors::default();
        // Caiu e voltou, mas a saída se perdeu.
        neighbors.up(peer(1));
        neighbors.up(peer(1));
        assert_eq!(neighbors.len(), 1);
        neighbors.down(&peer(1));
        neighbors.down(&peer(1));
        assert_eq!(neighbors.len(), 0);
    }
}
