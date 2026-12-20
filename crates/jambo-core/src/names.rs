//! Nomes de pessoas, de canais e do grupo.
//!
//! O que a pessoa digita aqui é recusado se passar do limite. O que chega da
//! rede ou do disco é cortado, sempre do mesmo jeito, pra dois PCs com o mesmo
//! nome recebido mostrarem a mesma coisa.

use crate::error::{CoreError, Result};

/// Tamanho máximo de um nome. O mesmo `maxlength` dos campos do front.
pub const MAX_NAME_CHARS: usize = 32;

/// O nome mostrado quando o que chegou está vazio.
const UNNAMED: &str = "Sem nome";

/// Confere um nome digitado neste PC.
pub fn check(name: &str) -> Result<String> {
    let name = tidy(name);
    if name.is_empty() {
        return Err(CoreError::EmptyName);
    }
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(CoreError::NameTooLong {
            max: MAX_NAME_CHARS,
        });
    }
    Ok(name)
}

/// Faz caber um nome que veio de fora. Aplicar de novo não muda nada.
pub fn fit(name: &str) -> String {
    let cut: String = tidy(name).chars().take(MAX_NAME_CHARS).collect();
    match cut.trim_end() {
        "" => UNNAMED.to_owned(),
        name => name.to_owned(),
    }
}

/// Junta espaços repetidos e tira as pontas e os caracteres de controle.
fn tidy(name: &str) -> String {
    name.split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nome_digitado_e_recusado_se_vazio_ou_comprido() {
        assert!(check(" \n ").is_err());
        assert!(check(&"a".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert_eq!(check("  Só \t de  boa ").unwrap(), "Só de boa");
        // O limite é em letras, não em bytes.
        assert!(check(&"ã".repeat(MAX_NAME_CHARS)).is_ok());
    }

    #[test]
    fn nome_de_fora_e_cortado_e_cortar_de_novo_nao_muda() {
        let corte_no_espaco = format!("{} b", "a".repeat(MAX_NAME_CHARS - 1));
        for name in ["", "\u{7}", "  Bia  ", &"é".repeat(5000), &corte_no_espaco] {
            let once = fit(name);
            assert!(!once.is_empty() && once.chars().count() <= MAX_NAME_CHARS);
            assert_eq!(fit(&once), once);
            assert_eq!(check(&once).unwrap(), once);
        }
        assert_eq!(fit(""), UNNAMED);
        assert_eq!(fit("Bia\n\u{0}Ana"), "Bia Ana");
    }
}
