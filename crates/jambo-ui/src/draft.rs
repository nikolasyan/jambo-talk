//! A cópia dos ajustes que a pessoa mexe. Só vale depois do "Aplicar".

use jambo_app::{
    settings::{Denoise, Echo, Prefs, Quality, VoiceMode},
    Action, App,
};

/// Uma mudança na cópia.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Mic(Option<String>),
    Speaker(Option<String>),
    Cam(Option<String>),
    /// De 0 a 200.
    MicVolume(f32),
    ChannelVolume(f32),
    Noise(bool),
    Denoise(Denoise),
    CutQuiet(bool),
    /// Em dB.
    Gate(f32),
    Echo(Echo),
    CamQuality(Quality),
    ScreenQuality(Quality),
    VideoOnClick(bool),
    Voice(VoiceMode),
    Key(String),
    ChannelSounds(bool),
    GroupSounds(bool),
    TouchSounds(bool),
    JoinOnClick(bool),
    Background(bool),
    Jambos(bool),
    FancyLoader(bool),
}

/// Os assuntos de Ajustes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    Group,
    #[default]
    Audio,
    Video,
    Interface,
    About,
}

impl Tab {
    pub const ALL: [(Self, &'static str); 5] = [
        (Self::Group, "Grupo"),
        (Self::Audio, "Áudio"),
        (Self::Video, "Vídeo"),
        (Self::Interface, "Interface"),
        (Self::About, "Sobre"),
    ];
}

/// A aba Grupo: entrar em outro ou criar um novo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupStep {
    Join,
    Create,
}

/// O que está aberto num dos outros grupos da lista.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OtherStep {
    /// O código à mostra.
    Code,
    /// Confirmando a entrada, que derruba a chamada de agora.
    Enter,
    /// Confirmando que é pra apagar.
    Forget,
}

/// O que Ajustes guarda enquanto está aberto.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    pub prefs: Prefs,
    /// O que valia na última olhada: o que está diferente disto foi a pessoa que mexeu.
    base: Prefs,
    pub tab: Tab,
    /// Esperando a pessoa apertar a tecla nova.
    pub recording: bool,
    /// Apertou uma que o Windows não segura, e ainda falta escolher outra.
    pub refused: bool,
    /// Tentou fechar com mudança sem aplicar.
    pub leaving: bool,
    /// "Aplicar e fechar": fecha se tudo der certo.
    pub closing: bool,
    pub show_code: bool,
    /// Se deu pra copiar o código, na última vez.
    pub copied: Option<bool>,
    pub group: Option<GroupStep>,
    pub new_code: String,
    /// O código do grupo da lista em que a pessoa mexe.
    pub other: Option<(String, OtherStep)>,
    /// Criando um grupo: o código aparece quando der certo.
    pub creating: bool,
    /// O Windows não conseguiu sortear o código.
    pub no_random: bool,
    /// Por que o arquivo escolhido pro som do grupo não serviu.
    pub sound_error: Option<&'static str>,
}

impl Settings {
    pub fn new(prefs: &Prefs) -> Self {
        Self {
            prefs: prefs.clone(),
            base: prefs.clone(),
            ..Self::default()
        }
    }

    /// Algo mudou por fora da cópia, como a qualidade trocada no menu da chamada: a cópia
    /// acompanha, menos no que a pessoa já mexeu nela.
    pub fn follow(&mut self, now: &Prefs) {
        macro_rules! follow {
            ($($field:ident)*) => {
                // Sem `..`: um ajuste novo tem que entrar aqui pra compilar.
                let Prefs { $($field),* } = now;
                $(if self.prefs.$field == self.base.$field {
                    self.prefs.$field.clone_from($field);
                })*
            };
        }
        if self.base != *now {
            follow! {
                mic_id cam_id speaker_id noise_suppression denoise echo cut_quiet gate_threshold cam_quality
                screen_quality video_on_click voice_mode ptt_key channel_sounds
                channel_volume group_sounds touch_sounds join_on_click animated_background jambos fancy_loader mic_volume
            }
            self.base = now.clone();
        }
    }

    pub fn dirty(&self, app: &App) -> bool {
        self.prefs != *app.prefs()
    }

    /// Muda a cópia e devolve o que contar pras regras: um teste aberto acompanha.
    pub fn change(&mut self, change: Change, app: &App) -> Vec<Action> {
        let p = &mut self.prefs;
        let (device, tune) = (p.mic_id.clone(), p.mic_tune());
        match change {
            Change::Mic(id) => p.mic_id = id,
            Change::Speaker(id) => p.speaker_id = id,
            Change::Cam(id) => p.cam_id = id,
            Change::MicVolume(percent) => p.mic_volume = percent / 100.0,
            Change::Noise(on) => p.noise_suppression = on,
            Change::Denoise(which) => p.denoise = which,
            Change::CutQuiet(on) => p.cut_quiet = on,
            Change::Gate(db) => p.gate_threshold = db,
            Change::Echo(echo) => p.echo = echo,
            Change::CamQuality(quality) => p.cam_quality = quality,
            Change::ScreenQuality(quality) => p.screen_quality = quality,
            Change::VideoOnClick(on) => p.video_on_click = on,
            Change::Voice(mode) => p.voice_mode = mode,
            Change::Key(key) => p.ptt_key = key,
            Change::ChannelSounds(on) => p.channel_sounds = on,
            Change::ChannelVolume(percent) => p.channel_volume = percent / 100.0,
            Change::GroupSounds(on) => p.group_sounds = on,
            Change::TouchSounds(on) => p.touch_sounds = on,
            Change::JoinOnClick(on) => p.join_on_click = on,
            Change::Background(on) => p.animated_background = on,
            Change::Jambos(on) => p.jambos = on,
            Change::FancyLoader(on) => p.fancy_loader = on,
        }
        self.leaving = false;
        let mut out = vec![Action::EditSettings];
        if app.mic_test.running() {
            let (now, tune_now) = (p.mic_id.clone(), p.mic_tune());
            if now != device {
                out.push(Action::TestMic {
                    device: now,
                    tune: tune_now,
                });
            } else if tune_now != tune {
                out.push(Action::TuneMicTest(tune_now));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jambo_app::{storage::Loaded, Effect, Event};

    use super::*;

    fn app() -> App {
        App::new(Loaded::default(), "1.0.0", Duration::ZERO).0
    }

    #[test]
    fn desfazer_a_mudanca_deixa_de_ter_o_que_aplicar() {
        let app = app();
        let mut settings = Settings::new(app.prefs());
        assert!(!settings.dirty(&app));
        let before = settings.prefs.noise_suppression;
        settings.leaving = true;
        let actions = settings.change(Change::Noise(!before), &app);
        assert_eq!(actions, [Action::EditSettings]);
        assert!(settings.dirty(&app) && !settings.leaving);
        settings.change(Change::Noise(before), &app);
        assert!(!settings.dirty(&app));
        settings.change(Change::MicVolume(150.0), &app);
        assert_eq!(settings.prefs.mic_volume, 1.5);
    }

    #[test]
    fn a_copia_acompanha_o_que_mudou_por_fora_sem_perder_o_mexido() {
        let mut app = app();
        let mut settings = Settings::new(app.prefs());
        settings.change(Change::MicVolume(150.0), &app);
        settings.change(Change::CamQuality(Quality::Leve), &app);
        app.act(Action::SetScreenQuality(Quality::Leve), Duration::ZERO);
        app.act(Action::SetCamQuality(Quality::Media), Duration::ZERO);
        settings.follow(app.prefs());
        assert_eq!(settings.prefs.screen_quality, Quality::Leve);
        assert_eq!(settings.prefs.cam_quality, Quality::Leve);
        assert_eq!(settings.prefs.mic_volume, 1.5);
        // Sem nada mexido, acompanhar não deixa mudança por aplicar.
        let mut clean = Settings::new(app.prefs());
        app.act(Action::SetCamQuality(Quality::Fluida), Duration::ZERO);
        clean.follow(app.prefs());
        assert!(!clean.dirty(&app));
    }

    #[test]
    fn o_teste_aberto_acompanha_a_copia() {
        let mut app = app();
        let mut settings = Settings::new(app.prefs());
        app.act(Action::OpenSettings, Duration::ZERO);
        let tune = settings.prefs.mic_tune();
        let test = Action::TestMic { device: None, tune };
        for effect in app.act(test, Duration::ZERO) {
            if let Effect::OpenMicTest { ticket, .. } = effect {
                let result = Ok("mic".into());
                app.on(Event::MicTestOpened { ticket, result }, Duration::ZERO);
            }
        }
        assert!(app.mic_test.running());
        // Trocar de aparelho reabre; mexer no tratamento, não.
        let actions = settings.change(Change::Mic(Some("outro".into())), &app);
        assert!(matches!(&actions[1], Action::TestMic { device: Some(id), .. } if id == "outro"));
        let actions = settings.change(Change::Denoise(Denoise::Forte), &app);
        assert!(matches!(actions[1], Action::TuneMicTest(t) if t.noise == Some(Denoise::Forte)));
        let actions = settings.change(Change::Noise(false), &app);
        assert!(matches!(actions[1], Action::TuneMicTest(t) if t.noise.is_none()));
        // Com ele desligado, qual é não muda nada no som.
        let actions = settings.change(Change::Denoise(Denoise::Suave), &app);
        assert_eq!(actions, [Action::EditSettings]);
        // O que não é do microfone não mexe no teste.
        assert_eq!(settings.change(Change::Jambos(false), &app).len(), 1);
    }
}
