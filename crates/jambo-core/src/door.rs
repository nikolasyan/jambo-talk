//! A porta de entrada: joga fora, sem alarde, o resto de ligações que já acabaram.
//!
//! De 20 em 20 e poucos segundos o iroh pergunta aos servidores de reserva qual é o nosso endereço
//! visto de fora. Assim que alguns respondem, ele larga as outras perguntas no meio. A resposta
//! de um servidor lento ainda chega, repetida em 1, 2, 4 e 8 s, e o endpoint não lembra mais
//! dela: acha que é alguém ligando, não consegue abrir, e a biblioteca avisava "authentication
//! failed". Foram 154 avisos em 54 minutos na primeira chamada, sem ninguém tentando entrar.
//!
//! Quem liga de verdade sempre passa: a chave dessa primeira mensagem vem nela mesma.

use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};

use iroh::{
    defaults::DEFAULT_RELAY_QUIC_PORT,
    endpoint::{Incoming, IncomingAddr},
    protocol::{IncomingFilter, IncomingFilterOutcome},
};

/// De onde veio o que não abre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum From {
    /// Da porta em que os servidores de reserva contam o nosso endereço.
    RelayServer,
    /// Direto, de outro endereço.
    Direct,
    /// De alguém, através do servidor de reserva.
    Relayed,
}

/// Quantos restos chegaram, por origem.
#[derive(Debug, Clone, Default)]
pub(crate) struct Leftovers(Arc<[AtomicU64; 3]>);

impl Leftovers {
    #[cfg(test)]
    pub(crate) fn count(&self, from: From) -> u64 {
        self.0[from as usize].load(Ordering::Relaxed)
    }

    /// O filtro que o iroh consulta antes de atender.
    pub(crate) fn filter(&self) -> IncomingFilter {
        let leftovers = self.clone();
        Arc::new(move |incoming| {
            if incoming.decrypt().is_some() {
                return IncomingFilterOutcome::Accept;
            }
            leftovers.add(origin(incoming));
            IncomingFilterOutcome::Ignore
        })
    }

    /// Conta e registra só o 1º, o 2º, o 4º, o 8º... pra não encher o registro. Sem endereço.
    fn add(&self, from: From) {
        let total = self.0[from as usize].fetch_add(1, Ordering::Relaxed) + 1;
        if total.is_power_of_two() {
            tracing::debug!(origem = ?from, total, "chegou resto de uma ligação que já acabou");
        }
    }
}

pub(crate) fn origin(incoming: &Incoming) -> From {
    match incoming.remote_addr() {
        IncomingAddr::Ip(at) if at.port() == DEFAULT_RELAY_QUIC_PORT => From::RelayServer,
        IncomingAddr::Relay { .. } => From::Relayed,
        _ => From::Direct,
    }
}
