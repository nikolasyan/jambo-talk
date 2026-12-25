//! Trabalho que espera (disco, aparelho, janela do Windows), fora da thread das telas.

use std::{
    sync::mpsc::{channel, Sender},
    thread::JoinHandle,
};

type Job = Box<dyn FnOnce() + Send>;

/// Uma thread que faz um trabalho depois do outro, na ordem. Soltar espera os que faltam.
pub struct Queue {
    jobs: Option<Sender<Job>>,
    thread: Option<JoinHandle<()>>,
}

impl Queue {
    pub fn start(name: &str) -> Result<Self, String> {
        let (jobs, inbox) = channel::<Job>();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || inbox.into_iter().for_each(|job| job()))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            jobs: Some(jobs),
            thread: Some(thread),
        })
    }

    pub fn run(&self, job: impl FnOnce() + Send + 'static) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(Box::new(job));
        }
    }

    /// Fecha sem esperar: o trabalho de agora pode estar preso no Windows. Os que faltam ainda
    /// rodam, se o app durar até lá.
    pub fn leave(mut self) {
        self.thread.take();
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        drop(self.jobs.take());
        if let Some(thread) = self.thread.take() {
            // Pode ser solta de dentro de um dos próprios trabalhos.
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

/// Um trabalho só, numa thread própria.
pub fn aside(name: &str, job: impl FnOnce() + Send + 'static) -> Result<(), String> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(job)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Solta algo que demora pra fechar. Sem thread, solta aqui mesmo.
pub fn drop_aside(thing: impl Send + 'static) {
    let _ = aside("soltando", move || drop(thing));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faz_na_ordem_e_soltar_espera_o_que_falta() {
        let queue = Queue::start("teste").unwrap();
        let (say, heard) = channel();
        for n in 0..20 {
            let say = say.clone();
            queue.run(move || {
                std::thread::sleep(std::time::Duration::from_millis(1));
                let _ = say.send(n);
            });
        }
        drop(queue);
        assert_eq!(
            heard.try_iter().collect::<Vec<_>>(),
            (0..20).collect::<Vec<_>>()
        );
    }
}
