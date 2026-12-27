//! O som: microfone e saída da chamada, o microfone em teste, os sons curtos e a lista de
//! aparelhos. Os pedidos vão direto pro `jambo-media`, que não prende quem chama; o que ele
//! avisa vira `Event`.

use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
    },
    time::Duration,
};

use jambo_app::{
    problems::ProblemId,
    settings::{Denoise, Device, Echo, MySounds},
    DeviceError, DeviceEvent, Event, MicTune, OpenedBy, Silence, Sound as Tone, SoundOf, Ticket,
    Whose,
};
use jambo_core::{
    sounds::{self, Which},
    Blob,
};
use jambo_media::{
    apart::{MicTest, OneShot},
    call::{self, Parts, Sound, Why},
    clock::Clock,
    codec::Codec,
    device::{self, Choice, DeviceId, Devices, Direction},
    mic::{EchoMode, MicControl, NoiseMode, Steps},
};

use crate::{jobs::aside, mail::Mail, net::Net, tones};

/// De quanto em quanto o teste de microfone conta o nível.
const LEVEL_EVERY: Duration = Duration::from_millis(50);

/// O que muda entre o programa de verdade e os testes.
#[derive(Clone)]
pub struct Kit {
    pub devices: Arc<dyn Devices>,
    pub codec: Arc<dyn Codec>,
    pub clock: Arc<dyn Clock>,
    /// O tratamento da voz: um pra chamada, outro pra cada teste.
    pub steps: fn() -> Steps,
}

/// O de verdade.
#[cfg(windows)]
pub fn windows() -> Kit {
    Kit {
        devices: Arc::new(jambo_media::wasapi::Wasapi),
        codec: Arc::new(jambo_media::opus::Opus),
        clock: Arc::new(jambo_media::clock::SystemClock),
        steps: jambo_media::clean::steps,
    }
}

pub struct Audio {
    kit: Kit,
    sound: Arc<Sound>,
    desk: Arc<Desk>,
    test: Mutex<Option<Testing>>,
    /// Há microfone ou saída da chamada pedidos.
    asked: [AtomicBool; 2],
}

/// O microfone em teste agora.
struct Testing {
    ticket: Ticket,
    control: Arc<MicControl>,
    stop: Arc<AtomicBool>,
}

impl Drop for Testing {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Audio {
    /// Liga as threads da voz. Aparelho nenhum abre ainda.
    pub fn start(kit: Kit, net: Net, mail: Mail) -> Result<Self, String> {
        let desk = Arc::new(Desk {
            mail,
            devices: kit.devices.clone(),
            speaker: Mutex::default(),
            playing: Mutex::default(),
            ready: Mutex::default(),
            chosen: Mutex::default(),
            on_silenced: OnceLock::new(),
        });
        let parts = Parts {
            devices: kit.devices.clone(),
            codec: kit.codec.clone(),
            clock: kit.clock.clone(),
            steps: (kit.steps)(),
        };
        let mic = Arc::new(OnceLock::<Arc<MicControl>>::new());
        let level = mic.clone();
        let theirs = desk.clone();
        let sound = Sound::start(
            parts,
            move |packet| {
                let level = level.get().map_or(0.0, |mic| mic.level());
                net.sound(SoundOf::Voice, packet.time, level, packet.last, packet.data);
            },
            move |event| theirs.heard(event),
        )
        .map_err(|e| e.to_string())?;
        let _ = mic.set(sound.mic().clone());
        Ok(Self {
            kit,
            sound: Arc::new(sound),
            desk,
            test: Mutex::default(),
            asked: Default::default(),
        })
    }

    /// Pra quem põe gente na mistura e pra quem manda o som da tela.
    pub fn sound(&self) -> &Arc<Sound> {
        &self.sound
    }

    /// O som desta tela não sai mais: quem segura ele tem que soltar.
    pub fn on_screen_silenced(&self, act: impl Fn(Ticket, Silence) + Send + Sync + 'static) {
        let _ = self.desk.on_silenced.set(Box::new(act));
    }

    /// Há chamada: vale contar a altura das vozes.
    pub fn is_on(&self) -> bool {
        self.asked.iter().any(|asked| asked.load(Ordering::Relaxed))
    }

    /// A altura do seu microfone já limpo, em dB.
    pub fn level(&self) -> f32 {
        self.sound.mic().level()
    }

    pub fn open_mic(&self, device: Option<String>, ask: u32) {
        self.asked[0].store(true, Ordering::Relaxed);
        self.sound.set_input(Some(choice(device)), ask);
    }

    pub fn close_mic(&self, ask: u32) {
        self.asked[0].store(false, Ordering::Relaxed);
        self.sound.set_input(None, ask);
    }

    pub fn tune_mic(&self, tune: MicTune) {
        apply(self.sound.mic(), tune);
    }

    pub fn transmit(&self, on: bool) {
        self.sound.mic().set_muted(!on);
    }

    pub fn resume_mic(&self) {
        self.sound.mic().resume();
    }

    pub fn open_speaker(&self, device: Option<String>, ask: u32) {
        self.asked[1].store(true, Ordering::Relaxed);
        lock(&self.desk.speaker).asked = device.clone();
        self.sound.set_output(Some(choice(device)), ask);
    }

    /// Solta microfone e saída, os da chamada e os de fora dela: o app está caindo, e não pode
    /// ficar ouvindo ninguém atrás de uma caixa de aviso.
    pub fn shut(&self) {
        // Ninguém mais espera a resposta: o número não importa.
        self.close_mic(0);
        *lock(&self.test) = None;
        self.close_speaker(0);
        // Fora da lista antes de soltar: o fim de cada som também mexe nela.
        let playing = std::mem::take(&mut *lock(&self.desk.playing));
        drop(playing);
    }

    pub fn close_speaker(&self, ask: u32) {
        self.asked[1].store(false, Ordering::Relaxed);
        lock(&self.desk.speaker).open = None;
        self.sound.set_output(None, ask);
    }

    pub fn silence(&self, on: bool) {
        self.sound.set_silenced(on);
    }

    /// Só há um microfone em teste: abrir outro fecha o de antes.
    pub fn open_test(&self, ticket: Ticket, device: Option<String>, tune: MicTune) {
        let testing = Testing {
            ticket,
            control: Arc::new(MicControl::default()),
            stop: Arc::default(),
        };
        apply(&testing.control, tune);
        let (kit, mail) = (self.kit.clone(), self.desk.mail.clone());
        let (control, stop) = (testing.control.clone(), testing.stop.clone());
        *lock(&self.test) = Some(testing);
        let started = aside("teste-do-microfone", move || {
            test(&kit, &mail, ticket, device, control, &stop);
        });
        if let Err(err) = started {
            self.desk.mail.event(Event::MicTestOpened {
                ticket,
                result: Err(DeviceError::Other(err)),
            });
        }
    }

    pub fn tune_test(&self, ticket: Ticket, tune: MicTune) {
        if let Some(test) = lock(&self.test).as_ref().filter(|t| t.ticket == ticket) {
            apply(&test.control, tune);
        }
    }

    pub fn close_test(&self, ticket: Ticket) {
        lock(&self.test).take_if(|test| test.ticket == ticket);
    }

    /// Os sons de entrada e saída escolhidos. Abrir eles leva uns milissegundos: o trabalho
    /// devolvido é pra rodar fora da thread das telas, na ordem.
    pub fn chosen_sounds(
        &self,
        mine: MySounds,
        enter: Option<Blob>,
        leave: Option<Blob>,
        on: bool,
    ) -> impl FnOnce() + Send + 'static {
        let desk = self.desk.clone();
        lock(&desk.chosen).group_on = on;
        move || {
            let mine = Pair {
                enter: mine.enter.and_then(open),
                leave: mine.leave.and_then(open),
            };
            let group = Pair {
                enter: enter.and_then(open),
                leave: leave.and_then(open),
            };
            let mut chosen = lock(&desk.chosen);
            (chosen.mine, chosen.group) = (mine, group);
        }
    }

    pub fn play(&self, ticket: Ticket, tone: Tone, speaker: Option<String>, volume: f32) {
        let samples = at_volume(self.desk.samples(tone), volume);
        let number = ticket as u32;
        let in_call = lock(&self.desk.speaker).suits(tone, speaker.as_deref());
        // Fora da lista, o fim do que foi cortado não toca por fora.
        let cut: Vec<_> = {
            let mut playing = lock(&self.desk.playing);
            let cut = playing.extract_if(|_, old| tones::cuts(tone, old.tone));
            let cut = cut.collect();
            let new = Playing {
                ticket,
                tone,
                speaker: speaker.clone(),
                samples: samples.clone(),
                _hand: None,
            };
            playing.insert(number, new);
            cut
        };
        for (number, old) in cut {
            self.sound.cut(number);
            self.desk.done(old.ticket, Ok(()));
        }
        if !in_call || !self.sound.play(number, samples) {
            self.desk.play_apart(number);
        }
    }
}

/// O som mais alto ou mais baixo. O guardado fica como é.
fn at_volume(samples: Arc<[f32]>, volume: f32) -> Arc<[f32]> {
    if volume == 1.0 {
        return samples;
    }
    samples.iter().map(|s| s * volume).collect()
}

/// Um som escolhido pronto pra tocar. Sem conseguir, fica o seguinte: o do grupo ou o do app.
fn open(data: Blob) -> Option<Arc<[f32]>> {
    let packets = sounds::packets(&data);
    let samples = packets.map(jambo_media::clip::decode);
    match samples {
        Some(Ok(samples)) => Some(samples),
        Some(Err(err)) => {
            tracing::warn!("um som de entrada ou saída não abriu, e fica o seguinte: {err}");
            None
        }
        None => {
            tracing::warn!("um som de entrada ou saída está quebrado, e fica o seguinte");
            None
        }
    }
}

/// Os microfones ou as saídas de som. `None` se não deu pra listar.
pub fn list(devices: &dyn Devices, direction: Direction) -> Option<Vec<Device>> {
    let found = devices.list(direction).map_err(|err| {
        tracing::warn!("não consegui listar os aparelhos ({direction:?}): {err}");
    });
    let found = found.ok()?.into_iter().map(|d| Device {
        id: d.id.0,
        name: d.name,
    });
    Some(found.collect())
}

fn choice(id: Option<String>) -> Choice {
    id.map_or(Choice::Default, |id| Choice::Only(DeviceId(id)))
}

fn apply(mic: &MicControl, tune: MicTune) {
    mic.set_volume(tune.volume);
    mic.set_noise(match tune.noise {
        None => NoiseMode::Off,
        Some(Denoise::Suave) => NoiseMode::Light,
        Some(Denoise::Padrao) => NoiseMode::Standard,
        Some(Denoise::Forte) => NoiseMode::Strong,
    });
    mic.set_gate(tune.gate);
    mic.set_echo(match tune.echo {
        Echo::Automatico => EchoMode::Auto,
        Echo::Sempre => EchoMode::Always,
        Echo::Nunca => EchoMode::Never,
    });
}

fn error(error: device::DeviceError) -> DeviceError {
    use device::DeviceError as Theirs;
    match error {
        Theirs::NoDevice => DeviceError::NoDevice,
        Theirs::Gone => DeviceError::Gone,
        Theirs::Busy => DeviceError::Busy,
        Theirs::Blocked => DeviceError::Blocked,
        Theirs::ServiceStopped => DeviceError::ServiceStopped,
        Theirs::NoAnswer => DeviceError::NoAnswer,
        Theirs::Other(text) => DeviceError::Other(text),
    }
}

fn opened_by(why: Why) -> OpenedBy {
    match why {
        Why::Asked => OpenedBy::Asked,
        Why::Fallback => OpenedBy::Fallback,
        Why::Back => OpenedBy::Back,
        Why::DefaultMoved => OpenedBy::DefaultMoved,
        Why::Recovered => OpenedBy::Recovered,
    }
}

/// A vida inteira de um teste de microfone, na thread dele.
fn test(
    kit: &Kit,
    mail: &Mail,
    ticket: Ticket,
    device: Option<String>,
    control: Arc<MicControl>,
    stop: &AtomicBool,
) {
    let device = device.map(DeviceId);
    let steps = (kit.steps)();
    let clock = kit.clock.clone();
    let opened = MicTest::open(&*kit.devices, clock, steps, control, device.as_ref());
    // Responde mesmo se já desistiram: o número diz de quem é.
    let test = match opened {
        Ok(test) => {
            let result = Ok(test.device().name.clone());
            mail.event(Event::MicTestOpened { ticket, result });
            test
        }
        Err(err) => {
            let result = Err(error(err));
            return mail.event(Event::MicTestOpened { ticket, result });
        }
    };
    while !stop.load(Ordering::Relaxed) {
        if let Some(err) = test.failure() {
            let error = error(err);
            return mail.event(Event::MicTestLost { ticket, error });
        }
        mail.event(Event::MicTestLevel(test.level()));
        std::thread::sleep(LEVEL_EVERY);
    }
}

/// A saída da chamada.
#[derive(Default)]
struct Speaker {
    asked: Option<String>,
    open: Option<String>,
}

impl Speaker {
    /// Dá pra tocar por ela? O teste só vale na saída que a pessoa quer testar.
    fn suits(&self, tone: Tone, wanted: Option<&str>) -> bool {
        match (&self.open, wanted) {
            (None, _) => false,
            (Some(_), _) if tone != Tone::Test => true,
            (Some(open), Some(wanted)) => open == wanted,
            (Some(_), None) => self.asked.is_none(),
        }
    }
}

#[derive(Default)]
struct Pair {
    enter: Option<Arc<[f32]>>,
    leave: Option<Arc<[f32]>>,
}

impl Pair {
    fn of(&self, which: Which) -> Option<Arc<[f32]>> {
        match which {
            Which::Enter => self.enter.clone(),
            Which::Leave => self.leave.clone(),
        }
    }
}

/// Os sons de entrada e saída escolhidos.
#[derive(Default)]
struct Chosen {
    /// Só deste PC. Valem mais que os do grupo.
    mine: Pair,
    group: Pair,
    /// A pessoa quer ouvir os do grupo nos avisos.
    group_on: bool,
}

impl Chosen {
    /// O escolhido pra este aviso. `None` é o do app.
    fn of(&self, tone: Tone) -> Option<Arc<[f32]>> {
        let which = match tone {
            Tone::Entered => Which::Enter,
            Tone::Left => Which::Leave,
            Tone::Hear(Some(Whose::Mine), which) => return self.mine.of(which),
            Tone::Hear(Some(Whose::Group), which) => return self.group.of(which),
            _ => return None,
        };
        let group = || self.group.of(which).filter(|_| self.group_on);
        self.mine.of(which).or_else(group)
    }
}

/// Um som curto que ainda não acabou.
struct Playing {
    ticket: Ticket,
    tone: Tone,
    speaker: Option<String>,
    samples: Arc<[f32]>,
    /// Só fora da chamada. Soltar corta.
    _hand: Option<OneShot>,
}

/// O que os avisos do `jambo-media` mexem, de qualquer thread.
struct Desk {
    mail: Mail,
    devices: Arc<dyn Devices>,
    speaker: Mutex<Speaker>,
    playing: Mutex<HashMap<u32, Playing>>,
    /// Os sons já desenhados.
    ready: Mutex<Vec<(Tone, Arc<[f32]>)>>,
    chosen: Mutex<Chosen>,
    on_silenced: OnceLock<Box<dyn Fn(Ticket, Silence) + Send + Sync>>,
}

impl Desk {
    fn samples(&self, tone: Tone) -> Arc<[f32]> {
        if let Some(samples) = lock(&self.chosen).of(tone) {
            return samples;
        }
        let mut ready = lock(&self.ready);
        if let Some((_, samples)) = ready.iter().find(|(t, _)| *t == tone) {
            return samples.clone();
        }
        let samples = tones::render(tone);
        ready.push((tone, samples.clone()));
        samples
    }

    fn done(&self, ticket: Ticket, result: Result<(), String>) {
        self.mail.event(Event::SoundDone { ticket, result });
    }

    fn finish(&self, number: u32, result: Result<(), String>) {
        // Sem ele na lista, outro já o cortou, e a resposta já foi.
        let ended = lock(&self.playing).remove(&number);
        if let Some(ended) = ended {
            self.done(ended.ticket, result);
        }
    }

    /// Fora da chamada: numa saída aberta só pra isto.
    fn play_apart(self: &Arc<Self>, number: u32) {
        let speaker = match lock(&self.playing).get(&number) {
            Some(playing) => playing.speaker.clone(),
            None => return,
        };
        self.shoot(number, choice(speaker));
    }

    fn shoot(self: &Arc<Self>, number: u32, at: Choice) {
        let Some((samples, tone)) =
            (lock(&self.playing).get(&number)).map(|p| (p.samples.clone(), p.tone))
        else {
            return;
        };
        let desk = self.clone();
        let chosen = matches!(at, Choice::Only(_));
        let shot = OneShot::play(self.devices.clone(), at, samples, move |result| {
            match result {
                // A escolhida não está ligada: vai na padrão. No teste, isso é a resposta.
                Err(device::DeviceError::Gone) if chosen && tone != Tone::Test => {
                    desk.shoot(number, Choice::Default);
                }
                result => desk.finish(number, result.map_err(|e| e.to_string())),
            }
        });
        match shot {
            // Se já acabou ou foi cortado, a mão cai aqui mesmo.
            Ok(hand) => {
                if let Some(playing) = lock(&self.playing).get_mut(&number) {
                    playing._hand = Some(hand);
                }
            }
            Err(err) => self.finish(number, Err(err)),
        }
    }

    fn device(&self, direction: Direction, event: DeviceEvent) {
        self.mail.event(match direction {
            Direction::Input => Event::Mic(event),
            Direction::Output => Event::Speaker(event),
        });
    }

    fn speaker_open(&self, direction: Direction, open: Option<String>) {
        if direction == Direction::Output {
            lock(&self.speaker).open = open;
        }
    }

    fn silenced(&self, share: u32, why: Silence) {
        let ticket = Ticket::from(share);
        if let Some(act) = self.on_silenced.get() {
            act(ticket, why);
        }
        self.mail.event(Event::ScreenSilenced { ticket, why });
    }

    fn heard(self: &Arc<Self>, event: call::Event) {
        use call::Event as Heard;
        match event {
            Heard::Opened {
                direction,
                ask,
                device,
                why,
            } => {
                self.speaker_open(direction, Some(device.id.0));
                let (name, by) = (device.name, opened_by(why));
                self.device(direction, DeviceEvent::Opened { ask, name, by });
            }
            Heard::Refused {
                direction,
                ask,
                why,
                error: err,
            } => {
                let (by, error) = (opened_by(why), error(err));
                self.device(direction, DeviceEvent::Refused { ask, by, error });
            }
            Heard::Lost {
                direction,
                ask,
                device,
                error: err,
            } => {
                self.speaker_open(direction, None);
                let (name, error) = (device.name, error(err));
                self.device(direction, DeviceEvent::Lost { ask, name, error });
            }
            Heard::Missing {
                direction,
                ask,
                error: err,
            } => {
                self.speaker_open(direction, None);
                let error = error(err);
                self.device(direction, DeviceEvent::Missing { ask, error });
            }
            Heard::Blind { direction, error } => {
                tracing::warn!("não dá pra saber se os aparelhos mudaram: {error}");
                self.device(direction, DeviceEvent::Blind);
            }
            Heard::PartialEcho(err) => {
                tracing::warn!("o eco só tira o som do app: {err}");
                self.mail.event(Event::Problem(ProblemId::PartialEcho));
            }
            Heard::FullEcho => self.mail.event(Event::Solved(ProblemId::PartialEcho)),
            Heard::EncodeFailed(err) => {
                tracing::error!("a voz não está saindo: {err}");
                self.mail.event(Event::Problem(ProblemId::VoiceOut));
            }
            Heard::EncodeBack => self.mail.event(Event::Solved(ProblemId::VoiceOut)),
            Heard::NoiseGaveUp => self.mail.event(Event::Problem(ProblemId::NoiseStrong)),
            Heard::NoiseBack => self.mail.event(Event::Solved(ProblemId::NoiseStrong)),
            Heard::Played {
                number,
                whole: true,
            } => self.finish(number, Ok(())),
            // A saída da chamada fechou no meio: toca de novo, por fora.
            Heard::Played {
                number,
                whole: false,
            } => self.play_apart(number),
            Heard::ScreenLeak { share, leak } => {
                tracing::warn!("a voz da galera estava no som da tela: {leak:?}");
                self.silenced(share, Silence::Leaking);
            }
            Heard::ScreenLost { share } => self.silenced(share, Silence::Stopped),
            Heard::ScreenEncodeFailed { share, error } => {
                tracing::error!("o som da tela não está saindo: {error}");
                self.silenced(share, Silence::Stopped);
            }
            Heard::ScreenFaint { share, faint } => {
                tracing::warn!("o som da tela {share} está quase mudo: {faint}");
                let id = ProblemId::ScreenSoundFaint;
                self.mail.event(if faint {
                    Event::Problem(id)
                } else {
                    Event::Solved(id)
                });
            }
            // Sem isto, o diagnóstico de quem compartilha não diz se o som já saía baixo daqui.
            Heard::ScreenLevels { share, got, sent } => {
                tracing::info!("som da tela {share}: entrou {got:.0} dB, saiu {sent:.0} dB");
            }
            // Já foi dado como parado.
            Heard::ScreenEncodeBack { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_som_do_grupo_toca_nos_avisos_so_com_eles_ligados() {
        let (enter, leave): (Arc<[f32]>, Arc<[f32]>) = ([0.1; 2].into(), [0.2; 2].into());
        let mut group = Chosen {
            group: Pair {
                enter: Some(enter.clone()),
                leave: Some(leave.clone()),
            },
            group_on: true,
            ..Chosen::default()
        };
        assert_eq!(group.of(Tone::Entered), Some(enter.clone()));
        assert_eq!(group.of(Tone::Left), Some(leave));
        assert!(group.of(Tone::Test).is_none() && group.of(Tone::On).is_none());
        group.group_on = false;
        assert!(group.of(Tone::Entered).is_none() && group.of(Tone::Left).is_none());
        // O botão "Ouvir" mostra o do grupo mesmo assim.
        let hear = Tone::Hear(Some(Whose::Group), Which::Enter);
        assert_eq!(group.of(hear), Some(enter));
        assert!(group.of(Tone::Hear(None, Which::Enter)).is_none());
        group.group.enter = None;
        assert!(group.of(hear).is_none(), "o do app");
    }

    #[test]
    fn o_som_so_deste_pc_toca_no_lugar_do_do_grupo() {
        let (theirs, mine): (Arc<[f32]>, Arc<[f32]>) = ([0.1; 2].into(), [0.2; 2].into());
        let pair = |samples: &Arc<[f32]>| Pair {
            enter: Some(samples.clone()),
            leave: None,
        };
        let mut chosen = Chosen {
            mine: pair(&mine),
            group: pair(&theirs),
            group_on: true,
        };
        assert_eq!(chosen.of(Tone::Entered), Some(mine.clone()));
        assert!(chosen.of(Tone::Left).is_none(), "sem nenhum, o do app");
        let hear = |whose| Tone::Hear(Some(whose), Which::Enter);
        assert_eq!(chosen.of(hear(Whose::Group)), Some(theirs.clone()));
        assert_eq!(chosen.of(hear(Whose::Mine)), Some(mine.clone()));
        // Desligar os do grupo não desliga o seu. Sem o seu, volta o do grupo.
        chosen.group_on = false;
        assert_eq!(chosen.of(Tone::Entered), Some(mine));
        (chosen.mine, chosen.group_on) = (Pair::default(), true);
        assert_eq!(chosen.of(Tone::Entered), Some(theirs));
    }

    #[test]
    fn o_volume_muda_o_que_toca_e_nao_o_som_guardado() {
        let kept: Arc<[f32]> = [0.2, -0.4].into();
        assert_eq!(*at_volume(kept.clone(), 0.5), [0.1, -0.2]);
        assert_eq!(*at_volume(kept.clone(), 0.0), [0.0, 0.0]);
        assert!(Arc::ptr_eq(&at_volume(kept.clone(), 1.0), &kept));
        assert_eq!(*kept, [0.2, -0.4]);
    }

    #[test]
    fn um_som_do_grupo_estragado_deixa_o_do_app() {
        assert!(open(Blob::from(vec![9; 40])).is_none());
        assert!(open(Blob::from(Vec::new())).is_none());
    }

    #[test]
    fn na_chamada_o_teste_so_vale_na_saida_pedida() {
        let speaker = |asked: Option<&str>, open: Option<&str>| Speaker {
            asked: asked.map(Into::into),
            open: open.map(Into::into),
        };
        let fallback = speaker(Some("fone"), Some("caixa"));
        assert!(fallback.suits(Tone::Entered, Some("fone")));
        assert!(!fallback.suits(Tone::Test, Some("fone")));
        assert!(!fallback.suits(Tone::Test, None));
        assert!(fallback.suits(Tone::Test, Some("caixa")));
        assert!(speaker(None, Some("caixa")).suits(Tone::Test, None));
        assert!(!speaker(None, None).suits(Tone::Entered, None));
    }
}
