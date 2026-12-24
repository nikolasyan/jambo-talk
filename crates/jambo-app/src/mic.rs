//! O microfone da chamada: quando pedir pra abrir e fechar, e por que você está mudo.
//!
//! Quem abre, perde, troca e recupera o aparelho é o `jambo-media`. Daqui sai só qual
//! microfone a pessoa quer; o que aconteceu com ele chega em `DeviceEvent`.
//!
//! Regra do mudo: microfone que sumiu, falhou ou demorou só volta a ser ouvido se a pessoa
//! pedir. Ninguém pode estar no ar sem saber.

use std::time::Duration;

use crate::{
    cx::{Cx, SoundWait},
    io::{DeviceError, DeviceEvent, Effect, MicTune, OpenedBy, Ticket},
    problems::ProblemId,
};

const CLICK: &str = "Pra falar, clique no botão do microfone.";

/// Teto da espera por um microfone à parte. Passou disso, é como se não respondesse.
pub(crate) const TEST_WAIT: Duration = Duration::from_secs(8);

/// Teto da espera pela resposta do `jambo-media`, que desiste sozinho de um aparelho travado
/// bem antes disto.
pub(crate) const DEVICE_WAIT: Duration = Duration::from_secs(20);

impl DeviceError {
    /// Por que o microfone não abriu, e o que fazer.
    pub fn mic_text(&self) -> String {
        match self {
            Self::Gone => "Esse microfone não está mais conectado. Conecte ele de novo ou escolha outro em Ajustes › Áudio.".into(),
            Self::NoDevice => "Nenhum microfone encontrado. Conecte um e teste de novo.".into(),
            Self::Blocked => "O Windows bloqueou o microfone. Abra Configurações › Privacidade e segurança › Microfone e ligue \"Permitir que aplicativos da área de trabalho acessem o microfone\".".into(),
            Self::Busy => "O microfone está ocupado ou travado. Feche outros apps que usam ele (Discord, Meet) e tente de novo.".into(),
            Self::ServiceStopped => "O som do Windows parou de funcionar. Reinicie o computador e tente de novo.".into(),
            Self::NoAnswer => "O microfone não respondeu. Desconecte e conecte ele de novo.".into(),
            Self::Other(why) => format!("Não consegui abrir o microfone ({why}). Desconecte e conecte ele de novo, ou escolha outro em Ajustes › Áudio. Se continuar, exporte o diagnóstico em Ajustes › Sobre."),
        }
    }
}

/// O que o botão do microfone mostra, na barra lateral e no pé da chamada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicButton {
    /// Aparece desligado.
    pub off: bool,
    pub label: &'static str,
    /// Pra linha embaixo do seu nome.
    pub status: Option<&'static str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Why {
    /// Entrou no canal, ou clicou no botão estando sem microfone.
    Bring { clicked: bool },
    /// Escolheu em Ajustes.
    Pick,
}

/// Um pedido ainda sem resposta: o de número `Mic::ask`. Vai um por vez.
#[derive(Debug)]
struct Asking {
    device: Option<String>,
    why: Why,
    until: Duration,
}

/// Vai pôr o microfone no ar, assim que o aviso de entrada acabar.
#[derive(Debug, Clone, Copy)]
struct Bring {
    clicked: bool,
    after: Option<SoundWait>,
}

#[derive(Debug, Default)]
pub struct Mic {
    /// Tem um microfone na chamada, aberto e com o aviso de entrada já tocado.
    pub on: bool,
    /// Você está no canal sem microfone nenhum, só ouvindo.
    pub missing: bool,
    /// Nome do último que abriu.
    pub label: String,
    /// Aviso pra mostrar na chamada.
    pub(crate) note: Option<String>,
    /// O resultado de uma troca pedida em Ajustes.
    pub(crate) answer: Option<Result<(), String>>,

    in_call: bool,
    /// O núcleo ainda está entrando no canal: nada vai ao ar antes do `bring`.
    arriving: bool,
    /// Você escolheu ficar no mudo.
    wants_mute: bool,
    /// O microfone parou no meio da chamada: só volta ao ar com um clique.
    needs_click: bool,
    /// O número do último `OpenMic` ou `CloseMic`.
    ask: u32,
    /// O número do último `CloseMic`: o que vier de antes dele já não existe.
    closed: u32,
    /// Há um `OpenMic` sem o `CloseMic` dele.
    requested: bool,
    /// A escolha que está valendo no `jambo-media`. `None` é fechado, e `Some(None)` é o
    /// padrão do Windows.
    chosen: Option<Option<String>>,
    /// Nome do que está aberto.
    open: Option<String>,
    asking: Option<Asking>,
    /// Escolhido em Ajustes, esperando a vez.
    pick: Option<Option<String>>,
    /// O de antes caiu, e o `jambo-media` procura outro.
    searching: bool,
    /// O `jambo-media` calou a voz por conta própria, até um `Effect::ResumeMic`.
    stopped: bool,
    bring: Option<Bring>,
    /// Saiu do canal, mas espera o aviso de saída acabar pra fechar.
    parting: Option<SoundWait>,
    /// Conferindo se o escolhido em Ajustes abre, fora da chamada, até esta hora.
    check: Option<(Ticket, Duration)>,
    /// "O microfone X foi desconectado.", enquanto procura outro.
    gone: String,
}

impl Mic {
    pub fn muted(&self) -> bool {
        self.wants_mute || self.needs_click
    }

    /// Está numa chamada, com ou sem microfone aberto.
    pub(crate) fn in_call(&self) -> bool {
        self.in_call
    }

    /// Numa chamada, ou com o aviso de saída ainda tocando.
    pub(crate) fn sounding(&self) -> bool {
        self.in_call || self.parting.is_some()
    }

    /// Sendo aberto agora, ou esperando o aviso de entrada acabar.
    pub fn opening(&self) -> bool {
        self.in_call && (self.bring.is_some() || self.pick.is_some() || self.waiting())
    }

    fn waiting(&self) -> bool {
        self.asking.is_some() || self.searching
    }

    /// A voz vai voltar ao ar. Devolve se antes é preciso um `Effect::ResumeMic`.
    pub(crate) fn resume(&mut self) -> bool {
        std::mem::take(&mut self.stopped)
    }

    /// Entrando num canal, calado até o `bring`. Trocando de canal, ou voltando logo,
    /// aproveita o que está aberto.
    pub(crate) fn start(&mut self, cx: &mut Cx) {
        if let Some((ticket, _)) = self.check.take() {
            // Não espera a conferência: já entra com este.
            cx.send(Effect::CloseMicTest(ticket));
            self.answer = Some(Ok(()));
        }
        (self.in_call, self.arriving) = (true, true);
        self.parting = None;
        self.on = false;
        self.drop_pick();
    }

    /// A escolha que esperava a vez vale no próximo `bring`, sem conferir.
    fn drop_pick(&mut self) {
        if self.pick.take().is_some() {
            self.answer = Some(Ok(()));
        }
    }

    /// Já no canal. Depois que o aviso acabar, abre o escolhido em Ajustes, se não é ele que
    /// já está aberto, e solta a voz.
    pub(crate) fn bring(&mut self, after: Option<SoundWait>) {
        self.arriving = false;
        let clicked = self.bring.is_some_and(|b| b.clicked);
        self.bring = Some(Bring { clicked, after });
    }

    /// Saindo do canal: mudo na hora, fechado quando o aviso de saída acabar.
    pub(crate) fn release(&mut self, chime: Option<SoundWait>, cx: &mut Cx) {
        (self.in_call, self.arriving) = (false, false);
        (self.on, self.missing, self.needs_click) = (false, false, false);
        self.bring = None;
        self.note = None;
        self.drop_pick();
        self.parting = chime;
        if chime.is_none() || self.open.is_none() || self.waiting() {
            self.close(cx);
        }
    }

    /// Fecha, ou desiste de abrir.
    fn close(&mut self, cx: &mut Cx) {
        let asking = self.asking.take();
        if asking.as_ref().is_some_and(|a| a.why == Why::Pick) {
            self.answer = Some(Ok(()));
        }
        self.searching = false;
        (self.open, self.chosen) = (None, None);
        if std::mem::take(&mut self.requested) {
            self.ask += 1;
            self.closed = self.ask;
            cx.send(Effect::CloseMic { ask: self.ask });
        }
    }

    /// O botão: liga, desliga ou, sem microfone, tenta abrir.
    pub(crate) fn click(&mut self) {
        if self.missing {
            if !self.opening() {
                self.bring = Some(Bring {
                    clicked: true,
                    after: None,
                });
            }
            return;
        }
        let on = self.muted();
        self.wants_mute = !on;
        self.needs_click = false;
        if on {
            self.note = None;
        }
    }

    /// Escolheu outro em Ajustes. O resultado vem em `answer`; se falhar, o de antes
    /// continua.
    pub(crate) fn pick(&mut self, device: Option<String>, cx: &mut Cx) {
        if !self.in_call {
            let ticket = cx.ticket();
            self.check = Some((ticket, cx.now + TEST_WAIT));
            cx.send(Effect::OpenMicTest {
                ticket,
                device,
                tune: MicTune::RAW,
            });
        } else if self.bring.is_some() || self.arriving {
            // Ainda vai abrir, e já abre este.
            self.answer = Some(Ok(()));
        } else {
            self.pick = Some(device);
        }
    }

    /// O escolhido em Ajustes, fora da chamada, abriu ou não. Devolve se era este.
    pub(crate) fn checked(
        &mut self,
        ticket: Ticket,
        result: &Result<String, DeviceError>,
        cx: &mut Cx,
    ) -> bool {
        if self.check.take_if(|(t, _)| *t == ticket).is_none() {
            return false;
        }
        self.answer = Some(match result {
            Ok(label) => {
                self.label.clone_from(label);
                cx.send(Effect::CloseMicTest(ticket));
                Ok(())
            }
            Err(error) => Err(error.mic_text()),
        });
        true
    }

    fn ask(&mut self, device: Option<String>, why: Why, cx: &mut Cx) {
        self.ask += 1;
        // A de antes pode ter parado sem que o aviso chegasse: pede a voz de volta de novo.
        self.stopped |= !std::mem::replace(&mut self.requested, true);
        cx.send(Effect::OpenMic {
            ask: self.ask,
            device: device.clone(),
        });
        let until = cx.now + DEVICE_WAIT;
        self.asking = Some(Asking { device, why, until });
    }

    pub(crate) fn on_device(&mut self, event: DeviceEvent, cx: &mut Cx) {
        let stopped = matches!(
            event,
            DeviceEvent::Lost { .. } | DeviceEvent::Missing { .. }
        );
        if let DeviceEvent::Opened { ask, .. }
        | DeviceEvent::Refused { ask, .. }
        | DeviceEvent::Lost { ask, .. }
        | DeviceEvent::Missing { ask, .. } = &event
        {
            if *ask <= self.closed {
                return;
            }
        }
        // O estado do aparelho vale mesmo num aviso de um pedido antigo.
        match &event {
            DeviceEvent::Opened { name, .. } if self.requested => self.open = Some(name.clone()),
            _ if stopped => (self.stopped, self.open) = (true, None),
            _ => {}
        }
        if !self.requested {
            return; // Já pedi pra fechar.
        }
        // Já a resposta, só a do pedido de agora.
        let now = self.ask;
        match event {
            DeviceEvent::Opened { ask, by, .. } if ask == now => self.opened(by, cx),
            DeviceEvent::Refused { ask, error, .. } if ask == now => self.refused(&error, cx),
            DeviceEvent::Missing { ask, error } if ask == now => self.not_found(&error, cx),
            // Quem estava no ar parou, seja qual for o pedido.
            DeviceEvent::Lost { ask, name, error } if ask == now || self.on => {
                self.lost(&name, &error, cx);
            }
            DeviceEvent::Blind => cx.show(ProblemId::MicWatch),
            old => tracing::debug!("aviso de um pedido antigo do microfone: {old:?}"),
        }
    }

    fn opened(&mut self, by: OpenedBy, cx: &mut Cx) {
        let was_lost = std::mem::take(&mut self.searching);
        cx.alerts.solved(ProblemId::MicSwitch);
        match by {
            // Depois de uma queda, o aviso é o da chamada.
            OpenedBy::Fallback if !was_lost => cx.show(ProblemId::MicDefault),
            OpenedBy::Fallback | OpenedBy::DefaultMoved => {}
            OpenedBy::Asked | OpenedBy::Back | OpenedBy::Recovered => {
                cx.alerts.solved(ProblemId::MicDefault);
            }
        }
        if let Some(done) = self.asking.take() {
            self.chosen = Some(done.device);
            match done.why {
                Why::Bring { clicked: true } => {
                    (self.wants_mute, self.needs_click) = (false, false);
                }
                Why::Bring { clicked: false } => {}
                Why::Pick => {
                    self.needs_click = false;
                    self.answer = Some(Ok(()));
                }
            }
        }
        // Com um aviso de entrada tocando, quem solta a voz é o `bring`.
        if self.bring.is_none() {
            self.ready();
            if self.needs_click && was_lost {
                let name = match self.label.as_str() {
                    "" => "padrão do Windows".to_owned(),
                    label => format!("\"{label}\""),
                };
                let gone = &self.gone;
                let text = format!("{gone} Pra falar pelo {name}, clique no botão do microfone.");
                self.note = Some(text);
            }
        }
    }

    /// O novo não abriu, e o de antes continua.
    fn refused(&mut self, error: &DeviceError, cx: &mut Cx) {
        if self.open.is_none() {
            return self.not_found(error, cx);
        }
        tracing::warn!("o microfone não trocou: {error:?}");
        self.searching = false;
        match self.asking.take().map(|a| a.why) {
            Some(Why::Pick) => self.answer = Some(Err(error.mic_text())),
            _ => cx.show(ProblemId::MicSwitch),
        }
        // O de antes pode ter aberto sozinho com este pedido já feito.
        if self.bring.is_none() && !self.on {
            self.ready();
        }
    }

    /// Não há nenhum aberto. O `jambo-media` continua tentando sozinho e, se conseguir, vem
    /// no mudo.
    fn not_found(&mut self, error: &DeviceError, cx: &mut Cx) {
        tracing::warn!("sem microfone: {error:?}");
        let was_lost = std::mem::take(&mut self.searching);
        let asking = self.asking.take();
        if !self.in_call {
            self.close(cx);
            return;
        }
        let picked = asking.as_ref().is_some_and(|a| a.why == Why::Pick);
        if let Some(done) = asking {
            self.chosen = Some(done.device);
        }
        let text = error.mic_text();
        let reason = if was_lost {
            self.gone.clone()
        } else {
            text.clone()
        };
        self.fail(&reason);
        if picked {
            self.answer = Some(Err(text));
            // Não valeu: volta a pedir o que está em Ajustes.
            self.bring = self.bring.or(Some(Bring {
                clicked: false,
                after: None,
            }));
        }
    }

    /// O microfone caiu. O `jambo-media` já procura outro.
    fn lost(&mut self, name: &str, error: &DeviceError, cx: &mut Cx) {
        if !self.in_call {
            self.parting = None;
            self.close(cx);
            return;
        }
        self.gone = match (name, error) {
            ("", DeviceError::Gone) => "O microfone foi desconectado.".into(),
            (name, DeviceError::Gone) => format!("O microfone \"{name}\" foi desconectado."),
            ("", _) => "O microfone parou de funcionar.".into(),
            (name, _) => format!("O microfone \"{name}\" parou de funcionar."),
        };
        tracing::warn!("{} {error:?}", self.gone);
        (self.searching, self.needs_click, self.on) = (true, true, false);
        self.label.clear();
        self.note = Some(format!("{} Procurando outro…", self.gone));
    }

    fn ready(&mut self) {
        let Some(open) = self
            .open
            .as_ref()
            .filter(|_| self.in_call && !self.arriving)
        else {
            return;
        };
        self.missing = false;
        self.on = true;
        self.label.clone_from(open);
        let text = || format!("O microfone abriu. {CLICK}");
        self.note = self.needs_click.then(text);
    }

    /// Fica no canal só ouvindo.
    fn fail(&mut self, reason: &str) {
        (self.missing, self.needs_click, self.on) = (true, true, false);
        self.label.clear();
        self.note = Some(format!("{reason} Você está só ouvindo. {CLICK}"));
    }

    /// Um aviso do canal acabou.
    pub(crate) fn sound_done(&mut self, ticket: Ticket, cx: &mut Cx) {
        if let Some(bring) = &mut self.bring {
            bring.after.take_if(|wait| wait.ticket == ticket);
        }
        if self.parting.take_if(|wait| wait.ticket == ticket).is_some() {
            self.close(cx);
        }
    }

    /// Faz o que já dá pra fazer: prazos que venceram e pedidos que esperavam a vez.
    pub(crate) fn step(&mut self, cx: &mut Cx) {
        let now = cx.now;
        if let Some((ticket, _)) = self.check.take_if(|(_, until)| *until <= now) {
            cx.send(Effect::CloseMicTest(ticket));
            self.answer = Some(Err(DeviceError::NoAnswer.mic_text()));
        }
        if self.parting.take_if(|wait| wait.until <= now).is_some() {
            self.close(cx);
        }
        if self.asking.as_ref().is_some_and(|a| a.until <= now) {
            self.refused(&DeviceError::NoAnswer, cx);
        }
        if self.waiting() || self.arriving {
            return;
        }
        let due = |b: &mut Bring| b.after.is_none_or(|wait| wait.until <= now);
        if let Some(bring) = self.bring.take_if(due) {
            self.bring_now(bring.clicked, cx);
        } else if self.bring.is_none() {
            if let Some(device) = self.pick.take() {
                self.ask(device, Why::Pick, cx);
            }
        }
    }

    fn bring_now(&mut self, clicked: bool, cx: &mut Cx) {
        let wanted = cx.saved.prefs.mic_id.clone();
        if self.open.is_some() && self.chosen.as_ref() == Some(&wanted) {
            if clicked {
                (self.wants_mute, self.needs_click) = (false, false);
            }
            self.ready();
        } else {
            self.ask(wanted, Why::Bring { clicked }, cx);
        }
    }

    pub(crate) fn wakes(&self) -> impl Iterator<Item = Duration> {
        let bring = self.bring.and_then(|b| b.after).map(|wait| wait.until);
        // Com um pedido aberto, o aviso não tem o que apressar.
        let bring = bring.filter(|_| !self.waiting());
        let parting = self.parting.map(|wait| wait.until);
        let check = self.check.map(|(_, until)| until);
        let asking = self.asking.as_ref().map(|a| a.until);
        [bring, parting, check, asking].into_iter().flatten()
    }

    pub fn button(&self, deafened: bool) -> MicButton {
        let button = |off, label, status| MicButton { off, label, status };
        if self.opening() {
            let text = "Abrindo o microfone…";
            button(true, text, Some(text))
        } else if self.missing {
            button(
                true,
                "Sem microfone: tentar abrir de novo",
                Some("Sem microfone, só ouvindo"),
            )
        } else if deafened || self.muted() {
            button(true, "Ligar microfone", Some("Microfone desligado"))
        } else {
            button(false, "Desligar microfone", None)
        }
    }
}
