//! Os sons curtos do app: canal, mudo, assistir. Os mesmos da v0.1.3, calculados na hora, e
//! mais dois: a tela que começou e a que acabou.

use std::{f32::consts::TAU, sync::Arc};

use jambo_app::Sound;
use jambo_core::sounds::Which;
use jambo_media::pcm::{CHANNELS, RATE};

/// Silêncio antes da primeira nota: o aparelho abre sem engolir o começo.
const LEAD: f32 = 0.06;
const ATTACK: f32 = 0.015;
/// Onde a nota acaba.
const FLOOR: f32 = 0.001;

struct Note {
    hz: f32,
    /// Em segundos, a partir do começo do som.
    at: f32,
    secs: f32,
}

const fn note(hz: f32, at: f32, secs: f32) -> Note {
    Note { hz, at, secs }
}

/// Avisos e toques. Um aviso só é cortado por outro aviso; um toque, só por outro toque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Notice,
    Touch,
}

fn group(sound: Sound) -> Group {
    match sound {
        Sound::Entered | Sound::Left | Sound::Test | Sound::Hear(_) | Sound::HearApp(_) => {
            Group::Notice
        }
        Sound::On
        | Sound::Off
        | Sound::Watch
        | Sound::ViewerCame
        | Sound::ViewerLeft
        | Sound::ScreenStarted
        | Sound::ScreenEnded => Group::Touch,
    }
}

/// O som novo cala um que ainda toca? A saída cala também o da tela que acabou: quem desliga a tela
/// e sai logo depois não pode soar duas vezes.
pub fn cuts(new: Sound, old: Sound) -> bool {
    group(new) == group(old) || (new, old) == (Sound::Left, Sound::ScreenEnded)
}

// Quem entra sobe e quem sai desce, pra não confundir. Nada abaixo de uns 500 Hz: caixinha de
// notebook quase não toca grave.
const ENTER: &[Note] = &[
    note(659.0, 0.0, 0.16),
    note(880.0, 0.08, 0.16),
    note(1319.0, 0.16, 0.38),
];
const LEAVE: &[Note] = &[note(784.0, 0.0, 0.3), note(523.0, 0.2, 0.55)];
const TEST: &[Note] = &[
    note(523.0, 0.0, 0.4),
    note(659.0, 0.18, 0.4),
    note(784.0, 0.36, 0.4),
];
// Curtos e bem mais baixos que os avisos: tocam muitas vezes.
const ON: &[Note] = &[note(587.0, 0.0, 0.07), note(880.0, 0.05, 0.1)];
const OFF: &[Note] = &[note(880.0, 0.0, 0.07), note(587.0, 0.05, 0.1)];
const WATCH: &[Note] = &[note(698.0, 0.0, 0.12), note(1047.0, 0.08, 0.22)];
const VIEWER_IN: &[Note] = &[note(1175.0, 0.0, 0.1), note(1568.0, 0.08, 0.2)];
const VIEWER_OUT: &[Note] = &[note(1175.0, 0.0, 0.1), note(784.0, 0.08, 0.2)];

/// Duas batidas iguais e uma mais alta. O ritmo é que separa este do de quem entra, que também
/// sobe.
const SCREEN_START: &[Note] = &[
    note(880.0, 0.0, 0.08),
    note(880.0, 0.11, 0.08),
    note(1175.0, 0.22, 0.26),
];

/// O de abrir uma tela, ao contrário, com um degrau no meio: três notas, e não as duas de quem sai.
const SCREEN_END: &[Note] = &[
    note(1047.0, 0.0, 0.1),
    note(880.0, 0.08, 0.1),
    note(698.0, 0.16, 0.24),
];

/// O som inteiro, em estéreo.
pub fn render(sound: Sound) -> Arc<[f32]> {
    let (notes, volume) = match sound {
        Sound::Entered | Sound::Hear(Which::Enter) | Sound::HearApp(Which::Enter) => (ENTER, 0.2),
        Sound::Left | Sound::Hear(Which::Leave) | Sound::HearApp(Which::Leave) => (LEAVE, 0.3),
        Sound::Test => (TEST, 0.25),
        Sound::On => (ON, 0.09),
        Sound::Off => (OFF, 0.09),
        Sound::Watch => (WATCH, 0.11),
        Sound::ViewerCame => (VIEWER_IN, 0.1),
        Sound::ViewerLeft => (VIEWER_OUT, 0.1),
        Sound::ScreenStarted => (SCREEN_START, 0.11),
        Sound::ScreenEnded => (SCREEN_END, 0.1),
    };
    let end = notes.iter().map(|n| n.at + n.secs).fold(0.0, f32::max);
    let rate = RATE as f32;
    let mut mono = vec![0.0; ((LEAD + end) * rate) as usize];
    for note in notes {
        let start = ((LEAD + note.at) * rate) as usize;
        let count = (note.secs * rate) as usize;
        for (i, out) in mono.iter_mut().skip(start).take(count).enumerate() {
            let t = i as f32 / rate;
            // Sobe rápido e some aos poucos.
            let level = if t < ATTACK {
                volume * t / ATTACK
            } else {
                volume * (FLOOR / volume).powf((t - ATTACK) / (note.secs - ATTACK))
            };
            // Onda triangular.
            *out += level * (TAU * note.hz * t).sin().asin() / (TAU / 4.0);
        }
    }
    let both = mono.into_iter().flat_map(|s| [s; CHANNELS]);
    both.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saida_cala_o_da_tela_e_nao_o_contrario() {
        assert!(cuts(Sound::Left, Sound::ScreenEnded));
        assert!(!cuts(Sound::ScreenEnded, Sound::Left));
        // O resto segue como era: cada grupo só cala o seu.
        assert!(!cuts(Sound::Left, Sound::Off) && !cuts(Sound::Entered, Sound::ScreenEnded));
        assert!(cuts(Sound::On, Sound::Off) && cuts(Sound::Left, Sound::Entered));
    }

    #[test]
    fn todos_comecam_e_acabam_em_silencio_e_no_volume_certo() {
        let sounds = [
            (Sound::Entered, 0.2),
            (Sound::Left, 0.3),
            (Sound::Test, 0.25),
            (Sound::On, 0.09),
            (Sound::Off, 0.09),
            (Sound::Watch, 0.11),
            (Sound::ViewerCame, 0.1),
            (Sound::ViewerLeft, 0.1),
            (Sound::ScreenStarted, 0.11),
            (Sound::ScreenEnded, 0.1),
        ];
        for (sound, volume) in sounds {
            let out = render(sound);
            assert!(out[..(LEAD * RATE as f32) as usize]
                .iter()
                .all(|s| *s == 0.0));
            assert!(out[out.len() - 2].abs() < 0.01, "{sound:?}");
            let peak = out.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
            assert!(
                peak > volume * 0.9 && peak < volume * 2.0,
                "{sound:?}: {peak}"
            );
            assert!(out.chunks(2).all(|pair| pair[0] == pair[1]));
        }
    }
}
