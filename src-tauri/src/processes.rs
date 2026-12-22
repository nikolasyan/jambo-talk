//! Os processos do app: o do Jambo Talk e os que ele abre por dentro.
//!
//! O WebView2 roda em processos separados (tela, som, placa de vídeo), então
//! "quanto o app gasta" e "que som é do app" só se respondem olhando a família.

use std::collections::HashSet;

/// Um processo do Windows: ele, quem o abriu e o nome do programa.
struct Process {
    pid: u32,
    parent: u32,
    exe: String,
}

/// Este processo e todos os que ele abriu, direta ou indiretamente.
pub fn family() -> HashSet<u32> {
    descendants(std::process::id(), &snapshot())
}

/// O som capturado da janela `hwnd` levaria a voz da galera junto? O WebView2
/// captura o som do programa dono da janela e de tudo o que ele abriu. É o caso da
/// janela do próprio app e a do programa que abriu o app (o Explorador de Arquivos).
pub fn window_has_app_sound(hwnd: isize) -> bool {
    owner_of(hwnd).is_some_and(|pid| sound_of(pid, &snapshot()).contains(&std::process::id()))
}

/// De que processos sai o som de uma janela de `pid`. O Chromium não começa nele, e sim
/// no mais antigo dos que o abriram com o mesmo programa (`GetAppMainProcessId`).
fn sound_of(pid: u32, processes: &[Process]) -> HashSet<u32> {
    let find = |pid| processes.iter().find(|p| p.pid == pid);
    let mut root = pid;
    let mut seen = HashSet::from([root]);
    while let Some(parent) = find(root)
        .and_then(|p| find(p.parent).filter(|parent| parent.exe.eq_ignore_ascii_case(&p.exe)))
    {
        // O Windows reaproveita números: sem isto, um ciclo não acabaria.
        if !seen.insert(parent.pid) {
            break;
        }
        root = parent.pid;
    }
    descendants(root, processes)
}

/// `root` e quem descende dele.
fn descendants(root: u32, processes: &[Process]) -> HashSet<u32> {
    let mut found = HashSet::from([root]);
    // Desce a árvore até não achar mais ninguém novo.
    loop {
        let before = found.len();
        for p in processes {
            if found.contains(&p.parent) {
                found.insert(p.pid);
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

/// Todos os processos do Windows.
#[cfg(windows)]
fn snapshot() -> Vec<Process> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
    };
    let mut processes = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return processes;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let exe = &entry.szExeFile;
                let end = exe.iter().position(|c| *c == 0).unwrap_or(exe.len());
                processes.push(Process {
                    pid: entry.th32ProcessID,
                    parent: entry.th32ParentProcessID,
                    exe: String::from_utf16_lossy(&exe[..end]),
                });
                if Process32NextW(snapshot, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
    }
    processes
}

#[cfg(not(windows))]
fn owner_of(_hwnd: isize) -> Option<u32> {
    None
}

#[cfg(not(windows))]
fn snapshot() -> Vec<Process> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(all: &[(u32, u32, &str)]) -> Vec<Process> {
        all.iter()
            .map(|&(pid, parent, exe)| Process {
                pid,
                parent,
                exe: exe.into(),
            })
            .collect()
    }

    #[test]
    fn a_familia_desce_a_arvore_em_qualquer_ordem() {
        let all = tree(&[(30, 20, "c"), (20, 10, "b"), (40, 99, "d"), (10, 1, "a")]);
        assert_eq!(descendants(10, &all), HashSet::from([10, 20, 30]));
        assert!(!descendants(20, &all).contains(&10));
    }

    #[test]
    fn o_som_da_janela_sobe_ate_o_primeiro_do_mesmo_programa() {
        // A pasta aberta (12) é filha do Explorador (10), que abriu o Jambo (20).
        let all = tree(&[
            (10, 1, "Explorer.EXE"),
            (12, 10, "explorer.exe"),
            (20, 10, "jambo-talk.exe"),
            (21, 20, "msedgewebview2.exe"),
            (30, 10, "jogo.exe"),
        ]);
        assert!(sound_of(12, &all).contains(&20));
        assert_eq!(sound_of(20, &all), HashSet::from([20, 21]));
        assert_eq!(sound_of(30, &all), HashSet::from([30]));
        // Números reaproveitados podem formar um ciclo.
        let cycle = tree(&[(1, 2, "a"), (2, 1, "a")]);
        assert_eq!(sound_of(1, &cycle), HashSet::from([1, 2]));
    }

    #[test]
    fn a_familia_sempre_tem_o_proprio_app() {
        assert!(family().contains(&std::process::id()));
        assert!(!window_has_app_sound(0));
    }
}
