//! O motivo de uma queda, guardado pra contar na próxima vez que o app abrir.

use std::{
    fs,
    panic::PanicHookInfo,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// A queda que ninguém viu ainda, e a anterior. As duas são `.log` pra irem no
/// "Exportar diagnóstico". Os mesmos nomes da v0.1.3.
const NEW: &str = "queda.log";
const SEEN: &str = "queda-anterior.log";

/// Daqui pra frente, um erro que derruba o app deixa o motivo num arquivo próprio: o log
/// comum é gravado por outra thread, que morre junto.
pub fn keep(logs: PathBuf, version: &'static str) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write(&logs, version, info);
        default(info);
    }));
}

fn write(logs: &Path, version: &str, info: &PanicHookInfo) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let secs = now.map_or(0, |d| d.as_secs());
    let thread = std::thread::current();
    let thread = thread.name().unwrap_or("sem nome");
    let text = format!(
        "Jambo Talk {version} caiu em {secs} (segundos desde 1970), thread {thread}\n{info}\n"
    );
    let _ = fs::create_dir_all(logs);
    let _ = fs::write(logs.join(NEW), text);
}

/// O app caiu da última vez? Só responde sim uma vez por queda.
pub fn happened(logs: &Path) -> bool {
    fs::rename(logs.join(NEW), logs.join(SEEN)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_queda_e_contada_uma_vez() {
        let logs = std::env::temp_dir().join(format!("jambo-quedas-pc-{}", std::process::id()));
        assert!(!happened(&logs));
        for _ in 0..2 {
            // Sem ligar o gancho: ele vale pro processo todo.
            fs::create_dir_all(&logs).unwrap();
            fs::write(logs.join(NEW), "motivo").unwrap();
            assert!(happened(&logs));
            assert!(!happened(&logs));
        }
        assert_eq!(fs::read_to_string(logs.join(SEEN)).unwrap(), "motivo");
        fs::remove_dir_all(&logs).unwrap();
    }
}
