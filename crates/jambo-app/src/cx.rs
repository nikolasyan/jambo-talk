//! O que toda parte das regras usa: a hora de agora, os ajustes, os avisos e a fila do que
//! fazer.

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use crate::{
    io::{Effect, Sound, Ticket},
    problems::{Alerts, ProblemId},
    settings::{Devices, Saved},
};

/// Teto da espera pelo fim de um aviso do canal.
///
/// A ordem importa: entrando, o aviso toca e só depois você é ouvido, senão ele iria pros
/// amigos pelo microfone. Saindo, o microfone é calado na hora e só fecha depois do aviso:
/// assim, voltar logo aproveita o que está aberto (ADR 0013).
const CHIME_CAP: Duration = Duration::from_millis(3_100);

/// O teto quando o som de entrada é um que o grupo escolheu. Ele pode ter 3 s, e ninguém ficaria
/// calado tudo isso: o que ainda tocar vaza pouco, porque o eco é tirado.
const LONG_CAP: Duration = Duration::from_secs(1);

/// Um som que não conta que acabou em tanto tempo não tocou.
const SOUND_WAIT: Duration = Duration::from_secs(10);

/// Quanto os ajustes esperam parados antes de ir pro disco: arrastar um volume muda dezenas de
/// vezes por segundo.
const SAVE_AFTER: Duration = Duration::from_millis(500);
/// Quanto esperar a resposta da gravação.
const SAVE_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
pub(crate) struct Cx {
    pub now: Duration,
    pub out: Vec<Effect>,
    pub alerts: Alerts,
    /// Os avisos mostrados por `tell`, até o problema acabar.
    lasting: BTreeSet<ProblemId>,
    pub saved: Saved,
    pub devices: Devices,
    /// Os ajustes mudaram e ainda não foram gravados.
    pub unsaved: bool,
    save_at: Option<Duration>,
    /// A gravação que ainda não foi respondida.
    saving: Option<Duration>,
    /// Os sons que ainda não contaram que acabaram, e até quando esperar.
    playing: BTreeMap<Ticket, Duration>,
    last_ticket: Ticket,
}

/// Espera por um som que está tocando.
#[derive(Debug, Clone, Copy)]
pub(crate) struct SoundWait {
    pub ticket: Ticket,
    pub until: Duration,
}

impl Cx {
    pub fn ticket(&mut self) -> Ticket {
        self.last_ticket += 1;
        self.last_ticket
    }

    pub fn send(&mut self, effect: Effect) {
        self.out.push(effect);
    }

    pub fn show(&mut self, id: ProblemId) {
        self.alerts.show(id, self.now);
    }

    /// Mostra o aviso enquanto o problema dura. Só tira o que ele mesmo mostrou: as telas e o
    /// programa podem ter contado o mesmo problema por outro caminho.
    pub fn tell(&mut self, id: ProblemId, on: bool) {
        if on {
            self.lasting.insert(id);
            self.show(id);
        } else if self.lasting.remove(&id) {
            self.alerts.solved(id);
        }
    }

    /// Mostra ou tira o aviso, conforme deu certo.
    pub fn outcome(&mut self, id: ProblemId, result: Result<(), String>) {
        match result {
            Ok(()) => self.alerts.solved(id),
            Err(err) => {
                tracing::warn!("{id:?}: {err}");
                self.show(id);
            }
        }
    }

    pub fn play(&mut self, sound: Sound) -> SoundWait {
        let volume = match sound {
            Sound::Entered | Sound::Left => self.saved.prefs.channel_volume,
            _ => 1.0,
        };
        self.play_at(sound, volume)
    }

    /// Na saída de sempre, nesse volume.
    pub fn play_at(&mut self, sound: Sound, volume: f32) -> SoundWait {
        let speaker = self.saved.prefs.speaker_id.clone();
        self.play_on(sound, speaker, volume)
    }

    /// Um som de entrada que o grupo escolheu pode ter 3 s: o microfone não espera tudo isso.
    pub fn no_longer(&self, wait: SoundWait) -> SoundWait {
        SoundWait {
            until: self.now + LONG_CAP,
            ..wait
        }
    }

    pub fn play_on(&mut self, sound: Sound, speaker: Option<String>, volume: f32) -> SoundWait {
        let ticket = self.ticket();
        self.playing.insert(ticket, self.now + SOUND_WAIT);
        self.send(Effect::Play {
            ticket,
            sound,
            speaker,
            volume,
        });
        SoundWait {
            ticket,
            until: self.now + CHIME_CAP,
        }
    }

    /// Esse som acabou. Devolve se ainda se esperava por ele.
    pub fn played(&mut self, ticket: Ticket) -> bool {
        self.playing.remove(&ticket).is_some()
    }

    /// Um som que passou do prazo sem responder.
    pub fn late_sound(&self) -> Option<Ticket> {
        let mut playing = self.playing.iter();
        playing
            .find(|(_, until)| **until <= self.now)
            .map(|(t, _)| *t)
    }

    /// Grava os ajustes, se mudaram e já pararam de mudar. Com `now`, grava já.
    pub fn save(&mut self, now: bool) {
        if std::mem::take(&mut self.unsaved) {
            self.save_at = Some(self.now + SAVE_AFTER);
        }
        if self.save_at.take_if(|at| now || *at <= self.now).is_some() {
            self.saving = Some(self.now + SAVE_WAIT);
            self.send(Effect::SaveSettings(Box::new(self.saved.clone())));
        }
        if self.saving.is_some_and(|until| until <= self.now) {
            self.save_done(Err("não respondeu".into()));
        }
    }

    /// A gravação respondeu.
    pub fn save_done(&mut self, result: Result<(), String>) {
        self.saving = None;
        self.outcome(ProblemId::SettingsUnsaved, result);
    }

    pub fn wakes(&self) -> impl Iterator<Item = Duration> + '_ {
        let waits = [self.save_at, self.saving].into_iter().flatten();
        waits.chain(self.playing.values().copied())
    }

    pub fn speaker_missing(&self) -> bool {
        let chosen = self.saved.prefs.speaker_id.as_deref();
        self.devices.speaker_missing(chosen)
    }
}
