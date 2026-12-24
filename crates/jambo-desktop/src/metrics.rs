//! O registro de desempenho das chamadas, só neste PC: `desempenho.AAAA-MM-DD.jsonl`, na pasta
//! dos logs, um arquivo por dia, guardando 7 (ADR 0014). Os campos são os da v0.1.3, com os mesmos nomes e
//! valores. Saíram `freezes`, `dropped` e `encoder`, que não existem mais; entraram `why`,
//! `queueMs`, `waitMs`, `upBps` e `lossOutPct`.

use std::{
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use jambo_app::{
    links::{Limit, LinkPath, VideoNumbers},
    settings::VoiceMode,
    CallState, LinkState, LogMoment,
};
use jambo_pc::usage::Meter;
use serde_json::{json, Value};
use tracing_appender::rolling::{RollingFileAppender, Rotation};

use crate::net::{short, Row};

const KEEP_FILES: usize = 7;

/// Uma linha normal tem uns 2 KB.
const MAX_LINE: usize = 64 * 1024;

pub struct Metrics {
    file: Option<RollingFileAppender>,
    meter: Meter,
}

impl Metrics {
    pub fn new(logs: &Path) -> Self {
        // Sem a pasta, o `tracing-appender` escreve um erro na saída do programa.
        let _ = std::fs::create_dir_all(logs);
        let file = RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix("desempenho")
            .filename_suffix("jsonl")
            .max_log_files(KEEP_FILES)
            .build(logs);
        Self {
            // Só serve pra investigar um defeito: sem ele, ninguém sente falta de nada.
            file: file
                .map_err(|err| tracing::warn!("sem registro de desempenho: {err}"))
                .ok(),
            meter: Meter::default(),
        }
    }

    pub fn write(&mut self, moment: LogMoment, me: CallState, people: &[Row]) {
        let Some(file) = &mut self.file else {
            return;
        };
        let usage = self.meter.look();
        let mut line = line(moment, me, people, SystemTime::now());
        line["app"] = json!({ "cpu": usage.cpu, "memoriaMb": usage.memory_mb, "processos": 1 });
        let mut text = line.to_string();
        text.push('\n');
        let written = match text.len() {
            ..=MAX_LINE => file.write_all(text.as_bytes()).map_err(|e| e.to_string()),
            _ => Err("linha grande demais".into()),
        };
        if let Err(err) = written {
            tracing::warn!("não gravei o desempenho: {err}");
        }
    }
}

fn line(moment: LogMoment, me: CallState, people: &[Row], now: SystemTime) -> Value {
    let event = match moment {
        LogMoment::Joined => "entrou",
        LogMoment::Measure => "medida",
        LogMoment::Left => "saiu",
    };
    let voice = match me.voice {
        VoiceMode::Aberto => "aberto",
        VoiceMode::Apertar => "apertar",
    };
    let people: Vec<_> = match moment {
        LogMoment::Left => Vec::new(),
        LogMoment::Joined | LogMoment::Measure => people.iter().map(person).collect(),
    };
    json!({
        "em": utc(now),
        "o": event,
        "eu": { "mic": me.mic, "cam": me.cam, "screen": me.screen, "voice": voice },
        "pessoas": people,
    })
}

fn person(row: &Row) -> Value {
    let n = &row.numbers;
    let state = match row.state {
        LinkState::Connecting => "connecting",
        LinkState::Direct | LinkState::Relayed => "connected",
        LinkState::Reconnecting => "disconnected",
        LinkState::Failed(_) => "failed",
        LinkState::NeedsUpdate => "outdated",
    };
    let why = match row.state {
        LinkState::Failed(why) => Some(format!("{why:?}")),
        _ => None,
    };
    let path = n.path.map(|path| match path {
        LinkPath::SameNetwork => "host",
        LinkPath::Direct => "srflx",
        LinkPath::Relay => "relay",
    });
    json!({
        "id": short(&row.id),
        "state": state,
        "why": why,
        "path": path,
        "rttMs": row.measure.rtt_ms,
        "queueMs": row.measure.queue_ms,
        "upBps": row.measure.up_bps,
        "lossPct": row.measure.loss_in.map(|loss| loss * 100.0),
        "lossOutPct": row.measure.loss.map(|loss| loss * 100.0),
        "jitterMs": n.jitter_ms,
        "waitMs": n.wait_ms,
        "voiceDb": n.voice_db,
        "screenDb": n.screen_db,
        "upKbps": n.up_kbps,
        "downKbps": n.down_kbps,
        "in": n.incoming.iter().map(video).collect::<Vec<_>>(),
        "out": n.outgoing.iter().map(video).collect::<Vec<_>>(),
    })
}

fn video(v: &VideoNumbers) -> Value {
    json!({
        "what": if v.screen { "screen" } else { "cam" },
        "kbps": v.kbps,
        "fps": v.fps,
        "size": v.size.map(|(width, height)| format!("{width}x{height}")),
        "frozenSecs": v.frozen_secs,
        "limitedBy": v.limited.map(|limit| match limit {
            Limit::Processor => "cpu",
            Limit::Internet => "bandwidth",
            Limit::Relay => "relay",
            Limit::Held => "held",
        }),
    })
}

/// `2026-12-24T13:05:09Z`.
pub fn utc(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, clock) = (secs / 86_400, secs % 86_400);
    // O ano aqui começa em março: assim o dia 29 de fevereiro cai no fim.
    let days = days + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    let (hour, minute, second) = (clock / 3_600, clock / 60 % 60, clock % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jambo_app::{links::LinkNumbers, LinkFailure, Measure};

    use super::*;

    #[test]
    fn a_data_sai_certa() {
        let at = |secs| utc(UNIX_EPOCH + Duration::from_secs(secs));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_399), "2000-02-28T23:59:59Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(1_798_117_509), "2026-12-24T13:05:09Z");
    }

    #[test]
    fn a_linha_nao_diz_quem_e_e_a_saida_nao_leva_ninguem() {
        let me = CallState {
            mic: true,
            cam: false,
            screen: false,
            voice: VoiceMode::Aberto,
        };
        let row = Row {
            id: "ybndrfg8ejkmcpqxot1u".into(),
            state: LinkState::Direct,
            measure: Measure::default(),
            numbers: LinkNumbers::default(),
        };
        let people = [row];
        let joined = line(LogMoment::Joined, me, &people, UNIX_EPOCH);
        assert_eq!(joined["pessoas"][0]["id"], "ot1u");
        assert!(!joined.to_string().contains("ybnd"));
        assert_eq!(joined["eu"]["voice"], "aberto");
        // Quem não conectou é o caso que mais interessa.
        let failed = Row {
            state: LinkState::Failed(LinkFailure::Unreachable),
            ..people[0].clone()
        };
        let failed = line(LogMoment::Measure, me, &[failed], UNIX_EPOCH);
        assert_eq!(failed["pessoas"][0]["state"], "failed");
        assert_eq!(failed["pessoas"][0]["why"], "Unreachable");
        let left = line(LogMoment::Left, me, &people, UNIX_EPOCH);
        assert_eq!(left["pessoas"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn grava_uma_linha_por_vez() {
        let dir = tempfile::tempdir().unwrap();
        let me = CallState {
            mic: true,
            cam: true,
            screen: false,
            voice: VoiceMode::Apertar,
        };
        let mut metrics = Metrics::new(dir.path());
        metrics.write(LogMoment::Joined, me, &[]);
        metrics.write(LogMoment::Left, me, &[]);
        let file = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        let lines: Vec<Value> = text
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[1]["o"], "saiu");
        assert!(lines[1]["app"]["memoriaMb"].as_u64().unwrap() > 0);
    }
}
