//! Um app só por PC, também na hora de fechar: quem está saindo deixa de responder "já estou
//! aberto", e o que a pessoa abriu espera ele sair pra usar a mesma pasta.

use std::time::{Duration, Instant};

use jambo_pc::only_one::{self, Claim, OnlyOne};
use windows::{
    core::HSTRING,
    Win32::{
        Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE},
        System::Threading::CreateMutexW,
    },
};

/// Sair leva até uns 5 s.
pub const PATIENCE: Duration = Duration::from_secs(10);

pub enum Entry {
    /// Pode abrir. A porta fecha assim que ele começa a sair; a marca fica até o fim.
    Mine(OnlyOne, Option<Here>),
    /// O que já está aberto vai mostrar a janela dele.
    Shown,
    /// Há um aberto que não responde, ou que não termina de sair.
    Stuck,
}

/// `again` roda noutra thread cada vez que alguém tenta abrir outro.
pub fn enter(
    id: &str,
    again: impl Fn() + Send + Clone + 'static,
    patience: Duration,
) -> Result<Entry, String> {
    let mut claim = only_one::claim(id, again.clone())?;
    if matches!(claim, Claim::Taken { told: false }) {
        // Pode ter começado a sair bem agora.
        claim = only_one::claim(id, again)?;
    }
    let door = match claim {
        Claim::Mine(door) => door,
        Claim::Taken { told: true } => return Ok(Entry::Shown),
        Claim::Taken { told: false } => return Ok(Entry::Stuck),
    };
    let until = Instant::now() + patience;
    loop {
        match Here::mark(id) {
            Ok(Some(here)) => return Ok(Entry::Mine(door, Some(here))),
            Ok(None) if Instant::now() >= until => return Ok(Entry::Stuck),
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            // Sem a marca, abre igual: só não dá pra saber se outro ainda está saindo.
            Err(_) => return Ok(Entry::Mine(door, None)),
        }
    }
}

/// Enquanto existir, este app ainda usa a pasta. O Windows solta sozinho se o processo cair.
pub struct Here(HANDLE);

impl Here {
    /// `None` se há outro.
    fn mark(id: &str) -> windows::core::Result<Option<Self>> {
        let name = HSTRING::from(format!("{id}-aqui"));
        // SAFETY: o nome vive até a chamada voltar, e o erro é lido logo depois dela.
        let (made, error) = unsafe {
            let made = CreateMutexW(None, false, &name);
            (made, GetLastError())
        };
        let here = Self(made?);
        Ok((error != ERROR_ALREADY_EXISTS).then_some(here))
    }
}

impl Drop for Here {
    fn drop(&mut self) {
        // SAFETY: é nosso, e só fecha uma vez.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn quem_abre_durante_a_saida_espera_ela_acabar() {
        let id = format!("jambo-teste-sair-{}", std::process::id());
        let (say, asked) = channel();
        let again = move || say.send(()).unwrap_or_default();
        let short = Duration::from_millis(200);
        let Ok(Entry::Mine(door, Some(here))) = enter(&id, again, short) else {
            panic!("ninguém tinha aberto");
        };
        // Aberto: mostra a janela dele.
        assert!(matches!(enter(&id, || {}, short), Ok(Entry::Shown)));
        asked.recv_timeout(Duration::from_secs(5)).unwrap();

        // Saindo: não responde mais, e o novo espera.
        drop(door);
        assert!(matches!(enter(&id, || {}, short), Ok(Entry::Stuck)));
        assert!(asked.try_recv().is_err());
        let theirs = id.clone();
        let started = Instant::now();
        let new = std::thread::spawn(move || {
            matches!(enter(&theirs, || {}, PATIENCE), Ok(Entry::Mine(..)))
        });
        std::thread::sleep(Duration::from_millis(400));
        assert!(!new.is_finished());
        drop(here);
        assert!(new.join().unwrap());
        assert!(started.elapsed() < PATIENCE);
    }
}
