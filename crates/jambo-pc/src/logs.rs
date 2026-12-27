//! Log do app em arquivo.
//!
//! Instalado, o app não tem terminal, então tudo o que ele registra vai pra
//! `logs/` dentro da pasta de dados do app (no Windows,
//! `%APPDATA%\com.nikolasyan.jambotalk\logs`). Um arquivo por dia, guardando
//! os últimos 7. Quem teve problema abre a pasta pelo app e manda o arquivo.
//!
//! Um erro que derruba o app vai pra um arquivo próprio: o comum é gravado por outra thread,
//! que morre junto.

use std::path::{Path, PathBuf};

use tracing_appender::{non_blocking::WorkerGuard, rolling};
use tracing_subscriber::{fmt, layer::SubscriberExt, util::SubscriberInitExt, EnvFilter, Layer};

/// O mainline avisa a cada 50 ms um "erro" 10060 que, no Windows, é só o
/// tempo de espera do socket da DHT acabando: não é falha, então fica fora.
/// O wgpu escreve, como informação, o código inteiro de cada desenho que manda pra placa de
/// vídeo: mais de mil linhas só pra abrir. Dele e do naga ficam só os avisos e os erros.
const DEFAULT_FILTER: &str =
    "info,jambo_core=debug,iroh::_events::qnt=debug,mainline::rpc::socket=error,wgpu_hal=warn,naga=warn";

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

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[derive(Clone, Default)]
    struct Page(Arc<Mutex<Vec<u8>>>);

    impl std::io::Write for Page {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn o_codigo_da_placa_fica_fora_e_os_avisos_dela_ficam() {
        let page = Page::default();
        let out = page.clone();
        let layer = fmt::layer()
            .with_ansi(false)
            .with_writer(move || out.clone())
            .with_filter(EnvFilter::new(DEFAULT_FILTER));
        tracing::subscriber::with_default(tracing_subscriber::registry().with(layer), || {
            tracing::info!(target: "wgpu_hal::dx12::device", "Naga generated shader");
            tracing::info!(target: "naga::back", "código");
            tracing::warn!(target: "wgpu_hal::dx12::device", "aviso da placa");
            tracing::error!(target: "wgpu_hal::auxil::dxgi", "erro da placa");
            tracing::error!(target: "naga::front", "erro do código");
            tracing::info!(target: "iced_wgpu::window::compositor", "placa escolhida");
            tracing::info!(target: "jambo_talk", "abrindo");
        });
        let text = String::from_utf8(page.0.lock().unwrap().clone()).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        let kept = [
            "aviso da placa",
            "erro da placa",
            "erro do código",
            "placa escolhida",
            "abrindo",
        ];
        assert_eq!(lines.len(), kept.len(), "{text}");
        for (line, kept) in lines.iter().zip(kept) {
            assert!(line.ends_with(kept), "{line}");
        }
    }
}
