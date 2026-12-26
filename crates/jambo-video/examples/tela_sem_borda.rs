//! Confere a tela inteira copiada direto da área de trabalho, o caminho do Windows 10
//! (`desktop.rs`), comparando com o caminho normal. Não guarda nem mostra imagem: só números.
//!
//! `cargo run -p jambo-video --example tela_sem_borda [segundos]`

use std::time::{Duration, Instant};

use windows::Win32::{
    Foundation::POINT,
    UI::{
        HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2},
        WindowsAndMessaging::GetCursorPos,
    },
};

use jambo_video::{monitors, Converter, Format, Gpu, Next, Pixels, ScreenSource, Size, Source};

fn main() {
    let secs = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(8);
    // Como o app, pra posição do cursor bater.
    // SAFETY: chamada sem ponteiros, antes de tudo.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    // `--sem-placa`: a de mentira não tem monitor, e tudo tem que cair no caminho normal.
    let pretend = std::env::args().any(|a| a == "--sem-placa");
    let gpu = if pretend {
        Gpu::open_software()
    } else {
        Gpu::open()
    }
    .expect("placa");
    println!("placa: {}", gpu.name());
    for monitor in monitors() {
        println!("monitor {:?} a {} Hz", monitor.size, monitor.hertz);
        let mut shots: Vec<Pixels> = Vec::new();
        for (name, copying, cursor) in [
            ("normal, sem cursor", false, false),
            ("copiada, sem cursor", true, false),
            ("copiada, com cursor", true, true),
        ] {
            let mut source = ScreenSource::new(monitor.target, cursor);
            if copying {
                source = source.copying_the_desktop();
            }
            source.tune(monitor.size, 60);
            if let Err(e) = source.open(&gpu) {
                println!("  {name}: {e}");
                continue;
            }
            let (start, mut frames, mut first) = (Instant::now(), 0, None);
            let mut busy = Duration::ZERO;
            let mut convert = Converter::new(Some(&gpu));
            while start.elapsed() < Duration::from_secs(secs) {
                let began = Instant::now();
                match source.next(Duration::from_millis(50)) {
                    Ok(Next::Frame(frame)) => {
                        frames += 1;
                        if frames == 1 {
                            println!("  {name}: primeira imagem em {:?}", start.elapsed());
                        }
                        busy = busy.max(began.elapsed());
                        if first.is_none() {
                            let size = frame.size().canvas(Size::new(640, 360));
                            let small = convert.convert(&frame, size, Format::Bgra);
                            first = small.and_then(|small| small.to_memory()).ok();
                        }
                    }
                    Ok(_) => {}
                    Err(e) => {
                        println!("  {name}: {e}");
                        break;
                    }
                }
            }
            println!(
                "  {name}: copiando={} quadros={frames} em {secs} s, maior espera {busy:?}",
                source.is_copying()
            );
            shots.extend(first.map(|p| (*p).clone()));
        }
        // Onde o cursor apareceu: os pontos que mudaram perto dele.
        if let [_, without, with] = &shots[..] {
            let mut at = POINT::default();
            // SAFETY: escreve numa variável daqui.
            let _ = unsafe { GetCursorPos(&mut at) };
            let (w, h) = (with.size().width as i32, with.size().height as i32);
            let x = (at.x - monitor.position.0) * w / monitor.size.width as i32;
            let y = (at.y - monitor.position.1) * h / monitor.size.height as i32;
            let changed = |x: i32, y: i32| {
                let at = ((y * w + x) * 4) as usize;
                (0..3).any(|c| without.data()[at + c].abs_diff(with.data()[at + c]) > 24)
            };
            let near = |x: i32, y: i32| (0..w).contains(&x) && (0..h).contains(&y) && changed(x, y);
            let count = (y - 2..y + 14)
                .flat_map(|y| (x - 2..x + 12).map(move |x| (x, y)))
                .filter(|(x, y)| near(*x, *y))
                .count();
            println!("  cursor em ({x}, {y}) de {w}x{h}: {count} pontos mudaram ali");
        }
        for (i, shot) in shots.iter().enumerate().skip(1) {
            let pairs = shots[0].data().iter().zip(shot.data());
            let far = pairs.filter(|(a, b)| a.abs_diff(**b) > 24).count();
            let dark = shot.data().iter().filter(|b| **b < 4).count();
            let all = shot.data().len();
            println!("  imagem {i}: {far} de {all} pontos diferentes da normal, {dark} pretos");
        }
    }
}
