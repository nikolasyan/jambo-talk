//! Log do app em arquivo.
//!
//! Instalado, o app não tem terminal, então tudo o que ele registra vai pra
//! `logs/` dentro da pasta de dados do app (no Windows,
//! `%APPDATA%\com.nikolasyan.jambotalk\logs`). Um arquivo por dia, guardando
//! os últimos 7. Quem teve problema abre a pasta pelo app e manda o arquivo.
//!
//! O front manda os próprios avisos e erros pelo comando `log_write`, então o
//! mesmo arquivo tem os dois lados.

use std::path::{Path, PathBuf};

use tracing_appender::{non_blocking::WorkerGuard, rolling};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Layer};

/// O mainline avisa a cada 50 ms um "erro" 10060 que, no Windows, é só o
/// tempo de espera do socket da DHT acabando: não é falha, então fica fora.
const DEFAULT_FILTER: &str = "info,jambo_core=debug,mainline::rpc::socket=error";

/// Quantos arquivos (dias) guardar.
const KEEP_FILES: usize = 7;

/// Enquanto existir, o que foi registrado vai sendo gravado no arquivo.
pub struct LogGuard {
    _guard: WorkerGuard,
}

/// Pasta dos logs dentro da pasta de dados.
pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join("logs")
}

/// Liga o log no terminal e no arquivo. Se não der pra criar o arquivo,
/// segue só com o terminal.
pub fn init(data_dir: &Path) -> Option<LogGuard> {
    let filter =
        || EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_FILTER));
    let stdout = fmt::layer().with_filter(filter());

    let appender = rolling::Builder::new()
        .rotation(rolling::Rotation::DAILY)
        .filename_prefix("jambo-talk")
        .filename_suffix("log")
        .max_log_files(KEEP_FILES)
        .build(dir(data_dir));

    match appender {
        Ok(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            let file = fmt::layer()
                .with_ansi(false)
                .with_writer(writer)
                .with_filter(filter());
            tracing_subscriber::registry()
                .with(stdout)
                .with(file)
                .init();
            Some(LogGuard { _guard: guard })
        }
        Err(err) => {
            tracing_subscriber::registry().with(stdout).init();
            tracing::warn!("não consegui criar o arquivo de log: {err}");
            None
        }
    }
}
