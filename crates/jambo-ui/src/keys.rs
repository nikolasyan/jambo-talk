//! A tecla do apertar pra falar, do teclado ou do mouse pro atalho. O nome pra mostrar é
//! `jambo_app::texts::shortcut_label`.

use iced::{
    keyboard::{
        key::{Code, Physical},
        Modifiers,
    },
    mouse,
};

/// O Windows não segura essa tecla pro app: as de mídia, de volume e outras especiais.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

/// As que o Windows segura, fora `F1` a `F24`, `Numpad0` a `Numpad9`, letras e números.
/// É a lista de `virtual_key` e `position`, em `jambo-pc/src/keys.rs`: muda lá, muda aqui.
const HELD: [&str; 41] = [
    "ArrowUp",
    "ArrowDown",
    "ArrowLeft",
    "ArrowRight",
    "Home",
    "End",
    "PageUp",
    "PageDown",
    "Insert",
    "Delete",
    "NumpadAdd",
    "NumpadSubtract",
    "NumpadMultiply",
    "NumpadDivide",
    "NumpadDecimal",
    "NumpadEnter",
    "NumLock",
    "ScrollLock",
    "CapsLock",
    "PrintScreen",
    "Pause",
    "Escape",
    "Minus",
    "Equal",
    "Backspace",
    "Tab",
    "BracketLeft",
    "BracketRight",
    "Enter",
    "Semicolon",
    "Quote",
    "Backquote",
    "Backslash",
    "Comma",
    "Period",
    "Slash",
    "Space",
    "IntlBackslash",
    "IntlRo",
    "IntlYen",
    "NumpadComma",
];

fn can_hold(name: &str) -> bool {
    let number = |prefix, most: u8| {
        let n = name.strip_prefix(prefix).and_then(|n| n.parse().ok());
        n.is_some_and(|n: u8| n <= most)
    };
    let one = |prefix| name.strip_prefix(prefix).is_some_and(|n| n.len() == 1);
    HELD.contains(&name) || number("F", 24) || number("Numpad", 9) || one("Key") || one("Digit")
}

/// `Shift+KeyV`, `F8`. `None` se só um Shift, Ctrl, Alt ou Win foi apertado: ainda falta a
/// tecla.
pub fn shortcut(key: Physical, held: Modifiers) -> Option<Result<String, Refused>> {
    let Physical::Code(code) = key else {
        return Some(Err(Refused));
    };
    let modifier = matches!(
        code,
        Code::ShiftLeft
            | Code::ShiftRight
            | Code::ControlLeft
            | Code::ControlRight
            | Code::AltLeft
            | Code::AltRight
            | Code::SuperLeft
            | Code::SuperRight
    );
    if modifier {
        return None;
    }
    // Os nomes do `iced` são os do navegador, que é como a v0.1.3 guardou.
    let name = format!("{code:?}");
    if !can_hold(&name) {
        return Some(Err(Refused));
    }
    let mut all = String::new();
    for (on, name) in [
        (held.control(), "Control+"),
        (held.alt(), "Alt+"),
        (held.shift(), "Shift+"),
        (held.logo(), "Super+"),
    ] {
        if on {
            all += name;
        }
    }
    Some(Ok(all + &name))
}

/// Só os botões laterais valem.
pub fn mouse_shortcut(button: mouse::Button) -> Option<String> {
    match button {
        mouse::Button::Back => Some("Mouse4".into()),
        mouse::Button::Forward => Some("Mouse5".into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn o_atalho_sai_como_a_versao_com_navegador_guardava() {
        let key = |code, held| shortcut(Physical::Code(code), held)?.ok();
        assert_eq!(key(Code::F8, Modifiers::empty()).as_deref(), Some("F8"));
        let all = Modifiers::CTRL | Modifiers::ALT | Modifiers::SHIFT;
        let full = key(Code::KeyV, all);
        assert_eq!(full.as_deref(), Some("Control+Alt+Shift+KeyV"));
        for (code, name) in [
            (Code::Backquote, "Backquote"),
            (Code::Digit5, "Digit5"),
            (Code::Numpad0, "Numpad0"),
            (Code::NumpadAdd, "NumpadAdd"),
            (Code::ArrowUp, "ArrowUp"),
            (Code::CapsLock, "CapsLock"),
        ] {
            assert_eq!(key(code, Modifiers::empty()).as_deref(), Some(name));
        }
    }

    #[test]
    fn tecla_que_o_windows_nao_segura_e_recusada_na_hora() {
        use iced::keyboard::key::NativeCode;
        for code in [
            Code::AudioVolumeUp,
            Code::MediaPlayPause,
            Code::BrowserHome,
            Code::ContextMenu,
            Code::F25,
        ] {
            let key = shortcut(Physical::Code(code), Modifiers::empty());
            assert_eq!(key, Some(Err(Refused)), "{code:?}");
        }
        let unknown = Physical::Unidentified(NativeCode::Unidentified);
        assert_eq!(shortcut(unknown, Modifiers::empty()), Some(Err(Refused)));
    }

    #[test]
    fn a_lista_e_a_mesma_do_jambo_pc() {
        let theirs = include_str!("../../jambo-pc/src/keys.rs");
        let theirs = theirs.lines().filter_map(|line| {
            let (name, value) = line.trim().strip_prefix('"')?.split_once("\" => ")?;
            (value.starts_with("VK_") || value.starts_with("0x")).then_some(name)
        });
        assert_eq!(theirs.collect::<Vec<_>>(), HELD);
    }

    #[test]
    fn so_um_modificador_ou_o_botao_esquerdo_nao_valem() {
        let shift = shortcut(Physical::Code(Code::ShiftLeft), Modifiers::SHIFT);
        assert_eq!(shift, None);
        assert_eq!(mouse_shortcut(mouse::Button::Left), None);
        assert_eq!(mouse_shortcut(mouse::Button::Middle), None);
        assert_eq!(
            mouse_shortcut(mouse::Button::Back).as_deref(),
            Some("Mouse4")
        );
    }
}
