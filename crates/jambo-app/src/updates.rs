//! Atualização automática: confere ao abrir o app e a cada 6 horas, baixa em segundo plano
//! e avisa quando dá pra reiniciar. Em Ajustes dá pra procurar na hora, com o resultado na
//! tela.

use std::time::Duration;

use crate::{cx::Cx, io::Effect, problems::ProblemId};

const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Quanto esperar a resposta da procura, o download andar e o app fechar pra instalar.
const CHECK_WAIT: Duration = Duration::from_secs(60);
const STALL: Duration = Duration::from_secs(3 * 60);
const INSTALL_WAIT: Duration = Duration::from_secs(60);
const NO_ANSWER: &str = "não respondeu";

/// O que aconteceu na última procura feita pelo botão.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckResult {
    Searching,
    UpToDate,
    Downloading,
    Ready,
    Failed,
}

/// O que o nome de uma versão de teste tem e o de uma publicada nunca tem.
const TEST: &str = "-teste";

#[derive(Debug, Default)]
pub struct Updates {
    /// O app de teste não procura versão nova: a publicada é mais velha que ele, e instalar por
    /// cima não é o que a pessoa quer.
    pub off: bool,
    /// Versão nova encontrada.
    pub version: Option<String>,
    /// Progresso do download, de 0 a 1.
    pub progress: f32,
    pub ready: bool,
    pub installing: bool,
    pub error: Option<String>,
    /// Resultado da procura pelo botão de Ajustes.
    pub result: Option<CheckResult>,
    /// Procurando ou baixando agora: o botão no meio espera a mesma.
    busy: bool,
    /// Alguém clicou no botão e espera a resposta.
    asked: bool,
    next: Duration,
    /// Até quando esperar o que foi pedido por último.
    until: Option<Duration>,
}

impl Updates {
    pub(crate) fn of(version: &str) -> Self {
        Self {
            off: version.contains(TEST),
            ..Self::default()
        }
    }

    /// Procura versão nova. Sozinho (`manual` falso) não incomoda ninguém se falhar.
    pub(crate) fn check(&mut self, manual: bool, cx: &mut Cx) {
        self.next = cx.now + EVERY;
        if self.off {
            return;
        }
        if manual {
            self.asked = true;
            self.result = Some(if self.ready {
                CheckResult::Ready
            } else if self.version.is_some() {
                CheckResult::Downloading
            } else {
                CheckResult::Searching
            });
        }
        if !self.ready && !self.busy {
            self.busy = true;
            self.until = Some(cx.now + CHECK_WAIT);
            cx.send(Effect::CheckUpdate);
        }
    }

    pub(crate) fn tick(&mut self, cx: &mut Cx) {
        if self.until.take_if(|until| *until <= cx.now).is_some() {
            if self.installing {
                self.install_failed(NO_ANSWER);
            } else if self.version.is_some() {
                self.downloaded(Err(NO_ANSWER.into()), cx);
            } else {
                self.found(Err(NO_ANSWER.into()), cx);
            }
        }
        if self.next <= cx.now {
            self.check(false, cx);
        }
    }

    pub(crate) fn found(&mut self, found: Result<Option<String>, String>, cx: &mut Cx) {
        if !self.busy || self.version.is_some() {
            return; // Respondeu depois do prazo.
        }
        match found {
            Ok(None) => self.finish(CheckResult::UpToDate),
            Ok(Some(version)) => {
                self.version = Some(version);
                self.progress = 0.0;
                self.until = Some(cx.now + STALL);
                self.answer(CheckResult::Downloading);
                cx.send(Effect::DownloadUpdate);
            }
            Err(err) => {
                // Sem internet, já há outro aviso.
                tracing::info!("procurar atualização: {err}");
                self.finish(CheckResult::Failed);
            }
        }
    }

    pub(crate) fn progress(&mut self, part: f32, cx: &Cx) {
        if self.busy && self.version.is_some() {
            let part = part.clamp(0.0, 1.0);
            if part > self.progress {
                self.until = Some(cx.now + STALL);
            }
            self.progress = part;
        }
    }

    pub(crate) fn downloaded(&mut self, result: Result<(), String>, cx: &mut Cx) {
        if !self.busy || self.version.is_none() {
            return; // Já desistiu dele: o próximo baixa de novo.
        }
        if result.is_ok() {
            self.ready = true;
            self.finish(CheckResult::Ready);
        } else {
            self.version = None;
            self.finish(CheckResult::Failed);
        }
        cx.outcome(ProblemId::Update, result);
    }

    /// O resultado só aparece pra quem clicou no botão.
    fn answer(&mut self, result: CheckResult) {
        if self.asked {
            self.result = Some(result);
        }
    }

    fn finish(&mut self, result: CheckResult) {
        self.answer(result);
        (self.busy, self.asked, self.until) = (false, false, None);
    }

    pub(crate) fn install(&mut self, cx: &mut Cx) {
        if self.ready && !self.installing {
            self.installing = true;
            self.until = Some(cx.now + INSTALL_WAIT);
            self.error = None;
            cx.save(true); // O app fecha logo em seguida.
            cx.send(Effect::InstallUpdate);
        }
    }

    pub(crate) fn install_failed(&mut self, why: &str) {
        (self.installing, self.until) = (false, None);
        self.error = Some(format!("Não consegui instalar ({why}). Feche o app pelo ícone perto do relógio, abra e tente de novo."));
    }

    pub(crate) fn wake(&self) -> Duration {
        self.until.map_or(self.next, |until| until.min(self.next))
    }

    /// A linha embaixo da versão, em Ajustes › Sobre.
    pub fn status_text(&self) -> String {
        if self.off {
            return "Esta é uma versão de teste: ela não se atualiza sozinha. Pra trocar, use a pasta nova que te mandarem.".into();
        }
        match (&self.version, self.result) {
            (Some(version), _) if self.ready => format!("A versão {version} já foi baixada."),
            (_, Some(CheckResult::Searching)) => "Procurando…".into(),
            (Some(version), _) => {
                let percent = (self.progress * 100.0).round();
                format!("Baixando a versão {version}… {percent}%")
            }
            (_, Some(CheckResult::UpToDate)) => "Você já está na versão mais nova.".into(),
            (_, Some(CheckResult::Failed)) => {
                "Não consegui conferir agora. Confira a internet e tente de novo.".into()
            }
            _ => "O app procura sozinho ao abrir e a cada 6 horas.".into(),
        }
    }

    /// A faixa no topo, quando a versão nova já está aqui.
    pub fn banner(&self, in_call: bool) -> Option<String> {
        let version = self.version.as_ref().filter(|_| self.ready)?;
        let when = if in_call {
            "Reinicie quando sair da chamada."
        } else {
            "Reinicie pra usar."
        };
        Some(format!("A versão {version} do Jambo Talk chegou. {when}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checks(cx: &Cx) -> usize {
        let is_check = |e: &&Effect| **e == Effect::CheckUpdate;
        cx.out.iter().filter(is_check).count()
    }

    #[test]
    fn a_versao_de_teste_nunca_procura_nem_oferece_outra() {
        let mut cx = Cx::default();
        let mut updates = Updates::of("0.2.0-teste.20261224.8e2324f");
        updates.check(false, &mut cx);
        updates.check(true, &mut cx);
        cx.now = EVERY * 2;
        updates.tick(&mut cx);
        assert_eq!(checks(&cx), 0);
        assert!(updates.wake() > cx.now, "sem acordar o app à toa");
        // Nem se alguém responder o que não foi perguntado.
        updates.found(Ok(Some("0.1.3".into())), &mut cx);
        assert_eq!(
            (updates.version.clone(), updates.banner(false)),
            (None, None)
        );
        assert!(updates.status_text().contains("versão de teste"));
        for official in ["0.1.3", "0.2.0"] {
            let mut updates = Updates::of(official);
            let mut cx = Cx::default();
            updates.check(false, &mut cx);
            assert_eq!(checks(&cx), 1, "{official}");
        }
    }

    #[test]
    fn clicar_no_meio_da_procura_nao_baixa_duas_vezes_e_responde_a_quem_clicou() {
        let (mut updates, mut cx) = (Updates::default(), Cx::default());
        updates.check(false, &mut cx);
        assert_eq!(updates.result, None);
        updates.check(true, &mut cx);
        assert_eq!(updates.result, Some(CheckResult::Searching));
        updates.found(Ok(Some("9.9.9".into())), &mut cx);
        assert_eq!(updates.result, Some(CheckResult::Downloading));
        updates.progress = 0.5;
        assert_eq!(updates.status_text(), "Baixando a versão 9.9.9… 50%");
        updates.downloaded(Ok(()), &mut cx);
        assert_eq!(updates.result, Some(CheckResult::Ready));
        updates.check(true, &mut cx);
        assert_eq!(updates.result, Some(CheckResult::Ready));
        assert_eq!(checks(&cx), 1);
        let banner = updates.banner(true).unwrap();
        assert!(banner.ends_with("Reinicie quando sair da chamada."));
    }

    #[test]
    fn download_que_cai_avisa_quem_clicou_e_da_pra_tentar_de_novo() {
        let (mut updates, mut cx) = (Updates::default(), Cx::default());
        updates.check(false, &mut cx);
        updates.found(Ok(Some("9.9.9".into())), &mut cx);
        updates.check(true, &mut cx);
        assert_eq!(updates.result, Some(CheckResult::Downloading));
        updates.downloaded(Err("sem internet".into()), &mut cx);
        assert_eq!(updates.result, Some(CheckResult::Failed));
        assert_eq!(updates.version, None);
        assert_eq!(cx.alerts.list(), [ProblemId::Update]);
        updates.check(true, &mut cx);
        assert_eq!(checks(&cx), 2);
    }

    #[test]
    fn sozinha_a_procura_nao_mostra_nada_e_se_repete_a_cada_6_horas() {
        let (mut updates, mut cx) = (Updates::default(), Cx::default());
        updates.tick(&mut cx);
        updates.found(Err("sem internet".into()), &mut cx);
        assert_eq!(updates.result, None);
        assert!(cx.alerts.list().is_empty());
        cx.now = EVERY - Duration::from_secs(1);
        updates.tick(&mut cx);
        assert_eq!(checks(&cx), 1);
        cx.now = EVERY;
        updates.tick(&mut cx);
        assert_eq!(checks(&cx), 2);
    }

    #[test]
    fn pedido_sem_resposta_tem_prazo_e_da_pra_tentar_de_novo() {
        let (mut updates, mut cx) = (Updates::default(), Cx::default());
        updates.check(true, &mut cx);
        cx.now += CHECK_WAIT;
        updates.tick(&mut cx);
        assert_eq!(updates.result, Some(CheckResult::Failed));
        updates.found(Ok(Some("9.9.9".into())), &mut cx);
        assert_eq!(updates.version, None, "atrasada");

        updates.check(true, &mut cx);
        updates.found(Ok(Some("9.9.9".into())), &mut cx);
        cx.now += STALL / 2;
        updates.progress(0.1, &cx);
        cx.now += STALL / 2;
        updates.tick(&mut cx);
        assert!(cx.alerts.list().is_empty(), "devagar, mas anda");
        cx.now += STALL;
        updates.tick(&mut cx);
        assert_eq!(cx.alerts.list(), [ProblemId::Update]);

        updates.check(true, &mut cx);
        updates.found(Ok(Some("9.9.9".into())), &mut cx);
        updates.downloaded(Ok(()), &mut cx);
        updates.install(&mut cx);
        cx.now += INSTALL_WAIT;
        updates.tick(&mut cx);
        assert!(!updates.installing && updates.error.is_some());
        assert_eq!(checks(&cx), 3);
    }

    #[test]
    fn instalar_que_falha_conta_o_motivo() {
        let (mut updates, mut cx) = (Updates::default(), Cx::default());
        updates.install(&mut cx);
        assert!(
            cx.out.is_empty(),
            "sem versão baixada não há o que instalar"
        );
        updates.check(false, &mut cx);
        updates.found(Ok(Some("9.9.9".into())), &mut cx);
        updates.downloaded(Ok(()), &mut cx);
        updates.install(&mut cx);
        assert!(updates.installing);
        updates.install_failed("acesso negado");
        assert!(updates.error.unwrap().contains("(acesso negado)"));
    }
}
