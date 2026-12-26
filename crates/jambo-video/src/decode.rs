//! A descompressão de H.264, pelo Media Foundation: na placa de vídeo quando dá.
//!
//! Aqui só entra o que já passou pela porta ([`crate::gate`]).

use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

use windows::Win32::{
    Media::MediaFoundation::*,
    System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
};

use crate::{
    encode::Engine,
    error::{Doing, Reject, Result, VideoError},
    frame::Frame,
    gpu::{start_windows_media, Gpu},
    h264,
    mft::{self, Output},
    sample::Unpacker,
    size::Size,
};

/// O do processador trabalha em outras threads, e às vezes responde que não tem nada um
/// instante antes de ter (medido: a imagem sai de 2 a 12 ms depois).
const LATE: Duration = Duration::from_millis(60);

/// Descomprime um vídeo de um tamanho só. Mudou o tamanho, é outro vídeo: abra outro.
pub struct Decoder {
    transform: IMFTransform,
    gpu: Option<Gpu>,
    size: Size,
    unpacker: Unpacker,
    times: VecDeque<(i64, u64)>,
    last_ticks: i64,
    /// Já esperou uma imagem atrasada à toa: não espera de novo até sair alguma.
    tired: bool,
}

// SAFETY: igual ao `Encoder`: qualquer thread pode usar, uma de cada vez.
unsafe impl Send for Decoder {}

impl Decoder {
    /// Abre um descompressor pra imagens de `size`, o tamanho que veio no SPS.
    pub fn open(gpu: Option<&Gpu>, size: Size, engine: Engine) -> Result<Self> {
        start_windows_media()?;
        if size.is_empty()
            || size.width > h264::MAX_SIZE.width
            || size.height > h264::MAX_SIZE.height
        {
            return Err(VideoError::Rejected(Reject::TooManyPixels));
        }
        let on_card =
            gpu.filter(|g| engine == Engine::Auto && g.is_hardware() && g.video().is_some());
        if let Some(gpu) = on_card {
            match Self::create(Some(gpu), size) {
                Ok(decoder) => return Ok(decoder),
                Err(e) => {
                    gpu.check()?;
                    tracing::warn!("a placa não quis descomprimir: {e}");
                }
            }
        }
        Self::create(None, size)
    }

    fn create(gpu: Option<&Gpu>, size: Size) -> Result<Self> {
        let what = "abrir o descompressor";
        // SAFETY: cria um objeto do próprio Windows. O gerente da placa vive tanto quanto o
        // `Gpu`, que fica guardado aqui.
        unsafe {
            let transform: IMFTransform =
                CoCreateInstance(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER).map_err(
                    |e| {
                        tracing::error!("sem o descompressor do Windows: {e}");
                        VideoError::NoCodec("descomprimir vídeo")
                    },
                )?;
            if let Ok(attributes) = transform.GetAttributes() {
                let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
                let _ = attributes.SetUINT32(&CODECAPI_AVLowLatencyMode, 1);
            }
            if let Some(gpu) = gpu {
                transform
                    .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.manager_address())
                    .doing(what)?;
            }
            let input = MFCreateMediaType().doing(what)?;
            input
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .doing(what)?;
            input
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)
                .doing(what)?;
            mft::set_size(&input, size).doing(what)?;
            transform.SetInputType(0, &input, 0).doing(what)?;
            let mut decoder = Self {
                transform,
                gpu: gpu.cloned(),
                size,
                unpacker: Unpacker::new(gpu, size),
                times: VecDeque::new(),
                last_ticks: -1,
                tired: false,
            };
            decoder.agree_output()?;
            for message in [
                MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
                MFT_MESSAGE_NOTIFY_START_OF_STREAM,
            ] {
                decoder.transform.ProcessMessage(message, 0).doing(what)?;
            }
            Ok(decoder)
        }
    }

    /// Escolhe NV12 entre os formatos que o descompressor oferece.
    fn agree_output(&mut self) -> Result<()> {
        let what = "combinar o formato da imagem";
        for index in 0..32 {
            // SAFETY: só lê e devolve um tipo que a própria peça ofereceu.
            unsafe {
                let kind = self
                    .transform
                    .GetOutputAvailableType(0, index)
                    .doing(what)?;
                if kind.GetGUID(&MF_MT_SUBTYPE).doing(what)? != MFVideoFormat_NV12 {
                    continue;
                }
                self.transform.SetOutputType(0, &kind, 0).doing(what)?;
                self.unpacker.learn(&kind);
                return Ok(());
            }
        }
        Err(VideoError::NoCodec("descomprimir vídeo"))
    }

    pub fn size(&self) -> Size {
        self.size
    }

    /// A placa está mesmo fazendo o trabalho? Só se sabe depois do primeiro quadro.
    pub fn on_card(&self) -> bool {
        self.unpacker.on_card()
    }

    /// Descomprime um quadro. Quase sempre devolve uma imagem NV12.
    pub fn decode(&mut self, data: &[u8], time_us: u64) -> Result<Vec<Frame>> {
        let result = self.try_decode(data, time_us);
        result.map_err(|e| match &self.gpu {
            Some(gpu) => gpu.explain(e),
            None => e,
        })
    }

    fn try_decode(&mut self, data: &[u8], time_us: u64) -> Result<Vec<Frame>> {
        let what = "descomprimir um quadro";
        // A hora é do outro PC, e pode vir qualquer uma: aqui dentro só conta a ordem.
        let ticks = self.last_ticks + 1;
        self.last_ticks = ticks;
        self.times.push_back((ticks, time_us));
        // Nunca passa disso num vídeo sem quadros B: seria o descompressor engolindo quadros.
        if self.times.len() > 32 {
            return Err(VideoError::Stuck(what));
        }
        let sample = mft::sample_from_bytes(data, 0)?;
        let mut frames = Vec::new();
        // SAFETY: a amostra é nossa, e a peça guarda a própria referência a ela.
        unsafe {
            sample.SetSampleTime(ticks).doing(what)?;
            let mut given = self.transform.ProcessInput(0, &sample, 0);
            if matches!(&given, Err(e) if e.code() == MF_E_NOTACCEPTING) {
                self.drain(&mut frames)?;
                given = self.transform.ProcessInput(0, &sample, 0);
            }
            given.doing(what)?;
        }
        self.drain(&mut frames)?;
        // Sem insistir, a imagem só sairia junto com o quadro seguinte, e numa tela parada ele
        // demora um segundo. Mandar esvaziar também solta, mas estraga os próximos (medido).
        let began = Instant::now();
        while frames.is_empty() && !self.tired {
            if began.elapsed() >= LATE {
                self.tired = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
            self.drain(&mut frames)?;
        }
        self.tired &= frames.is_empty();
        Ok(frames)
    }

    fn drain(&mut self, frames: &mut Vec<Frame>) -> Result<()> {
        let what = "receber uma imagem";
        // O limite é só pra um driver com defeito não prender esta thread.
        for _ in 0..64 {
            match mft::pull(&self.transform, what)? {
                Output::Empty => return Ok(()),
                Output::Changed => self.agree_output()?,
                Output::Sample(sample) => frames.push(self.take(&sample)?),
            }
        }
        Err(VideoError::Stuck(what))
    }

    fn take(&mut self, sample: &IMFSample) -> Result<Frame> {
        // SAFETY: só lê valores.
        let (ticks, broken) = unsafe {
            let ticks = sample.GetSampleTime().unwrap_or(self.last_ticks);
            let broken = sample.GetUINT32(&MFSampleExtension_FrameCorruption);
            (ticks, broken.unwrap_or(0) != 0)
        };
        let mut time_us = 0;
        while let Some(&(at, time)) = self.times.front() {
            if at > ticks {
                break;
            }
            time_us = time;
            self.times.pop_front();
        }
        if broken {
            return Err(VideoError::Rejected(Reject::Malformed));
        }
        let image = self.unpacker.image(sample)?;
        Ok(Frame { image, time_us })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: avisa a peça que acabou, antes de soltar.
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
        }
    }
}
