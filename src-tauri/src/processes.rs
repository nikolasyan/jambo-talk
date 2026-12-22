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

/// O processo principal do WebView2 que este app abriu: é de um filho direto dele que sai a
/// voz da galera. `None` se não há nenhum ou se há mais de um, e aí não dá pra saber de qual.
///
/// Há um WebView2 só por pasta de dados: se ele sobrou de outra vez que o app abriu, é
/// filho de um processo que já morreu, e não aparece aqui.
pub fn webview() -> Option<u32> {
    webview_of(std::process::id(), &snapshot())
}

fn webview_of(app: u32, processes: &[Process]) -> Option<u32> {
    let mut found = processes
        .iter()
        .filter(|p| p.parent == app && p.exe.eq_ignore_ascii_case("msedgewebview2.exe"));
    let only = found.next()?.pid;
    found.next().is_none().then_some(only)
}

/// De quem é o som de uma janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSound {
    /// Levaria a voz da galera junto. É o caso da janela do próprio app e a do programa
    /// que abriu o app (o Explorador de Arquivos).
    App,
    /// Desse processo e dos que ele abriu.
    Program(u32),
}

/// De quem é o som da janela `hwnd`, ou `None` se ela não existe mais. Capturar uma janela
/// traz o som do programa dono dela e de tudo o que ele abriu.
pub fn sound_of_window(hwnd: isize) -> Option<WindowSound> {
    let processes = snapshot();
    let root = root_of(owner_of(hwnd)?, &processes);
    Some(
        if descendants(root, &processes).contains(&std::process::id()) {
            WindowSound::App
        } else {
            WindowSound::Program(root)
        },
    )
}

/// O mais antigo dos que abriram `pid` com o mesmo programa. O som de um navegador, por
/// exemplo, sai de um irmão do processo da janela. O Chromium faz a mesma conta
/// (`GetAppMainProcessId`).
fn root_of(pid: u32, processes: &[Process]) -> u32 {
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
    root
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
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId};
    let owner = |window| {
        let mut pid = 0;
        // SAFETY: só lê; uma janela que não existe mais deixa o `pid` em zero.
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        (pid != 0).then_some(pid)
    };
    let window = hwnd as *mut _;
    // Num app da Microsoft Store, a janela é do Windows e o programa está dentro dela.
    // SAFETY: só procura; sem achar, devolve nulo.
    let inside = unsafe {
        FindWindowExW(
            window,
            std::ptr::null_mut(),
            windows_sys::w!("Windows.UI.Core.CoreWindow"),
            std::ptr::null(),
        )
    };
    (!inside.is_null())
        .then(|| owner(inside))
        .flatten()
        .or_else(|| owner(window))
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
        let sound_of = |pid| descendants(root_of(pid, &all), &all);
        assert!(sound_of(12).contains(&20));
        assert_eq!(sound_of(20), HashSet::from([20, 21]));
        assert_eq!(sound_of(30), HashSet::from([30]));
        // O alvo é o WebView2 do app, e não o app nem um processo de dentro do WebView2.
        let mut all = all;
        assert_eq!(
            (webview_of(20, &all), webview_of(30, &all)),
            (Some(21), None)
        );
        all.extend(tree(&[(22, 21, "msedgewebview2.exe")]));
        assert_eq!(webview_of(20, &all), Some(21));
        all.extend(tree(&[(23, 20, "msedgewebview2.exe")]));
        assert_eq!(webview_of(20, &all), None);
        // Números reaproveitados podem formar um ciclo.
        let cycle = tree(&[(1, 2, "a"), (2, 1, "a")]);
        assert_eq!(root_of(1, &cycle), 2);
    }

    #[test]
    fn a_familia_sempre_tem_o_proprio_app() {
        assert!(family().contains(&std::process::id()));
        assert_eq!(sound_of_window(1), None);
    }
}
