//! O que falhou neste PC e a pessoa precisa saber.
//!
//! Muita coisa falha antes de a página existir (arquivo estragado, app que fechou sozinho).
//! Por isso cada problema espera numa fila: o evento só diz que há algo novo, e a página
//! busca com `problems_take`. O texto de cada um fica em `src/lib/problems.ts`.

use std::{
    fs,
    panic::PanicHookInfo,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use jambo_core::Problem;
use tauri::{Emitter, Manager};

/// O nome do evento. O mesmo de `src/lib/api/events.ts`.
pub const PROBLEM: &str = "problem";

/// A queda que ninguém viu ainda, e a anterior. As duas são `.log` pra irem no
/// "Exportar diagnóstico".
const NEW_CRASH: &str = "queda.log";
const SEEN_CRASH: &str = "queda-anterior.log";

#[derive(Default)]
pub struct Problems(Mutex<Vec<Problem>>);

impl Problems {
    /// Entrega o que está na fila. Cada problema sai uma vez só.
    pub fn take(&self) -> Vec<Problem> {
        std::mem::take(&mut self.0.lock().unwrap())
    }
}

/// Põe na fila e avisa a página, se ela já estiver ouvindo.
pub fn tell(app: &tauri::AppHandle, problem: Problem) {
    tracing::warn!("avisando a pessoa: {problem:?}");
    app.state::<Problems>().0.lock().unwrap().push(problem);
    let _ = app.emit(PROBLEM, ());
}

/// Daqui pra frente, um erro que derruba o app deixa o motivo num arquivo próprio: o log
/// comum é gravado por outra thread, que morre junto.
pub fn keep_crashes(logs: PathBuf) {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write_crash(&logs, info);
        default(info);
    }));
}

fn write_crash(logs: &Path, info: &PanicHookInfo) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let thread = std::thread::current();
    let text = format!(
        "Jambo Talk {} caiu em {secs} (segundos desde 1970), thread {}\n{info}\n",
        env!("CARGO_PKG_VERSION"),
        thread.name().unwrap_or("sem nome"),
    );
    let _ = fs::create_dir_all(logs);
    let _ = fs::write(logs.join(NEW_CRASH), text);
}

/// O app caiu da última vez? Só responde sim uma vez por queda.
pub fn crashed_last_time(logs: &Path) -> bool {
    fs::rename(logs.join(NEW_CRASH), logs.join(SEEN_CRASH)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cada_queda_e_contada_uma_vez() {
        let logs = std::env::temp_dir().join(format!("jambo-quedas-{}", std::process::id()));
        assert!(!crashed_last_time(&logs));
        for _ in 0..2 {
            // Só o teste desta thread: o gancho de verdade vale pro processo todo.
            fs::create_dir_all(&logs).unwrap();
            fs::write(logs.join(NEW_CRASH), "motivo").unwrap();
            assert!(crashed_last_time(&logs));
            assert!(!crashed_last_time(&logs));
        }
        assert_eq!(fs::read_to_string(logs.join(SEEN_CRASH)).unwrap(), "motivo");
        fs::remove_dir_all(&logs).unwrap();
    }
}
