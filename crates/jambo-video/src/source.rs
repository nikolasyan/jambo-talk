//! De onde a imagem vem. A tela, a câmera e as fontes de mentira dos testes seguem o mesmo
//! contrato, então o resto não sabe a diferença.

use std::time::Duration;

use crate::{error::Result, frame::Frame, gpu::Gpu, size::Size};

/// Por que a fonte está parada, sem ter acabado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pause {
    /// A janela está minimizada: o Windows não desenha ela.
    Minimized,
    /// Um jogo tomou a tela só pra ele, e o Windows não entrega a imagem. Trocar o jogo pra
    /// "janela sem borda" resolve.
    ExclusiveGame,
    /// O Windows não está deixando copiar a tela: um pedido de administrador ou a tela bloqueada.
    Blocked,
}

/// O que a fonte tem agora.
#[derive(Debug)]
pub enum Next {
    /// Um quadro novo, em BGRA ou NV12.
    Frame(Frame),
    /// Nada mudou. Vale o último quadro.
    Same,
    /// Parada por um motivo que passa.
    Paused(Pause),
}

/// Uma fonte de imagem. Toda chamada vem da mesma thread, a de quem comprime.
pub trait Source: Send {
    /// Abre nesta placa, ou reabre, se a anterior se perdeu.
    fn open(&mut self, gpu: &Gpu) -> Result<()>;

    /// O maior tamanho e quantos quadros por segundo interessam agora. Não fecha a fonte.
    fn tune(&mut self, max: Size, fps: u32);

    /// Espera um quadro por até `patience`. Um erro quer dizer que a fonte acabou, menos o
    /// `GpuLost`, que se resolve com outro `open`.
    fn next(&mut self, patience: Duration) -> Result<Next>;
}
