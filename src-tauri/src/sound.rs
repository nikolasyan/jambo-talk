//! Avisos de entrada e saída do canal, sons de interação e o teste da saída de som.
//!
//! Tocam daqui, e não da tela: com o microfone aberto, o Windows trata o som do
//! WebView2 como conversa. Ele fica mudo por cerca de 1 s quando o microfone abre
//! ou fecha, e depois passa por um filtro que deixa a voz e apaga notas musicais,
//! que é o que um aviso é (ADR 0013). O som deste processo fica de fora disso.

use std::{
    f32::consts::TAU,
    sync::atomic::{AtomicU64, Ordering},
};

const RATE: u32 = 48_000;

/// Uma nota: frequência em Hz, quando começa e quanto dura, em segundos.
struct Note {
    hz: f32,
    at: f32,
    secs: f32,
}

const fn note(hz: f32, at: f32, secs: f32) -> Note {
    Note { hz, at, secs }
}

struct Sound {
    notes: &'static [Note],
    loudness: f32,
    kind: Kind,
}

/// Um som novo corta o anterior do mesmo tipo. De tipos diferentes, tocam juntos:
/// um clique não pode cortar o aviso de que alguém entrou.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// Avisos do canal e o teste.
    Notice,
    /// Resposta a um clique, ou alguém chegando na sua transmissão.
    Touch,
}

/// Quem entra: três notas agudas, rápidas e subindo.
const ENTER: Sound = Sound {
    notes: &[
        note(659.0, 0.0, 0.16),
        note(880.0, 0.08, 0.16),
        note(1319.0, 0.16, 0.38),
    ],
    loudness: 0.2,
    kind: Kind::Notice,
};

/// Quem sai: duas mais baixas, lentas e descendo, pra não confundir com a
/// entrada. Nada abaixo de uns 500 Hz: caixinha de notebook quase não toca grave.
const LEAVE: Sound = Sound {
    notes: &[note(784.0, 0.0, 0.3), note(523.0, 0.2, 0.55)],
    loudness: 0.3,
    kind: Kind::Notice,
};

const TEST: Sound = Sound {
    notes: &[
        note(523.0, 0.0, 0.4),
        note(659.0, 0.18, 0.4),
        note(784.0, 0.36, 0.4),
    ],
    loudness: 0.25,
    kind: Kind::Notice,
};

const fn touch(notes: &'static [Note], loudness: f32) -> Sound {
    Sound {
        notes,
        loudness,
        kind: Kind::Touch,
    }
}

// Curtos e bem mais baixos que os avisos: tocam muitas vezes. Subindo é ligar ou
// chegar; descendo é desligar ou ir embora.
const ON: Sound = touch(&[note(587.0, 0.0, 0.07), note(880.0, 0.05, 0.1)], 0.09);
const OFF: Sound = touch(&[note(880.0, 0.0, 0.07), note(587.0, 0.05, 0.1)], 0.09);
const WATCH: Sound = touch(&[note(698.0, 0.0, 0.12), note(1047.0, 0.08, 0.22)], 0.11);
const VIEWER_IN: Sound = touch(&[note(1175.0, 0.0, 0.1), note(1568.0, 0.08, 0.2)], 0.1);
const VIEWER_OUT: Sound = touch(&[note(1175.0, 0.0, 0.1), note(784.0, 0.08, 0.2)], 0.1);

/// Silêncio antes da primeira nota, pra saída de som acordar.
const LEAD_SECS: f32 = 0.06;

/// Conta os sons de cada tipo: um novo corta o que ainda está tocando.
static LATEST: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// O som com esse nome. Os mesmos nomes de `src/lib/api/commands.ts`.
fn named(which: &str) -> Option<Sound> {
    Some(match which {
        "entrou" => ENTER,
        "saiu" => LEAVE,
        "teste" => TEST,
        "ligou" => ON,
        "desligou" => OFF,
        "assistir" => WATCH,
        "plateia_entrou" => VIEWER_IN,
        "plateia_saiu" => VIEWER_OUT,
        _ => return None,
    })
}

/// Toca um som pelo nome e volta quando acaba. `speaker` é o nome da
/// saída de som, ou a padrão. Aviso cuja saída sumiu vai na padrão; no teste, isso
/// é erro. Devolve se o medidor do Windows viu o som sair.
pub fn play(which: &str, speaker: Option<&str>) -> Result<bool, String> {
    let sound = named(which).ok_or_else(|| format!("som desconhecido: {which}"))?;
    let latest = &LATEST[sound.kind as usize];
    let mine = latest.fetch_add(1, Ordering::Relaxed) + 1;
    let replaced = || latest.load(Ordering::Relaxed) != mine;
    let samples = render(&sound);

    let play = |speaker| {
        let heard = output::play(&samples, speaker, &replaced)?;
        // Saída muda bem nessa hora: vale tocar mais uma vez. Um clique, não: a
        // resposta atrasada confunde mais do que ajuda.
        if heard || replaced() || sound.kind == Kind::Touch {
            return Ok(heard);
        }
        output::play(&samples, speaker, &replaced)
    };
    match play(speaker) {
        Err(err) if speaker.is_some() && which != "teste" => {
            tracing::warn!("aviso fora da saída escolhida, indo na padrão: {err}");
            play(None)
        }
        result => result,
    }
    .map_err(|err| format!("não consegui tocar o som: {err}"))
}

/// Desenha o som: cada nota é uma onda triangular que sobe rápido e some aos
/// poucos.
fn render(sound: &Sound) -> Vec<f32> {
    const ATTACK: f32 = 0.015;
    const FLOOR: f32 = 0.001;
    let rate = RATE as f32;
    let loudness = sound.loudness;
    let secs = sound
        .notes
        .iter()
        .map(|n| n.at + n.secs)
        .fold(0.0, f32::max);
    let mut samples = vec![0.0; ((LEAD_SECS + secs) * rate) as usize];
    for n in sound.notes {
        let first = ((LEAD_SECS + n.at) * rate) as usize;
        let count = (n.secs * rate) as usize;
        for (i, out) in samples.iter_mut().skip(first).take(count).enumerate() {
            let t = i as f32 / rate;
            let level = if t < ATTACK {
                loudness * t / ATTACK
            } else {
                loudness * (FLOOR / loudness).powf((t - ATTACK) / (n.secs - ATTACK))
            };
            *out += level * (TAU * n.hz * t).sin().asin() / (TAU / 4.0);
        }
    }
    samples
}

#[cfg(windows)]
mod output {
    use std::{
        thread::sleep,
        time::{Duration, Instant},
    };

    use windows::{
        core::{Error, Result},
        Win32::{
            Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
            Foundation::E_FAIL,
            Media::Audio::{
                eConsole, eRender, Endpoints::IAudioMeterInformation, IAudioClient,
                IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
                AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
            },
            System::Com::{
                CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ,
            },
        },
    };

    use super::RATE;

    /// `WAVE_FORMAT_IEEE_FLOAT`, que o crate só tem numa parte que não usamos.
    const FLOAT: u16 = 3;

    /// Quanto som fica na fila do Windows, em unidades de 100 ns (100 ms).
    const QUEUE: i64 = 1_000_000;

    /// Além da duração do som, quanto esperar de uma saída travada.
    const PATIENCE: Duration = Duration::from_secs(1);

    /// Abaixo disso nada está saindo. Não é zero: com a saída muda, o medidor
    /// ainda mostra um resto do próprio Windows.
    const SILENCE: f32 = 1e-4;

    /// Toca até o fim, ou até `cut`. Devolve se o som saiu na maior parte do tempo.
    pub fn play(samples: &[f32], speaker: Option<&str>, cut: &dyn Fn() -> bool) -> Result<bool> {
        let format = WAVEFORMATEX {
            wFormatTag: FLOAT,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 4,
            nBlockAlign: 4,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        unsafe {
            // Já ligado nesta thread também serve.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let device = find(speaker)?;
            let meter: IAudioMeterInformation = device.Activate(CLSCTX_ALL, None)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                // O Windows converte pro formato do aparelho.
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                QUEUE,
                0,
                &format,
                None,
            )?;
            let size = client.GetBufferSize()?;
            let render: IAudioRenderClient = client.GetService()?;

            let secs = samples.len() as f32 / RATE as f32;
            let deadline = Instant::now() + Duration::from_secs_f32(secs) + PATIENCE;
            let mut left = samples;
            let mut started = false;
            let (mut audible, mut checks) = (0, 0);
            loop {
                let queued = client.GetCurrentPadding()?;
                if cut() || (left.is_empty() && queued == 0) {
                    break;
                }
                if Instant::now() > deadline {
                    let _ = client.Stop();
                    return Err(Error::new(E_FAIL, "a saída de som travou"));
                }
                let count = left.len().min((size - queued) as usize);
                if count > 0 {
                    let buffer = render.GetBuffer(count as u32)?.cast::<f32>();
                    // SAFETY: o Windows deu espaço pra `count` amostras de 32 bits.
                    std::ptr::copy_nonoverlapping(left.as_ptr(), buffer, count);
                    render.ReleaseBuffer(count as u32, 0)?;
                    left = &left[count..];
                }
                if started {
                    checks += 1;
                    audible += usize::from(meter.GetPeakValue()? > SILENCE);
                } else {
                    client.Start()?;
                    started = true;
                }
                sleep(Duration::from_millis(10));
            }
            client.Stop()?;
            Ok(audible * 2 > checks)
        }
    }

    /// Acha a saída pelo nome que a tela mostra. O Chromium acrescenta um final
    /// em alguns aparelhos, como " (Bluetooth)" ou " (046d:0a66)".
    unsafe fn find(speaker: Option<&str>) -> Result<IMMDevice> {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let Some(name) = speaker else {
            return devices.GetDefaultAudioEndpoint(eRender, eConsole);
        };
        let all = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        for i in 0..all.GetCount()? {
            let device = all.Item(i)?;
            let friendly = device
                .OpenPropertyStore(STGM_READ)?
                .GetValue(&PKEY_Device_FriendlyName)?
                .to_string();
            if !friendly.is_empty() && name.starts_with(&friendly) {
                return Ok(device);
            }
        }
        Err(Error::new(E_FAIL, "essa saída não está conectada"))
    }
}

#[cfg(not(windows))]
mod output {
    pub fn play(_: &[f32], _: Option<&str>, _: &dyn Fn() -> bool) -> Result<bool, &'static str> {
        Err("só funciona no Windows")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_sons_tocam_sem_estourar_e_terminam_em_silencio() {
        const NAMES: [&str; 8] = [
            "entrou",
            "saiu",
            "teste",
            "ligou",
            "desligou",
            "assistir",
            "plateia_entrou",
            "plateia_saiu",
        ];
        for sound in NAMES.map(|name| named(name).unwrap()) {
            let samples = render(&sound);
            let peak = samples.iter().fold(0.0_f32, |max, s| max.max(s.abs()));
            assert!(peak > sound.loudness * 0.8 && peak < 1.0, "pico {peak}");
            let lead = (LEAD_SECS * RATE as f32) as usize;
            assert!(samples[..lead].iter().all(|s| *s == 0.0));
            assert!(samples[samples.len() - 100..]
                .iter()
                .all(|s| s.abs() < 0.01));
        }
    }

    #[test]
    fn som_desconhecido_da_erro() {
        assert!(play("outro", None).is_err());
    }
}
