//! Por onde as outras threads falam com a das telas, e o despertador das regras.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver, Sender},
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
    },
    thread::JoinHandle,
    time::Instant,
};

use jambo_app::Event;
use jambo_ui::Answer;

/// Um recado pra thread das telas.
// Um recado vive só até a próxima volta: caixa pra cada um não paga.
#[allow(clippy::large_enum_variant)]
pub enum Note {
    Event(Event),
    /// A resposta de um `Ask` das telas.
    Answer(Answer),
    /// Chegou a hora que o `App` marcou.
    Tick,
    /// Clicaram no ícone da bandeja ou abriram o app de novo: mostrar a janela.
    Show,
    /// "Sair" da bandeja, o Windows desligando ou o instalador.
    Quit,
    /// Já saiu do grupo e gravou tudo: a janela pode fechar.
    Closed,
    /// Minimizaram a janela (`false`) ou trouxeram de volta.
    Shown(bool),
    /// Hora de olhar os aparelhos sem ninguém pedir. As câmeras só com um aviso do Windows:
    /// listar elas pesa mais.
    Devices {
        cams: bool,
    },
    /// O "reduzir movimento" do Windows mudou.
    Calm(bool),
}

/// O lado de quem manda. Barato de clonar, e serve de qualquer thread.
#[derive(Clone)]
pub struct Mail {
    notes: Sender<Note>,
    waiting: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

/// O lado de quem lê: a thread das telas.
pub struct Inbox {
    notes: Receiver<Note>,
    waiting: Arc<AtomicBool>,
}

/// `wake` avisa a thread das telas que há recado. Vários juntos avisam uma vez só.
pub fn mail(wake: impl Fn() + Send + Sync + 'static) -> (Mail, Inbox) {
    let (to, notes) = channel();
    let waiting = Arc::new(AtomicBool::new(false));
    let mail = Mail {
        notes: to,
        waiting: waiting.clone(),
        closed: Arc::default(),
        wake: Arc::new(wake),
    };
    (mail, Inbox { notes, waiting })
}

impl Mail {
    pub fn send(&self, note: Note) {
        if matches!(note, Note::Closed) {
            self.closed.store(true, Ordering::Release);
        }
        // Só falha com o programa já fechando.
        let _ = self.notes.send(note);
        if !self.waiting.swap(true, Ordering::AcqRel) {
            (self.wake)();
        }
    }

    /// O programa já terminou de fechar.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    pub fn event(&self, event: Event) {
        self.send(Note::Event(event));
    }
}

impl Inbox {
    /// Começa uma leitura: o que chegar daqui pra frente avisa de novo.
    pub fn open(&self) {
        self.waiting.store(false, Ordering::Release);
    }

    pub fn next(&self) -> Option<Note> {
        self.notes.try_recv().ok()
    }
}

#[derive(Default)]
struct Watch {
    at: Option<Instant>,
    stop: bool,
}

#[derive(Default)]
struct Shared {
    watch: Mutex<Watch>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Watch> {
        self.watch.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Manda um `Note::Tick` na hora marcada. Marcar de novo troca a hora.
pub struct Alarm {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Alarm {
    pub fn start(mail: Mail) -> Result<Self, String> {
        let shared = Arc::new(Shared::default());
        let theirs = shared.clone();
        let thread = std::thread::Builder::new()
            .name("despertador".into())
            .spawn(move || ring(&theirs, &mail))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn set(&self, at: Option<Instant>) {
        let mut watch = self.shared.lock();
        if watch.at != at {
            watch.at = at;
            self.shared.changed.notify_one();
        }
    }
}

fn ring(shared: &Shared, mail: &Mail) {
    let mut watch = shared.lock();
    while !watch.stop {
        let now = Instant::now();
        let wait = match watch.at {
            Some(at) if at <= now => {
                watch.at = None;
                drop(watch);
                mail.send(Note::Tick);
                watch = shared.lock();
                continue;
            }
            Some(at) => Some(at - now),
            None => None,
        };
        let changed = &shared.changed;
        watch = match wait {
            Some(wait) => {
                let waited = changed.wait_timeout(watch, wait);
                waited.unwrap_or_else(PoisonError::into_inner).0
            }
            None => changed.wait(watch).unwrap_or_else(PoisonError::into_inner),
        };
    }
}

impl Drop for Alarm {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.changed.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::atomic::AtomicUsize, time::Duration};

    use super::*;

    #[test]
    fn varios_recados_acordam_uma_vez_ate_alguem_ler() {
        let wakes = Arc::new(AtomicUsize::new(0));
        let count = wakes.clone();
        let (mail, inbox) = mail(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        for _ in 0..3 {
            mail.send(Note::Show);
        }
        assert_eq!(wakes.load(Ordering::Relaxed), 1);
        inbox.open();
        assert_eq!(std::iter::from_fn(|| inbox.next()).count(), 3);
        mail.send(Note::Quit);
        assert_eq!(wakes.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn o_despertador_toca_uma_vez_na_ultima_hora_marcada() {
        let (mail, inbox) = mail(|| {});
        let alarm = Alarm::start(mail).unwrap();
        alarm.set(Some(Instant::now() + Duration::from_secs(60)));
        alarm.set(Some(Instant::now() + Duration::from_millis(20)));
        std::thread::sleep(Duration::from_millis(300));
        assert!(matches!(inbox.next(), Some(Note::Tick)));
        assert!(inbox.next().is_none());
    }
}
