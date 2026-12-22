//! Registro de desempenho das chamadas, só neste PC.
//!
//! Durante a chamada, o front manda a cada 10 s os números de cada conexão. Aqui
//! entram a CPU e a memória do app, com os processos do WebView2, e a linha vai
//! pra `desempenho.AAAA-MM-DD.jsonl`, na pasta dos logs. Um arquivo por dia,
//! guardando 7. Nada disso sai do PC sozinho (ADR 0014).

use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::Serialize;
use serde_json::{Map, Value};
use tracing_appender::rolling::{RollingFileAppender, Rotation};

/// Começo do nome dos arquivos.
const PREFIX: &str = "desempenho";

/// Quantos arquivos (dias) guardar.
const KEEP_FILES: usize = 7;

/// Uma linha normal tem uns 2 KB.
const MAX_LINE: usize = 64 * 1024;

pub struct Metrics {
    inner: Mutex<Inner>,
}

struct Inner {
    file: Option<RollingFileAppender>,
    before: Option<Usage>,
    /// A medida anterior de quem olha na tela, que tem outro ritmo.
    looked: Option<Usage>,
}

/// O gasto do app, com os processos do WebView2. O registro usa os mesmos nomes.
#[derive(Serialize)]
pub struct AppUsage {
    /// Em % do PC inteiro. Na primeira medida ainda não dá pra saber.
    cpu: Option<f64>,
    #[serde(rename = "memoriaMb")]
    memory_mb: u64,
    #[serde(rename = "processos")]
    processes: usize,
}

/// Quanto a família do app gastou até um instante.
struct Usage {
    at: Instant,
    /// Tempo de processador de cada processo.
    cpu: HashMap<u32, Duration>,
    memory: u64,
}

impl Metrics {
    pub fn new(logs: &Path) -> Self {
        let file = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix(PREFIX)
            .filename_suffix("jsonl")
            .max_log_files(KEEP_FILES)
            .build(logs)
            .map_err(|err| tracing::warn!("sem registro de desempenho: {err}"))
            .ok();
        Self {
            inner: Mutex::new(Inner {
                file,
                before: None,
                looked: None,
            }),
        }
    }

    /// O gasto desde a última olhada. Não mexe no registro.
    pub fn look(&self) -> AppUsage {
        since(&mut self.inner.lock().unwrap_or_else(|e| e.into_inner()).looked)
    }

    /// Grava uma linha com os números do front, a CPU e a memória.
    pub fn write(&self, mut line: Map<String, Value>) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.file.is_none() {
            return Ok(());
        }
        let app = since(&mut inner.before);
        line.insert(
            "app".into(),
            serde_json::to_value(app).map_err(|e| e.to_string())?,
        );

        let mut text = Value::Object(line).to_string();
        if text.len() > MAX_LINE {
            return Err("linha de desempenho grande demais".into());
        }
        text.push('\n');
        match &mut inner.file {
            Some(file) => file.write_all(text.as_bytes()).map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }
}

/// O gasto desde a medida em `before`, que passa a ser a de agora.
fn since(before: &mut Option<Usage>) -> AppUsage {
    let now = usage();
    let measured = AppUsage {
        cpu: before.as_ref().and_then(|b| cpu_percent(b, &now)),
        memory_mb: now.memory / (1024 * 1024),
        processes: now.cpu.len(),
    };
    *before = Some(now);
    measured
}

/// CPU entre duas medidas, em % do PC inteiro, como no Gerenciador de Tarefas.
/// Processo que nasceu no meio conta desde que nasceu.
fn cpu_percent(before: &Usage, now: &Usage) -> Option<f64> {
    let wall = now.at.duration_since(before.at).as_secs_f64();
    if wall < 0.1 {
        return None;
    }
    let spent: f64 = now
        .cpu
        .iter()
        .map(|(pid, total)| {
            let was = before.cpu.get(pid).copied().unwrap_or_default();
            total.saturating_sub(was).as_secs_f64()
        })
        .sum();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
    Some((spent / wall / cores * 1000.0).round() / 10.0)
}

#[cfg(windows)]
fn usage() -> Usage {
    use windows::Win32::{
        Foundation::{CloseHandle, FILETIME},
        System::{
            ProcessStatus::{
                GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
            },
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION},
        },
    };

    let time = |t: FILETIME| {
        let ticks = (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
        Duration::from_nanos(ticks.saturating_mul(100))
    };
    let mut cpu = HashMap::new();
    let mut memory = 0;
    for pid in crate::processes::family() {
        // SAFETY: as estruturas são nossas e o processo é fechado logo depois.
        unsafe {
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                continue;
            };
            let mut t = [FILETIME::default(); 4];
            let [born, ended, kernel, user] = &mut t;
            if GetProcessTimes(process, born, ended, kernel, user).is_ok() {
                cpu.insert(pid, time(*kernel) + time(*user));
            }
            let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
            let size = std::mem::size_of_val(&counters) as u32;
            let base: *mut PROCESS_MEMORY_COUNTERS = std::ptr::addr_of_mut!(counters).cast();
            if GetProcessMemoryInfo(process, base, size).is_ok() {
                // A privada: a compartilhada entre os processos contaria várias vezes.
                memory += counters.PrivateUsage as u64;
            }
            let _ = CloseHandle(process);
        }
    }
    Usage {
        at: Instant::now(),
        cpu,
        memory,
    }
}

#[cfg(not(windows))]
fn usage() -> Usage {
    Usage {
        at: Instant::now(),
        cpu: HashMap::new(),
        memory: 0,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn spent(at: Instant, cpu: &[(u32, u64)]) -> Usage {
        Usage {
            at,
            cpu: cpu
                .iter()
                .map(|(pid, ms)| (*pid, Duration::from_millis(*ms)))
                .collect(),
            memory: 0,
        }
    }

    #[test]
    fn cpu_soma_os_processos_e_divide_pelos_nucleos() {
        let start = Instant::now();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        // 1 s e 0,5 s de processador em 10 s; o 3 fechou e o 2 nasceu no meio.
        let before = spent(start, &[(1, 4000), (3, 9000)]);
        let now = spent(start + Duration::from_secs(10), &[(1, 5000), (2, 500)]);
        let expected = 15.0 / cores;
        assert!((cpu_percent(&before, &now).unwrap() - expected).abs() < 0.06);
        assert_eq!(cpu_percent(&before, &spent(start, &[(1, 5000)])), None);
    }

    #[test]
    fn grava_uma_linha_de_json_por_vez() {
        let dir = std::env::temp_dir().join(format!("jambo-metricas-{}", std::process::id()));
        let metrics = Metrics::new(&dir);
        for n in 0..2 {
            let line = json!({ "pessoas": n }).as_object().unwrap().clone();
            metrics.write(line).unwrap();
        }
        drop(metrics);
        let file = std::fs::read_dir(&dir).unwrap().next().unwrap().unwrap();
        let text = std::fs::read_to_string(file.path()).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1]["pessoas"], 1);
        #[cfg(windows)]
        assert!(lines[1]["app"]["memoriaMb"].is_u64());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
