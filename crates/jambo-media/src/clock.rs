//! A hora, atrás de um trait: os testes andam com ela na mão.

/// A hora em microssegundos. Só anda pra frente.
pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
}

/// O contador do Windows (QPC), o mesmo da hora que ele dá em cada captura de som e
/// da imagem.
pub struct SystemClock;

#[cfg(windows)]
impl Clock for SystemClock {
    fn now(&self) -> u64 {
        use windows::Win32::System::Performance::{
            QueryPerformanceCounter, QueryPerformanceFrequency,
        };
        let (mut ticks, mut per_second) = (0, 0);
        // SAFETY: só preenchem os dois números. Do Windows XP em diante, não falham.
        unsafe {
            let _ = QueryPerformanceCounter(&mut ticks);
            let _ = QueryPerformanceFrequency(&mut per_second);
        }
        (i128::from(ticks) * 1_000_000 / i128::from(per_second.max(1))) as u64
    }
}

#[cfg(not(windows))]
impl Clock for SystemClock {
    fn now(&self) -> u64 {
        use std::{sync::OnceLock, time::Instant};
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_micros() as u64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_relogio_anda_no_ritmo_certo() {
        let (before, began) = (SystemClock.now(), std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(30));
        let (passed, real) = (
            SystemClock.now() - before,
            began.elapsed().as_micros() as u64,
        );
        assert!(passed.abs_diff(real) < 5_000, "{passed} {real}");
    }
}
