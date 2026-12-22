//! Os processos do app: o do Jambo Talk e os que ele abre por dentro.
//!
//! O WebView2 roda em processos separados (tela, som, placa de vídeo), então
//! "quanto o app gasta" e "que som é do app" só se respondem olhando a família.

use std::collections::HashSet;

/// Este processo e todos os que ele abriu, direta ou indiretamente.
pub fn family() -> HashSet<u32> {
    descendants(std::process::id(), &snapshot())
}

/// O som capturado da janela `hwnd` levaria a voz da galera junto? O Windows
/// captura o som do programa dono da janela e de tudo o que ele abriu. É o caso da
/// janela do próprio app e a do programa que abriu o app (o Explorador de Arquivos).
pub fn window_has_app_sound(hwnd: isize) -> bool {
    owner_of(hwnd).is_some_and(|pid| descendants(pid, &snapshot()).contains(&std::process::id()))
}

/// `root` e quem descende dele, a partir de pares (processo, quem abriu).
fn descendants(root: u32, parents: &[(u32, u32)]) -> HashSet<u32> {
    let mut found = HashSet::from([root]);
    // Desce a árvore até não achar mais ninguém novo.
    loop {
        let before = found.len();
        for (pid, parent) in parents {
            if found.contains(parent) {
                found.insert(*pid);
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

#[cfg(windows)]
fn owner_of(hwnd: isize) -> Option<u32> {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut pid = 0;
    // SAFETY: só lê; uma janela que não existe mais deixa o `pid` em zero.
    unsafe { GetWindowThreadProcessId(hwnd as *mut _, &mut pid) };
    (pid != 0).then_some(pid)
}

/// Todos os processos do Windows, cada um com quem o abriu.
#[cfg(windows)]
fn snapshot() -> Vec<(u32, u32)> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    let mut parents = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return parents;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                parents.push((entry.th32ProcessID, entry.th32ParentProcessID));
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    parents
}

#[cfg(not(windows))]
fn owner_of(_hwnd: isize) -> Option<u32> {
    None
}

#[cfg(not(windows))]
fn snapshot() -> Vec<(u32, u32)> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_familia_desce_a_arvore_em_qualquer_ordem() {
        let parents = [(30, 20), (20, 10), (40, 99), (10, 1)];
        assert_eq!(descendants(10, &parents), HashSet::from([10, 20, 30]));
        assert!(!descendants(20, &parents).contains(&10));
    }

    #[test]
    fn a_familia_sempre_tem_o_proprio_app() {
        assert!(family().contains(&std::process::id()));
        assert!(!window_has_app_sound(0));
    }
}
