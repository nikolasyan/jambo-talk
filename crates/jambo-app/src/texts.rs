//! Textos curtos que mais de uma tela usa.

/// "Lucas", "Lucas e Bia", "Lucas, Bia e Rafa", "Lucas, Bia e mais 3".
pub fn join_names(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [a] => (*a).to_owned(),
        [a, b] => format!("{a} e {b}"),
        [a, b, c] => format!("{a}, {b} e {c}"),
        [a, b, rest @ ..] => format!("{a}, {b} e mais {}", rest.len()),
    }
}

/// "1 pessoa", "3 pessoas".
pub fn people(count: usize) -> String {
    match count {
        1 => "1 pessoa".into(),
        _ => format!("{count} pessoas"),
    }
}

/// Um título de canal antes de entrar: quem está lá.
pub fn preview_title(names: &[&str], channel: &str) -> String {
    match names.len() {
        0 => format!("Ninguém no {channel} ainda"),
        1 => format!("{} está no {channel}", join_names(names)),
        _ => format!("{} estão no {channel}", join_names(names)),
    }
}

/// Nome curto do atalho: `Shift+KeyV` vira "Shift + V".
///
/// O atalho são os modificadores, na ordem `Control`, `Alt`, `Shift`, `Super`, e a tecla
/// pela posição no teclado (`KeyV`, `F8`, `Numpad1`), ou `Mouse4` e `Mouse5` pros botões
/// laterais do mouse (o de trás e o da frente).
pub fn shortcut_label(shortcut: &str) -> String {
    let parts = shortcut.split('+').map(|part| {
        let name = match part {
            "Mouse4" => "Mouse 4 (lateral de trás)",
            "Mouse5" => "Mouse 5 (lateral da frente)",
            "Control" => "Ctrl",
            "Super" => "Win",
            "Space" => "Espaço",
            "Backquote" => "`",
            "CapsLock" => "Caps Lock",
            "Backslash" => "\\",
            "BracketLeft" => "[",
            "BracketRight" => "]",
            "Minus" => "-",
            "Equal" => "=",
            "Semicolon" => "Ç",
            "Quote" => "~",
            "Comma" => ",",
            "Period" => ".",
            "Slash" => ";",
            _ => {
                for (start, shown) in [
                    ("Key", ""),
                    ("Digit", ""),
                    ("Numpad", "Num "),
                    ("Arrow", "Seta "),
                ] {
                    if let Some(rest) = part.strip_prefix(start) {
                        return format!("{shown}{rest}");
                    }
                }
                part
            }
        };
        name.to_owned()
    });
    parts.collect::<Vec<_>>().join(" + ")
}

/// Um código de grupo novo. São 16 letras de um alfabeto sem letras parecidas (sem 0/O nem
/// 1/I/L), sorteadas com os bytes que vêm de fora: têm que ser do sorteio do Windows.
pub fn new_group_code(random: [u8; 16]) -> String {
    const ALPHABET: &[u8; 31] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
    let mut code = String::from("jambo");
    for (i, byte) in random.into_iter().enumerate() {
        if i % 4 == 0 {
            code.push('-');
        }
        code.push(char::from(ALPHABET[usize::from(byte) % ALPHABET.len()]));
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nomes_e_pessoas() {
        assert_eq!(join_names(&[]), "");
        assert_eq!(join_names(&["Lucas"]), "Lucas");
        assert_eq!(join_names(&["Lucas", "Bia"]), "Lucas e Bia");
        assert_eq!(join_names(&["Lucas", "Bia", "Rafa"]), "Lucas, Bia e Rafa");
        let many = ["Lucas", "Bia", "Rafa", "Ana", "Caio"];
        assert_eq!(join_names(&many), "Lucas, Bia e mais 3");
        assert_eq!([people(1), people(3)], ["1 pessoa", "3 pessoas"]);
        assert_eq!(preview_title(&[], "Geral"), "Ninguém no Geral ainda");
        assert_eq!(preview_title(&["Bia"], "Geral"), "Bia está no Geral");
        assert_eq!(
            preview_title(&["Bia", "Ana"], "Geral"),
            "Bia e Ana estão no Geral"
        );
    }

    #[test]
    fn atalhos_com_nome_de_teclado_brasileiro() {
        let shown = [
            ("F8", "F8"),
            ("Shift+KeyV", "Shift + V"),
            ("Control+Alt+Digit1", "Ctrl + Alt + 1"),
            ("Super+Numpad5", "Win + Num 5"),
            ("ArrowUp", "Seta Up"),
            ("Semicolon", "Ç"),
            ("Mouse4", "Mouse 4 (lateral de trás)"),
        ];
        for (shortcut, label) in shown {
            assert_eq!(shortcut_label(shortcut), label);
        }
    }

    #[test]
    fn codigo_novo_serve_pro_nucleo() {
        let code = new_group_code([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 30, 31, 255]);
        assert_eq!(code, "jambo-ABCD-EFGH-JKMN-P9AH");
        assert_eq!(jambo_core::config::clean_group_code(&code).unwrap(), code);
    }
}
