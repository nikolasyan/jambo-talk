//! O relógio da imagem: o contador do Windows (QPC), em microssegundos. É o mesmo do som, e
//! o mesmo que o Windows escreve em cada quadro que captura da tela.

use std::sync::OnceLock;

use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// Agora, em microssegundos. Só se compara com horas deste mesmo PC.
pub fn now_us() -> u64 {
    static FREQUENCY: OnceLock<u64> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut value = 0;
        // SAFETY: só escreve em `value`. Do Windows XP pra cá, nunca falha.
        let _ = unsafe { QueryPerformanceFrequency(&mut value) };
        u64::try_from(value).unwrap_or(0).max(1)
    });
    let mut ticks = 0;
    // SAFETY: só escreve em `ticks`.
    let _ = unsafe { QueryPerformanceCounter(&mut ticks) };
    let ticks = u64::try_from(ticks).unwrap_or(0);
    // Em duas partes, pra multiplicação não estourar depois de semanas ligado.
    ticks / frequency * 1_000_000 + ticks % frequency * 1_000_000 / frequency
}
