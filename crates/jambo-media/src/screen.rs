//! O som da tela compartilhada, da captura até o pacote, sem a voz da galera.

use std::sync::{
    atomic::{AtomicU32, Ordering},
    Arc, Mutex, PoisonError,
};

use crate::{
    boost::{Boost, News},
    call::{Event, Events},
    codec::{Air, CodecError, Packer, Packet},
    device::{Devices, Stream},
    loopback::Source,
    pcm::{BLOCK, CHANNELS, CHUNK_FRAMES},
    process::{sound_of_window, WindowSound},
    ring::Reader,
    watch::Watch,
};

/// O que está sendo compartilhado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shared {
    /// A tela inteira: o som de tudo, menos o deste app.
    Screen,
    /// Uma janela, pelo número dela no Windows: só o som do programa dono.
    Window(isize),
}

/// Por que a tela vai sem som.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScreenError {
    #[error("essa janela não existe mais")]
    WindowClosed,
    #[error("o som dessa janela traria junto a voz da chamada")]
    OwnWindow,
    #[error("não deu pra saber de que programa é essa janela")]
    UnknownOwner,
    #[error("o Windows não separou o som dos programas: {0}")]
    NotSeparated(String),
    #[error(transparent)]
    Codec(#[from] CodecError),
}

impl Shared {
    pub(crate) fn source(self) -> Result<Source, ScreenError> {
        match self {
            Shared::Screen => Ok(Source::AllExcept(std::process::id())),
            Shared::Window(hwnd) => match sound_of_window(hwnd) {
                WindowSound::Program(pid) => Ok(Source::Only(pid)),
                WindowSound::App => Err(ScreenError::OwnWindow),
                WindowSound::Closed => Err(ScreenError::WindowClosed),
                WindowSound::Unknown => Err(ScreenError::UnknownOwner),
            },
        }
    }
}

/// O som da tela saindo. Soltar desliga.
pub struct ScreenSound {
    _capture: Box<dyn Stream>,
}

impl ScreenSound {
    pub(crate) fn open(
        devices: &dyn Devices,
        source: Source,
        mut pipe: ScreenPipe,
    ) -> Result<Self, ScreenError> {
        devices
            .open_screen(source, Box::new(move |chunk, at| pipe.push(chunk, at)))
            .map(|capture| Self { _capture: capture })
            .map_err(ScreenError::NotSeparated)
    }
}

/// As vozes que saem daqui, pro vigia. Só uma captura por vez as ouve: a mais nova. Quando
/// ela começa, a de antes para, porque iria sem vigia.
#[derive(Clone)]
pub(crate) struct Voices {
    reader: Arc<Mutex<Reader>>,
    asked: Arc<AtomicU32>,
    turn: Arc<AtomicU32>,
}

impl Voices {
    pub fn new(reader: Reader) -> Self {
        Self {
            reader: Arc::new(Mutex::new(reader)),
            asked: Arc::default(),
            turn: Arc::default(),
        }
    }
}

/// O caminho de cada pedaço: vigia, volume, compressão e rede.
pub(crate) struct ScreenPipe {
    packer: Packer,
    watch: Watch,
    boost: Boost,
    voices: Voices,
    /// O número que quem chamou deu, pros avisos.
    share: u32,
    /// O número desta captura, e se ela já começou.
    number: u32,
    started: bool,
    send: Box<dyn FnMut(Packet) + Send>,
    events: Events,
    failing: bool,
    ended: bool,
    samples: Vec<f32>,
    mono: Vec<f32>,
}

impl ScreenPipe {
    pub fn new(
        share: u32,
        packer: Packer,
        voices: Voices,
        send: Box<dyn FnMut(Packet) + Send>,
        events: Events,
    ) -> Self {
        let number = voices.asked.fetch_add(1, Ordering::Relaxed) + 1;
        Self {
            share,
            number,
            started: false,
            packer,
            watch: Watch::new(),
            boost: Boost::new(),
            voices,
            send,
            events,
            failing: false,
            ended: false,
            samples: Vec::new(),
            mono: Vec::new(),
        }
    }

    /// Recebe 20 ms da captura. Devolve `false` quando ela não serve mais.
    fn push(&mut self, chunk: &[f32], at: u64) -> bool {
        if self.ended {
            return false;
        }
        // Antes de tomar a vez: uma captura que já nasce morta não para a que funciona.
        if chunk.is_empty() {
            return self.end(at, Some(Event::ScreenLost { share: self.share }));
        }
        if !std::mem::replace(&mut self.started, true) {
            self.voices.turn.fetch_max(self.number, Ordering::Relaxed);
            // O que tocou antes de compartilhar não interessa.
            let voices = self.voices.reader.lock();
            voices.unwrap_or_else(PoisonError::into_inner).clear();
        }
        if self.voices.turn.load(Ordering::Relaxed) != self.number {
            return self.end(at, None);
        }
        self.samples.clear();
        self.samples.extend_from_slice(chunk);
        self.mono.clear();
        let frames = self.samples.as_chunks::<CHANNELS>().0.iter();
        self.mono.extend(frames.map(|f| (f[0] + f[1]) / 2.0));

        self.hear_voices();
        if let Some(leak) = self.watch.screen(&self.mono, at) {
            return self.end(
                at,
                Some(Event::ScreenLeak {
                    share: self.share,
                    leak,
                }),
            );
        }
        // Depois do vigia: ele compara com o que o Windows deu.
        let (share, events) = (self.share, &mut self.events);
        self.boost.process(&mut self.samples, |news| {
            events(match news {
                News::Faint(faint) => Event::ScreenFaint { share, faint },
                News::Levels { got, sent } => Event::ScreenLevels { share, got, sent },
            });
        });
        self.pack(at, Air::ON);
        true
    }

    fn hear_voices(&mut self) {
        let mut voices = self
            .voices
            .reader
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut block = [0.0; BLOCK];
        while let Some(at) = voices.pop(&mut block) {
            self.watch.voices(&block, at);
        }
    }

    fn pack(&mut self, at: u64, air: Air) {
        let (send, failing) = (&mut self.send, &mut self.failing);
        let mut back = false;
        let result = self.packer.push(&self.samples, at, air, |packet| {
            back |= std::mem::take(failing);
            send(packet);
        });
        let share = self.share;
        if back {
            (self.events)(Event::ScreenEncodeBack { share });
        }
        if let Err(error) = result {
            if !std::mem::replace(failing, true) {
                (self.events)(Event::ScreenEncodeFailed { share, error });
            }
        }
    }

    /// Avisa quem ouve que acabou, com 20 ms de silêncio, e não manda mais nada.
    fn end(&mut self, at: u64, event: Option<Event>) -> bool {
        self.ended = true;
        self.samples.clear();
        self.samples.resize(CHUNK_FRAMES * CHANNELS, 0.0);
        let last = Air {
            heard: true,
            goes_on: false,
        };
        self.pack(at, last);
        if let Some(event) = event {
            (self.events)(event);
        }
        false
    }
}
