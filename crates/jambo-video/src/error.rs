//! O que pode dar errado com a imagem, com tipo, pra quem chama montar o aviso (ADR 0016).

/// Um problema da captura, da compressão ou da descompressão.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VideoError {
    /// O driver da placa de vídeo reiniciou ou a placa sumiu. Tudo que era dela não vale mais.
    #[error("a placa de vídeo reiniciou")]
    GpuLost,
    /// O quadro é de um dispositivo que não é o desta peça.
    #[error("o quadro é de outra placa de vídeo")]
    OtherGpu,
    /// Este Windows não sabe fazer isso.
    #[error("este Windows não tem {0}")]
    Unsupported(&'static str),
    /// A janela compartilhada foi fechada.
    #[error("a janela foi fechada")]
    WindowClosed,
    /// O monitor compartilhado foi desligado ou desconectado.
    #[error("o monitor foi desconectado")]
    MonitorGone,
    /// A janela está minimizada, e o Windows não desenha janela minimizada.
    #[error("a janela está minimizada")]
    Minimized,
    /// A câmera foi desconectada, ou a escolhida não existe mais.
    #[error("a câmera sumiu")]
    CameraGone,
    /// Outro programa está com a câmera.
    #[error("a câmera está em uso por outro programa")]
    CameraBusy,
    /// A privacidade do Windows não deixa o app usar a câmera.
    #[error("o Windows bloqueou a câmera")]
    CameraBlocked,
    /// A câmera não oferece nenhuma imagem que dê pra usar.
    #[error("a câmera não tem um formato que sirva")]
    CameraFormat,
    /// Nada neste PC sabe comprimir ou descomprimir o vídeo desse jeito.
    #[error("este PC não consegue {0}")]
    NoCodec(&'static str),
    /// O que chegou passa do limite ou não é vídeo de verdade.
    #[error("vídeo recusado: {0}")]
    Rejected(Reject),
    /// O Windows ou o driver parou de responder.
    #[error("sem resposta ao {0}")]
    Stuck(&'static str),
    /// Qualquer outra falha do Windows, com o código dela pro diagnóstico.
    #[error("falha ao {doing}: {text} (0x{code:08X})")]
    Windows {
        doing: &'static str,
        code: u32,
        text: String,
    },
}

/// Por que um quadro que chegou da rede nem foi pro descompressor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Reject {
    #[error("quadro grande demais")]
    TooManyBytes,
    #[error("imagem grande demais")]
    TooManyPixels,
    #[error("quadros demais por segundo")]
    TooFast,
    #[error("não é H.264 como o nosso")]
    Malformed,
}

pub type Result<T> = std::result::Result<T, VideoError>;

/// Diz o que se tentava fazer quando o Windows recusou.
#[cfg(windows)]
pub(crate) trait Doing<T> {
    fn doing(self, what: &'static str) -> Result<T>;
}

#[cfg(windows)]
impl<T> Doing<T> for windows::core::Result<T> {
    fn doing(self, what: &'static str) -> Result<T> {
        self.map_err(|e| from_windows(what, &e))
    }
}

#[cfg(windows)]
pub(crate) fn from_windows(doing: &'static str, e: &windows::core::Error) -> VideoError {
    use windows::Win32::{
        Graphics::Dxgi::{
            DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET,
            DXGI_ERROR_DRIVER_INTERNAL_ERROR,
        },
        Media::MediaFoundation::MF_E_DXGI_NEW_VIDEO_DEVICE,
    };
    let code = e.code();
    if [
        DXGI_ERROR_DEVICE_HUNG,
        DXGI_ERROR_DEVICE_REMOVED,
        DXGI_ERROR_DEVICE_RESET,
        DXGI_ERROR_DRIVER_INTERNAL_ERROR,
        MF_E_DXGI_NEW_VIDEO_DEVICE,
    ]
    .contains(&code)
    {
        return VideoError::GpuLost;
    }
    VideoError::Windows {
        doing,
        code: code.0 as u32,
        text: e.message().trim().to_owned(),
    }
}
