//! O que dá pra compartilhar: os monitores e as janelas abertas.

use std::ffi::c_void;

use windows::{
    core::{w, BOOL, HSTRING, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, FILETIME, HWND, LPARAM, RECT},
        Graphics::{
            Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS},
            Gdi::{
                EnumDisplayMonitors, EnumDisplaySettingsW, GetMonitorInfoW, MonitorFromWindow,
                DEVMODEW, ENUM_CURRENT_SETTINGS, HDC, HMONITOR, MONITORINFOEXW,
                MONITOR_DEFAULTTONULL,
            },
        },
        Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
        System::Threading::{
            GetProcessTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION,
        },
        UI::WindowsAndMessaging::{
            EnumWindows, GetForegroundWindow, GetWindow, GetWindowDisplayAffinity,
            GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
            GWL_EXSTYLE, GW_OWNER, MONITORINFOF_PRIMARY, WDA_NONE, WS_EX_APPWINDOW,
            WS_EX_TOOLWINDOW,
        },
    },
};

use crate::size::Size;

/// O que compartilhar. Só vale enquanto a janela ou o monitor existir.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Target {
    Window(WindowId),
    Monitor(isize),
}

/// Uma janela, e de quem ela era quando a pessoa escolheu. O Windows reaproveita os números das
/// janelas: só com eles, fechar uma e abrir outra poderia mostrar a errada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId {
    number: isize,
    pid: u32,
    /// A thread dona. Ajuda quando o Windows não deixa ver a hora em que o programa começou.
    thread: u32,
    /// Quando o programa dono começou: os números dos programas também são reaproveitados.
    born: u64,
}

impl WindowId {
    /// A janela com este número agora. `None` se não existe.
    pub fn of(number: isize) -> Option<Self> {
        let mut pid = 0;
        // SAFETY: só pergunta, e um número velho só dá zero.
        let thread =
            unsafe { GetWindowThreadProcessId(HWND(number as *mut c_void), Some(&mut pid)) };
        (thread != 0 && pid != 0).then(|| Self {
            number,
            pid,
            thread,
            born: born(pid).unwrap_or(0),
        })
    }

    /// O número do Windows (`HWND`).
    pub fn number(self) -> isize {
        self.number
    }

    pub fn pid(self) -> u32 {
        self.pid
    }

    /// Ainda é a mesma, do mesmo programa?
    fn is_same(self) -> bool {
        Self::of(self.number) == Some(self)
    }
}

/// Quando um programa começou, na contagem do Windows.
fn born(pid: u32) -> Option<u64> {
    let [mut made, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: o processo aberto é fechado logo abaixo, e os quatro são variáveis daqui.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let found = GetProcessTimes(process, &mut made, &mut ended, &mut kernel, &mut user);
        let _ = CloseHandle(process);
        found.ok()?;
    }
    Some(u64::from(made.dwHighDateTime) << 32 | u64::from(made.dwLowDateTime))
}

/// Uma janela que dá pra compartilhar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowInfo {
    pub target: Target,
    pub title: String,
    /// O programa dono. Serve pra não oferecer a janela do próprio app, e pro som dela.
    pub pid: u32,
    /// O arquivo do programa, sem a pasta: `chrome.exe`.
    pub program: String,
    /// Dá pra escolher, mas a imagem só vem quando ela voltar.
    pub minimized: bool,
    pub size: Size,
}

/// Um monitor ligado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    pub target: Target,
    /// O nome do Windows: `\\.\DISPLAY1`.
    pub name: String,
    pub primary: bool,
    /// O canto dele na área de trabalho, pra mostrar em ordem.
    pub position: (i32, i32),
    pub size: Size,
    pub hertz: u32,
}

/// Os monitores, o principal primeiro.
pub fn monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` é o vetor de `monitors`, que espera esta função terminar.
        let list = unsafe { &mut *(list.0 as *mut Vec<MonitorInfo>) };
        list.extend(describe_monitor(monitor));
        true.into()
    }
    let mut list = Vec::new();
    // SAFETY: a função só é chamada antes de esta linha acabar.
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut list as isize)) };
    list.sort_by_key(|m: &MonitorInfo| (!m.primary, m.position));
    list
}

fn describe_monitor(monitor: HMONITOR) -> Option<MonitorInfo> {
    let info = monitor_info(monitor)?;
    let area = info.monitorInfo.rcMonitor;
    let mut mode = DEVMODEW {
        dmSize: size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };
    // SAFETY: o nome termina em zero, e `mode` diz o próprio tamanho.
    let known = unsafe {
        EnumDisplaySettingsW(
            PCWSTR(info.szDevice.as_ptr()),
            ENUM_CURRENT_SETTINGS,
            &mut mode,
        )
    }
    .as_bool();
    Some(MonitorInfo {
        target: Target::Monitor(monitor.0 as isize),
        name: until_zero(&info.szDevice),
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        position: (area.left, area.top),
        // O do modo é o tamanho de verdade; o outro muda com o aumento do Windows.
        size: if known {
            Size::new(mode.dmPelsWidth, mode.dmPelsHeight)
        } else {
            area_size(&area)
        },
        hertz: if known { mode.dmDisplayFrequency } else { 0 },
    })
}

fn monitor_info(monitor: HMONITOR) -> Option<MONITORINFOEXW> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `info` diz o próprio tamanho, que inclui o nome.
    let found = unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) };
    found.as_bool().then_some(info)
}

/// As janelas que aparecem no Alt+Tab, da frente pro fundo.
pub fn windows() -> Vec<WindowInfo> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` é o vetor de `windows`, que espera esta função terminar.
        let list = unsafe { &mut *(list.0 as *mut Vec<WindowInfo>) };
        list.extend(describe_window(window));
        true.into()
    }
    let mut list = Vec::new();
    // SAFETY: a função só é chamada antes de esta linha acabar.
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut list as isize)) };
    list
}

/// `None` se não é uma janela que a pessoa reconheceria como tal.
fn describe_window(window: HWND) -> Option<WindowInfo> {
    // SAFETY: tudo aqui só pergunta. Se a janela fechar no meio, cada chamada falha sozinha.
    unsafe {
        if !IsWindowVisible(window).as_bool() {
            return None;
        }
        let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let owned = GetWindow(window, GW_OWNER).is_ok_and(|owner| !owner.is_invalid());
        let forced = style & WS_EX_APPWINDOW.0 != 0;
        if style & WS_EX_TOOLWINDOW.0 != 0 || (owned && !forced) {
            return None;
        }
        // Escondida pelo Windows: app suspenso, ou em outra área de trabalho.
        let mut cloaked = 0u32;
        let address: *mut c_void = (&raw mut cloaked).cast();
        let asked = DwmGetWindowAttribute(window, DWMWA_CLOAKED, address, 4);
        if asked.is_ok() && cloaked != 0 {
            return None;
        }
        // O dono pediu pra ela não aparecer em captura: viria preta.
        let mut hidden = 0;
        if GetWindowDisplayAffinity(window, &mut hidden).is_ok() && hidden != WDA_NONE.0 {
            return None;
        }
        let mut letters = [0u16; 512];
        let count = usize::try_from(GetWindowTextW(window, &mut letters)).unwrap_or(0);
        let title = String::from_utf16_lossy(&letters[..count.min(letters.len())]);
        if title.trim().is_empty() {
            return None;
        }
        let mut area = RECT::default();
        let address: *mut c_void = (&raw mut area).cast();
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            address,
            size_of::<RECT>() as u32,
        );
        let id = WindowId::of(window.0 as isize)?;
        let pid = id.pid;
        let path = program_path(pid).unwrap_or_default();
        Some(WindowInfo {
            target: Target::Window(id),
            title,
            pid,
            program: path.rsplit('\\').next().unwrap_or_default().to_owned(),
            minimized: IsIconic(window).as_bool(),
            size: area_size(&area),
        })
    }
}

/// O nome bonito do programa, como "Google Chrome". Lê o arquivo dele, então é pra pedir só
/// do que for aparecer. `None`: mostre [`WindowInfo::program`].
pub fn program_name(pid: u32) -> Option<String> {
    description(&program_path(pid)?)
}

fn program_path(pid: u32) -> Option<String> {
    let mut letters = [0u16; 1024];
    let mut count = letters.len() as u32;
    // SAFETY: o processo aberto é fechado logo abaixo, e `count` diz o espaço que existe.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let found = QueryFullProcessImageNameW(
            process,
            PROCESS_NAME_WIN32,
            PWSTR(letters.as_mut_ptr()),
            &mut count,
        );
        let _ = CloseHandle(process);
        found.ok()?;
    }
    Some(String::from_utf16_lossy(letters.get(..count as usize)?))
}

/// A descrição escrita dentro de um programa.
fn description(path: &str) -> Option<String> {
    let path = HSTRING::from(path);
    // SAFETY: `block` tem o tamanho que o Windows pediu. Os trechos que ele devolve ficam
    // dentro de `block`, com o tamanho que ele diz, e são copiados antes de soltar.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        if size == 0 {
            return None;
        }
        // Em `u32`, pra ficar alinhado como os números de dentro pedem.
        let mut block = vec![0u32; (size as usize).div_ceil(4)];
        GetFileVersionInfoW(&path, None, size, block.as_mut_ptr().cast()).ok()?;
        let start = block.as_ptr().cast();
        let (mut found, mut count) = (std::ptr::null_mut(), 0);
        let languages = w!("\\VarFileInfo\\Translation");
        if !VerQueryValueW(start, languages, &mut found, &mut count).as_bool() || count < 4 {
            return None;
        }
        let [language, page] = found.cast::<[u16; 2]>().read_unaligned();
        let key = HSTRING::from(format!(
            "\\StringFileInfo\\{language:04x}{page:04x}\\FileDescription"
        ));
        if !VerQueryValueW(start, &key, &mut found, &mut count).as_bool() || found.is_null() {
            return None;
        }
        let letters = std::slice::from_raw_parts(found.cast::<u16>(), count as usize);
        let text = until_zero(letters).trim().to_owned();
        (!text.is_empty()).then_some(text)
    }
}

impl Target {
    /// Ainda existe, e ainda é a mesma?
    pub fn exists(self) -> bool {
        match self {
            Self::Window(id) => id.is_same(),
            Self::Monitor(number) => monitor_info(HMONITOR(number as *mut c_void)).is_some(),
        }
    }

    pub(crate) fn is_minimized(self) -> bool {
        // SAFETY: só pergunta, e um número velho só dá `false`.
        matches!(self, Self::Window(_)) && unsafe { IsIconic(self.window()) }.as_bool()
    }

    /// O que está na frente é isto, ou está neste monitor?
    pub(crate) fn is_in_front(self) -> bool {
        // SAFETY: só pergunta. Sem ninguém na frente, os dois números são zero.
        let (front, monitor) = unsafe {
            let front = GetForegroundWindow();
            (front, MonitorFromWindow(front, MONITOR_DEFAULTTONULL))
        };
        self.is_covered_by(front.0 as isize, monitor.0 as isize)
    }

    fn is_covered_by(self, front: isize, its_monitor: isize) -> bool {
        match self {
            Self::Window(id) => id.number == front,
            Self::Monitor(number) => number == its_monitor,
        }
    }

    pub(crate) fn window(self) -> HWND {
        match self {
            Self::Window(id) => HWND(id.number as *mut c_void),
            Self::Monitor(_) => HWND::default(),
        }
    }
}

fn area_size(area: &RECT) -> Size {
    let side = |from: i32, to: i32| u32::try_from(to.saturating_sub(from)).unwrap_or(0);
    Size::new(side(area.left, area.right), side(area.top, area.bottom))
}

fn until_zero(letters: &[u16]) -> String {
    let end = letters.iter().position(|c| *c == 0);
    String::from_utf16_lossy(&letters[..end.unwrap_or(letters.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_janela_de_outro_programa_com_o_mesmo_numero_nao_passa() {
        let real = windows().into_iter().find_map(|w| match w.target {
            Target::Window(id) => Some(id),
            Target::Monitor(_) => None,
        });
        // O PC do GitHub pode não ter janela nenhuma.
        let Some(real) = real else { return };
        assert!(Target::Window(real).exists());
        for other in [
            WindowId {
                pid: real.pid + 4,
                ..real
            },
            WindowId {
                born: real.born + 1,
                ..real
            },
            WindowId {
                thread: real.thread + 4,
                ..real
            },
        ] {
            assert!(!Target::Window(other).exists());
        }
        assert_eq!(WindowId::of(0), None);
    }

    #[test]
    fn jogo_em_outro_monitor_nao_para_este() {
        let id = WindowId {
            number: 7,
            pid: 1,
            thread: 1,
            born: 1,
        };
        assert!(Target::Monitor(100).is_covered_by(9, 100));
        assert!(!Target::Monitor(100).is_covered_by(9, 200));
        assert!(Target::Window(id).is_covered_by(7, 100));
        // Uma janela parada, com um jogo na frente de outra coisa, só está parada.
        assert!(!Target::Window(id).is_covered_by(9, 100));
    }

    #[test]
    fn a_hora_em_que_o_programa_comecou_nao_muda() {
        let me = std::process::id();
        assert!(born(me).is_some_and(|time| time > 0));
        assert_eq!(born(me), born(me));
    }
}
