//! Quanto de um tom há no som do PC, em dB (0 é o máximo). Não toca nem grava nada.
//!
//! `medir_tom 523 6 menos:1234 so:1234`: a nota, em Hz, por quantos segundos, e o que
//! medir ao mesmo tempo: tudo menos um processo e os que ele abriu, ou só eles. Sem
//! escolha, mede o PC inteiro. Usado por `testes/eco-da-tela`.

use std::{f64::consts::TAU, sync::mpsc, time::Duration};

use jambo_media::{
    loopback::{Capture, Source},
    pcm::{CHANNELS, RATE},
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let number = |i: usize, or: f64| args.get(i).and_then(|a| a.parse().ok()).unwrap_or(or);
    let (hz, secs) = (number(0, 523.0), number(1, 6.0));
    let mut sources: Vec<(String, Source)> = args
        .iter()
        .skip(2)
        .filter_map(|arg| {
            let (mode, pid) = arg.split_once(':')?;
            let pid = pid.parse().ok()?;
            let source = match mode {
                "menos" => Source::AllExcept(pid),
                "so" => Source::Only(pid),
                _ => return None,
            };
            Some((arg.clone(), source))
        })
        .collect();
    if sources.is_empty() {
        sources.push(("tudo".into(), Source::AllExcept(std::process::id())));
    }
    let open: Vec<_> = sources
        .into_iter()
        .map(|(name, source)| {
            let (send, chunks) = mpsc::channel();
            let capture = Capture::start(source, move |chunk| send.send(chunk.to_vec()).is_ok());
            (name, capture, chunks)
        })
        .collect();
    std::thread::sleep(Duration::from_secs_f64(secs));
    for (name, capture, chunks) in open {
        match capture {
            Ok(capture) => drop(capture),
            Err(err) => {
                println!("{name} {err}");
                continue;
            }
        }
        println!("{name} {:.1}", level_of(hz, chunks.iter().flatten()));
    }
}

/// A altura do tom no lado esquerdo.
fn level_of(hz: f64, samples: impl Iterator<Item = i16>) -> f64 {
    let (mut re, mut im, mut count) = (0.0, 0.0, 0.0);
    for sample in samples.step_by(CHANNELS) {
        let angle = TAU * hz * count / f64::from(RATE);
        let value = f64::from(sample) / 32_768.0;
        re += value * angle.cos();
        im += value * angle.sin();
        count += 1.0;
    }
    20.0 * (2.0 * re.hypot(im) / f64::max(count, 1.0))
        .max(1e-6)
        .log10()
}
