//! Captura da tela e da câmera, e a compressão da imagem.

mod error;
mod gate;
pub mod h264;
mod pace;
pub mod pattern;
mod pixels;
mod size;

#[cfg(windows)]
mod alone;
#[cfg(windows)]
mod broadcast;
#[cfg(windows)]
mod camera;
#[cfg(windows)]
mod clock;
#[cfg(windows)]
mod convert;
#[cfg(windows)]
mod decode;
#[cfg(windows)]
mod desktop;
#[cfg(windows)]
mod encode;
#[cfg(windows)]
mod frame;
#[cfg(windows)]
mod gpu;
#[cfg(windows)]
mod mft;
#[cfg(windows)]
mod sample;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
mod source;
#[cfg(windows)]
mod targets;
#[cfg(windows)]
mod watch;

pub use error::{Reject, Result, VideoError};
pub use gate::Packet;
pub use pixels::{likeness, Format, Pixels};
pub use size::{Place, Size};

#[cfg(windows)]
pub use {
    broadcast::{Broadcast, Lane, LaneSettings, Preview, Sent},
    camera::{cameras, CameraInfo, CameraSource},
    clock::now_us,
    convert::Converter,
    decode::Decoder,
    encode::{Encoded, Encoder, EncoderSettings, Engine},
    frame::{Delivery, Frame, Image, Texture},
    gpu::{Gpu, Graphics},
    screen::{can_capture, can_hide_border, thumbnail, ScreenSource},
    source::{Next, Pause, Source},
    targets::{monitors, program_name, windows, MonitorInfo, Target, WindowId, WindowInfo},
    watch::{Seen, Watch},
};
