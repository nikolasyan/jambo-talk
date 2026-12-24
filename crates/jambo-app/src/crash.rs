//! A queda anterior: o app que fechou por um erro conta isso na abertura seguinte.
//!
//! O log comum é gravado por outra thread, que morre junto. Por isso o motivo vai num
//! arquivo próprio. Os dois nomes terminam em `.log` pra irem no "Exportar diagnóstico".

use std::{fs, io, path::Path};

const NEW: &str = "queda.log";
const SEEN: &str = "queda-anterior.log";

/// Guarda o motivo. Pra chamar do gancho de pânico, com a hora e o motivo já em mãos.
pub fn write(logs: &Path, version: &str, secs: u64, thread: &str, reason: &str) -> io::Result<()> {
    fs::create_dir_all(logs)?;
    let head = format!("Jambo Talk {version} caiu em {secs} (segundos desde 1970)");
    fs::write(
        logs.join(NEW),
        format!("{head}, thread {thread}\n{reason}\n"),
    )
}

/// O app caiu da última vez? Só responde sim uma vez por queda. Quem recebe o sim manda
/// `Problem::Crashed`.
pub fn crashed_last_time(logs: &Path) -> bool {
    fs::rename(logs.join(NEW), logs.join(SEEN)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_queda_e_contada_uma_vez() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        assert!(!crashed_last_time(&logs));
        for secs in [10, 20] {
            write(&logs, "1.0.0", secs, "main", "o motivo").unwrap();
            assert!(crashed_last_time(&logs));
            assert!(!crashed_last_time(&logs));
        }
        assert_eq!(
            fs::read_to_string(logs.join(SEEN)).unwrap(),
            "Jambo Talk 1.0.0 caiu em 20 (segundos desde 1970), thread main\no motivo\n"
        );
    }
}
