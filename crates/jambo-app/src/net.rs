//! O que está errado na conexão com o grupo, com o motivo e o que fazer. Uma regra só pra
//! cada problema, mostrada de dois jeitos: o diagnóstico lista todas as etapas (`steps`) e o
//! aviso escolhe a que mais explica o resto (`notice`).

use std::time::Duration;

use jambo_core::{CheckState, NetReport, NetStatus};

/// Depois desse tempo procurando sem achar ninguém, o app avisa.
const LONG_SEARCH: Duration = Duration::from_secs(60);

const NO_INTERNET: &str =
    "Confira o Wi-Fi ou o cabo. Quando a internet voltar, o app reconecta sozinho.";
const BLOCKED: &str = "Pode ser a internet, um antivírus ou um firewall bloqueando o Jambo Talk.";
const CLOCK_WHY: &str = "Com a hora errada, o app não acha a galera.";
const CLOCK_FIX: &str = "Em Data e hora do Windows, ligue \"Definir horário automaticamente\" e clique em \"Sincronizar agora\".";
const FIREWALL: &str = "Libere o Jambo Talk no Firewall do Windows, em redes privadas e públicas.";

/// Em que pé está uma etapa do diagnóstico.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    Pending,
    /// Ainda não deu pra saber, e tudo bem.
    Waiting,
    Ok,
    /// Falhou, mas há outro caminho: dá pra conectar.
    Warned,
    Failed,
}

/// Uma página das Configurações do Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowsPage {
    Clock,
    MicPrivacy,
}

impl WindowsPage {
    /// O texto do botão que abre ela.
    pub fn label(self) -> &'static str {
        match self {
            Self::Clock => "Abrir Data e hora",
            Self::MicPrivacy => "Abrir a privacidade do microfone",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub title: &'static str,
    pub state: StepState,
    pub detail: String,
    pub tip: Option<String>,
    /// Onde resolver.
    pub page: Option<WindowsPage>,
}

impl Step {
    pub(crate) fn new(title: &'static str, state: StepState, detail: impl Into<String>) -> Self {
        Self {
            title,
            state,
            detail: detail.into(),
            tip: None,
            page: None,
        }
    }

    fn tip(mut self, tip: impl Into<String>) -> Self {
        self.tip = Some(tip.into());
        self
    }

    pub(crate) fn page(mut self, page: Option<WindowsPage>) -> Self {
        self.page = page;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeId {
    Internet,
    Clock,
    Blocked,
    Dropped,
    Dht,
    Nobody,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeAction {
    OpenClock,
    Retry,
    Details,
}

impl NoticeAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::OpenClock => "Abrir Data e hora",
            Self::Retry => "Tentar de novo",
            Self::Details => "Ver detalhes",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: NoticeId,
    pub title: String,
    pub text: String,
    /// Botões, em ordem. O primeiro fica em destaque.
    pub actions: Vec<NoticeAction>,
    /// Não é erro: aparece sem alarme.
    pub calm: bool,
}

/// A conexão com o grupo, como o núcleo contou.
#[derive(Debug)]
pub struct Net {
    pub status: NetStatus,
    pub report: Option<NetReport>,
    /// O Windows diz que tem internet.
    pub internet: bool,
    /// Faz tempo que procura e ainda não achou ninguém.
    pub searching_long: bool,
    /// Quando a procura passa a ser longa.
    pub(crate) search_until: Option<Duration>,
    /// Aviso fechado. Só volta se o problema sumir e aparecer de novo.
    dismissed: Option<NoticeId>,
}

impl Default for Net {
    fn default() -> Self {
        Self {
            status: NetStatus::Starting,
            report: None,
            internet: true,
            searching_long: false,
            search_until: None,
            dismissed: None,
        }
    }
}

impl Net {
    pub(crate) fn apply(&mut self, report: NetReport, now: Duration) {
        self.status = report.status;
        let searching = report.status == NetStatus::Searching && report.neighbors == 0;
        self.report = Some(report);
        if !searching {
            self.search_until = None;
            self.searching_long = false;
        } else if self.search_until.is_none() && !self.searching_long {
            self.restart_search(now);
        }
        self.forget_dismissed();
    }

    pub(crate) fn restart_search(&mut self, now: Duration) {
        self.search_until = Some(now + LONG_SEARCH);
        self.searching_long = false;
        self.forget_dismissed();
    }

    pub(crate) fn tick(&mut self, now: Duration) {
        if self.search_until.is_some_and(|at| at <= now) {
            self.search_until = None;
            self.searching_long = self.status == NetStatus::Searching;
        }
        self.forget_dismissed();
    }

    fn forget_dismissed(&mut self) {
        if self.active().map(|n| n.id) != self.dismissed {
            self.dismissed = None;
        }
    }

    pub(crate) fn dismiss(&mut self) {
        self.dismissed = self.active().map(|n| n.id);
    }

    /// O aviso na tela agora.
    pub fn notice(&self) -> Option<Notice> {
        self.active().filter(|n| self.dismissed != Some(n.id))
    }

    fn facts(&self) -> Facts {
        let report = self.report.as_ref();
        let neighbors = report.map_or(0, |r| r.neighbors);
        let relay = report.map_or(CheckState::Pending, |r| r.relay);
        let dht = report.map_or(CheckState::Pending, |r| r.dht);
        let offset = report.and_then(|r| r.clock_offset_secs);
        let clock_failed = report.is_some_and(|r| r.clock == CheckState::Failed);
        Facts {
            relay,
            dht,
            neighbors,
            blocked: neighbors == 0 && relay == CheckState::Failed && dht == CheckState::Failed,
            clock_off: offset.filter(|_| clock_failed),
            clock_known: offset.is_some(),
            dropped: self.status == NetStatus::Offline && neighbors == 0,
            retrying: match report.and_then(|r| r.retry_in_secs) {
                None | Some(0) => "Tentando de novo…".into(),
                Some(secs) => format!("Tentando de novo em {secs}s."),
            },
        }
    }

    /// O aviso que cabe agora. Com alguém conectado só o relógio incomoda: o resto o app já
    /// contornou. Sem internet vem antes de tudo, porque todo o resto falha junto.
    fn active(&self) -> Option<Notice> {
        use NoticeAction::{Details, OpenClock, Retry};
        self.report.as_ref()?;
        let facts = self.facts();
        let alone = facts.neighbors == 0;
        let notice = |id, title: String, text: String, actions: &[NoticeAction]| Notice {
            id,
            title,
            text,
            actions: actions.to_vec(),
            calm: matches!(id, NoticeId::Nobody | NoticeId::Dht),
        };
        if !self.internet && alone {
            let title = "Este PC está sem internet".into();
            return Some(notice(
                NoticeId::Internet,
                title,
                NO_INTERNET.into(),
                &[Retry],
            ));
        }
        if let Some(offset) = facts.clock_off {
            let title = format!("O relógio deste PC está {}", offset_text(offset));
            let text = format!("{CLOCK_WHY} {CLOCK_FIX}");
            return Some(notice(NoticeId::Clock, title, text, &[OpenClock, Retry]));
        }
        let (id, title, text) = if alone && facts.blocked {
            (
                NoticeId::Blocked,
                "Nada de fora respondeu",
                BLOCKED.to_owned(),
            )
        } else if facts.dropped {
            (
                NoticeId::Dropped,
                "A conexão com o grupo caiu",
                facts.retrying,
            )
        } else if alone && facts.dht == CheckState::Failed {
            (
                NoticeId::Dht,
                "Pode demorar mais pra achar a galera",
                format!("A lista pública que o app usa pra achar o grupo não respondeu nesta rede. Ainda dá pra conectar. Se ninguém aparecer, {} Ou tente outra rede.", lower(FIREWALL)),
            )
        } else if self.searching_long {
            (
                NoticeId::Nobody,
                "Ainda não achei ninguém",
                "Pode ser que ninguém esteja com o app aberto. Se tem gente online, confira se o código do grupo é igual ao deles.".to_owned(),
            )
        } else {
            return None;
        };
        Some(notice(id, title.into(), text, &[Retry, Details]))
    }

    /// As etapas de rede do diagnóstico, na ordem em que uma depende da outra.
    pub fn steps(&self) -> Vec<Step> {
        use StepState::{Failed, Ok, Pending, Waiting, Warned};
        let facts = self.facts();

        let title = "Internet";
        let internet = if !self.internet {
            Step::new(
                title,
                Failed,
                "O Windows diz que este PC está sem internet.",
            )
            .tip(NO_INTERNET)
        } else if facts.neighbors > 0
            || facts.relay == CheckState::Ok
            || facts.dht == CheckState::Ok
        {
            Step::new(title, Ok, "Este PC chega na internet.")
        } else if facts.blocked {
            Step::new(title, Failed, "Nenhum serviço de fora respondeu.").tip(BLOCKED)
        } else {
            Step::new(title, Pending, "Testando…")
        };

        let title = "Relógio do Windows";
        let clock = if let Some(offset) = facts.clock_off {
            let detail = format!("Está {}. {CLOCK_WHY}", offset_text(offset));
            Step::new(title, Failed, detail)
                .tip(CLOCK_FIX)
                .page(Some(WindowsPage::Clock))
        } else if facts.clock_known {
            Step::new(title, Ok, "A hora está certa.")
        } else {
            Step::new(
                title,
                Waiting,
                "Conferindo a hora. Se ela estiver errada, o app não acha a galera.",
            )
        };

        let title = "Servidor de reserva";
        let reserve = match facts.relay {
            CheckState::Ok => Step::new(
                title,
                Ok,
                "Conectado. Se a conexão direta não rolar, a conversa passa por ele.",
            ),
            CheckState::Failed => {
                let state = if facts.blocked { Failed } else { Warned };
                Step::new(title, state, "O servidor de reserva ainda não respondeu. Dá pra conectar, mas quem não conseguir conexão direta com você fica sem te ouvir.").tip(
                    "O app continua tentando sozinho. Se não mudar, algum firewall ou antivírus pode estar barrando o Jambo Talk: libere o app.",
                )
            }
            CheckState::Pending => Step::new(title, Pending, "Testando…"),
        };

        let title = "Lista telefônica (DHT)";
        let phonebook = match facts.dht {
            CheckState::Ok => {
                let nodes = self.report.as_ref().map_or(0, |r| r.dht_nodes);
                let detail = match nodes {
                    1 => "Funcionando: 1 computador da lista respondeu.".to_owned(),
                    n => format!("Funcionando: {n} computadores da lista responderam."),
                };
                Step::new(title, Ok, detail)
            }
            CheckState::Failed if facts.neighbors > 0 => Step::new(
                title,
                Waiting,
                "Não respondeu nesta rede, mas você já está com a galera: não faz falta agora.",
            ),
            CheckState::Failed => Step::new(
                title,
                if facts.blocked { Failed } else { Warned },
                "A lista pública que o app usa pra achar o grupo (DHT) ainda não respondeu nesta rede. Dá pra conectar, mas pode demorar mais pra achar a galera.",
            )
            .tip(format!(
                "{FIREWALL} Se continuar, o roteador ou o provedor deve estar barrando esse tipo de conexão (UDP): teste em outra rede, tipo o 4G do celular."
            )),
            CheckState::Pending => Step::new(title, Pending, "Procurando a lista…"),
        };

        let title = "Grupo";
        let friends = if facts.neighbors > 0 {
            let friends = match facts.neighbors {
                1 => "1 amigo".to_owned(),
                n => format!("{n} amigos"),
            };
            Step::new(title, Ok, format!("Conectado a {friends}."))
        } else if facts.dropped {
            let detail = format!("A conexão com o grupo caiu. {}", facts.retrying);
            // O motivo técnico está no registro e no diagnóstico exportado.
            Step::new(title, Failed, detail).tip(BLOCKED)
        } else {
            Step::new(
                title,
                Waiting,
                "Procurando a galera. Se ninguém mais estiver com o app aberto, é normal ficar aqui: não é erro.",
            )
        };

        vec![internet, clock, reserve, phonebook, friends]
    }

    /// A linha de estado na barra de canais.
    pub fn status_text(&self) -> String {
        match self.status {
            NetStatus::Starting => "Ligando a rede…".into(),
            NetStatus::Searching => "Procurando a galera…".into(),
            NetStatus::Connected => "Conectado".into(),
            NetStatus::Offline => match self.report.as_ref().and_then(|r| r.retry_in_secs) {
                None | Some(0) => "Sem conexão · tentando de novo".into(),
                Some(secs) => format!("Sem conexão · tentando em {secs}s"),
            },
        }
    }
}

struct Facts {
    relay: CheckState,
    dht: CheckState,
    neighbors: u32,
    /// Nem o servidor de reserva nem a DHT: nada de fora responde.
    blocked: bool,
    /// Quanto o relógio está errado, se está.
    clock_off: Option<i32>,
    clock_known: bool,
    dropped: bool,
    retrying: String,
}

/// O título do diagnóstico.
pub fn summary(steps: &[Step]) -> String {
    let count = |state| steps.iter().filter(|s| s.state == state).count();
    match (count(StepState::Pending), count(StepState::Failed)) {
        (1.., _) => "Testando sua conexão…".into(),
        (_, 0) if count(StepState::Warned) > 0 => "Dá pra conversar, com um porém".into(),
        (_, 0) => "Tudo certo pra conversar".into(),
        (_, 1) => "Uma coisa precisa de atenção".into(),
        (_, n) => format!("{n} coisas precisam de atenção"),
    }
}

/// Pra seguir no meio de uma frase.
fn lower(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_lowercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

/// "3 minutos adiantado", "2 horas atrasado". Positivo é adiantado.
fn offset_text(secs: i32) -> String {
    let side = if secs > 0 { "adiantado" } else { "atrasado" };
    let (unit, one, many) = match secs.unsigned_abs() {
        86_400.. => (86_400, "dia", "dias"),
        3_600.. => (3_600, "hora", "horas"),
        _ => (60, "minuto", "minutos"),
    };
    let n = ((secs.unsigned_abs() + unit / 2) / unit).max(1);
    format!("{n} {} {side}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: Duration = Duration::from_secs(100);

    fn report(status: NetStatus) -> NetReport {
        NetReport {
            status,
            relay: CheckState::Ok,
            relay_url: None,
            dht: CheckState::Ok,
            dht_nodes: 40,
            clock: CheckState::Ok,
            clock_offset_secs: Some(0),
            neighbors: 0,
            reconnects: 0,
            retry_in_secs: None,
            last_error: None,
            surroundings: None,
        }
    }

    fn net(change: impl FnOnce(&mut NetReport)) -> Net {
        let mut net = Net::default();
        let mut report = report(NetStatus::Searching);
        change(&mut report);
        net.apply(report, T0);
        net
    }

    fn notice(net: &Net) -> Option<NoticeId> {
        net.notice().map(|n| n.id)
    }

    #[test]
    fn um_aviso_por_vez_o_que_mais_explica_o_resto() {
        assert_eq!(notice(&Net::default()), None);
        assert_eq!(notice(&net(|_| {})), None);
        let all_bad = |r: &mut NetReport| {
            r.relay = CheckState::Failed;
            r.dht = CheckState::Failed;
            r.clock = CheckState::Failed;
            r.clock_offset_secs = Some(-7200);
            r.status = NetStatus::Offline;
        };
        let mut worst = net(all_bad);
        assert_eq!(
            worst.notice().unwrap().title,
            "O relógio deste PC está 2 horas atrasado"
        );
        worst.internet = false;
        assert_eq!(notice(&worst), Some(NoticeId::Internet));
        let blocked = net(|r| {
            all_bad(r);
            r.clock = CheckState::Ok;
        });
        assert_eq!(notice(&blocked), Some(NoticeId::Blocked));
        let dropped = net(|r| {
            r.status = NetStatus::Offline;
            r.retry_in_secs = Some(5);
        });
        assert_eq!(dropped.notice().unwrap().text, "Tentando de novo em 5s.");
        assert_eq!(dropped.status_text(), "Sem conexão · tentando em 5s");
        let dht = net(|r| r.dht = CheckState::Failed);
        assert_eq!(notice(&dht), Some(NoticeId::Dht));
        // Com alguém conectado, só o relógio incomoda.
        let fine = net(|r| {
            r.neighbors = 1;
            r.dht = CheckState::Failed;
            r.relay = CheckState::Failed;
        });
        assert_eq!(notice(&fine), None);
    }

    #[test]
    fn procurar_muito_tempo_sem_achar_ninguem_avisa_com_calma() {
        let mut net = net(|_| {});
        net.tick(T0 + Duration::from_secs(59));
        assert_eq!(notice(&net), None);
        // Um relatório novo no meio não recomeça a conta.
        net.apply(report(NetStatus::Searching), T0 + Duration::from_secs(59));
        net.tick(T0 + Duration::from_secs(60));
        assert!(net.notice().unwrap().calm);
        net.dismiss();
        assert_eq!(notice(&net), None);
        // Sumiu e apareceu de novo: volta.
        net.restart_search(T0 + Duration::from_secs(70));
        net.tick(T0 + Duration::from_secs(131));
        assert_eq!(notice(&net), Some(NoticeId::Nobody));
        let mut found = report(NetStatus::Connected);
        found.neighbors = 2;
        net.apply(found, T0 + Duration::from_secs(140));
        assert_eq!(notice(&net), None);
    }

    #[test]
    fn diagnostico_diz_o_que_falhou_e_o_resumo_conta() {
        let good = net(|r| r.neighbors = 1);
        assert_eq!(summary(&good.steps()), "Tudo certo pra conversar");
        assert_eq!(good.steps()[4].detail, "Conectado a 1 amigo.");
        let bad = net(|r| {
            r.relay = CheckState::Failed;
            r.clock = CheckState::Failed;
            r.clock_offset_secs = Some(180);
        });
        let steps = bad.steps();
        // O servidor de reserva é só um porém: a lista telefônica responde.
        assert_eq!(steps[2].state, StepState::Warned);
        assert_eq!(summary(&steps), "Uma coisa precisa de atenção");
        assert_eq!(steps[1].page, Some(WindowsPage::Clock));
        assert!(steps[1].detail.starts_with("Está 3 minutos adiantado."));
        assert_eq!(summary(&Net::default().steps()), "Testando sua conexão…");
    }

    /// Na primeira chamada de verdade, no 4G, tudo funcionava e o diagnóstico dizia que não.
    #[test]
    fn vermelho_so_quando_nada_de_fora_responde() {
        let states = |relay, dht, neighbors| {
            let net = net(|r| (r.relay, r.dht, r.neighbors) = (relay, dht, neighbors));
            let steps = net.steps();
            let all = [&steps[0], &steps[2], &steps[3]].map(|s| s.state);
            (all, summary(&steps), net.notice().map(|n| (n.id, n.calm)))
        };
        use CheckState::{Failed as Bad, Ok as Good};
        use StepState::{Failed, Ok, Waiting, Warned};
        let one = "Dá pra conversar, com um porém".to_owned();
        assert_eq!(
            states(Good, Bad, 0),
            ([Ok, Ok, Warned], one.clone(), Some((NoticeId::Dht, true)))
        );
        assert_eq!(states(Bad, Good, 0), ([Ok, Warned, Ok], one.clone(), None));
        assert_eq!(
            states(Bad, Bad, 0),
            (
                [Failed; 3],
                "3 coisas precisam de atenção".into(),
                Some((NoticeId::Blocked, false))
            )
        );
        // Com a galera conectada, a lista nem conta.
        let fine = "Tudo certo pra conversar".to_owned();
        assert_eq!(states(Good, Bad, 1), ([Ok, Ok, Waiting], fine, None));
        assert_eq!(states(Bad, Bad, 1), ([Ok, Warned, Waiting], one, None));
    }

    #[test]
    fn o_diagnostico_fala_portugues_de_leigo() {
        let state = [CheckState::Ok, CheckState::Failed, CheckState::Pending];
        for check in state {
            let mut dropped = report(NetStatus::Offline);
            (dropped.dht, dropped.relay, dropped.dht_nodes) = (check, check, 12);
            dropped.reconnects = 1;
            dropped.last_error = Some("gossip: os error 10054".into());
            let mut net = Net::default();
            net.apply(dropped, T0);
            for step in net.steps() {
                let text = format!("{} {}", step.detail, step.tip.unwrap_or_default());
                for word in ["BitTorrent", "iroh", "nós", "tráfego", "os error"] {
                    assert!(!text.contains(word), "{text}");
                }
            }
        }
    }
}
