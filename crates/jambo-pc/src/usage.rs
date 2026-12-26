//! Quanto o app gasta do PC. Um processo só: não há mais navegador.

use std::time::{Duration, Instant};

use windows::Win32::{
    Foundation::FILETIME,
    System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::{GetCurrentProcess, GetProcessTimes},
    },
};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Usage {
    /// Em % do PC inteiro, como no Gerenciador de Tarefas, desde a pergunta anterior. Na
    /// primeira ainda não dá pra saber.
    pub cpu: Option<f64>,
    pub memory_mb: u64,
}

/// Quem pergunta em ritmos diferentes usa um destes pra cada um.
#[derive(Default)]
pub struct Meter {
    before: Option<(Instant, Duration)>,
}

impl Meter {
    pub fn look(&mut self) -> Usage {
        let now = (Instant::now(), cpu_time());
        let before = self.before.replace(now);
        Usage {
            cpu: before.and_then(|before| percent(before, now)),
            memory_mb: memory() / (1024 * 1024),
        }
    }
}

fn percent(before: (Instant, Duration), now: (Instant, Duration)) -> Option<f64> {
    let wall = now.0.duration_since(before.0).as_secs_f64();
    if wall < 0.1 {
        return None;
    }
    let spent = now.1.saturating_sub(before.1).as_secs_f64();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    Some((spent / wall / cores * 1000.0).round() / 10.0)
}

fn cpu_time() -> Duration {
    let mut t = [FILETIME::default(); 4];
    let [born, ended, kernel, user] = &mut t;
    let asked = unsafe { GetProcessTimes(GetCurrentProcess(), born, ended, kernel, user) };
    if asked.is_err() {
        return Duration::ZERO;
    }
    // Contado de 100 em 100 nanossegundos.
    let ticks = |t: &FILETIME| u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime);
    Duration::from_nanos((ticks(kernel) + ticks(user)).saturating_mul(100))
}

fn memory() -> u64 {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&counters) as u32;
    let base: *mut PROCESS_MEMORY_COUNTERS = (&raw mut counters).cast();
    match unsafe { GetProcessMemoryInfo(GetCurrentProcess(), base, size) } {
        Ok(()) => counters.PrivateUsage as u64,
        Err(_) => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn processador_e_dividido_pelos_nucleos() {
        let start = Instant::now();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let before = (start, Duration::from_secs(4));
        let now = (start + Duration::from_secs(10), Duration::from_secs(5));
        assert!((percent(before, now).unwrap() - 10.0 / cores).abs() < 0.06);
        assert_eq!(percent(before, (start, Duration::from_secs(9))), None);
    }

    #[test]
    fn mede_este_processo() {
        let mut meter = Meter::default();
        assert_eq!(meter.look().cpu, None);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(150) {
            std::hint::spin_loop();
        }
        let usage = meter.look();
        assert!(usage.cpu.unwrap() > 0.0);
        assert!(usage.memory_mb > 0);
    }
}
