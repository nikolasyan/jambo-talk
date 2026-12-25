//! A volta sozinho: a placa de vídeo se perdeu, ou um erro vai derrubar o app. Ele solta os
//! aparelhos, grava o que falta, avisa o grupo, abre outro no lugar e fecha. O novo entra no mesmo canal.
//!
//! São duas voltas ao canal em 5 minutos. A terceira abre fora do canal, e caindo de novo logo
//! em seguida não abre mais: uma placa morta não pode reabrir o app pra sempre.

use std::{
    io,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::channel,
        Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use jambo_app::{problems::ProblemId, settings::Saved};
use serde_json::{json, Value};

use crate::jobs::aside;

/// O argumento que diz que este app abriu no lugar de outro.
const FLAG: &str = "--volta";

const WINDOW_SECS: u64 = 5 * 60;
const MOST: usize = 2;

/// Quanto soltar, gravar e sair do grupo podem demorar, tudo junto: ninguém fica esperando com a tela parada.
const PATIENCE: Duration = Duration::from_secs(3);

/// Quanto esperar antes de cada nova tentativa de abrir o outro. O Windows sem memória pode recusar
/// agora e aceitar em seguida: o microfone, a câmera e a tela acabaram de ser soltos.
const PAUSES: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// Como a pessoa estava.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub channel: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    /// A janela estava na bandeja ou minimizada.
    pub hidden: bool,
}

/// As voltas de antes, que passam de um app pro outro.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// Em segundos desde 1970.
    times: Vec<u64>,
    /// A última já foi fora do canal.
    out: bool,
}

/// O que o app novo recebe.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Back {
    pub place: Place,
    pub history: History,
    /// Foi a placa de vídeo, e não um erro do app.
    pub card: bool,
    /// O processo que está saindo.
    pub old: u32,
}

/// `None`: caiu vezes demais, melhor ficar fechado.
pub fn plan(place: Place, before: &History, card: bool, now: u64) -> Option<Back> {
    let recent = before.times.iter().copied();
    let mut times: Vec<_> = recent
        .filter(|at| now.saturating_sub(*at) < WINDOW_SECS)
        .collect();
    let out = times.len() >= MOST;
    if out && before.out {
        return None;
    }
    times.push(now);
    let channel = place.channel.filter(|_| !out);
    Some(Back {
        place: Place { channel, ..place },
        history: History { times, out },
        card,
        old: std::process::id(),
    })
}

impl Back {
    fn args(&self) -> [String; 2] {
        let text = json!({
            "canal": self.place.channel,
            "mudo": self.place.muted,
            "surdo": self.place.deafened,
            "escondido": self.place.hidden,
            "voltas": self.history.times,
            "fora": self.history.out,
            "placa": self.card,
            "antigo": self.old,
        });
        [FLAG.into(), text.to_string()]
    }

    /// `None` numa abertura comum, ou se o texto não é nosso.
    pub fn from_args(args: impl Iterator<Item = String>) -> Option<Self> {
        let text = args.skip_while(|arg| arg != FLAG).nth(1)?;
        let value: Value = serde_json::from_str(&text).ok()?;
        let flag = |name: &str| value[name].as_bool().unwrap_or(false);
        let times = value["voltas"].as_array()?;
        Some(Self {
            place: Place {
                channel: value["canal"].as_str().map(Into::into),
                muted: flag("mudo"),
                deafened: flag("surdo"),
                hidden: flag("escondido"),
            },
            history: History {
                times: times.iter().filter_map(Value::as_u64).collect(),
                out: flag("fora"),
            },
            card: flag("placa"),
            old: value["antigo"].as_u64()?.try_into().ok()?,
        })
    }

    /// O que contar pra pessoa.
    pub fn notice(&self) -> ProblemId {
        match (&self.place.channel, self.card) {
            _ if self.history.out => ProblemId::CameBackOut,
            (Some(_), _) => ProblemId::CameBack,
            // Não estava em canal nenhum: não há volta pra contar, só o motivo.
            (None, true) => ProblemId::VideoCard,
            (None, false) => ProblemId::Crashed,
        }
    }
}

/// O código do grupo está preso com quem caiu: não dá pra ler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held;

/// O que dá pra fazer com o app já caindo, sem a thread das telas.
pub struct Rescue {
    pub history: History,
    /// Grava estes ajustes.
    pub save: Box<dyn Fn(&Saved) + Send + Sync>,
    /// Sai do grupo.
    pub leave: Box<dyn Fn() + Send + Sync>,
    /// Desliga microfone, câmera e tela.
    pub shut: Box<dyn Fn() + Send + Sync>,
    now: Mutex<Now>,
    /// Pra tirar do diagnóstico.
    codes: Mutex<Vec<String>>,
    done: AtomicBool,
}

#[derive(Default)]
struct Now {
    place: Place,
    unsaved: Option<Saved>,
}

impl Rescue {
    pub fn new(
        history: History,
        save: impl Fn(&Saved) + Send + Sync + 'static,
        leave: impl Fn() + Send + Sync + 'static,
        shut: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            history,
            save: Box::new(save),
            leave: Box::new(leave),
            shut: Box::new(shut),
            now: Mutex::default(),
            codes: Mutex::default(),
            done: AtomicBool::new(false),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Como tudo está agora. `unsaved` são os ajustes que ainda não foram pro disco.
    pub fn note(&self, place: Place, unsaved: Option<Saved>, codes: &[&str]) {
        *self.lock() = Now { place, unsaved };
        let mut known = self.codes.lock().unwrap_or_else(PoisonError::into_inner);
        if *known != codes {
            *known = codes.iter().map(|&code| code.to_owned()).collect();
        }
    }

    /// O código de cada grupo guardado neste PC.
    pub fn codes(&self) -> Result<Vec<String>, Held> {
        match self.codes.try_lock() {
            Ok(codes) => Ok(codes.clone()),
            Err(TryLockError::Poisoned(codes)) => Ok(codes.into_inner().clone()),
            Err(TryLockError::WouldBlock) => Err(Held),
        }
    }

    /// O app está fechando do jeito certo: não há o que salvar nem por que voltar.
    pub fn stand_down(&self) {
        self.done.store(true, Ordering::SeqCst);
    }

    /// Solta os aparelhos, grava, sai do grupo e diz como voltar. Uma vez só: `None` se outro já
    /// cuida disto.
    pub fn prepare(self: &Arc<Self>, card: bool, now: u64) -> Option<Option<Back>> {
        if self.done.swap(true, Ordering::SeqCst) {
            return None;
        }
        // Cada parte na sua thread e todas com o mesmo prazo: a que caiu pode estar segurando
        // algo daqui, e um disco preso não pode impedir o microfone de fechar.
        let until = Instant::now() + PATIENCE;
        let (say, place) = channel();
        // Ninguém manda nada por aqui: fecha quando as três acabam.
        let (busy, done) = channel::<()>();
        let part = |name: &str, job: Box<dyn FnOnce(&Self) + Send>| {
            let (rescue, busy) = (self.clone(), busy.clone());
            let _ = aside(name, move || {
                job(&rescue);
                drop(busy);
            });
        };
        part("resgate-soltar", Box::new(|rescue| (rescue.shut)()));
        part("resgate-sair", Box::new(|rescue| (rescue.leave)()));
        part(
            "resgate-gravar",
            Box::new(move |rescue| {
                let state = std::mem::take(&mut *rescue.lock());
                let _ = say.send(state.place);
                if let Some(saved) = &state.unsaved {
                    (rescue.save)(saved);
                }
            }),
        );
        drop(busy);
        let left = || until.saturating_duration_since(Instant::now());
        let place = place.recv_timeout(left()).unwrap_or_default();
        let _ = done.recv_timeout(left());
        Some(plan(place, &self.history, card, now))
    }
}

/// Por que não vai abrir outro no lugar.
#[derive(Debug)]
pub enum Stopped {
    /// Caiu vezes demais.
    TooMany,
    /// O Windows não deixou.
    Refused(io::Error),
}

pub type GaveUp = fn(&Rescue, card: bool, why: &Stopped);

/// O deste programa.
static RESCUE: OnceLock<Arc<Rescue>> = OnceLock::new();

/// Daqui pra frente, a placa perdida e um erro do app abrem outro no lugar. `gave_up` conta
/// pra pessoa que não vai abrir mais.
pub fn watch(rescue: Arc<Rescue>, gave_up: GaveUp, before_exit: fn()) {
    if RESCUE.set(rescue).is_err() {
        return;
    }
    jambo_ui::on_lost(move || {
        run(true, gave_up);
        before_exit();
        std::process::exit(1);
    });
    // Sem o `abort`, um pânico numa thread não derruba o app, e abrir outro faria dois.
    if cfg!(panic = "abort") {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            before(info);
            run(jambo_ui::is_lost(), gave_up);
        }));
    }
}

/// Um resgate por vez. Quem chega depois espera o primeiro: se seguisse, fecharia o app antes
/// de o outro abrir.
fn turn() -> Option<MutexGuard<'static, ()>> {
    static TURN: Mutex<()> = Mutex::new(());
    // O tempo de o primeiro soltar tudo e gastar todas as tentativas, com folga.
    let until = Instant::now() + PATIENCE * 2 + PAUSES.iter().sum::<Duration>();
    while Instant::now() < until {
        match TURN.try_lock() {
            Ok(turn) => return Some(turn),
            Err(TryLockError::Poisoned(turn)) => return Some(turn.into_inner()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(PATIENCE / 30),
        }
    }
    None
}

/// Tenta abrir. Se o Windows recusar, espera e tenta de novo.
fn insist(pauses: &[Duration], mut open: impl FnMut() -> io::Result<()>) -> io::Result<()> {
    for pause in pauses {
        match open() {
            Ok(()) => return Ok(()),
            Err(err) => tracing::warn!("ainda não consegui reabrir o app: {err}"),
        }
        std::thread::sleep(*pause);
    }
    open()
}

fn run(card: bool, gave_up: GaveUp) {
    let Some(_turn) = turn() else {
        return;
    };
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |d| d.as_secs());
    let Some(rescue) = RESCUE.get() else {
        return;
    };
    let Some(back) = rescue.prepare(card, now) else {
        return;
    };
    let Some(back) = back else {
        return gave_up(rescue, card, &Stopped::TooMany);
    };
    let opened = insist(&PAUSES, || {
        let exe = std::env::current_exe()?;
        Command::new(exe).args(back.args()).spawn().map(drop)
    });
    if let Err(err) = opened {
        tracing::error!("não consegui reabrir o app: {err}");
        gave_up(rescue, card, &Stopped::Refused(err));
    }
}

/// Espera o app de antes sair, por uns segundos no máximo.
#[cfg(windows)]
pub fn wait_for_old(back: &Back) {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    // SAFETY: o número é do processo que nos abriu. Se ele já saiu, não abre, e tudo bem.
    unsafe {
        if let Ok(old) = OpenProcess(PROCESS_SYNCHRONIZE, false, back.old) {
            WaitForSingleObject(old, 8_000);
            let _ = CloseHandle(old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn there() -> Place {
        Place {
            channel: Some("geral".into()),
            muted: true,
            deafened: false,
            hidden: true,
        }
    }

    #[test]
    fn volta_duas_vezes_pro_canal_depois_fora_dele_e_depois_para() {
        let mut history = History::default();
        for now in [1_000, 1_010] {
            let back = plan(there(), &history, true, now).unwrap();
            assert_eq!(back.place, there());
            assert_eq!(back.notice(), ProblemId::CameBack);
            history = back.history;
        }
        let out = plan(there(), &history, true, 1_020).unwrap();
        assert_eq!(out.place.channel, None);
        assert!(out.place.muted);
        assert_eq!(out.notice(), ProblemId::CameBackOut);
        assert_eq!(plan(there(), &out.history, true, 1_030), None);
        // Uma queda muito depois é outra história.
        let later = plan(there(), &out.history, true, 1_020 + WINDOW_SECS).unwrap();
        assert_eq!(later.place, there());
    }

    #[test]
    fn o_app_novo_recebe_tudo_pelos_argumentos() {
        let mut back = plan(there(), &History::default(), false, 7).unwrap();
        back.place.channel = Some("canal \"com aspas\" e ç".into());
        let args = std::iter::once("jambo.exe".to_owned()).chain(back.args());
        assert_eq!(Back::from_args(args), Some(back));
        let none = |args: &[&str]| Back::from_args(args.iter().map(|a| (*a).to_owned()));
        assert_eq!(none(&["jambo.exe"]), None);
        assert_eq!(none(&["jambo.exe", FLAG]), None);
        assert_eq!(none(&["jambo.exe", FLAG, "{}"]), None);
    }

    #[test]
    fn sem_canal_conta_so_o_motivo() {
        let back = |card| plan(Place::default(), &History::default(), card, 7).unwrap();
        assert_eq!(back(true).notice(), ProblemId::VideoCard);
        assert_eq!(back(false).notice(), ProblemId::Crashed);
    }

    #[test]
    fn o_resgate_grava_sai_do_grupo_e_so_acontece_uma_vez() {
        let (say, heard) = channel();
        let (say_too, say_last) = (say.clone(), say.clone());
        let rescue = Arc::new(Rescue::new(
            History::default(),
            move |_| say.send("gravou").unwrap(),
            move || say_too.send("saiu").unwrap(),
            move || say_last.send("soltou").unwrap(),
        ));
        rescue.note(there(), Some(Saved::default()), &[]);
        let back = rescue.prepare(true, 5).unwrap().unwrap();
        assert_eq!(back.place, there());
        assert!(back.card);
        let mut all: Vec<_> = heard.try_iter().collect();
        all.sort_unstable();
        assert_eq!(all, ["gravou", "saiu", "soltou"]);
        assert!(rescue.prepare(false, 6).is_none());
    }

    #[test]
    fn windows_sem_recursos_nao_faz_desistir_na_primeira() {
        let short = [Duration::ZERO; 3];
        let refuse = || io::Error::from_raw_os_error(1450);
        let mut tries = 0;
        let opened = insist(&short, || {
            tries += 1;
            if tries < 3 {
                return Err(refuse());
            }
            Ok(())
        });
        assert!(opened.is_ok());
        assert_eq!(tries, 3);

        // Recusando sempre, para e diz o motivo.
        let mut tries = 0;
        let opened = insist(&short, || {
            tries += 1;
            Err(refuse())
        });
        assert_eq!(opened.unwrap_err().raw_os_error(), Some(1450));
        assert_eq!(tries, 4);
    }

    #[test]
    fn fechando_direito_nao_volta() {
        let rescue = Arc::new(Rescue::new(History::default(), |_| {}, || {}, || {}));
        rescue.stand_down();
        assert!(rescue.prepare(true, 5).is_none());
    }

    #[test]
    fn quem_trava_no_resgate_nao_prende_a_volta() {
        // O disco preso não segura o resto: sai do grupo e solta os aparelhos igual.
        let (say, heard) = channel();
        let say_too = say.clone();
        let rescue = Arc::new(Rescue::new(
            History::default(),
            |_| std::thread::sleep(Duration::from_secs(60)),
            move || say.send("saiu").unwrap(),
            move || say_too.send("soltou").unwrap(),
        ));
        rescue.note(there(), Some(Saved::default()), &[]);
        let started = Instant::now();
        let back = rescue.prepare(true, 5).unwrap().unwrap();
        assert_eq!(back.place, there());
        assert!(started.elapsed() < PATIENCE + Duration::from_secs(1));
        let mut all: Vec<_> = heard.try_iter().collect();
        all.sort_unstable();
        assert_eq!(all, ["saiu", "soltou"]);
    }
}
