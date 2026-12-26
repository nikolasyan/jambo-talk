//! Os ajustes: valores de fábrica, limites, qualidades de vídeo e a lista de aparelhos.
//!
//! Os nomes no arquivo são os mesmos que as versões com navegador usavam.

use std::collections::{BTreeMap, BTreeSet};

use jambo_core::{sounds::Which, Blob};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{io::MicTune, legacy::OldDevices};

/// Limites do corte de sons baixos, em dB.
pub const GATE_MIN: f32 = -60.0;
pub const GATE_MAX: f32 = -20.0;

/// Volume máximo de uma voz ou do som de uma tela: 4 = 400%.
pub const MAX_VOLUME: f32 = 4.0;

/// Volume máximo do próprio microfone: 2 = 200%.
pub const MAX_MIC_VOLUME: f32 = 2.0;

/// Volume máximo dos avisos de entrada e saída: 2 = 200%.
pub const MAX_CHANNEL_VOLUME: f32 = 2.0;

/// Passo dos controles de volume, em %.
pub const VOLUME_STEP: u32 = 5;

/// Qualidade escolhida pra câmera ou tela.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    Fluida,
    Alta,
    Media,
    Leve,
}

/// Resolução, quadros por segundo e teto de banda de uma qualidade.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoPreset {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Teto do envio pra cada pessoa, em bits por segundo.
    pub max_bitrate: u32,
    pub label: &'static str,
    pub hint: &'static str,
}

const fn preset(
    (width, height, fps): (u32, u32, u32),
    max_bitrate: u32,
    label: &'static str,
    hint: &'static str,
) -> VideoPreset {
    VideoPreset {
        width,
        height,
        fps,
        max_bitrate,
        label,
        hint,
    }
}

impl Quality {
    /// Na ordem dos menus.
    pub const ALL: [Quality; 4] = [Self::Fluida, Self::Alta, Self::Media, Self::Leve];

    pub fn cam(self) -> VideoPreset {
        match self {
            Self::Fluida => preset(
                (1280, 720, 60),
                2_500_000,
                "Fluida",
                "720p, 60 quadros · se a câmera aguentar",
            ),
            Self::Alta => preset((1280, 720, 30), 1_500_000, "Alta", "720p, 30 quadros"),
            Self::Media => preset((640, 360, 30), 600_000, "Média", "360p, 30 quadros"),
            Self::Leve => preset(
                (320, 180, 15),
                200_000,
                "Leve",
                "180p, 15 quadros · internet fraca",
            ),
        }
    }

    /// O tamanho é teto: uma janela pequena não é esticada.
    pub fn screen(self) -> VideoPreset {
        match self {
            Self::Fluida => preset(
                (1920, 1080, 60),
                6_000_000,
                "Fluida",
                "1080p, 60 quadros · pra jogo, pesa na internet",
            ),
            Self::Alta => preset((1920, 1080, 30), 4_000_000, "Alta", "1080p, 30 quadros"),
            Self::Media => preset((1280, 720, 30), 2_000_000, "Média", "720p, 30 quadros"),
            Self::Leve => preset(
                (854, 480, 10),
                600_000,
                "Leve",
                "480p, 10 quadros · bom pra texto",
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VoiceMode {
    /// O microfone fica ligado.
    Aberto,
    /// Só enquanto segura a tecla.
    Apertar,
}

/// Quando tirar do microfone o som que sai da caixa. É o "Tirar o eco" de Ajustes › Áudio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Echo {
    Automatico,
    Sempre,
    Nunca,
}

impl Echo {
    /// Na ordem do menu.
    pub const ALL: [Echo; 3] = [Self::Automatico, Self::Sempre, Self::Nunca];

    pub fn label(self) -> &'static str {
        match self {
            Self::Automatico => "Automático",
            Self::Sempre => "Sempre",
            Self::Nunca => "Nunca",
        }
    }

    /// Pra que serve.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Automatico => "Tira o eco quando o som sai numa caixa, e não mexe na sua voz quando você usa fone. Serve pra quase todo mundo.",
            Self::Sempre => "Pra quando você usa fone e a galera se ouve de volta: o fone está deixando o som vazar pro microfone.",
            Self::Nunca => "Pra quando você usa fone e a sua voz chega picotada: o Windows pode achar que ele é uma caixa de som.",
        }
    }
}

/// Como tirar o ruído de fundo da sua voz, com o supressor ligado (ADR 0025).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Denoise {
    Suave,
    Padrao,
    Forte,
}

impl Denoise {
    /// Na ordem do menu.
    pub const ALL: [Denoise; 3] = [Self::Suave, Self::Padrao, Self::Forte];

    pub fn label(self) -> &'static str {
        match self {
            Self::Suave => "Suave",
            Self::Padrao => "Padrão",
            Self::Forte => "Forte",
        }
    }

    /// Pra que serve.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Suave => "Tira só uma parte do barulho e quase não mexe na sua voz. Bom pra quem já fala num lugar quieto.",
            Self::Padrao => "Tira bem ventilador e teclado, e não pesa no PC. Serve pra quase todo mundo.",
            Self::Forte => "Tira mais barulho e deixa a voz mais limpa. Pesa mais no PC, e a voz chega um pouquinho depois. Se o PC não der conta, o app volta pro Padrão e avisa.",
        }
    }
}

/// O que se muda na janela de Ajustes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Prefs {
    /// Aparelho escolhido, pelo id do Windows. `None` é o padrão.
    pub mic_id: Option<String>,
    pub cam_id: Option<String>,
    pub speaker_id: Option<String>,
    pub noise_suppression: bool,
    /// Qual, com ele ligado.
    pub denoise: Denoise,
    pub echo: Echo,
    /// Corta do microfone o que ficar abaixo de `gate_threshold` (dB).
    pub cut_quiet: bool,
    pub gate_threshold: f32,
    pub cam_quality: Quality,
    pub screen_quality: Quality,
    /// Câmera e tela dos outros só vêm depois de clicar no quadro.
    pub video_on_click: bool,
    pub voice_mode: VoiceMode,
    /// `F8`, `Shift+KeyV`, `Mouse4` (`texts::shortcut_label`).
    pub ptt_key: String,
    /// Aviso quando alguém entra ou sai do seu canal.
    pub channel_sounds: bool,
    /// Volume desses avisos, de 0 a 2, só neste PC.
    pub channel_volume: f32,
    /// Nesses avisos, os sons que o grupo escolheu. Desligado, os do app.
    pub group_sounds: bool,
    /// Sons curtos ao clicar e quando alguém entra ou sai da sua transmissão.
    pub touch_sounds: bool,
    /// Clicar no nome do canal já entra nele.
    pub join_on_click: bool,
    pub animated_background: bool,
    /// Cesta de jambos, e os arremessos dos outros.
    pub jambos: bool,
    /// Terra com o jambo em órbita (desligado: rodinha simples).
    pub fancy_loader: bool,
    /// Volume do seu microfone, de 0 a 2.
    pub mic_volume: f32,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            mic_id: None,
            cam_id: None,
            speaker_id: None,
            noise_suppression: true,
            denoise: Denoise::Padrao,
            echo: Echo::Automatico,
            cut_quiet: false,
            gate_threshold: -40.0,
            cam_quality: Quality::Alta,
            screen_quality: Quality::Media,
            video_on_click: false,
            voice_mode: VoiceMode::Aberto,
            ptt_key: "F8".into(),
            channel_sounds: true,
            channel_volume: 1.0,
            group_sounds: true,
            touch_sounds: true,
            join_on_click: true,
            animated_background: true,
            jambos: true,
            fancy_loader: true,
            mic_volume: 1.0,
        }
    }
}

impl Prefs {
    /// Nível do corte em uso, ou `None` se estiver desligado.
    pub fn gate(&self) -> Option<f32> {
        self.cut_quiet.then_some(self.gate_threshold)
    }

    /// Como tratar a voz com estes ajustes.
    pub fn mic_tune(&self) -> MicTune {
        MicTune {
            volume: self.mic_volume,
            noise: self.noise_suppression.then_some(self.denoise),
            gate: self.gate(),
            echo: self.echo,
        }
    }
}

/// Os sons de entrada e saída só deste PC, no formato dos do grupo. Valem mais que os do grupo, e
/// ninguém fica sabendo deles.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MySounds {
    pub enter: Option<Blob>,
    pub leave: Option<Blob>,
}

impl MySounds {
    pub fn of(&self, which: Which) -> Option<&Blob> {
        match which {
            Which::Enter => self.enter.as_ref(),
            Which::Leave => self.leave.as_ref(),
        }
    }

    pub(crate) fn set(&mut self, which: Which, data: Option<Blob>) {
        match which {
            Which::Enter => self.enter = data,
            Which::Leave => self.leave = data,
        }
    }
}

/// Tudo o que fica em `settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Saved {
    #[serde(flatten)]
    pub prefs: Prefs,
    /// Volume de cada pessoa, de 0 a 4. Quem não está aqui fica em 1.
    pub volumes: BTreeMap<String, f32>,
    /// Volume do som da tela de cada pessoa.
    pub live_volumes: BTreeMap<String, f32>,
    /// O volume que cada tela tinha antes de você silenciar.
    pub live_before_mute: BTreeMap<String, f32>,
    pub my_sounds: MySounds,
    /// De quem você tira o ruído aqui, sem a pessoa precisar fazer nada.
    pub cleaned: BTreeSet<String>,
    /// Coluna da direita aberta.
    pub members_open: bool,
    /// Faixa de quadros do modo expandido aberta.
    pub strip_open: bool,
    /// Esconde o quadro de quem está sem câmera e sem tela.
    pub only_sharing: bool,
    /// Os escolhidos na versão antiga, até a primeira lista de aparelhos chegar.
    pub(crate) old_devices: Option<OldDevices>,
    /// Os ajustes da versão antiga estavam ocupados: tenta de novo na próxima abertura.
    pub(crate) old_unread: bool,
    /// O que uma versão mais nova gravou e esta não conhece. Volta igual pro arquivo.
    #[serde(flatten)]
    pub(crate) other: Map<String, Value>,
}

/// Os que são uma lista de volumes: um ruim não leva os outros.
const VOLUMES: [&str; 3] = ["volumes", "liveVolumes", "liveBeforeMute"];

impl Default for Saved {
    fn default() -> Self {
        Self {
            prefs: Prefs::default(),
            volumes: BTreeMap::new(),
            live_volumes: BTreeMap::new(),
            live_before_mute: BTreeMap::new(),
            my_sounds: MySounds::default(),
            cleaned: BTreeSet::new(),
            members_open: true,
            strip_open: true,
            only_sharing: false,
            old_devices: None,
            old_unread: false,
            other: Map::new(),
        }
    }
}

impl Saved {
    /// Lê o texto salvo. Um campo que falta ou não serve fica no padrão, sem levar os
    /// outros junto. O segundo valor diz se tudo serviu. `None` se não é nem um objeto.
    pub fn parse(text: &str) -> Option<(Self, bool)> {
        let found: Map<String, Value> = serde_json::from_str(text).ok()?;
        let Ok(Value::Object(mut fields)) = serde_json::to_value(Self::default()) else {
            return None;
        };
        let mut saved = Self::default();
        let (mut other, mut whole) = (Map::new(), true);
        for (key, mut value) in found {
            let Some(before) = fields.get(&key).cloned() else {
                other.insert(key, value); // De outra versão.
                continue;
            };
            if let (true, Value::Object(all)) = (VOLUMES.contains(&key.as_str()), &mut value) {
                let count = all.len();
                all.retain(|_, volume| volume.is_number());
                whole &= all.len() == count;
            }
            fields.insert(key.clone(), value);
            match serde_json::from_value(Value::Object(fields.clone())) {
                Ok(read) => saved = read,
                Err(err) => {
                    tracing::warn!("ajuste {key} ilegível, seguindo com o padrão: {err}");
                    fields.insert(key, before);
                    whole = false;
                }
            }
        }
        saved.other = other;
        saved.fit();
        Some((saved, whole))
    }

    /// Põe os ajustes da versão antiga por baixo destes: o que ainda está no padrão passa a
    /// valer o de lá.
    pub(crate) fn over(self, old: Self) -> Self {
        let json = |saved: &Self| match serde_json::to_value(saved) {
            Ok(Value::Object(fields)) => fields,
            _ => Map::new(),
        };
        let (mut fields, untouched) = (json(&self), json(&Self::default()));
        for (key, value) in json(&old) {
            if fields.get(&key) == untouched.get(&key) {
                fields.insert(key, value);
            }
        }
        serde_json::from_value(Value::Object(fields)).unwrap_or(self)
    }

    /// Põe tudo dentro dos limites.
    pub(crate) fn fit(&mut self) {
        let prefs = &mut self.prefs;
        prefs.gate_threshold = prefs.gate_threshold.clamp(GATE_MIN, GATE_MAX);
        prefs.mic_volume = prefs.mic_volume.clamp(0.0, MAX_MIC_VOLUME);
        prefs.channel_volume = prefs.channel_volume.clamp(0.0, MAX_CHANNEL_VOLUME);
        if prefs.ptt_key.is_empty() {
            prefs.ptt_key = Prefs::default().ptt_key;
        }
        for all in [
            &mut self.volumes,
            &mut self.live_volumes,
            &mut self.live_before_mute,
        ] {
            all.values_mut().for_each(|v| *v = v.clamp(0.0, MAX_VOLUME));
        }
    }

    pub fn volume_of(&self, id: &str) -> f32 {
        self.volumes.get(id).copied().unwrap_or(1.0)
    }

    pub fn live_volume_of(&self, id: &str) -> f32 {
        self.live_volumes.get(id).copied().unwrap_or(1.0)
    }
}

/// Um aparelho: o id do Windows e o nome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Devices {
    pub mics: Vec<Device>,
    pub cams: Vec<Device>,
    pub speakers: Vec<Device>,
}

/// Uma leitura dos aparelhos. `None`: essa lista não deu pra ler, e vale a de antes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Listed {
    pub mics: Option<Vec<Device>>,
    pub cams: Option<Vec<Device>>,
    pub speakers: Option<Vec<Device>>,
}

impl Listed {
    pub fn is_whole(&self) -> bool {
        self.mics.is_some() && self.cams.is_some() && self.speakers.is_some()
    }
}

impl From<Devices> for Listed {
    fn from(all: Devices) -> Self {
        Self {
            mics: Some(all.mics),
            cams: Some(all.cams),
            speakers: Some(all.speakers),
        }
    }
}

impl Devices {
    pub(crate) fn update(&mut self, listed: Listed) {
        let Listed {
            mics,
            cams,
            speakers,
        } = listed;
        if let Some(mics) = mics {
            self.mics = mics;
        }
        if let Some(cams) = cams {
            self.cams = cams;
        }
        if let Some(speakers) = speakers {
            self.speakers = speakers;
        }
    }

    /// Essa saída não está conectada. Com a lista vazia não dá pra saber.
    pub(crate) fn speaker_missing(&self, id: Option<&str>) -> bool {
        id.is_some_and(|id| !self.speakers.is_empty() && self.speakers.iter().all(|d| d.id != id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Como a v0.1.3 grava, com tudo diferente do padrão.
    const V013: &str = r#"{"micId":null,"camId":null,"speakerId":null,"noiseSuppression":false,
        "cutQuiet":true,"gateThreshold":-35,"camQuality":"leve","screenQuality":"fluida",
        "videoOnClick":true,"voiceMode":"apertar","pttKey":"Shift+KeyV","channelSounds":false,
        "touchSounds":false,"joinOnClick":false,"animatedBackground":false,"jambos":false,
        "fancyLoader":false,"micVolume":1.35,"volumes":{"ana":2.5},"liveVolumes":{"bia":0}}"#;

    #[test]
    fn os_ajustes_da_versao_com_navegador_valem_inteiros() {
        let (saved, whole) = Saved::parse(V013).unwrap();
        assert!(whole);
        let expected = Saved {
            prefs: Prefs {
                mic_id: None,
                cam_id: None,
                speaker_id: None,
                noise_suppression: false,
                denoise: Denoise::Padrao,
                // Não existia.
                echo: Echo::Automatico,
                cut_quiet: true,
                gate_threshold: -35.0,
                cam_quality: Quality::Leve,
                screen_quality: Quality::Fluida,
                video_on_click: true,
                voice_mode: VoiceMode::Apertar,
                ptt_key: "Shift+KeyV".into(),
                channel_sounds: false,
                // Também não existia.
                channel_volume: 1.0,
                group_sounds: true,
                touch_sounds: false,
                join_on_click: false,
                animated_background: false,
                jambos: false,
                fancy_loader: false,
                mic_volume: 1.35,
            },
            volumes: BTreeMap::from([("ana".into(), 2.5)]),
            live_volumes: BTreeMap::from([("bia".into(), 0.0)]),
            ..Saved::default()
        };
        assert_eq!(saved, expected);
        let again = serde_json::to_string(&saved).unwrap();
        assert_eq!(Saved::parse(&again).unwrap(), (saved, true));
    }

    #[test]
    fn campo_estragado_ou_desconhecido_nao_leva_os_outros() {
        let text = r#"{"camQuality":"8k","pttKey":"F9","micVolume":"alto","novo":{"a":1}}"#;
        let (saved, whole) = Saved::parse(text).unwrap();
        assert!(!whole);
        assert_eq!(saved.prefs.cam_quality, Quality::Alta);
        assert_eq!(saved.prefs.mic_volume, 1.0);
        assert_eq!(saved.prefs.ptt_key, "F9");
        let again = serde_json::to_value(&saved).unwrap();
        assert_eq!(again["novo"]["a"], 1, "volta igual pro arquivo");
        assert_eq!(Saved::parse("{}").unwrap(), (Saved::default(), true));
        for bad in ["", "[]", "{\"pttKey\":", "null"] {
            assert_eq!(Saved::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn um_volume_ruim_nao_zera_os_outros() {
        let text = r#"{"volumes":{"ana":"x","bia":0.5},"liveVolumes":{"caio":null,"davi":3}}"#;
        let (saved, whole) = Saved::parse(text).unwrap();
        assert!(!whole);
        assert_eq!(saved.volumes, BTreeMap::from([("bia".into(), 0.5)]));
        assert_eq!(saved.live_volumes, BTreeMap::from([("davi".into(), 3.0)]));
    }

    #[test]
    fn os_sons_so_seus_voltam_do_disco_e_um_ruim_nao_leva_o_resto() {
        let mut saved = Saved::default();
        saved
            .my_sounds
            .set(Which::Leave, Some(vec![1, 2, 3].into()));
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(Saved::parse(&text).unwrap(), (saved, true));
        let bad = r#"{"mySounds":{"enter":"não é base64"},"pttKey":"F9"}"#;
        let (saved, whole) = Saved::parse(bad).unwrap();
        assert!(!whole && saved.my_sounds == MySounds::default());
        assert_eq!(saved.prefs.ptt_key, "F9");
    }

    #[test]
    fn os_antigos_entram_por_baixo_do_que_ja_mudou() {
        let read = |text| Saved::parse(text).unwrap().0;
        let now = read(r#"{"pttKey":"F9","volumes":{"ana":2}}"#);
        let old = read(r#"{"pttKey":"Mouse4","camQuality":"leve","jambos":false}"#);
        let both = now.over(old);
        assert_eq!(both.prefs.ptt_key, "F9");
        assert_eq!(both.prefs.cam_quality, Quality::Leve);
        assert!(!both.prefs.jambos);
        assert_eq!(both.volume_of("ana"), 2.0);
    }

    #[test]
    fn valores_fora_do_limite_sao_trazidos_pra_dentro() {
        let (saved, _) = Saved::parse(
            r#"{"gateThreshold":-300,"micVolume":9,"channelVolume":7,"volumes":{"ana":40,"bia":-1},"pttKey":""}"#,
        )
        .unwrap();
        assert_eq!(saved.prefs.gate_threshold, GATE_MIN);
        assert_eq!(saved.prefs.mic_volume, MAX_MIC_VOLUME);
        assert_eq!(saved.prefs.channel_volume, MAX_CHANNEL_VOLUME);
        assert_eq!([saved.volume_of("ana"), saved.volume_of("bia")], [4.0, 0.0]);
        assert_eq!(saved.prefs.ptt_key, "F8");
    }
}
