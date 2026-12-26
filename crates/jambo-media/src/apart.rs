//! O que funciona fora da chamada: o microfone à parte (teste de Ajustes e diagnóstico) e um
//! som curto numa saída qualquer.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use crate::{
    clock::Clock,
    device::{Choice, Device, DeviceError, DeviceId, Devices, Direction, Stream},
    level::{repair, SILENCE_DB},
    mic::{Chain, MicControl, Steps},
    pcm::{BLOCK, CHANNELS},
    ring::ring,
};

/// Um microfone aberto só pra medir, com o mesmo tratamento da voz. Nada dele vai pra rede.
/// Soltar fecha.
pub struct MicTest {
    control: Arc<MicControl>,
    device: Device,
    stream: Box<dyn Stream>,
}

impl MicTest {
    /// `None` é o padrão do Windows. Vale só o aparelho pedido: se ele não está conectado, é
    /// [`DeviceError::Gone`]. Pode levar uns segundos. Os ajustes vêm e mudam pelo `control`,
    /// que é só deste teste.
    pub fn open(
        devices: &dyn Devices,
        clock: Arc<dyn Clock>,
        steps: Steps,
        control: Arc<MicControl>,
        device: Option<&DeviceId>,
    ) -> Result<Self, DeviceError> {
        let device = find(devices, Direction::Input, device)?;
        let mut chain = Chain::new(steps);
        // Sem referência da caixa, não há eco que dê pra tirar.
        chain.new_speaker(true);
        let (mut writer, mut reader) = ring(BLOCK * 16);
        let mut block = [0.0; BLOCK];
        let tuned = control.clone();
        let stream = devices.open_input(
            &device.id,
            Box::new(move |samples, at| {
                writer.push(samples, at);
                chain.look(&tuned, clock.now());
                while let Some(at) = reader.pop(&mut block) {
                    chain.process(&mut block, at, &tuned);
                }
            }),
        )?;
        Ok(Self {
            control,
            device,
            stream,
        })
    }

    pub fn device(&self) -> &Device {
        &self.device
    }

    /// Por que ele parou sozinho, se parou.
    pub fn failure(&self) -> Option<DeviceError> {
        self.stream.failure()
    }

    /// A altura agora, em dB, já com a voz limpa e antes do corte e do volume.
    pub fn level(&self) -> f32 {
        match self.failure() {
            Some(_) => SILENCE_DB,
            None => self.control.level(),
        }
    }
}

/// O aparelho pedido, ou o padrão do Windows.
fn find(
    devices: &dyn Devices,
    direction: Direction,
    wanted: Option<&DeviceId>,
) -> Result<Device, DeviceError> {
    let id = match wanted {
        Some(id) => id.clone(),
        None => devices
            .default_id(direction)?
            .ok_or(DeviceError::NoDevice)?,
    };
    let mut list = devices.list(direction)?.into_iter();
    list.find(|d| d.id == id).ok_or(DeviceError::Gone)
}

/// Silêncio depois do fim, pro aparelho tocar o que ainda guarda.
const TAIL: usize = 4_800 * CHANNELS;

/// Um aparelho que abriu e não pede som não prende ninguém.
const PATIENCE: Duration = Duration::from_secs(3);

/// Um som curto numa saída aberta só pra ele: fora da chamada, ou no teste de outra saída.
/// Na chamada é o [`crate::call::Sound::play`]. Soltar antes do fim cala, e aí o `done` não vem.
pub struct OneShot(Arc<AtomicBool>);

impl OneShot {
    /// `samples` é estéreo, a 48 kHz. Vale só a saída pedida. Volta na hora: o resultado vem
    /// em `done`, de outra thread.
    pub fn play(
        devices: Arc<dyn Devices>,
        choice: Choice,
        samples: Arc<[f32]>,
        done: impl FnOnce(Result<(), DeviceError>) + Send + 'static,
    ) -> Result<Self, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::Builder::new()
            .name("som-curto".into())
            .spawn(move || {
                let result = play_through(&*devices, choice, samples, &stopped);
                if !stopped.load(Ordering::Relaxed) {
                    done(result);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self(stop))
    }
}

impl Drop for OneShot {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

fn play_through(
    devices: &dyn Devices,
    choice: Choice,
    samples: Arc<[f32]>,
    stopped: &Arc<AtomicBool>,
) -> Result<(), DeviceError> {
    let wanted = match &choice {
        Choice::Default => None,
        Choice::Only(id) => Some(id),
    };
    let device = find(devices, Direction::Output, wanted)?;
    let limit = Duration::from_millis((samples.len() / CHANNELS) as u64 / 48) + PATIENCE;
    let ended = Arc::new(AtomicBool::new(false));
    let (end, quiet, mut at) = (ended.clone(), stopped.clone(), 0);
    let stream = devices.open_output(
        &device.id,
        Box::new(move |out| {
            out.fill(0.0);
            if quiet.load(Ordering::Relaxed) {
                return;
            }
            let left = samples.get(at..).unwrap_or_default();
            let count = left.len().min(out.len());
            out[..count].copy_from_slice(&left[..count]);
            repair(out);
            at += out.len();
            if at >= samples.len() + TAIL {
                end.store(true, Ordering::Relaxed);
            }
        }),
    )?;
    let started = Instant::now();
    while !ended.load(Ordering::Relaxed) && !stopped.load(Ordering::Relaxed) {
        if let Some(error) = stream.failure() {
            return Err(error);
        }
        if started.elapsed() > limit {
            return Err(DeviceError::NoAnswer);
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use super::*;
    use crate::fake::{FakeClock, FakeDevices};

    fn pc() -> FakeDevices {
        let devices = FakeDevices::default();
        devices.plug(Direction::Input, "mic");
        devices.plug(Direction::Input, "outro");
        devices.plug(Direction::Output, "caixa");
        devices.plug(Direction::Output, "fone");
        devices
    }

    fn open(devices: &FakeDevices, id: Option<&str>) -> Result<MicTest, DeviceError> {
        let id = id.map(|id| DeviceId(id.into()));
        let clock = Arc::new(FakeClock::default());
        MicTest::open(
            devices,
            clock,
            Steps::default(),
            Arc::default(),
            id.as_ref(),
        )
    }

    #[test]
    fn o_teste_mede_o_microfone_pedido_e_fecha_ao_soltar() {
        let devices = pc();
        let test = open(&devices, Some("outro")).unwrap();
        assert_eq!(test.device().name, "Aparelho outro");
        assert_eq!(test.level(), SILENCE_DB);
        // Em pedaços que não são de 10 ms, como o Windows entrega.
        for n in 0..40 {
            devices.speak("outro", &[0.1; 333], n * 6_937);
        }
        assert!((test.level() - -20.0).abs() < 1.0, "{}", test.level());
        devices.unplug("outro");
        assert_eq!(test.failure(), Some(DeviceError::Gone));
        assert_eq!(test.level(), SILENCE_DB);
        drop(test);
        assert!(devices.open().is_empty());
    }

    #[test]
    fn o_teste_nao_troca_de_microfone_por_conta_propria() {
        let devices = pc();
        assert_eq!(open(&devices, None).unwrap().device().id.0, "mic");
        assert_eq!(open(&devices, Some("sumiu")).err(), Some(DeviceError::Gone));
        devices.refuse("mic", Some(DeviceError::Busy));
        assert_eq!(open(&devices, None).err(), Some(DeviceError::Busy));
        let empty = FakeDevices::default();
        assert_eq!(open(&empty, None).err(), Some(DeviceError::NoDevice));
    }

    type Done = std::sync::mpsc::Receiver<Result<(), DeviceError>>;

    fn play(devices: &FakeDevices, id: &str, frames: usize) -> (OneShot, Done) {
        let (say, done) = channel();
        let samples: Arc<[f32]> = vec![0.25; frames * CHANNELS].into();
        let shot = OneShot::play(
            Arc::new(devices.clone()),
            Choice::Only(DeviceId(id.into())),
            samples,
            move |result| {
                let _ = say.send(result);
            },
        );
        (shot.unwrap(), done)
    }

    fn until(what: impl Fn() -> bool) {
        let started = Instant::now();
        while !what() {
            assert!(started.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn o_som_curto_toca_inteiro_uma_vez_e_avisa() {
        let devices = pc();
        let (_shot, done) = play(&devices, "fone", 1_000);
        until(|| devices.open() == ["fone"]);
        let heard: Vec<f32> = (0..15)
            .flat_map(|_| devices.listen("fone", 480, 0))
            .collect();
        assert_eq!(heard.iter().filter(|s| **s == 0.25).count(), 2_000);
        assert!(heard[2_000..].iter().all(|s| *s == 0.0));
        assert_eq!(done.recv_timeout(Duration::from_secs(5)), Ok(Ok(())));
        until(|| devices.open().is_empty());
    }

    #[test]
    fn o_som_curto_cortado_ou_sem_saida_nao_engana() {
        let devices = pc();
        let (_shot, done) = play(&devices, "sumiu", 1_000);
        let second = Duration::from_secs(5);
        assert_eq!(done.recv_timeout(second), Ok(Err(DeviceError::Gone)));

        let (_shot, done) = play(&devices, "fone", 48_000);
        until(|| devices.open() == ["fone"]);
        devices.unplug("fone");
        assert_eq!(done.recv_timeout(second), Ok(Err(DeviceError::Gone)));

        let (shot, done) = play(&devices, "caixa", 48_000);
        until(|| devices.open() == ["caixa"]);
        drop(shot);
        assert!(devices.listen("caixa", 480, 0).iter().all(|s| *s == 0.0));
        until(|| devices.open().is_empty());
        assert!(done.recv_timeout(Duration::from_millis(100)).is_err());
    }
}
