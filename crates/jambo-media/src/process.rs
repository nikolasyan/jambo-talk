//! De quem é o som de uma janela, pra nunca levar a voz da galera junto.

use std::collections::HashSet;

/// Um processo do Windows: ele, quem o abriu e o nome do programa.
struct Process {
    pid: u32,
    parent: u32,
    exe: String,
}

/// De quem é o som de uma janela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowSound {
    /// Levaria a voz da galera junto. É o caso da janela do próprio app e a do programa
    /// que abriu o app (o Explorador de Arquivos).
    App,
    /// Desse processo e dos que ele abriu.
    Program(u32),
    /// A janela não existe mais.
    Closed,
    /// O Windows não disse quem abriu quem: não dá pra garantir que a voz fica de fora.
    Unknown,
}

/// Capturar uma janela traz o som do programa dono dela e de tudo o que ele abriu.
pub fn sound_of_window(hwnd: isize) -> WindowSound {
    match owner_of(hwnd) {
        Some(owner) => sound_of(owner, std::process::id(), &snapshot()),
        None => WindowSound::Closed,
    }
}

fn sound_of(owner: u32, app: u32, processes: &[Process]) -> WindowSound {
    let known = |pid| processes.iter().any(|p| p.pid == pid);
    if !known(app) || !known(owner) {
        return WindowSound::Unknown;
    }
    // A moldura de um app da Microsoft Store: o programa de dentro dela não apareceu, e ela
    // mesma nunca toca nada.
    let frame =
        |p: &Process| p.pid == owner && p.exe.eq_ignore_ascii_case("ApplicationFrameHost.exe");
    if processes.iter().any(frame) {
        return WindowSound::Unknown;
    }
    let root = root_of(owner, processes);
    if descendants(root, processes).contains(&app) {
        WindowSound::App
    } else {
        WindowSound::Program(root)
    }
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
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::HWND,
            UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId},
        },
    };
    let owner = |window| {
        let mut pid = 0;
        // SAFETY: só lê; uma janela que não existe mais deixa o `pid` em zero.
        unsafe { GetWindowThreadProcessId(window, Some(&mut pid)) };
        (pid != 0).then_some(pid)
    };
    let window = HWND(hwnd as *mut _);
    // Num app da Microsoft Store, a janela é do Windows e o programa está dentro dela.
    // SAFETY: só procura; sem achar, dá erro.
    let inside = unsafe {
        FindWindowExW(
            Some(window),
            None,
            w!("Windows.UI.Core.CoreWindow"),
            PCWSTR::null(),
        )
    };
    inside.ok().and_then(owner).or_else(|| owner(window))
}

/// Todos os processos do Windows. Vazio se ele não respondeu.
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
    // SAFETY: `entry` diz o próprio tamanho e vive mais que as chamadas; a lista é
    // fechada uma vez só.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return processes;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let exe = &entry.szExeFile;
            let end = exe.iter().position(|c| *c == 0).unwrap_or(exe.len());
            processes.push(Process {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                exe: String::from_utf16_lossy(&exe[..end]),
            });
            more = Process32NextW(snapshot, &mut entry).is_ok();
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

    const APP: u32 = 20;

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
    fn nunca_a_janela_do_app_nem_a_de_quem_o_abriu() {
        // A pasta aberta (12) é filha do Explorador (10), que abriu o Jambo (20).
        let all = tree(&[
            (10, 1, "Explorer.EXE"),
            (12, 10, "explorer.exe"),
            (APP, 10, "jambo-talk.exe"),
            (21, APP, "ajudante.exe"),
            (30, 10, "jogo.exe"),
            (40, 10, "navegador.exe"),
            (41, 40, "Navegador.exe"),
        ]);
        let of = |pid| sound_of(pid, APP, &all);
        assert_eq!([of(12), of(10), of(APP)], [WindowSound::App; 3]);
        assert_eq!(of(30), WindowSound::Program(30));
        assert_eq!(of(41), WindowSound::Program(40));
        // Uma janela que um ajudante do app abriu não tem o app embaixo dela, e a voz sai
        // do app: pode.
        assert_eq!(of(21), WindowSound::Program(21));
        // Números reaproveitados podem formar um ciclo.
        let cycle = tree(&[(1, 2, "a"), (2, 1, "a")]);
        assert_eq!(root_of(1, &cycle), 2);
    }

    #[test]
    fn sem_a_lista_de_processos_nao_arrisca() {
        assert_eq!(sound_of(30, APP, &[]), WindowSound::Unknown);
        let without_owner = tree(&[(APP, 10, "jambo-talk.exe")]);
        assert_eq!(sound_of(30, APP, &without_owner), WindowSound::Unknown);
    }

    #[cfg(windows)]
    #[test]
    fn o_proprio_processo_esta_na_lista_do_windows() {
        let me = std::process::id();
        assert_eq!(sound_of(me, me, &snapshot()), WindowSound::App);
        assert_eq!(sound_of_window(1), WindowSound::Closed);
    }
}
