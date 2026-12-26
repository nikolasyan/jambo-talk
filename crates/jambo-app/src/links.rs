//! Como está a sua conexão com uma pessoa da chamada, em palavras: o que foi medido vira
//! "boa", "ruim", "conectando", com o motivo provável.

use crate::io::{LinkFailure, LinkState};

/// O que se sabe de uma conexão.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LinkSample {
    pub state: LinkState,
    /// Quantas vezes já se tentou de novo.
    pub attempts: u32,
    /// Há quantos segundos está de pé ou tentando.
    pub secs: u64,
    /// Ida e volta, em ms.
    pub rtt_ms: Option<f32>,
    /// Parte do som que se perde no lado pior, o que vai ou o que vem, de 0 a 1.
    pub loss: Option<f32>,
    /// Segundos sem chegar voz de quem está falando no canal. `None` se a pessoa está calada.
    pub silent_secs: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkTone {
    Good,
    Warn,
    Bad,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkStatus {
    pub tone: LinkTone,
    pub title: String,
    pub detail: String,
    /// Vale oferecer "Tentar de novo".
    pub can_retry: bool,
}

/// Sem som por mais que isso, algo está errado.
const SILENT_SECS: u64 = 8;

/// "45 s", "3 min", "1 h 20 min".
pub fn duration(secs: u64) -> String {
    match secs {
        0..=59 => format!("{} s", secs.max(1)),
        60..=3599 => format!("{} min", secs / 60),
        _ => format!("{} h {} min", secs / 3600, secs / 60 % 60),
    }
}

pub fn describe_link(s: &LinkSample) -> LinkStatus {
    let status = |tone, title: &str, detail: String| LinkStatus {
        tone,
        title: title.to_owned(),
        detail,
        can_retry: tone == LinkTone::Bad,
    };
    if s.state == LinkState::NeedsUpdate {
        return LinkStatus {
            can_retry: false,
            ..status(
                LinkTone::Bad,
                "Essa pessoa precisa atualizar o Jambo Talk",
                "A versão dela não conversa com a sua. Peça pra abrir Ajustes › Sobre e clicar em \"Procurar atualizações\".".into(),
            )
        };
    }
    if s.state == LinkState::MineIsOld {
        return LinkStatus {
            can_retry: false,
            ..status(
                LinkTone::Bad,
                "Você precisa atualizar o Jambo Talk",
                "Essa pessoa está numa versão mais nova, que não conversa com a sua. Abra Ajustes › Sobre e clique em \"Procurar atualizações\".".into(),
            )
        };
    }
    if !s.state.is_up() {
        let tries = match s.attempts {
            0 => String::new(),
            n => format!(" · tentativa {}", n + 1),
        };
        let doing = match s.state {
            LinkState::Reconnecting => "Reconectando",
            _ => "Conectando",
        };
        let title = format!("{doing} há {}{tries}", duration(s.secs));
        let LinkState::Failed(why) = s.state else {
            let tone = if s.attempts == 0 {
                LinkTone::Warn
            } else {
                LinkTone::Bad
            };
            return status(tone, &title, "Costuma levar poucos segundos.".into());
        };
        let detail = match why {
            LinkFailure::Unreachable => "As duas redes não conseguem se ligar. É comum em 4G, Wi-Fi de empresa, VPN ou firewall. Se um dos dois usa isso, tente outra rede.",
            LinkFailure::NotSeen => "O app dessa pessoa ainda não viu você neste canal. Costuma se acertar sozinho. Se demorar, saia do canal e entre de novo.",
            LinkFailure::Silent => "A conexão parou de responder. A internet de um dos dois pode ter caído ou estar instável.",
            LinkFailure::BadData => "Chegaram dados estragados dessa pessoa. Peça pra ela atualizar e abrir o app de novo.",
            LinkFailure::Refused => "O app dessa pessoa recusou o que chegou daqui. Confiram se os dois estão com a mesma versão, em Ajustes › Sobre.",
            LinkFailure::ClosedThere => "O app dessa pessoa fechou a conexão. Ela pode estar saindo do canal ou reabrindo o app.",
            LinkFailure::OpenElsewhere => "O seu Jambo Talk também está aberto em outro PC, e essa pessoa já está falando com ele. Feche ele no outro PC.",
        };
        return status(LinkTone::Bad, &title, detail.into());
    }

    if let Some(silent) = s.silent_secs.filter(|secs| *secs >= SILENT_SECS) {
        return status(
            LinkTone::Bad,
            "Conectado, mas o som não está chegando",
            format!("Sem receber nada há {}.", duration(silent)),
        );
    }
    let mut numbers = Vec::new();
    numbers.extend(s.rtt_ms.map(|ms| format!("atraso de {} ms", ms.round())));
    let percent = s.loss.map(|loss| (loss * 100.0).round());
    numbers.extend(percent.map(|p| format!("{p}% do som perdido")));
    numbers.push(format!("há {}", duration(s.secs)));
    let detail = numbers.join(" · ");

    let (rtt, loss) = (s.rtt_ms.unwrap_or(0.0), s.loss.unwrap_or(0.0));
    if loss >= 0.1 {
        status(LinkTone::Bad, "Conexão ruim: a voz pode picotar", detail)
    } else if rtt >= 400.0 {
        let title = "Conexão ruim: a conversa pode atrasar";
        status(LinkTone::Bad, title, detail)
    } else if loss >= 0.03 || rtt >= 200.0 {
        status(LinkTone::Warn, "Conexão razoável", detail)
    } else {
        status(LinkTone::Good, "Conexão boa", detail)
    }
}

/// Um vídeo que chega ou sai, medido.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoNumbers {
    pub screen: bool,
    pub kbps: Option<u32>,
    pub fps: Option<f32>,
    pub size: Option<(u32, u32)>,
    /// Tempo travado desde a última medida, em segundos. Só do que chega.
    pub frozen_secs: f32,
    /// O que segura a qualidade. Só do que sai, e quem preenche é o `App`.
    pub limited: Option<Limit>,
}

impl VideoNumbers {
    /// Um vídeo seu que a pessoa quer e que não está indo: sem tamanho, só com o motivo.
    pub(crate) fn stopped(screen: bool, why: Limit) -> Self {
        Self {
            screen,
            limited: Some(why),
            ..Self::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    Processor,
    Internet,
    /// A conversa passa pelo servidor do meio do caminho, que só leva a versão leve.
    Relay,
    /// A internet não reclamou: é o próprio app que ainda não soltou, pra proteger a voz.
    Held,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkPath {
    SameNetwork,
    Direct,
    Relay,
}

/// Os números de uma conexão, pros detalhes de Conexões.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LinkNumbers {
    pub path: Option<LinkPath>,
    pub down_kbps: Option<u32>,
    pub up_kbps: Option<u32>,
    /// Quanto a chegada da voz varia na rede.
    pub jitter_ms: Option<u32>,
    /// Quanto a voz espera neste PC antes de tocar, pra essa variação não picotar.
    pub wait_ms: Option<u32>,
    /// Volume médio do que chega, em dB.
    pub voice_db: Option<i32>,
    pub screen_db: Option<i32>,
    pub incoming: Vec<VideoNumbers>,
    pub outgoing: Vec<VideoNumbers>,
}

/// Abaixo disso o som da tela é silêncio, e abaixo do outro, baixo. Em dB, na média.
const SILENT_DB: i32 = -70;
const QUIET_DB: i32 = -40;

/// Uma linha por assunto: o nome e o texto. O que ainda não foi medido não aparece.
pub fn describe_numbers(n: &LinkNumbers) -> Vec<(&'static str, String)> {
    let join = |parts: Vec<Option<String>>| {
        let parts: Vec<_> = parts.into_iter().flatten().collect();
        parts.join(" · ")
    };
    let volume = |db: i32| match db {
        ..=SILENT_DB => "em silêncio".to_owned(),
        _ => format!("volume de {db} dB"),
    };
    let picture = |v: &VideoNumbers| {
        vec![
            v.size.map(|(w, h)| format!("{w} × {h}")),
            v.fps.map(|fps| format!("{} quadros/s", fps.round())),
            v.kbps.map(rate),
        ]
    };

    let path = n.path.map(|path| match path {
        LinkPath::SameNetwork => "direto, na mesma rede".to_owned(),
        LinkPath::Direct => "direto, pela internet".to_owned(),
        LinkPath::Relay => "por servidor".to_owned(),
    });
    let mut rows = vec![
        (
            "Conexão",
            join(vec![
                path,
                n.down_kbps.map(|k| format!("recebe {}", rate(k))),
                n.up_kbps.map(|k| format!("envia {}", rate(k))),
            ]),
        ),
        (
            "Voz",
            join(vec![
                n.voice_db.map(volume),
                n.jitter_ms.map(|ms| format!("variação da rede de {ms} ms")),
                n.wait_ms
                    .map(|ms| format!("espera de {ms} ms antes de tocar")),
            ]),
        ),
    ];
    for v in &n.incoming {
        let name = if v.screen {
            "Tela que chega"
        } else {
            "Câmera que chega"
        };
        let mut parts = picture(v);
        let frozen = (v.frozen_secs > 0.0).then(|| decimal(v.frozen_secs));
        parts.push(frozen.map(|secs| format!("travou {secs} s")));
        rows.push((name, join(parts)));
    }
    if let Some(db) = n.screen_db {
        // Só aqui dá pra dizer "baixo": na voz, as pausas da fala derrubam a média.
        let quiet = db > SILENT_DB && db < QUIET_DB;
        let low = quiet.then(|| "já chega baixo".to_owned());
        rows.push(("Som da tela", join(vec![Some(volume(db)), low])));
    }
    for v in &n.outgoing {
        let name = if v.screen { "Sua tela" } else { "Sua câmera" };
        let mut parts = picture(v);
        let state = if v.size.is_none() && v.kbps.is_none() {
            "não está indo"
        } else {
            "qualidade reduzida"
        };
        parts.push(v.limited.map(|limit| {
            let why = match limit {
                Limit::Processor => "processador no limite",
                Limit::Internet => "internet no limite",
                Limit::Relay => "a conversa passa pelo servidor de reserva",
                Limit::Held => "o app ainda não sabe se cabe sem atrasar a voz",
            };
            format!("{state}: {why}")
        }));
        rows.push((name, join(parts)));
    }
    rows.retain(|(_, text)| !text.is_empty());
    rows
}

/// Uma casa depois da vírgula, se precisar.
fn decimal(value: f32) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    rounded.to_string().replace('.', ",")
}

fn rate(kbps: u32) -> String {
    match kbps {
        0..=999 => format!("{kbps} kbps"),
        _ => format!("{} Mbps", decimal(kbps as f32 / 1000.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: LinkSample = LinkSample {
        state: LinkState::Direct,
        attempts: 0,
        secs: 90,
        rtt_ms: Some(30.0),
        loss: Some(0.0),
        silent_secs: Some(0),
    };

    fn tone(sample: LinkSample) -> (LinkTone, bool) {
        let status = describe_link(&sample);
        (status.tone, status.can_retry)
    }

    #[test]
    fn conexao_boa_nao_oferece_tentar_de_novo() {
        assert_eq!(tone(GOOD), (LinkTone::Good, false));
        let detail = describe_link(&GOOD).detail;
        assert_eq!(detail, "atraso de 30 ms · 0% do som perdido · há 1 min");
    }

    #[test]
    fn sem_medida_ainda_nao_e_conexao_ruim() {
        let unknown = LinkSample {
            rtt_ms: None,
            loss: None,
            ..GOOD
        };
        assert_eq!(tone(unknown).0, LinkTone::Good);
        assert_eq!(describe_link(&unknown).detail, "há 1 min");
    }

    #[test]
    fn a_perda_pesa_mesmo_com_atraso_baixo_e_o_atraso_mesmo_sem_perda() {
        let lossy = |loss| LinkSample {
            loss: Some(loss),
            ..GOOD
        };
        let slow = LinkSample {
            rtt_ms: Some(600.0),
            ..GOOD
        };
        assert_eq!(tone(lossy(0.2)), (LinkTone::Bad, true));
        assert_eq!(tone(slow), (LinkTone::Bad, true));
        assert_eq!(tone(lossy(0.05)).0, LinkTone::Warn);
    }

    #[test]
    fn conectado_sem_receber_som_e_problema() {
        let silent = LinkSample {
            silent_secs: Some(12),
            ..GOOD
        };
        assert_eq!(tone(silent), (LinkTone::Bad, true));
    }

    #[test]
    fn os_primeiros_segundos_conectando_nao_assustam() {
        let starting = LinkSample {
            state: LinkState::Connecting,
            secs: 3,
            ..GOOD
        };
        assert_eq!(tone(starting), (LinkTone::Warn, false));
    }

    #[test]
    fn cada_falha_tem_o_motivo_e_o_que_fazer() {
        let all = [
            LinkFailure::Unreachable,
            LinkFailure::NotSeen,
            LinkFailure::Silent,
            LinkFailure::BadData,
            LinkFailure::Refused,
            LinkFailure::ClosedThere,
            LinkFailure::OpenElsewhere,
        ];
        let mut seen = std::collections::BTreeSet::new();
        for why in all {
            let stuck = LinkSample {
                state: LinkState::Failed(why),
                attempts: 2,
                secs: 25,
                ..GOOD
            };
            assert_eq!(tone(stuck), (LinkTone::Bad, true));
            let status = describe_link(&stuck);
            assert_eq!(status.title, "Conectando há 25 s · tentativa 3");
            assert!(seen.insert(status.detail), "{why:?}");
        }
    }

    #[test]
    fn quem_precisa_atualizar_nao_adianta_tentar_de_novo() {
        let mut titles = [LinkState::NeedsUpdate, LinkState::MineIsOld].map(|state| {
            let old = LinkSample { state, ..GOOD };
            assert_eq!(tone(old), (LinkTone::Bad, false));
            describe_link(&old).title
        });
        titles.sort();
        assert_ne!(titles[0], titles[1], "precisa dizer quem é o atrasado");
    }

    #[test]
    fn duracao_nunca_mostra_zero_nem_60_minutos() {
        let shown = [0, 59, 60, 3599, 3600, 7260].map(duration);
        let expected = ["1 s", "59 s", "1 min", "59 min", "1 h 0 min", "2 h 1 min"];
        assert_eq!(shown, expected);
    }

    fn row(numbers: LinkNumbers, label: &str) -> String {
        let rows = describe_numbers(&numbers);
        let found = rows.into_iter().find(|(name, _)| *name == label);
        found.map(|(_, text)| text).unwrap_or_default()
    }

    #[test]
    fn so_voz_mostra_conexao_e_volume() {
        let numbers = LinkNumbers {
            path: Some(LinkPath::Direct),
            down_kbps: Some(2480),
            up_kbps: Some(40),
            jitter_ms: Some(4),
            wait_ms: Some(60),
            voice_db: Some(-28),
            ..LinkNumbers::default()
        };
        let expected = [
            (
                "Conexão",
                "direto, pela internet · recebe 2,5 Mbps · envia 40 kbps",
            ),
            (
                "Voz",
                "volume de -28 dB · variação da rede de 4 ms · espera de 60 ms antes de tocar",
            ),
        ];
        assert_eq!(
            describe_numbers(&numbers),
            expected.map(|(k, v)| (k, v.to_owned()))
        );
        // A primeira medida, ainda sem contas, não mostra nada.
        assert!(describe_numbers(&LinkNumbers::default()).is_empty());
    }

    #[test]
    fn diz_quando_o_som_da_tela_ja_chega_baixo_ou_em_silencio() {
        let sound = |db| {
            let numbers = LinkNumbers {
                screen_db: Some(db),
                ..LinkNumbers::default()
            };
            row(numbers, "Som da tela")
        };
        assert_eq!(sound(-52), "volume de -52 dB · já chega baixo");
        assert_eq!(sound(-20), "volume de -20 dB");
        assert_eq!(sound(-100), "em silêncio");
    }

    #[test]
    fn video_que_trava_e_o_que_segura_a_qualidade() {
        let numbers = LinkNumbers {
            incoming: vec![VideoNumbers {
                screen: true,
                kbps: Some(900),
                fps: Some(29.6),
                size: Some((1280, 720)),
                frozen_secs: 1.5,
                limited: None,
            }],
            outgoing: vec![VideoNumbers {
                kbps: Some(300),
                fps: Some(15.0),
                size: Some((640, 360)),
                limited: Some(Limit::Processor),
                ..VideoNumbers::default()
            }],
            ..LinkNumbers::default()
        };
        assert_eq!(
            row(numbers.clone(), "Tela que chega"),
            "1280 × 720 · 30 quadros/s · 900 kbps · travou 1,5 s"
        );
        assert_eq!(
            row(numbers.clone(), "Sua câmera"),
            "640 × 360 · 15 quadros/s · 300 kbps · qualidade reduzida: processador no limite"
        );
        for (limit, says) in [(Limit::Internet, "internet"), (Limit::Relay, "servidor")] {
            let mut numbers = numbers.clone();
            numbers.outgoing[0].limited = Some(limit);
            assert!(row(numbers, "Sua câmera").contains(says));
        }
        let numbers = LinkNumbers {
            outgoing: vec![VideoNumbers::stopped(false, Limit::Internet)],
            ..LinkNumbers::default()
        };
        assert_eq!(
            row(numbers, "Sua câmera"),
            "não está indo: internet no limite"
        );
    }
}
