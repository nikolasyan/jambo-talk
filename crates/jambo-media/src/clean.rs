//! Eco, ganho automático e ruído. O eco e o ganho são os do Chrome (WebRTC), refeitos em
//! Rust pela `sonora`; o ruído é o RNNoise, o mesmo da v0.1.3, pela `nnnoiseless`.

use nnnoiseless::DenoiseState;
use sonora::{
    config::{
        AdaptiveDigital, EchoCanceller as Aec, GainController2, MaxProcessingRate, Pipeline,
        TransparentModeType,
    },
    AudioProcessing, Config, StreamConfig,
};

use crate::{
    mic::{EchoCanceller, Step, Steps},
    pcm::{Block, BLOCK, RATE},
};

/// Tudo ligado, como o app usa.
pub fn steps() -> Steps {
    Steps {
        echo: Box::new(Echo::new()),
        auto_gain: Box::new(AutoGain::new()),
        noise: Box::new(Noise::new()),
    }
}

fn processing(config: Config) -> AudioProcessing {
    let config = Config {
        pipeline: Pipeline {
            maximum_internal_processing_rate: MaxProcessingRate::Rate48kHz,
            ..Default::default()
        },
        ..config
    };
    let mono = StreamConfig::new(RATE, 1);
    AudioProcessing::builder()
        .config(config)
        .capture_config(mono)
        .render_config(mono)
        .build()
}

/// Passa o bloco pela biblioteca. Se ela recusar, o som segue como estava.
fn capture(apm: &mut AudioProcessing, block: &mut Block) {
    let mut out = [0.0; BLOCK];
    if apm
        .process_capture_f32(&[&block[..]], &mut [&mut out[..]])
        .is_ok()
    {
        *block = out;
    }
}

pub struct Echo {
    apm: AudioProcessing,
    /// A hora do último pedaço da caixa de som.
    far_at: Option<u64>,
}

impl Echo {
    pub fn new() -> Self {
        Self {
            apm: processing(Config {
                echo_canceller: Some(Aec {
                    // É como ele percebe que a pessoa está de fone. O outro modo (Hmm) às vezes
                    // é mais rápido, mas numa conversa comum voltou atrás e calou a pessoa.
                    transparent_mode: TransparentModeType::Legacy,
                    ..Default::default()
                }),
                ..Default::default()
            }),
            far_at: None,
        }
    }
}

impl Default for Echo {
    fn default() -> Self {
        Self::new()
    }
}

impl EchoCanceller for Echo {
    fn reference(&mut self, far: &Block, at: u64) {
        self.far_at = Some(at);
        let _ = self
            .apm
            .process_render_f32(&[&far[..]], &mut [&mut [0.0; BLOCK][..]]);
    }

    fn process(&mut self, near: &mut Block, at: u64) {
        // Só um palpite pra começar: ele mesmo mede o atraso de verdade.
        let ahead = self.far_at.map_or(0, |far| at.saturating_sub(far) / 1_000);
        let _ = self.apm.set_stream_delay_ms(ahead.min(500) as i32);
        capture(&mut self.apm, near);
    }

    fn reset(&mut self) {
        *self = Self::new();
    }
}

/// Aproxima quem fala baixo de quem fala alto.
pub struct AutoGain(AudioProcessing);

impl AutoGain {
    pub fn new() -> Self {
        Self(processing(Config {
            gain_controller2: Some(GainController2 {
                adaptive_digital: Some(AdaptiveDigital::default()),
                ..Default::default()
            }),
            ..Default::default()
        }))
    }
}

impl Default for AutoGain {
    fn default() -> Self {
        Self::new()
    }
}

impl Step for AutoGain {
    fn process(&mut self, block: &mut Block) {
        capture(&mut self.0, block);
    }

    fn reset(&mut self) {
        *self = Self::new();
    }
}

pub struct Noise(Box<DenoiseState<'static>>);

impl Noise {
    pub fn new() -> Self {
        Self(DenoiseState::new())
    }
}

impl Default for Noise {
    fn default() -> Self {
        Self::new()
    }
}

impl Step for Noise {
    fn process(&mut self, block: &mut Block) {
        /// O RNNoise conta em números de 16 bits.
        const SCALE: f32 = 32_768.0;
        let input = block.map(|s| s * SCALE);
        self.0.process_frame(&mut block[..], &input);
        block.iter_mut().for_each(|s| *s /= SCALE);
    }

    fn reset(&mut self) {
        self.0 = DenoiseState::new();
    }
}

const _: () = assert!(BLOCK == nnnoiseless::FRAME_SIZE);

#[cfg(test)]
mod tests;
