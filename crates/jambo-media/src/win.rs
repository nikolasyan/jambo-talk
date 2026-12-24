//! O que as partes que falam com o Windows têm em comum.

use windows::{
    core::Result,
    Win32::{
        Foundation::{CloseHandle, HANDLE, RPC_E_CHANGED_MODE},
        Media::Audio::WAVEFORMATEX,
        System::{
            Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED},
            Threading::CreateEventW,
        },
    },
};

use crate::pcm::RATE;

/// `WAVE_FORMAT_IEEE_FLOAT`, que o crate só tem numa parte que não usamos.
const FLOAT: u16 = 3;

/// 48 kHz, com casas decimais.
pub fn format(channels: usize) -> WAVEFORMATEX {
    let channels = channels as u16;
    WAVEFORMATEX {
        wFormatTag: FLOAT,
        nChannels: channels,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * u32::from(channels) * 4,
        nBlockAlign: channels * 4,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

/// Um sinal do Windows, fechado quando ninguém mais usa.
pub struct Event(pub HANDLE);

// SAFETY: um evento pode ser sinalizado e esperado de qualquer thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> Result<Self> {
        // SAFETY: sem nome nem atributos; o próprio `Event` fecha.
        unsafe { CreateEventW(None, false, false, None).map(Self) }
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: aberto em `new` e fechado só aqui.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// O COM ligado nesta thread.
pub struct Com {
    ours: bool,
}

impl Com {
    pub fn start() -> Result<Self> {
        // SAFETY: cada `start` que liga o COM tem o seu `CoUninitialize`.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        // Quem chamou já ligou de outro jeito: serve, e não é nosso pra desligar.
        if result == RPC_E_CHANGED_MODE {
            return Ok(Self { ours: false });
        }
        result.ok()?;
        Ok(Self { ours: true })
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.ours {
            // SAFETY: ver `start`.
            unsafe { CoUninitialize() };
        }
    }
}
