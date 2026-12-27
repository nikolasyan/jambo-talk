//! O Jambo Talk. Aqui só se monta: quem faz é o resto do crate.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::sync::{Arc, Mutex, PoisonError};

use jambo_app::{problems::ProblemId, storage::Store};
use jambo_pc::{
    crash,
    logs::{self, LogGuard},
    photo,
    tray::{Tray, TrayEvent},
    update::Updater,
};
use jambo_talk::{
    alone::{self, Entry},
    capture::WindowsEyes,
    comeback::{self, Back, Held, Rescue, Stopped},
    mail::{Mail, Note},
    net,
    outside::{self, Pc, TEST, VERSION},
    program::{Program, Setup},
    session, sound, window,
};
use jambo_video::{Engine, Graphics};

/// O mesmo desde a v0.1: dele saem a pasta de dados e a trava de um app só.
const ID: &str = "com.nikolasyan.jambotalk";

/// Onde procurar versão nova: o repositório só dos instaladores, que pode ainda não existir, e o
/// do código, de onde elas saem hoje e que um dia fecha (ADR 0022).
const NOTICES: [&str; 2] = [
    "https://github.com/nikolasyan/jambo-talk-instaladores/releases/latest/download/latest.json",
    "https://github.com/nikolasyan/jambo-talk/releases/latest/download/latest.json",
];
/// A chave que confere os instaladores. É a pública, a mesma da v0.1.3.
const KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDExODE3QjE2MjM3NzFCN0QKUldSOUczY2pGbnVCRVdpKzNGUkppR0d1RndnRnN1bUtTVlgxUk9kWTVsS0p4VGM0b3VvU1NXSDIK";

const WINDOW_ICON: &[u8] = include_bytes!("../icons/128x128.png");
const TRAY_ICON: &[u8] = include_bytes!("../icons/32x32.png");

const NO_FOLDER: &str = "O Jambo Talk não abriu.\n\nO Windows não disse onde fica a pasta dos seus dados.\n\nReinicie o PC e tente de novo.";
const STUCK: &str = "O Jambo Talk já está aberto, mas não respondeu.\n\nEle pode estar abrindo, fechando ou travado.\n\nEspere um pouco e tente de novo. Se continuar, reinicie o PC.";

/// Enquanto existir, o log vai pro arquivo.
static LOG: Mutex<Option<LogGuard>> = Mutex::new(None);

fn main() {
    // Pelo Vulkan e pelo OpenGL, a janela escondida voltava toda branca num driver Intel antigo. O
    // DirectX 12 vem com o Windows, e é nele que a queda da placa foi testada. Sem ele, o iced desenha no
    // processador. Precisa vir antes de qualquer thread.
    if std::env::var_os("WGPU_BACKEND").is_none() {
        std::env::set_var("WGPU_BACKEND", "dx12");
    }
    let back = Back::from_args(std::env::args());
    if let Some(back) = &back {
        comeback::wait_for_old(back);
    }
    let Some(data_dir) = outside::data_dir(ID) else {
        return session::message_box(NO_FOLDER);
    };
    let (mail, inbox, bell) = window::connect();

    // Com `JAMBO_DATA_DIR`, nos testes com dois apps no mesmo PC, a trava fica desligada.
    let alone = outside::asked_dir().is_none();
    let again = mail.clone();
    let lock = outside::lock(ID, &data_dir);
    let entry = alone.then(|| alone::enter(&lock, move || again.send(Note::Show), alone::PATIENCE));
    let (door, _here, unlocked) = match entry {
        None => (None, None, None),
        Some(Ok(Entry::Mine(door, here))) => (Some(door), here, None),
        // O que já estava aberto mostra a janela dele.
        Some(Ok(Entry::Shown)) => return,
        Some(Ok(Entry::Stuck)) => return session::message_box(STUCK),
        Some(Err(err)) => (None, None, Some(err)),
    };

    let mut problems = Vec::new();
    let logs = logs::dir(&data_dir);
    let guard = logs::init(&data_dir);
    // Voltando sozinho, o aviso da volta já conta da queda.
    if crash::happened(&logs) && back.is_none() {
        problems.push(ProblemId::Crashed);
    }
    crash::keep(logs, VERSION);
    if guard.is_none() {
        problems.push(ProblemId::NoLog);
    }
    *LOG.lock().unwrap_or_else(PoisonError::into_inner) = guard;
    tracing::info!(versao = VERSION, pasta = %data_dir.display(), "Jambo Talk abrindo");
    if let Some(err) = unlocked {
        tracing::error!("sem a trava de um app só: {err}");
    }

    let tray = start_tray(&mail);
    if tray.is_none() {
        problems.push(ProblemId::NoTray);
    }
    let (store, loaded) = Store::open(&data_dir, &outside::old_settings(ID));
    // Só pra testar, e nunca com a pasta de verdade: janela fora da vista, e nada de rede, que
    // faria o Windows perguntar do firewall.
    let apart = (!alone || TEST.is_some()) && std::env::args().any(|arg| arg == "--parado");
    // O app de teste não vira o publicado, nem oferece isso: seria voltar pra uma versão velha.
    let updater = match apart || TEST.is_some() {
        true => Err("aberto só pra testar".into()),
        false => Updater::new(&NOTICES, KEY, VERSION)
            .map(Arc::new)
            .map_err(|e| e.to_string()),
    };
    if updater.is_ok() {
        // Fora do caminho: a pasta temporária pode ter milhares de arquivos.
        let sweeper = std::thread::Builder::new().name("limpeza".into());
        if let Err(err) = sweeper.spawn(jambo_pc::update::sweep) {
            tracing::warn!("sem limpar os instaladores antigos: {err}");
        }
    }
    let windows = Arc::new(outside::Windows::default());
    let hidden = tray.is_some() && back.as_ref().is_some_and(|back| back.place.hidden);
    let setup = Setup {
        version: VERSION,
        data_dir,
        store,
        loaded,
        dial: match apart {
            true => net::nowhere(),
            false => net::internet(),
        },
        kit: sound::windows(),
        eyes: Arc::new(WindowsEyes),
        graphics: Arc::new(Graphics::after_window()),
        engine: Engine::Auto,
        pc: windows.clone(),
        updater,
        problems,
        back,
    };
    let mut program = match Program::start(setup, mail.clone(), inbox) {
        Ok(program) => program,
        Err(err) => {
            tracing::error!("não consegui abrir: {err}");
            return session::message_box(&format!(
                "O Jambo Talk não abriu.\n\nO Windows não deu o que ele precisa pra funcionar: {err}.\n\nFeche outros programas ou reinicie o PC e tente de novo."
            ));
        }
    };
    program.ui.set_reduce_motion(session::is_calm());
    let rescue = program.rescue();
    comeback::watch(rescue.clone(), gave_up, flush);
    session::listen(mail);

    let settings = window::Settings {
        windows,
        icon: picture(WINDOW_ICON),
        tray: tray.is_some(),
        hidden,
        apart,
        door,
    };
    if let Err(err) = window::run(program, bell, settings) {
        tracing::error!("a janela não abriu: {err}");
        // A caixa pode ficar aberta por horas: nada de microfone atrás dela.
        (rescue.shut)();
        offer(
            &rescue,
            &format!("O Jambo Talk não conseguiu abrir a janela.\n\nA placa de vídeo não respondeu: {err}.\n\nAtualize o driver da placa de vídeo, reinicie o PC e tente de novo."),
        );
    }
    drop(tray);
    flush();
}

fn start_tray(mail: &Mail) -> Option<Tray> {
    let mail = mail.clone();
    let (rgba, side) = picture(TRAY_ICON)?;
    let tray = Tray::start(rgba, side, move |event| {
        mail.send(match event {
            TrayEvent::Open => Note::Show,
            TrayEvent::Quit => Note::Quit,
        });
    });
    // Sem ela, fechar a janela fecha o app.
    tray.map_err(|err| tracing::error!("sem o ícone perto do relógio: {err}"))
        .ok()
}

fn picture(png: &[u8]) -> Option<(Vec<u8>, u32)> {
    let picture = photo::open(png)
        .map_err(|err| tracing::error!("um ícone do app não abriu: {err}"))
        .ok()?;
    Some((picture.rgba, picture.width))
}

/// Grava no arquivo o que o log ainda guarda.
fn flush() {
    drop(LOG.lock().unwrap_or_else(PoisonError::into_inner).take());
}

/// Caiu vezes demais, ou o Windows não abriu outro: fica fechado, e a pessoa sabe por quê.
fn gave_up(rescue: &Rescue, card: bool, why: &Stopped) {
    if let Stopped::Refused(err) = why {
        let fell = match card {
            true => "A placa de vídeo reiniciou",
            false => "O app deu erro",
        };
        return offer(
            rescue,
            &format!("O Jambo Talk fechou.\n\n{fell}, e o Windows não deixou ele se abrir de novo: {err}\n\nFeche outros programas pra liberar memória e abra o app de novo. Se não abrir, reinicie o PC."),
        );
    }
    let why = match card {
        true => "A placa de vídeo reiniciou várias vezes seguidas, e o app não consegue desenhar a janela.",
        false => "O app deu erro várias vezes seguidas.",
    };
    offer(
        rescue,
        &format!("O Jambo Talk fechou.\n\n{why}\n\nAtualize o driver da placa de vídeo, reinicie o PC e abra o app de novo."),
    );
}

/// Conta o que houve e se oferece pra salvar o diagnóstico: sem o app abrir, ninguém chega em
/// Ajustes.
fn offer(rescue: &Rescue, text: &str) {
    let question = "Se continuar, mande o diagnóstico pra quem cuida do app. Salvar ele agora na pasta Downloads?";
    if !session::ask(&format!("{text}\n\n{question}")) {
        return;
    }
    flush();
    let logs = outside::data_dir(ID).map(|dir| logs::dir(&dir));
    let place = match (TEST, &logs) {
        (Some(_), Some(logs)) => format!("Os registros ficam em {}", logs.display()),
        _ => format!("Os registros ficam na pasta {ID}\\logs, dentro de %APPDATA%. Cole %APPDATA% na barra do Explorador de Arquivos pra chegar lá."),
    };
    let saved = match (logs, rescue.codes()) {
        (Some(logs), Ok(codes)) => {
            let summary = outside::describe(VERSION, "não perguntei: o app estava caindo", text);
            let secrets: Vec<_> = codes.iter().map(String::as_str).collect();
            outside::Windows::default().export(&logs, &summary, &secrets)
        }
        (None, _) => Err("não achei a pasta dos registros".into()),
        // Sem saber os códigos, não dá pra garantir que eles ficam de fora.
        (_, Err(Held)) => Err("o app travou no meio".into()),
    };
    if let Err(err) = saved {
        session::message_box(&format!(
            "Não consegui salvar o diagnóstico.\n\nO motivo: {err}.\n\n{place}"
        ));
    }
}
