//! Estado compartilhado entre os comandos.

use std::{sync::Mutex, time::Duration};

use jambo_core::Node;

/// Fechar a janela só esconde o app, então "abra de novo" não bastaria.
const REOPEN: &str = "Clique com o botão direito no ícone do Jambo Talk perto do relógio, \
                      escolha Sair e abra o app de novo.";

/// O nó liga em segundo plano quando o app abre. Até lá, os comandos esperam.
#[derive(Default)]
pub struct AppState {
    inner: Mutex<Slot>,
}

#[derive(Default)]
enum Slot {
    #[default]
    Starting,
    Ready(Node),
    Failed(String),
}

impl AppState {
    pub fn set_node(&self, node: Node) {
        *self.inner.lock().unwrap() = Slot::Ready(node);
    }

    /// O nó não ligou. `reason` é o motivo, sem ponto final.
    pub fn fail(&self, reason: String) {
        *self.inner.lock().unwrap() = Slot::Failed(format!("{reason}. {REOPEN}"));
    }

    pub fn node(&self) -> Option<Node> {
        match &*self.inner.lock().unwrap() {
            Slot::Ready(node) => Some(node.clone()),
            _ => None,
        }
    }

    /// Espera o nó ficar pronto, por até 15 segundos.
    pub async fn ready(&self) -> Result<Node, String> {
        for _ in 0..150 {
            match &*self.inner.lock().unwrap() {
                Slot::Ready(node) => return Ok(node.clone()),
                Slot::Failed(message) => return Err(message.clone()),
                Slot::Starting => {}
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        Err(format!(
            "A rede ainda não ligou. Confira a internet. {REOPEN}"
        ))
    }
}
