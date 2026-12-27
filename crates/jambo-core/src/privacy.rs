//! Limpa um texto de log antes de ele sair do PC.
//!
//! O "Exportar diagnóstico" junta os logs num arquivo que a pessoa manda pros
//! amigos. O log das bibliotecas de rede pode citar endereços, então IPs, o nome
//! do usuário do Windows (que aparece nos caminhos) e os segredos conhecidos, como
//! o código do grupo, são trocados aqui.

use std::net::{Ipv4Addr, Ipv6Addr};

const HIDDEN: &str = "•••";

/// Devolve o texto sem IPs, sem o nome do usuário do Windows e sem os `secrets`.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut clean = text.to_owned();
    for secret in secrets.iter().filter(|s| !s.trim().is_empty()) {
        clean = clean.replace(secret, HIDDEN);
    }
    hide_ipv6(&hide_ipv4(&hide_user(&clean)))
}

/// `C:\Users\fulano\AppData` vira `C:\Users\•••\AppData`, também com as barras
/// dobradas do JSON.
fn hide_user(text: &str) -> String {
    const FOLDER: &str = "users";
    let is_slash = |c: char| c == '\\' || c == '/';
    // Só troca A-Z: os índices continuam valendo no texto original.
    let lower = text.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for (at, _) in lower.match_indices(FOLDER) {
        let after = at + FOLDER.len();
        if at < done || !text[..at].ends_with(is_slash) || !text[after..].starts_with(is_slash) {
            continue;
        }
        let slashes = text[after..].chars().take_while(|c| is_slash(*c)).count();
        let name = after + slashes;
        let len = text[name..]
            .find(|c: char| is_slash(c) || matches!(c, '"' | '\r' | '\n'))
            .unwrap_or(text.len() - name);
        out.push_str(&text[done..name]);
        out.push_str(HIDDEN);
        done = name + len;
    }
    out.push_str(&text[done..]);
    out
}

/// Troca cada IPv4, com ou sem porta, mesmo grudado numa palavra (`addr:10.0.0.1`).
/// Na dúvida esconde: uma versão como `1.2.3.4` some junto.
fn hide_ipv4(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(tail.len());
        let core = tail[..end].trim_end_matches('.');
        rest = &tail[core.len()..];
        if core.parse::<Ipv4Addr>().is_err() {
            out.push_str(core);
            continue;
        }
        out.push_str(HIDDEN);
        // A porta vai junto.
        if let Some(port) = rest.strip_prefix(':') {
            let digits = port.len() - port.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            if digits > 0 {
                rest = &port[digits..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Troca cada IPv6. Vem depois dos IPv4: de `::ffff:10.0.0.1` já só sobrou o começo.
fn hide_ipv6(text: &str) -> String {
    let in_address = |c: char| c.is_ascii_hexdigit() || c == ':' || c == '.';
    let in_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut before = None;
    while let Some(mut start) = rest.find(in_address) {
        before = rest[..start].chars().next_back().or(before);
        // Em `addr:fe80::1` o primeiro `:` separa, não é do endereço.
        let at = &rest[start..];
        if before.is_some_and(in_word) && at.starts_with(':') && !at.starts_with("::") {
            start += 1;
            before = Some(':');
        }
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail.find(|c| !in_address(c)).unwrap_or(tail.len());
        let run = &tail[..end];
        let next = tail[end..].chars().next();
        // `iroh::add` tem um pedaço que parece IPv6: endereço nunca é parte de uma palavra.
        let whole = !before.is_some_and(in_word) && !next.is_some_and(in_word);
        let core = run.trim_end_matches(['.', ':']);
        if whole && is_address(core) {
            out.push_str(HIDDEN);
            out.push_str(&run[core.len()..]);
        } else if whole && is_address(run) {
            out.push_str(HIDDEN); // Termina em "::".
        } else {
            out.push_str(run);
        }
        before = run.chars().next_back();
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

fn is_address(text: &str) -> bool {
    text.parse::<Ipv6Addr>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn esconde_enderecos_com_e_sem_porta() {
        for (before, after) in [
            ("de 189.10.20.30 agora", "de ••• agora"),
            ("de 189.10.20.30:4433, ok", "de •••, ok"),
            ("fim 189.10.20.30.", "fim •••."),
            ("[2804:14c:5b::1]:4433", "[•••]:4433"),
            ("rota fe80:: caiu", "rota ••• caiu"),
            ("V4(10.0.0.2:80)", "V4(•••)"),
            ("addr:10.0.0.1:80 ip:10.0.0.2", "addr:••• ip:•••"),
            (
                "feed:10.0.0.1x e http://10.0.0.1/a",
                "feed:•••x e http://•••/a",
            ),
            ("addr:fe80::1 peer=2804:14c::9%12", "addr:••• peer=•••%12"),
            ("de ::ffff:10.0.0.1 já", "de •••:••• já"),
            ("10.0.0.1:sem porta", "•••:sem porta"),
            // Como o iroh lista os endereços de cada procura.
            (
                "remote_candidates={189.10.20.30:4433, [2804:14c::1]:4433}",
                "remote_candidates={•••, [•••]:4433}",
            ),
        ] {
            assert_eq!(redact(before, &[]), after);
        }
    }

    #[test]
    fn nao_estraga_o_resto_do_log() {
        for line in [
            "2026-12-22T14:15:47.123456Z  INFO jambo_core::node: versao=0.1.3",
            "WebView2 159.0.4402.72 em 12:30:59",
            "iroh::add dead::beef_x ação às 9:05",
        ] {
            assert_eq!(redact(line, &[]), line);
        }
    }

    #[test]
    fn esconde_o_usuario_do_windows() {
        assert_eq!(
            redact(
                r"pasta=C:\Users\Fulano de Tal\AppData e C:\USERS\outro",
                &[]
            ),
            r"pasta=C:\Users\•••\AppData e C:\USERS\•••"
        );
        assert_eq!(
            redact(r#"{"p":"C:\\Users\\nome\\x"}"#, &[]),
            r#"{"p":"C:\\Users\\•••\\x"}"#
        );
        assert_eq!(redact("os users / canais", &[]), "os users / canais");
    }

    #[test]
    fn esconde_os_segredos_e_ignora_segredo_vazio() {
        assert_eq!(
            redact("código abc-123!", &["abc-123", "", " "]),
            "código •••!"
        );
    }
}
