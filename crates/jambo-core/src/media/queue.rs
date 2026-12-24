//! As filas curtas: do som que sai e de tudo que chega. Cheia, a fila joga fora o velho;
//! acumular só trocaria uma falha por atraso.

use std::{
    collections::VecDeque,
    sync::{Condvar, Mutex},
    time::{Duration, Instant},
};

use bytes::Bytes;
use tokio::sync::Notify;

use super::SoundTrack;

/// Som mais velho que isso já não serve.
const SOUND_MAX_AGE: Duration = Duration::from_millis(100);

/// Pacotes de 20 ms de cada trilha.
const SOUND_MAX: usize = 5;

/// O som esperando pra sair pra uma pessoa.
#[derive(Debug, Default)]
pub(super) struct SoundOut {
    voice: VecDeque<(Instant, Bytes)>,
    screen: VecDeque<(Instant, Bytes)>,
    /// Quantos foram jogados fora por atraso.
    pub(super) dropped: u64,
}

impl SoundOut {
    pub(super) fn push(&mut self, track: SoundTrack, bytes: Bytes, now: Instant) {
        let line = match track {
            SoundTrack::Voice => &mut self.voice,
            SoundTrack::Screen => &mut self.screen,
        };
        if line.len() >= SOUND_MAX {
            line.pop_front();
            self.dropped += 1;
        }
        line.push_back((now, bytes));
    }

    /// O próximo: a voz sempre na frente do som da tela.
    pub(super) fn pop(&mut self, now: Instant) -> Option<Bytes> {
        for line in [&mut self.voice, &mut self.screen] {
            while let Some((at, bytes)) = line.pop_front() {
                if now.saturating_duration_since(at) <= SOUND_MAX_AGE {
                    return Some(bytes);
                }
                self.dropped += 1;
            }
        }
        None
    }
}

/// O que chegou, esperando o app buscar. O limite é por origem (pessoa e trilha), pra uma
/// pessoa não empurrar a voz das outras pra fora.
#[derive(Debug)]
pub(super) struct Inbox<T> {
    line: Mutex<Line<T>>,
    thread: Condvar,
    task: Notify,
    max_each: usize,
}

#[derive(Debug)]
struct Line<T> {
    items: VecDeque<(Source, T)>,
    closed: bool,
}

/// De quem e de que trilha.
pub(super) type Source = ([u8; 32], u8);

impl<T> Inbox<T> {
    pub(super) fn new(max_each: usize) -> Self {
        Self {
            line: Mutex::new(Line {
                items: VecDeque::new(),
                closed: false,
            }),
            thread: Condvar::new(),
            task: Notify::new(),
            max_each,
        }
    }

    /// Põe na fila. Se a origem já está no limite, sai o mais velho dela. `still` diz se a
    /// conexão ainda vale: ela é conferida com a fila na mão, pra nada entrar depois do
    /// [`forget`](Self::forget) de quem saiu.
    pub(super) fn push(&self, source: Source, item: T, still: impl FnOnce() -> bool) {
        let mut line = self.line.lock().unwrap();
        if !still() {
            return;
        }
        let mut mine = line.items.iter().filter(|(s, _)| *s == source);
        if mine.by_ref().count() >= self.max_each {
            if let Some(at) = line.items.iter().position(|(s, _)| *s == source) {
                line.items.remove(at);
            }
        }
        line.items.push_back((source, item));
        drop(line);
        self.wake();
    }

    /// Põe na fila só se couber. Vídeo não pode perder um quadro do meio.
    pub(super) fn try_push(&self, source: Source, item: T, still: impl FnOnce() -> bool) -> bool {
        let mut line = self.line.lock().unwrap();
        if !still() {
            return true;
        }
        if line.items.iter().filter(|(s, _)| *s == source).count() >= self.max_each {
            return false;
        }
        line.items.push_back((source, item));
        drop(line);
        self.wake();
        true
    }

    /// Joga fora o que é dessa origem.
    pub(super) fn forget(&self, source: Source) {
        self.line
            .lock()
            .unwrap()
            .items
            .retain(|(s, _)| *s != source);
    }

    fn wake(&self) {
        self.thread.notify_one();
        self.task.notify_one();
    }

    pub(super) fn close(&self) {
        self.line.lock().unwrap().closed = true;
        self.thread.notify_all();
        self.task.notify_one();
    }

    /// `Err` quando o nó fechou e não vem mais nada.
    pub(super) fn try_pop(&self) -> Result<Option<T>, ()> {
        let mut line = self.line.lock().unwrap();
        match line.items.pop_front() {
            Some((_, item)) => Ok(Some(item)),
            None if line.closed => Err(()),
            None => Ok(None),
        }
    }

    /// Espera o próximo, numa tarefa do tokio. Só um por vez.
    pub(super) async fn pop(&self) -> Option<T> {
        loop {
            let ready = self.task.notified();
            match self.try_pop() {
                Ok(Some(item)) => return Some(item),
                Ok(None) => ready.await,
                Err(()) => return None,
            }
        }
    }

    /// Espera o próximo, numa thread comum.
    pub(super) fn pop_wait(&self, limit: Duration) -> Result<Option<T>, ()> {
        let line = self.line.lock().unwrap();
        let waiting = |line: &mut Line<T>| line.items.is_empty() && !line.closed;
        let Ok((guard, _)) = self.thread.wait_timeout_while(line, limit, waiting) else {
            return Err(());
        };
        drop(guard);
        self.try_pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_voz_passa_na_frente_e_o_velho_sai() {
        let start = Instant::now();
        let mut out = SoundOut::default();
        let packet = |n: u8| Bytes::copy_from_slice(&[n]);
        out.push(SoundTrack::Screen, packet(100), start);
        for n in 0..7 {
            out.push(SoundTrack::Voice, packet(n), start);
        }
        let mut order = Vec::new();
        while let Some(bytes) = out.pop(start) {
            order.push(bytes[0]);
        }
        assert_eq!(order, [2, 3, 4, 5, 6, 100]);
        assert_eq!(out.dropped, 2);

        out.push(SoundTrack::Voice, packet(1), start);
        out.push(SoundTrack::Voice, packet(2), start + SOUND_MAX_AGE);
        let next = out.pop(start + SOUND_MAX_AGE + Duration::from_millis(1));
        assert_eq!(next.unwrap()[0], 2);
    }

    #[test]
    fn uma_pessoa_nao_empurra_a_outra_pra_fora() {
        let inbox = Inbox::new(3);
        let (ana, beto) = (([1; 32], 0), ([2; 32], 0));
        let yes = || true;
        inbox.push(ana, 0, yes);
        inbox.push(ana, 7, || false);
        for n in 1..=100 {
            inbox.push(beto, n, yes);
        }
        let mut got = Vec::new();
        while let Ok(Some(n)) = inbox.try_pop() {
            got.push(n);
        }
        assert_eq!(got, [0, 98, 99, 100]);

        assert!((0..3).all(|n| inbox.try_push(ana, n, yes)));
        assert!(!inbox.try_push(ana, 3, yes));
        assert!(inbox.try_push(beto, 9, yes));
        inbox.forget(ana);
        assert_eq!(inbox.pop_wait(Duration::ZERO), Ok(Some(9)));
        assert_eq!(inbox.pop_wait(Duration::from_millis(1)), Ok(None));
        inbox.close();
        assert_eq!(inbox.pop_wait(Duration::from_secs(9)), Err(()));
    }
}
