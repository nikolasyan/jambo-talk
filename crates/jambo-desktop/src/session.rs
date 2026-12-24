//! O que o Windows conta pro app fora da janela: está desligando, o instalador quer fechar o
//! app, minimizaram, a internet caiu, a pessoa pediu menos movimento.
//!
//! Uma janela que ninguém vê ouve isso numa thread própria. A do iced não serve: no meio de um
//! desenho, ela não teria como esperar a despedida.

use std::{
    cell::RefCell,
    time::{Duration, Instant},
};

use jambo_app::Event;
use windows::{
    core::{w, BOOL, PCWSTR},
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        Networking::NetworkListManager::{
            INetworkListManager, NetworkListManager, NLM_CONNECTIVITY_DISCONNECTED,
        },
        System::{
            Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
            LibraryLoader::GetModuleHandleW,
            Threading::GetCurrentProcessId,
        },
        UI::{
            Accessibility::{SetWinEventHook, HWINEVENTHOOK},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, MessageBoxW,
                RegisterClassExW, SystemParametersInfoW, EVENT_SYSTEM_MINIMIZEEND,
                EVENT_SYSTEM_MINIMIZESTART, IDYES, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_YESNO, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MSG,
                SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
                WINEVENT_OUTOFCONTEXT, WM_DEVICECHANGE, WM_ENDSESSION, WM_QUERYENDSESSION, WM_SETTINGCHANGE,
                WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
            },
        },
    },
};

use crate::{
    jobs::aside,
    mail::{Mail, Note},
};

/// Quanto segurar o desligamento. Passando de uns 5 s, o Windows mostra que o app o prende.
const PATIENCE: Duration = Duration::from_secs(4);

/// De quanto em quanto ver se há internet.
const LOOK: Duration = Duration::from_secs(3);

thread_local! {
    static MAIL: RefCell<Option<Mail>> = const { RefCell::new(None) };
}

/// Começa a ouvir. O que não der pra ligar fica no log: a pessoa não sente falta na hora, e a
/// rede do app percebe a queda da internet por conta própria, só que mais tarde.
pub fn listen(mail: Mail) {
    let theirs = mail.clone();
    let heard = aside("sessao", move || {
        MAIL.set(Some(theirs));
        // SAFETY: a janela e os avisos vivem nesta thread, que nunca termina.
        if let Err(err) = unsafe { hear() } {
            tracing::error!("não vou saber se o Windows desligar: {err}");
        }
    });
    let looked = aside("internet", move || {
        if let Err(err) = look(&mail) {
            tracing::warn!("não vou saber se a internet cair: {err}");
        }
    });
    for err in [heard, looked].into_iter().filter_map(Result::err) {
        tracing::error!("faltou uma thread: {err}");
    }
}

unsafe fn hear() -> windows::core::Result<()> {
    let module = GetModuleHandleW(None)?.into();
    let class = w!("jambo-talk-sessao");
    RegisterClassExW(&WNDCLASSEXW {
        cbSize: size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(on_message),
        hInstance: module,
        lpszClassName: class,
        ..Default::default()
    });
    // Uma janela comum, e não de mensagens: só as comuns ouvem o desligamento.
    CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class,
        w!("Jambo Talk"),
        WS_POPUP,
        0,
        0,
        0,
        0,
        None,
        None,
        Some(module),
        None,
    )?;
    let hook = SetWinEventHook(
        EVENT_SYSTEM_MINIMIZESTART,
        EVENT_SYSTEM_MINIMIZEEND,
        None,
        Some(on_minimize),
        GetCurrentProcessId(),
        0,
        WINEVENT_OUTOFCONTEXT,
    );
    if hook.is_invalid() {
        tracing::warn!("não vou saber se minimizarem a janela");
    }
    let mut message = MSG::default();
    while GetMessageW(&mut message, None, 0, 0).0 > 0 {
        DispatchMessageW(&message);
    }
    Ok(())
}

fn tell(note: Note) {
    MAIL.with_borrow(|mail| {
        if let Some(mail) = mail {
            mail.send(note);
        }
    });
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    match message {
        // Pode desligar. O que há pra fazer é feito no aviso seguinte, se for pra valer.
        WM_QUERYENDSESSION => LRESULT(1),
        // Vale igual pro desligamento e pro instalador (`ENDSESSION_CLOSEAPP`).
        WM_ENDSESSION if w.0 != 0 => {
            tracing::info!("o Windows pediu pra fechar");
            tell(Note::Quit);
            let mail = MAIL.with_borrow(Clone::clone);
            let until = Instant::now() + PATIENCE;
            // Voltando daqui, o Windows já pode matar o processo.
            while mail.as_ref().is_some_and(|mail| !mail.is_closed()) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(20));
            }
            LRESULT(0)
        }
        // Um aparelho entrou ou saiu. Vem pra toda janela, sem precisar pedir.
        WM_DEVICECHANGE => {
            tell(Note::Devices { cams: true });
            LRESULT(1)
        }
        WM_SETTINGCHANGE => {
            tell(Note::Calm(is_calm()));
            LRESULT(0)
        }
        _ => DefWindowProcW(window, message, w, l),
    }
}

unsafe extern "system" fn on_minimize(
    _: HWINEVENTHOOK,
    event: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    tell(Note::Shown(event == EVENT_SYSTEM_MINIMIZEEND));
}

/// A pessoa pediu ao Windows menos movimento.
pub fn is_calm() -> bool {
    let mut animated = BOOL(1);
    // SAFETY: o Windows só preenche o número.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut animated).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    asked.is_ok() && !animated.as_bool()
}

fn look(mail: &Mail) -> windows::core::Result<()> {
    // SAFETY: tudo aqui só pergunta, nesta thread.
    let manager: INetworkListManager = unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL)?
    };
    let mut before = None;
    loop {
        // Sem resposta, vale o de antes: melhor não dizer que caiu.
        if let Ok(now) = unsafe { manager.GetConnectivity() } {
            let online = now != NLM_CONNECTIVITY_DISCONNECTED;
            if before.replace(online) != Some(online) {
                mail.event(Event::Internet(online));
            }
        }
        std::thread::sleep(LOOK);
    }
}

/// Uma caixa do Windows, pra quando não há tela do app onde avisar.
pub fn message_box(text: &str) {
    show(text, MB_OK);
}

/// A mesma, com "Sim" e "Não".
pub fn ask(text: &str) -> bool {
    show(text, MB_YESNO) == IDYES
}

fn show(text: &str, buttons: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: o texto termina em zero e vive até a pessoa fechar a caixa.
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(text.as_ptr()),
            w!("Jambo Talk"),
            buttons | MB_ICONERROR | MB_SETFOREGROUND,
        )
    }
}
