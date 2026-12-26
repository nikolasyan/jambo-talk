//! Mantém um aparelho aberto: o escolhido, ou o padrão do Windows enquanto ele não está.
//!
//! Há um para o microfone e um para a saída, cada um na sua thread, porque abrir um
//! aparelho pode levar segundos. Aqui fica só a decisão; a thread chama [`Keeper::tick`].

use std::sync::Arc;

use crate::{
    call::{Event, Why},
    device::{Choice, Device, DeviceError, DeviceId, Devices, Direction, Stream},
};

const SECOND: u64 = 1_000_000;

/// De quanto em quanto olhar a lista de aparelhos. Trocar é raro, e olhar custa pouco.
const LOOK_EVERY: u64 = 2 * SECOND;

/// Quem cai antes disto não chegou a funcionar. É mais do que a espera por um driver que
/// abre e não dá sinal.
const STEADY: u64 = 10 * SECOND;
/// Quem fica fora da lista por isto foi mesmo desligado: quando voltar, começa do zero.
const AWAY: u64 = 15 * SECOND;

/// Um driver travado prende uma thread a cada tentativa: insiste bem menos.
const STUCK_PAUSE: u64 = 300 * SECOND;

/// Abre um aparelho já ligado no resto do som. `true`: ele volta de uma queda, ou não abria,
/// e o microfone espera a pessoa pedir.
pub(crate) type Open =
    Box<dyn FnMut(&DeviceId, bool) -> Result<Box<dyn Stream>, DeviceError> + Send>;

/// A pausa dobra a cada falha seguida, de `first` até `most`.
fn pause(first: u64, times: u32, most: u64) -> u64 {
    (first << times.saturating_sub(1).min(9)).min(most)
}

struct Current {
    device: Device,
    stream: Box<dyn Stream>,
    opened_at: u64,
}

/// Um aparelho com defeito. A pausa é só dele: os outros continuam valendo.
struct Bad {
    id: DeviceId,
    /// Falhas seguidas.
    times: u32,
    /// Abriu e caiu logo, em vez de não abrir.
    fell: bool,
    error: DeviceError,
    again_at: u64,
    /// Desde quando está fora da lista.
    gone_at: Option<u64>,
}

pub(crate) struct Keeper {
    devices: Arc<dyn Devices>,
    direction: Direction,
    open: Open,
    /// Chamado assim que o aparelho para ou não abre, antes do aviso.
    stopped: Box<dyn Fn() + Send>,
    events: Arc<dyn Fn(Event) + Send + Sync>,

    /// `None` é pra ficar fechado.
    choice: Option<Choice>,
    /// O número do último pedido. Vai em cada aviso.
    ask: u32,
    current: Option<Current>,
    /// Quando olhar a lista, ou tentar abrir, de novo.
    next_at: u64,
    now: u64,
    /// Voltas seguidas sem nenhum aberto.
    tries: u32,
    /// O motivo que a pessoa já sabe.
    told: Option<DeviceError>,
    /// Já abriu alguma vez desde a escolha.
    worked: bool,
    bad: Vec<Bad>,
    blind: bool,
}

impl Keeper {
    pub fn new(
        devices: Arc<dyn Devices>,
        direction: Direction,
        open: Open,
        stopped: Box<dyn Fn() + Send>,
        events: Arc<dyn Fn(Event) + Send + Sync>,
    ) -> Self {
        Self {
            devices,
            direction,
            open,
            stopped,
            events,
            choice: None,
            ask: 0,
            current: None,
            next_at: 0,
            now: 0,
            tries: 0,
            told: None,
            worked: false,
            bad: Vec::new(),
            blind: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.current.is_some()
    }

    /// Troca de aparelho a pedido. Com um já aberto, se o novo falhar, o de antes continua
    /// e a escolha antiga também. `None` fecha.
    pub fn choose(&mut self, choice: Option<Choice>, ask: u32, now: u64) {
        self.ask = ask;
        self.now = now;
        self.bad.clear();
        let Some(new) = choice else {
            self.choice = None;
            self.current = None;
            return;
        };
        if self.current.is_none() {
            self.choice = Some(new);
            self.tries = 0;
            self.told = None;
            self.worked = false;
            self.next_at = now;
            return;
        }
        let wanted = self.look().and_then(|seen| match &new {
            Choice::Only(id) => seen.find(id).ok_or(DeviceError::Gone),
            Choice::Default => seen.default().ok_or(DeviceError::NoDevice),
        });
        match wanted.and_then(|device| self.switch(device, Why::Asked)) {
            Ok(()) => self.choice = Some(new),
            Err(error) => self.say(Event::Refused {
                direction: self.direction,
                ask: self.ask,
                why: Why::Asked,
                error,
            }),
        }
    }

    /// Chamado várias vezes por segundo.
    pub fn tick(&mut self, now: u64) {
        self.now = now;
        let Some(choice) = self.choice.clone() else {
            return;
        };
        if let Some(error) = self.current.as_ref().and_then(|c| c.stream.failure()) {
            self.lost(error, now);
        }
        if now < self.next_at {
            return;
        }
        self.next_at = now + LOOK_EVERY;
        if self.current.is_some() {
            self.follow(&choice, now);
        }
        // O que `follow` viu sumir já tenta outro neste passo.
        if self.current.is_none() {
            self.retry(&choice, now);
        }
    }

    fn say(&self, event: Event) {
        (self.events)(event);
    }

    fn look(&mut self) -> Result<Seen, DeviceError> {
        let seen = Seen {
            list: self.devices.list(self.direction)?,
            default: self.devices.default_id(self.direction)?,
        };
        let now = self.now;
        self.bad.retain_mut(|bad| {
            if seen.find(&bad.id).is_some() {
                bad.gone_at = None;
                return true;
            }
            now.saturating_sub(*bad.gone_at.get_or_insert(now)) < AWAY
        });
        Ok(seen)
    }

    /// O defeito dele, se ainda for cedo pra tentar.
    fn resting(&self, id: &DeviceId) -> Option<&Bad> {
        let bad = self.bad.iter().find(|bad| bad.id == *id)?;
        (self.now < bad.again_at).then_some(bad)
    }

    /// Anota que `id` falhou. Diz se o motivo é novo.
    fn mark(&mut self, id: &DeviceId, error: &DeviceError, fell: bool) -> bool {
        let at = self.bad.iter().position(|bad| bad.id == *id);
        let mut bad = at.map_or_else(
            || Bad {
                id: id.clone(),
                times: 0,
                fell,
                error: DeviceError::NoDevice,
                again_at: 0,
                gone_at: None,
            },
            |at| self.bad.swap_remove(at),
        );
        let new = bad.times == 0 || bad.error != *error;
        bad.times += 1;
        bad.fell = fell;
        bad.error = error.clone();
        bad.again_at = self.now
            + match error {
                DeviceError::NoAnswer if !fell => STUCK_PAUSE,
                // Uma queda só pode ser azar: tenta de novo na hora.
                _ if fell && bad.times == 1 => 0,
                _ if fell => pause(10 * SECOND, bad.times - 1, STUCK_PAUSE),
                // Com outro funcionando, não há pressa.
                _ if self.current.is_some() => pause(10 * SECOND, bad.times, STUCK_PAUSE),
                _ => pause(SECOND, bad.times, 30 * SECOND),
            };
        self.bad.push(bad);
        new
    }

    /// Abre `device` e só então solta o de antes.
    fn switch(&mut self, device: Device, why: Why) -> Result<(), DeviceError> {
        if self.current.as_ref().map(|c| &c.device.id) != Some(&device.id) {
            let waits = self.current.is_none() && (self.worked || self.told.is_some());
            let stream = (self.open)(&device.id, waits)?;
            self.current = Some(Current {
                device: device.clone(),
                stream,
                opened_at: self.now,
            });
        }
        // O que não abria agora abre. Quem abre e cai precisa durar, pra se provar.
        let open = self.current.as_ref().map(|c| &c.device.id);
        self.bad.retain(|bad| bad.fell || Some(&bad.id) != open);
        self.tries = 0;
        self.told = None;
        self.worked = true;
        self.say(Event::Opened {
            direction: self.direction,
            ask: self.ask,
            device,
            why,
        });
        Ok(())
    }

    fn lost(&mut self, error: DeviceError, now: u64) {
        let Some(current) = self.current.take() else {
            return;
        };
        (self.stopped)();
        // Só depois de calar: fechar pode demorar.
        let (device, opened_at) = (current.device, current.opened_at);
        let id = device.id.clone();
        drop(current.stream);
        self.say(Event::Lost {
            direction: self.direction,
            ask: self.ask,
            device,
            error: error.clone(),
        });
        self.tries = 0;
        self.next_at = now;
        if now.saturating_sub(opened_at) >= STEADY {
            self.bad.retain(|bad| bad.id != id);
        } else {
            self.mark(&id, &error, true);
        }
    }

    fn missing(&mut self, error: DeviceError) {
        if self.told.replace(error.clone()).as_ref() != Some(&error) {
            (self.stopped)();
            self.say(Event::Missing {
                direction: self.direction,
                ask: self.ask,
                error,
            });
        }
    }

    /// Sem nada aberto: tenta o escolhido e, se ele não estiver, o padrão.
    fn retry(&mut self, choice: &Choice, now: u64) {
        let Err(error) = self.open_any(choice) else {
            return;
        };
        self.tries += 1;
        if self.tries == 1 {
            self.next_at = now + SECOND;
        }
        // Logo depois de uma queda, o Windows leva um instante pra eleger outro.
        let known = self.bad.iter().any(|bad| bad.fell && bad.times > 1);
        if !self.worked || self.tries > 1 || known || error == DeviceError::NoAnswer {
            self.missing(error);
        }
    }

    fn open_any(&mut self, choice: &Choice) -> Result<(), DeviceError> {
        let seen = self.look()?;
        let again = self.worked;
        let why = |usual| if again { Why::Recovered } else { usual };
        let mut failed = None;
        if let Choice::Only(id) = choice {
            if let Some(device) = seen.find(id) {
                match self.attempt(device, why(Why::Asked)) {
                    Ok(()) => return Ok(()),
                    // Microfone ocupado ou bloqueado: a pessoa precisa saber desse. Já o que
                    // abre e cai não serve, e a saída é melhor tocar em outra do que em
                    // nenhuma.
                    Err((error, fell)) => {
                        let sure = error != DeviceError::Gone && !fell;
                        if self.direction == Direction::Input && sure {
                            return Err(error);
                        }
                        failed = Some(error);
                    }
                }
            }
        }
        let usual = match choice {
            Choice::Only(_) => Why::Fallback,
            Choice::Default => why(Why::Asked),
        };
        let device = match (seen.default(), choice) {
            // O padrão é o próprio escolhido, que acabou de falhar.
            (Some(device), Choice::Only(id)) if device.id == *id => None,
            (device, _) => device,
        };
        let device = device.ok_or(failed.unwrap_or(DeviceError::NoDevice))?;
        self.attempt(device, usual).map_err(|(error, _)| error)
    }

    /// Abre com nada aberto, se não for cedo demais. No erro, diz se ele abre e cai.
    fn attempt(&mut self, device: Device, why: Why) -> Result<(), (DeviceError, bool)> {
        if let Some(bad) = self.resting(&device.id) {
            return Err((bad.error.clone(), bad.fell));
        }
        let id = device.id.clone();
        self.switch(device, why).map_err(|error| {
            self.mark(&id, &error, false);
            (error, false)
        })
    }

    /// Com um aberto: volta pro escolhido se ele reapareceu, ou segue o padrão.
    fn follow(&mut self, choice: &Choice, now: u64) {
        let seen = match self.look() {
            Ok(seen) => seen,
            Err(error) => {
                if !std::mem::replace(&mut self.blind, true) {
                    self.say(Event::Blind {
                        direction: self.direction,
                        error,
                    });
                }
                return;
            }
        };
        self.blind = false;
        let Some(current) = self.current.as_ref() else {
            return;
        };
        let open = current.device.id.clone();
        // Sumiu da lista, e o aparelho ainda não avisou que caiu.
        if seen.find(&open).is_none() {
            self.lost(DeviceError::Gone, now);
            return;
        }
        if now.saturating_sub(current.opened_at) >= STEADY {
            self.bad.retain(|bad| bad.id != open);
        }
        let chosen = match choice {
            Choice::Only(id) => seen.find(id),
            Choice::Default => None,
        };
        // Um fone sem fio aparece na lista antes de estar pronto: insiste, com calma.
        let ready = |device: &Device| device.id == open || self.resting(&device.id).is_none();
        let (wanted, why) = match chosen.filter(ready) {
            Some(device) => (device, Why::Back),
            None => match seen.default().filter(ready) {
                Some(device) => (device, Why::DefaultMoved),
                None => return,
            },
        };
        if wanted.id == open {
            return;
        }
        let id = wanted.id.clone();
        if let Err(error) = self.switch(wanted, why) {
            if self.mark(&id, &error, false) {
                self.say(Event::Refused {
                    direction: self.direction,
                    ask: self.ask,
                    why,
                    error,
                });
            }
        }
    }
}

/// O que o Windows mostra agora.
struct Seen {
    list: Vec<Device>,
    default: Option<DeviceId>,
}

impl Seen {
    fn find(&self, id: &DeviceId) -> Option<Device> {
        self.list.iter().find(|d| d.id == *id).cloned()
    }

    fn default(&self) -> Option<Device> {
        self.find(self.default.as_ref()?)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        atomic::{AtomicU32, Ordering},
        Mutex,
    };

    use super::*;
    use crate::fake::FakeDevices;

    const INPUT: Direction = Direction::Input;

    struct Room {
        devices: FakeDevices,
        keeper: Keeper,
        events: Arc<Mutex<Vec<Event>>>,
        stops: Arc<AtomicU32>,
        now: u64,
    }

    impl Room {
        fn new(direction: Direction, ids: &[&str]) -> Self {
            let devices = FakeDevices::default();
            ids.iter().for_each(|id| devices.plug(direction, id));
            let events = Arc::new(Mutex::new(Vec::new()));
            let stops = Arc::new(AtomicU32::new(0));
            let (all, seen, count) = (devices.clone(), events.clone(), stops.clone());
            let keeper = Keeper::new(
                Arc::new(devices.clone()),
                direction,
                Box::new(move |id, _| all.open_input(id, Box::new(|_, _| {}))),
                Box::new(move || {
                    count.fetch_add(1, Ordering::Relaxed);
                }),
                Arc::new(move |event| seen.lock().unwrap().push(event)),
            );
            Self {
                devices,
                keeper,
                events,
                stops,
                now: 0,
            }
        }

        fn choose(&mut self, choice: Choice) -> Vec<String> {
            self.keeper.choose(Some(choice), 1, self.now);
            self.wait(0.0)
        }

        /// Deixa o tempo passar e conta o que foi avisado.
        fn wait(&mut self, seconds: f32) -> Vec<String> {
            let end = self.now + (seconds * SECOND as f32) as u64;
            loop {
                self.keeper.tick(self.now);
                if self.now >= end {
                    break;
                }
                self.now += SECOND / 10;
            }
            let all = std::mem::take(&mut *self.events.lock().unwrap());
            all.iter().map(short).collect()
        }

        fn stops(&self) -> u32 {
            self.stops.load(Ordering::Relaxed)
        }
    }

    fn short(event: &Event) -> String {
        match event {
            Event::Opened { device, why, .. } => format!("abriu {} {why:?}", device.id.0),
            Event::Lost { device, .. } => format!("caiu {}", device.id.0),
            Event::Refused { error, .. } => format!("recusou {error:?}"),
            Event::Missing { error, .. } => format!("sem nenhum {error:?}"),
            other => format!("{other:?}"),
        }
    }

    fn only(id: &str) -> Choice {
        Choice::Only(DeviceId(id.into()))
    }

    #[test]
    fn segue_o_padrao_do_windows() {
        let mut room = Room::new(INPUT, &["a", "b"]);
        assert_eq!(room.choose(Choice::Default), ["abriu a Asked"]);
        assert!(room.wait(10.0).is_empty());
        room.devices.set_default(INPUT, "b");
        assert_eq!(room.wait(3.0), ["abriu b DefaultMoved"]);
        assert_eq!(room.devices.open(), ["b"]);
        assert_eq!(room.stops(), 0);
    }

    #[test]
    fn o_escolhido_some_e_volta_quando_reaparece() {
        let mut room = Room::new(INPUT, &["a", "b"]);
        assert_eq!(room.choose(only("b")), ["abriu b Asked"]);
        // Com um escolhido, a troca do padrão não importa.
        room.devices.plug(INPUT, "c");
        room.devices.set_default(INPUT, "c");
        assert!(room.wait(5.0).is_empty());
        room.devices.unplug("b");
        assert_eq!(room.wait(0.2), ["caiu b", "abriu c Fallback"]);
        assert_eq!(room.stops(), 1);
        room.devices.plug(INPUT, "b");
        assert_eq!(room.wait(3.0), ["abriu b Back"]);
        assert_eq!(room.devices.open(), ["b"]);
    }

    #[test]
    fn escolhido_que_nao_esta_conectado_vira_o_padrao() {
        let mut room = Room::new(INPUT, &["a"]);
        assert_eq!(room.choose(only("x")), ["abriu a Fallback"]);
    }

    #[test]
    fn se_o_novo_falhar_o_de_antes_continua() {
        let mut room = Room::new(INPUT, &["a", "b"]);
        room.choose(Choice::Default);
        room.devices.refuse("b", Some(DeviceError::Busy));
        assert_eq!(room.choose(only("b")), ["recusou Busy"]);
        assert_eq!(room.choose(only("x")), ["recusou Gone"]);
        assert_eq!(room.devices.open(), ["a"]);
        // A escolha antiga também continua: não fica tentando o que falhou.
        assert!(room.wait(60.0).is_empty());
        // Na troca sozinha, avisa uma vez só.
        room.devices.set_default(INPUT, "b");
        assert_eq!(room.wait(60.0), ["recusou Busy"]);
        room.devices.refuse("b", None);
        assert_eq!(room.choose(only("b")), ["abriu b Asked"]);
    }

    #[test]
    fn cada_motivo_de_nao_abrir_chega_inteiro_e_uma_vez_so() {
        for error in [DeviceError::Busy, DeviceError::Blocked] {
            let mut room = Room::new(INPUT, &["a", "b"]);
            room.devices.refuse("a", Some(error.clone()));
            assert_eq!(room.choose(only("a")), [format!("sem nenhum {error:?}")]);
            assert!(room.wait(100.0).is_empty());
            assert!(room.stops() > 0);
            room.devices.refuse("a", None);
            assert_eq!(room.wait(31.0), ["abriu a Asked"]);
        }
        // Já a saída vai pra outra.
        let mut room = Room::new(Direction::Output, &["a", "b"]);
        room.devices.refuse("b", Some(DeviceError::Busy));
        assert_eq!(room.choose(only("b")), ["abriu a Fallback"]);
    }

    #[test]
    fn sem_nenhum_aparelho_avisa_e_abre_o_primeiro_que_aparecer() {
        let mut room = Room::new(INPUT, &[]);
        assert_eq!(room.choose(Choice::Default), ["sem nenhum NoDevice"]);
        assert!(room.wait(60.0).is_empty());
        room.devices.plug(INPUT, "a");
        assert_eq!(room.wait(31.0), ["abriu a Asked"]);
        room.devices.unplug("a");
        // Espera um instante antes de dizer que não há outro.
        assert_eq!(room.wait(0.5), ["caiu a"]);
        assert_eq!(room.wait(1.0), ["sem nenhum NoDevice"]);
    }

    #[test]
    fn aparelho_que_cai_toda_hora_para_de_ser_insistido() {
        let mut room = Room::new(INPUT, &["a"]);
        room.choose(Choice::Default);
        let drop_it = |room: &mut Room| {
            room.devices.unplug("a");
            room.devices.plug(INPUT, "a");
            room.wait(0.0)
        };
        assert_eq!(drop_it(&mut room), ["caiu a", "abriu a Recovered"]);
        room.wait(1.0);
        assert_eq!(drop_it(&mut room), ["caiu a", "sem nenhum Gone"]);
        assert!(room.wait(9.0).is_empty());
        assert_eq!(room.wait(3.0), ["abriu a Recovered"]);
    }

    #[test]
    fn driver_que_abre_e_nao_da_sinal_e_insistido_cada_vez_menos() {
        let mut room = Room::new(INPUT, &["a"]);
        room.choose(Choice::Default);
        let mut told = Vec::new();
        for _ in 0..60 {
            told.extend(room.wait(5.0));
            room.devices.unplug("a");
            room.devices.plug(INPUT, "a");
        }
        assert!((4..=20).contains(&told.len()), "{told:?}");
    }

    #[test]
    fn o_escolhido_que_volta_sem_estar_pronto_e_tentado_de_novo() {
        let mut room = Room::new(INPUT, &["a", "fone"]);
        room.choose(only("fone"));
        room.wait(20.0);
        room.devices.unplug("fone");
        assert_eq!(room.wait(3.0), ["caiu fone", "abriu a Fallback"]);
        room.devices.refuse("fone", Some(DeviceError::Busy));
        room.devices.plug(INPUT, "fone");
        assert_eq!(room.wait(5.0), ["recusou Busy"]);
        room.devices.refuse("fone", None);
        assert_eq!(room.wait(12.0), ["abriu fone Back"]);
    }

    #[test]
    fn se_o_motivo_muda_a_pessoa_fica_sabendo() {
        let mut room = Room::new(INPUT, &[]);
        assert_eq!(room.choose(Choice::Default), ["sem nenhum NoDevice"]);
        room.devices.refuse("a", Some(DeviceError::Blocked));
        room.devices.plug(INPUT, "a");
        assert_eq!(room.wait(60.0), ["sem nenhum Blocked"]);
    }

    #[test]
    fn o_escolhido_que_abre_e_cai_da_lugar_ao_padrao() {
        for direction in [INPUT, Direction::Output] {
            let mut room = Room::new(direction, &["bom", "ruim"]);
            room.choose(only("ruim"));
            let mut silent = 0;
            for tenth in 0..6_000 {
                room.wait(0.1);
                silent += u32::from(room.devices.open().is_empty());
                let opened = room.keeper.current.as_ref().map(|c| c.opened_at);
                let old = opened.is_some_and(|at| room.now - at > 5 * SECOND);
                if tenth % 10 == 0 && old && room.devices.open() == ["ruim"] {
                    room.devices.drop_open("ruim");
                }
            }
            assert!(silent < 30, "{} s sem nada aberto", silent / 10);
        }
    }

    #[test]
    fn aparelho_novo_vale_na_hora_mesmo_com_outro_em_pausa() {
        for error in [DeviceError::NoAnswer, DeviceError::Busy] {
            let mut room = Room::new(INPUT, &["ruim"]);
            room.devices.refuse("ruim", Some(error));
            room.choose(Choice::Default);
            room.wait(100.0);
            room.devices.plug(INPUT, "novo");
            room.devices.set_default(INPUT, "novo");
            assert_eq!(room.wait(2.5), ["abriu novo Asked"]);
        }
    }

    #[test]
    fn o_que_pisca_na_lista_nao_enche_de_avisos_e_motivo_novo_avisa() {
        let mut room = Room::new(INPUT, &["a"]);
        room.choose(only("fone"));
        room.devices.refuse("fone", Some(DeviceError::Busy));
        let mut told = Vec::new();
        for _ in 0..10 {
            room.devices.plug(INPUT, "fone");
            told.extend(room.wait(3.0));
            room.devices.unplug("fone");
            told.extend(room.wait(3.0));
        }
        assert_eq!(told, ["recusou Busy"]);
        room.devices.plug(INPUT, "fone");
        room.devices
            .refuse("fone", Some(DeviceError::ServiceStopped));
        assert_eq!(room.wait(310.0), ["recusou ServiceStopped"]);
    }

    #[test]
    fn fechar_fecha_e_nao_volta_sozinho() {
        let mut room = Room::new(INPUT, &["a"]);
        room.choose(Choice::Default);
        room.keeper.choose(None, 2, room.now);
        assert!(room.wait(10.0).is_empty());
        assert!(room.devices.open().is_empty());
    }
}
