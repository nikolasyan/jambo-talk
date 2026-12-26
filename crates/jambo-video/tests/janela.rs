//! A captura de verdade, só de uma janela deste teste: pequena, atrás de todas as outras e sem
//! tomar o foco. Nada da tela de quem usa o PC é capturado.
#![cfg(windows)]

use std::{
    sync::mpsc,
    time::{Duration, Instant},
};

use jambo_video::{
    can_capture, now_us, program_name, thumbnail, windows as open_windows, Converter, Format,
    Frame, Gpu, Next, Pause, ScreenSource, Size, Source, Target, VideoError, WindowId,
};
use windows::{
    core::w,
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, InvalidateRect,
            PAINTSTRUCT,
        },
        UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
            GetForegroundWindow, GetMessageW, PostMessageW, PostQuitMessage, RegisterClassW,
            SetWindowPos, ShowWindow, HWND_BOTTOM, MSG, SWP_NOACTIVATE, SWP_NOMOVE,
            SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, WM_APP, WM_DESTROY, WM_PAINT, WNDCLASSW,
            WS_EX_NOACTIVATE, WS_POPUP,
        },
    },
};

const REPAINT: u32 = WM_APP;
const RESIZE: u32 = WM_APP + 1;
const MINIMIZE: u32 = WM_APP + 2;
const CLOSE: u32 = WM_APP + 3;

/// Uma janela com a metade esquerda vermelha e a direita azul.
struct Window {
    handle: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Window {
    fn open() -> Self {
        let (tell, opened) = mpsc::channel();
        let thread = std::thread::spawn(move || unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(handle),
                lpszClassName: w!("JamboVideoTeste"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("JamboVideoTeste"),
                w!("teste do jambo-video"),
                WS_POPUP,
                0,
                0,
                200,
                120,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let still = SWP_NOACTIVATE | SWP_NOMOVE;
            SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 200, 120, still).unwrap();
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
            SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 200, 120, still).unwrap();
            tell.send(window.0 as isize).unwrap();
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        });
        Self {
            handle: opened.recv().unwrap(),
            thread: Some(thread),
        }
    }

    fn target(&self) -> Target {
        Target::Window(WindowId::of(self.handle).unwrap())
    }

    fn tell(&self, message: u32) {
        let window = HWND(self.handle as *mut _);
        let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.tell(CLOSE);
        let _ = self.thread.take().unwrap().join();
    }
}

unsafe extern "system" fn handle(window: HWND, message: u32, a: WPARAM, b: LPARAM) -> LRESULT {
    unsafe {
        let still = SWP_NOACTIVATE | SWP_NOMOVE;
        match message {
            WM_PAINT => {
                let mut paint = PAINTSTRUCT::default();
                let context = BeginPaint(window, &mut paint);
                let mut area = RECT::default();
                let _ = GetClientRect(window, &mut area);
                let half = area.right / 2;
                for (left, right, colour) in
                    [(0, half, 0x0000_00FF), (half, area.right, 0x00FF_0000)]
                {
                    let brush = CreateSolidBrush(COLORREF(colour));
                    FillRect(
                        context,
                        &RECT {
                            left,
                            right,
                            ..area
                        },
                        brush,
                    );
                    let _ = DeleteObject(brush.into());
                }
                let _ = EndPaint(window, &paint);
            }
            REPAINT => {
                let _ = InvalidateRect(Some(window), None, false);
            }
            RESIZE => {
                let _ = SetWindowPos(window, Some(HWND_BOTTOM), 0, 0, 320, 200, still);
                let _ = InvalidateRect(Some(window), None, false);
            }
            MINIMIZE => {
                let _ = ShowWindow(window, SW_SHOWMINNOACTIVE);
            }
            CLOSE => {
                let _ = DestroyWindow(window);
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(window, message, a, b),
        }
        LRESULT(0)
    }
}

fn wait_frame(source: &mut ScreenSource, good: impl Fn(&Frame) -> bool) -> Frame {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if let Next::Frame(frame) = source.next(Duration::from_millis(50)).unwrap() {
            if good(&frame) {
                return frame;
            }
        }
    }
    panic!("a janela do teste não foi capturada");
}

/// A cor em (x, y), em azul, verde e vermelho.
fn colour(frame: &Frame, x: u32, y: u32) -> [u8; 3] {
    let pixels = frame.to_memory().unwrap();
    let at = ((y * pixels.size().width + x) * 4) as usize;
    pixels.data()[at..at + 3].try_into().unwrap()
}

/// Um teste só, pra ter uma janela só de cada vez.
#[test]
fn captura_a_janela_deste_teste_do_comeco_ao_fim() {
    let gpu = Gpu::open().unwrap();
    // O PC do GitHub pode não ter área de trabalho.
    if !can_capture() {
        return;
    }
    // Como o app de verdade: medidas em pontos da tela, sem o aumento do Windows.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let window = Window::open();
    let in_front = || unsafe { GetForegroundWindow() }.0 as isize == window.handle;
    assert!(!in_front(), "a janela do teste tomou o foco");

    // Aparece na lista, sem mostrar nada do resto dela.
    let me = std::process::id();
    let listed = open_windows()
        .into_iter()
        .find(|w| w.target == window.target());
    let listed = listed.expect("a janela do teste não está na lista");
    assert!(listed.pid == me && listed.title == "teste do jambo-video");
    assert!(listed.program.starts_with("janela-") && !listed.minimized);
    assert_eq!(listed.size, Size::new(200, 120));
    // Um programa sem descrição não dá erro.
    assert_eq!(program_name(me), None);

    let mut source = ScreenSource::new(window.target(), false);
    source.tune(Size::new(1920, 1080), 30);
    source.open(&gpu).unwrap();
    let frame = wait_frame(&mut source, |_| true);
    println!(
        "primeiro quadro: {:?}, há {} µs",
        frame,
        now_us() as i64 - frame.time_us as i64
    );
    assert_eq!(
        (frame.size(), frame.format()),
        (Size::new(200, 120), Format::Bgra)
    );
    // A hora do quadro é a do mesmo relógio que `now_us`.
    assert!(now_us().abs_diff(frame.time_us) < 1_000_000);
    // Sem borda amarela por cima, e cada cor no seu lado.
    for (x, y, want) in [
        (2, 2, [0, 0, 255]),
        (50, 60, [0, 0, 255]),
        (197, 117, [255, 0, 0]),
    ] {
        assert_eq!(colour(&frame, x, y), want, "em {x},{y}");
    }
    // Vai direto pra compressão.
    let nv12 = Converter::new(Some(&gpu)).convert(&frame, Size::new(200, 120), Format::Nv12);
    let light = nv12.unwrap().to_memory().unwrap().data()[0];
    assert!(light.abs_diff(63) <= 2, "{light}");
    drop(frame);

    // Mudando sem parar, respeita os quadros por segundo.
    source.tune(Size::new(1920, 1080), 20);
    let began = Instant::now();
    let mut count = 0;
    while began.elapsed() < Duration::from_secs(2) {
        window.tell(REPAINT);
        count += usize::from(matches!(
            source.next(Duration::from_millis(5)).unwrap(),
            Next::Frame(_)
        ));
    }
    println!("{count} quadros em 2 s, com limite de 20 por segundo");
    assert!((25..=42).contains(&count), "{count}");

    // Mudou de tamanho: a imagem inteira nova chega, mesmo com a janela parada depois.
    window.tell(RESIZE);
    // O primeiro quadro pode vir antes de a janela pintar a parte nova, ainda preta.
    let resized = Instant::now();
    let big = wait_frame(&mut source, |f| {
        f.size() == Size::new(320, 200) && colour(f, 310, 190) == [255, 0, 0]
    });
    println!("inteira {:?} depois de mudar", resized.elapsed());
    drop(big);

    let small = thumbnail(&gpu, window.target(), Size::new(160, 100)).unwrap();
    assert_eq!(
        (small.size(), small.format()),
        (Size::new(160, 100), Format::Bgra)
    );
    assert!(small.data()[2] > 240 && small.data()[0] < 15);

    // Volta em outra placa, como depois de o driver reiniciar.
    gpu.pretend_lost();
    let lost = source.next(Duration::from_millis(50)).unwrap_err();
    assert_eq!(lost, VideoError::GpuLost);
    let gpu = Gpu::open().unwrap();
    source.open(&gpu).unwrap();
    let again = wait_frame(&mut source, |_| true);
    assert_eq!(again.gpu(), Some(&gpu));
    drop(again);

    window.tell(MINIMIZE);
    let until = Instant::now() + Duration::from_secs(3);
    let mut paused = false;
    while !paused && Instant::now() < until {
        let next = source.next(Duration::from_millis(50)).unwrap();
        paused = matches!(next, Next::Paused(Pause::Minimized));
    }
    assert!(paused, "não percebeu que minimizou");
    assert_eq!(
        thumbnail(&gpu, window.target(), Size::new(160, 100)).unwrap_err(),
        VideoError::Minimized
    );

    assert!(!in_front(), "a janela do teste tomou o foco");
    let target = window.target();
    drop(window);
    let until = Instant::now() + Duration::from_secs(3);
    let end = loop {
        match source.next(Duration::from_millis(50)) {
            Err(e) => break e,
            Ok(_) => assert!(Instant::now() < until, "não percebeu que fechou"),
        }
    };
    assert_eq!(end, VideoError::WindowClosed);
    assert_eq!(
        ScreenSource::new(target, true).open(&gpu),
        Err(VideoError::WindowClosed)
    );
}
