//! A compressão em H.264, pelo Media Foundation: na placa de vídeo, e no processador se ela
//! não souber ou não quiser.
//!
//! Sem quadros B e sem guardar quadros: cada um que entra sai logo. SPS e PPS vão em todo
//! quadro-chave, então dá pra começar a ver por qualquer um deles.

use std::{
    collections::VecDeque,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

use windows::{
    core::{implement, IUnknown, Interface, Ref, GUID, HRESULT},
    Win32::{
        Media::MediaFoundation::*,
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER},
            Variant::VARIANT,
        },
    },
};

use windows_core::IUnknownImpl;

use crate::{
    error::{Doing, Result, VideoError},
    frame::{Download, Frame, Image},
    gpu::{start_windows_media, Gpu},
    h264,
    mft::{self, Output, PATIENCE, TICKS_PER_US},
    pixels::Format,
    size::Size,
};

/// Quem faz a conta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Engine {
    /// A placa de vídeo, com o processador de reserva.
    #[default]
    Auto,
    /// Só o processador.
    Processor,
}

/// Como comprimir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncoderSettings {
    pub size: Size,
    pub fps: u32,
    /// Bits por segundo.
    pub bitrate: u32,
}

/// Um quadro comprimido, ainda sem número de sequência.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    pub data: Vec<u8>,
    pub keyframe: bool,
    pub time_us: u64,
}

/// De quanto em quanto vem um quadro-chave sem ninguém pedir. Longo: eles pesam, e quem
/// precisa de um pede.
const KEY_EVERY_SECONDS: u32 = 20;

/// Quantos quadros o driver pode segurar antes de devolver o primeiro.
const MOST_HELD: usize = 4;

pub struct Encoder {
    transform: IMFTransform,
    control: Option<ICodecAPI>,
    kind: Kind,
    settings: EncoderSettings,
    gpu: Option<Gpu>,
    name: String,
    headers: Vec<u8>,
    /// Quadros que entraram e ainda não saíram. Segurar eles impede que a textura seja
    /// reaproveitada enquanto a placa ainda lê.
    inside: VecDeque<(i64, Frame)>,
    /// Quantos este driver costuma segurar. Aprendido na hora.
    lag: usize,
    last_ticks: i64,
    /// Os bits por segundo da abertura.
    opened_at: u32,
    download: Download,
}

enum Kind {
    /// Uma chamada entra, outra sai.
    Direct,
    /// Os da placa avisam por eventos quando querem um quadro e quando têm um pronto.
    Events {
        activate: IMFActivate,
        events: Receiver<Event>,
        wanted: usize,
        ready: usize,
    },
}

enum Event {
    NeedInput,
    HaveOutput,
    Failed(HRESULT),
}

// SAFETY: as peças de vídeo do Media Foundation funcionam em qualquer thread do COM livre
// (ver `start_windows_media`), e o `Encoder` só é usado por uma de cada vez (`&mut`).
unsafe impl Send for Encoder {}

impl Encoder {
    /// Abre um compressor. Com `gpu`, tenta os da placa primeiro.
    pub fn open(gpu: Option<&Gpu>, settings: EncoderSettings, engine: Engine) -> Result<Self> {
        start_windows_media()?;
        let fits = settings.size.width <= h264::MAX_SIZE.width
            && settings.size.height <= h264::MAX_SIZE.height
            && settings.size.width.is_multiple_of(2)
            && settings.size.height.is_multiple_of(2);
        if !fits || settings.size.is_empty() || settings.fps == 0 {
            return Err(VideoError::NoCodec("comprimir neste tamanho"));
        }
        let on_card = gpu.filter(|gpu| engine == Engine::Auto && gpu.is_hardware());
        if let Some(gpu) = on_card {
            for activate in card_encoders(gpu)? {
                let name = friendly_name(&activate);
                match Self::open_on_card(gpu, &activate, name.clone(), settings) {
                    Ok(encoder) => return Ok(encoder),
                    Err(e) => {
                        gpu.check()?;
                        tracing::warn!("o compressor {name} não abriu: {e}");
                        // SAFETY: solta o que a tentativa tiver criado.
                        let _ = unsafe { activate.ShutdownObject() };
                    }
                }
            }
        }
        Self::open_on_processor(settings)
    }

    fn open_on_card(
        gpu: &Gpu,
        activate: &IMFActivate,
        name: String,
        settings: EncoderSettings,
    ) -> Result<Self> {
        let what = "abrir o compressor da placa";
        // SAFETY: o gerente da placa vive tanto quanto o `Gpu`, que fica guardado aqui.
        unsafe {
            let transform: IMFTransform = activate.ActivateObject().doing(what)?;
            let attributes = transform.GetAttributes().doing(what)?;
            let by_events = attributes.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0;
            if by_events {
                attributes
                    .SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)
                    .doing(what)?;
            }
            let _ = attributes.SetUINT32(&MF_LOW_LATENCY, 1);
            transform
                .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, gpu.manager_address())
                .doing(what)?;
            let kind = if by_events {
                let events = listen(&transform)?;
                Kind::Events {
                    activate: activate.clone(),
                    events,
                    wanted: 0,
                    ready: 0,
                }
            } else {
                Kind::Direct
            };
            Self::start(transform, kind, settings, Some(gpu.clone()), name)
        }
    }

    fn open_on_processor(settings: EncoderSettings) -> Result<Self> {
        // SAFETY: cria um objeto do próprio Windows, sem ponteiros nossos.
        let transform: IMFTransform =
            unsafe { CoCreateInstance(&CLSID_MSH264EncoderMFT, None, CLSCTX_INPROC_SERVER) }
                .map_err(|e| {
                    tracing::error!("sem o compressor do Windows: {e}");
                    VideoError::NoCodec("comprimir vídeo")
                })?;
        let name = "processador".to_owned();
        Self::start(transform, Kind::Direct, settings, None, name)
    }

    fn start(
        transform: IMFTransform,
        kind: Kind,
        settings: EncoderSettings,
        gpu: Option<Gpu>,
        name: String,
    ) -> Result<Self> {
        let what = "combinar o formato da compressão";
        // Nem todo driver aceita tudo: o que ele recusar fica no padrão dele.
        let control = transform.cast::<ICodecAPI>().ok();
        // Já dentro do `Encoder`: se algo falhar daqui pra frente, o `drop` desliga a peça.
        let mut encoder = Self {
            transform,
            control,
            kind,
            settings,
            gpu,
            name,
            headers: Vec::new(),
            inside: VecDeque::new(),
            lag: 0,
            last_ticks: -1,
            opened_at: settings.bitrate,
            download: Download::default(),
        };
        encoder.set(&CODECAPI_AVLowLatencyMode, VARIANT::from(true));
        // Medido na Intel: no modo constante, a placa enche a tela parada de bytes à toa e
        // ignora a troca de taxa. No de teto, faz as duas coisas certo. No do processador é
        // o contrário: o de teto oscila, e o constante segue a taxa.
        let mode = if encoder.on_card() {
            eAVEncCommonRateControlMode_PeakConstrainedVBR
        } else {
            eAVEncCommonRateControlMode_CBR
        };
        encoder.set(&CODECAPI_AVEncCommonRateControlMode, (mode.0 as u32).into());
        encoder.set_rate(settings.bitrate);
        // Em bytes: meio segundo de folga. Um quadro-chave cabe, e o atraso não cresce. Só na
        // abertura: mexer nela junto com a taxa trava o compressor da Intel (medido).
        encoder.set(
            &CODECAPI_AVEncCommonBufferSize,
            (settings.bitrate / 16).into(),
        );
        encoder.set(&CODECAPI_AVEncMPVDefaultBPictureCount, 0u32.into());
        let gop = settings.fps.saturating_mul(KEY_EVERY_SECONDS);
        encoder.set(&CODECAPI_AVEncMPVGOPSize, gop.into());

        let transform = &encoder.transform;
        // SAFETY: os tipos são criados aqui e copiados pela peça.
        unsafe {
            let output = MFCreateMediaType().doing(what)?;
            describe(&output, &MFVideoFormat_H264, settings).doing(what)?;
            output
                .SetUINT32(&MF_MT_AVG_BITRATE, settings.bitrate)
                .doing(what)?;
            let profile = eAVEncH264VProfile_High.0 as u32;
            output
                .SetUINT32(&MF_MT_MPEG2_PROFILE, profile)
                .doing(what)?;
            transform.SetOutputType(0, &output, 0).doing(what)?;

            let input = MFCreateMediaType().doing(what)?;
            describe(&input, &MFVideoFormat_NV12, settings).doing(what)?;
            transform.SetInputType(0, &input, 0).doing(what)?;

            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)
                .doing(what)?;
            transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)
                .doing(what)?;
        }
        encoder.learn_headers();
        Ok(encoder)
    }

    /// Guarda SPS e PPS, pros drivers que não põem eles em todo quadro-chave.
    fn learn_headers(&mut self) {
        // SAFETY: o trecho tem o tamanho que o Windows acabou de dizer.
        let found = unsafe {
            self.transform.GetOutputCurrentType(0).and_then(|kind| {
                let count = kind.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER)?;
                let mut bytes = vec![0; count as usize];
                kind.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut bytes, None)?;
                Ok(bytes)
            })
        };
        if let Ok(headers) = found {
            self.headers = headers;
        }
    }

    fn set(&self, key: &GUID, value: VARIANT) -> bool {
        // SAFETY: a chave e o valor valem durante a chamada.
        let done = self
            .control
            .as_ref()
            .map(|control| unsafe { control.SetValue(key, &value) });
        if let Some(Err(e)) = &done {
            tracing::debug!("{} recusou {key:?}: {e}", self.name);
        }
        matches!(done, Some(Ok(())))
    }

    fn set_rate(&self, bitrate: u32) -> bool {
        let done = self.set(&CODECAPI_AVEncCommonMeanBitRate, bitrate.into());
        self.set(&CODECAPI_AVEncCommonMaxBitRate, bitrate.into());

        done
    }

    /// O nome de quem está comprimindo, pro diagnóstico.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// A placa está mesmo fazendo o trabalho?
    pub fn on_card(&self) -> bool {
        self.gpu.is_some()
    }

    pub fn settings(&self) -> EncoderSettings {
        self.settings
    }

    /// Muda os bits por segundo sem parar. `false` se não dá: aí é abrir outro compressor.
    /// Na Intel, cada troca custa um quadro-chave, então não vale trocar por pouca coisa.
    pub fn set_bitrate(&mut self, bitrate: u32) -> bool {
        if bitrate == self.settings.bitrate {
            return true;
        }
        // A folga é a da abertura. Muito acima dela, um quadro-chave não cabe, e o compressor
        // da Intel para de aceitar quadros sem dar erro (medido).
        if self.on_card() && bitrate > self.opened_at.saturating_mul(2) {
            return false;
        }
        let done = self.set_rate(bitrate);
        if done {
            self.settings.bitrate = bitrate;
        }
        done
    }

    /// Comprime um quadro NV12 do tamanho combinado. Quase sempre devolve um; pode devolver
    /// nenhum, se o driver segura alguns, e aí ele sai numa chamada seguinte.
    pub fn encode(&mut self, frame: &Frame, keyframe: bool) -> Result<Vec<Encoded>> {
        let result = self.try_encode(frame, keyframe);
        result.map_err(|e| match &self.gpu {
            Some(gpu) => gpu.explain(e),
            None => e,
        })
    }

    fn try_encode(&mut self, frame: &Frame, keyframe: bool) -> Result<Vec<Encoded>> {
        if frame.size() != self.settings.size || frame.format() != Format::Nv12 {
            return Err(VideoError::NoCodec("comprimir um quadro de outro tamanho"));
        }
        let what = "comprimir um quadro";
        let sample = self.sample(frame)?;
        // Duas horas iguais confundiriam qual quadro saiu.
        let ticks = i64::try_from(frame.time_us * TICKS_PER_US).unwrap_or(i64::MAX);
        let ticks = ticks.max(self.last_ticks + 1);
        self.last_ticks = ticks;
        let long = 10_000_000 / i64::from(self.settings.fps);
        // SAFETY: a amostra é nossa.
        unsafe {
            sample.SetSampleTime(ticks).doing(what)?;
            sample.SetSampleDuration(long).doing(what)?;
        }
        let mut out = Vec::new();
        self.unlearn(&mut out)?;
        self.wait_for_room(&mut out)?;
        if keyframe && !self.set(&CODECAPI_AVEncVideoForceKeyFrame, 1u32.into()) {
            return Err(VideoError::NoCodec("mandar um quadro-chave sob pedido"));
        }
        let began = Instant::now();
        loop {
            // SAFETY: a amostra tem a imagem deste quadro, que fica guardado em `inside`.
            match unsafe { self.transform.ProcessInput(0, &sample, 0) } {
                Ok(()) => break,
                // Logo depois de trocar a taxa, a placa pode pedir um quadro e não aceitar:
                // está esvaziando o que tem dentro.
                Err(e) if e.code() == MF_E_NOTACCEPTING && began.elapsed() < PATIENCE => {
                    if matches!(self.kind, Kind::Direct) {
                        out.extend(self.pull()?);
                    } else {
                        self.next_event(Duration::from_millis(5))?;
                        self.take_ready(&mut out)?;
                    }
                }
                Err(e) => return Err(crate::error::from_windows(what, &e)),
            }
        }
        self.inside.push_back((ticks, frame.clone()));
        if let Kind::Events { wanted, .. } = &mut self.kind {
            *wanted = wanted.saturating_sub(1);
        }
        self.collect(&mut out)?;
        Ok(out)
    }

    /// A imagem do quadro do jeito que o compressor lê.
    fn sample(&mut self, frame: &Frame) -> Result<IMFSample> {
        let what = "entregar o quadro ao compressor";
        match (&self.gpu, &frame.image) {
            (Some(gpu), Image::Texture(texture)) => {
                if texture.gpu() != gpu {
                    return Err(VideoError::OtherGpu);
                }
                // SAFETY: a textura é desta placa e fica viva em `inside`.
                unsafe {
                    let buffer = MFCreateDXGISurfaceBuffer(
                        &windows::Win32::Graphics::Direct3D11::ID3D11Texture2D::IID,
                        texture.raw(),
                        0,
                        false,
                    )
                    .doing(what)?;
                    let count = Format::Nv12.bytes(texture.size()) as u32;
                    buffer.SetCurrentLength(count).doing(what)?;
                    mft::sample_with(&buffer, frame.time_us)
                }
            }
            // Os da placa também aceitam memória comum, só que mais devagar.
            (_, Image::Memory(pixels)) => mft::sample_from_bytes(pixels.data(), frame.time_us),
            (None, Image::Texture(texture)) => {
                let pixels = self.download.read(texture)?;
                mft::sample_from_bytes(pixels.data(), frame.time_us)
            }
        }
    }

    /// Espera o compressor da placa pedir um quadro.
    fn wait_for_room(&mut self, out: &mut Vec<Encoded>) -> Result<()> {
        let began = Instant::now();
        loop {
            match &self.kind {
                Kind::Events { wanted: 0, .. } => {}
                _ => return Ok(()),
            }
            let left = PATIENCE.saturating_sub(began.elapsed());
            if !self.next_event(left)? {
                return Err(VideoError::Stuck("comprimir um quadro"));
            }
            self.take_ready(out)?;
        }
    }

    /// Pega o que saiu desde a última vez. Se foi mais do que se pensava, o driver não segura
    /// quadros: foi só um engasgo, e volta a valer a pena esperar.
    fn unlearn(&mut self, out: &mut Vec<Encoded>) -> Result<()> {
        if self.lag == 0 {
            return Ok(());
        }
        while self.next_event(Duration::ZERO)? {}
        self.take_ready(out)?;
        self.lag = self.lag.min(self.inside.len());
        Ok(())
    }

    /// Pega o que já saiu, esperando o quadro que acabou de entrar.
    fn collect(&mut self, out: &mut Vec<Encoded>) -> Result<()> {
        if matches!(self.kind, Kind::Direct) {
            while let Some(encoded) = self.pull()? {
                out.push(encoded);
            }
            return Ok(());
        }
        // Um quadro inteiro de espera basta pra qualquer placa em tempo real. Passou disso,
        // este driver segura quadros: aprende quantos, e não espera mais por eles.
        let patience = Duration::from_millis(u64::from(2_000 / self.settings.fps).max(60));
        let began = Instant::now();
        self.take_ready(out)?;
        while self.inside.len() > self.lag {
            let left = patience.saturating_sub(began.elapsed());
            if left.is_zero() || !self.next_event(left)? {
                if self.inside.len() > MOST_HELD {
                    return Err(VideoError::Stuck("comprimir um quadro"));
                }
                self.lag = self.inside.len();
                tracing::info!("{} segura {} quadro(s)", self.name, self.lag);
                break;
            }
            self.take_ready(out)?;
        }
        Ok(())
    }

    /// Espera um aviso do compressor da placa. `false` se não veio nenhum a tempo.
    fn next_event(&mut self, patience: Duration) -> Result<bool> {
        let Kind::Events {
            events,
            wanted,
            ready,
            ..
        } = &mut self.kind
        else {
            return Ok(false);
        };
        match events.recv_timeout(patience) {
            Ok(Event::NeedInput) => *wanted += 1,
            Ok(Event::HaveOutput) => *ready += 1,
            Ok(Event::Failed(code)) => {
                return Err(crate::error::from_windows(
                    "comprimir um quadro",
                    &code.into(),
                ))
            }
            Err(RecvTimeoutError::Timeout) => return Ok(false),
            Err(RecvTimeoutError::Disconnected) => {
                return Err(VideoError::Stuck("comprimir um quadro"))
            }
        }
        Ok(true)
    }

    fn take_ready(&mut self, out: &mut Vec<Encoded>) -> Result<()> {
        loop {
            match &mut self.kind {
                Kind::Events { ready, .. } if *ready > 0 => *ready -= 1,
                _ => return Ok(()),
            }
            out.extend(self.pull()?);
        }
    }

    fn pull(&mut self) -> Result<Option<Encoded>> {
        let what = "receber um quadro comprimido";
        for _ in 0..4 {
            let sample = match mft::pull(&self.transform, what)? {
                Output::Empty => return Ok(None),
                Output::Sample(sample) => sample,
                Output::Changed => {
                    // SAFETY: aceita de volta o formato que a própria peça oferece.
                    unsafe {
                        let kind = self.transform.GetOutputAvailableType(0, 0).doing(what)?;
                        self.transform.SetOutputType(0, &kind, 0).doing(what)?;
                    }
                    self.learn_headers();
                    // Os da placa avisam de novo quando o quadro estiver pronto no formato
                    // novo. Pedir antes disso é erro.
                    if matches!(self.kind, Kind::Events { .. }) {
                        return Ok(None);
                    }
                    continue;
                }
            };
            let data = mft::read_sample(&sample, <[u8]>::to_vec)?;
            if data.is_empty() {
                return Ok(None);
            }
            // SAFETY: só lê a hora.
            let ticks = unsafe { sample.GetSampleTime() }.unwrap_or(self.last_ticks);
            let time_us = self.leaving(ticks);
            let data = h264::with_headers(data, &self.headers);
            let keyframe = h264::parts(&data).any(|part| part[0] & 0x1f == 5);
            return Ok(Some(Encoded {
                data,
                keyframe,
                time_us,
            }));
        }
        Err(VideoError::Stuck(what))
    }

    /// Solta o quadro que saiu, e os de antes dele que o compressor pulou. Devolve a hora
    /// da captura. Um driver que arredonda a hora ainda solta o mais antigo.
    fn leaving(&mut self, ticks: i64) -> u64 {
        let mut time_us = u64::try_from(ticks).unwrap_or(0) / TICKS_PER_US;
        let gone = self
            .inside
            .iter()
            .take_while(|(at, _)| *at <= ticks)
            .count();
        for (_, frame) in self.inside.drain(..gone.max(1).min(self.inside.len())) {
            time_us = frame.time_us;
        }
        time_us
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: desliga a peça antes de soltar. Sem isso, o driver guarda a sessão dele, e
        // as placas têm poucas.
        unsafe {
            let _ = self
                .transform
                .ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Kind::Events { activate, .. } = &self.kind {
                if let Ok(shutdown) = self.transform.cast::<IMFShutdown>() {
                    let _ = shutdown.Shutdown();
                }
                let _ = activate.ShutdownObject();
            }
        }
    }
}

fn describe(
    kind: &IMFMediaType,
    format: &GUID,
    settings: EncoderSettings,
) -> windows::core::Result<()> {
    // SAFETY: só constantes e números.
    unsafe {
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        kind.SetGUID(&MF_MT_SUBTYPE, format)?;
        kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
        kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, 1 << 32 | 1)?;
    }
    mft::set_size(kind, settings.size)?;
    mft::set_fps(kind, settings.fps)
}

/// Os compressores de H.264 desta placa, o preferido do Windows primeiro.
fn card_encoders(gpu: &Gpu) -> Result<Vec<IMFActivate>> {
    let what = "procurar compressores na placa";
    let kind = |format| MFT_REGISTER_TYPE_INFO {
        guidMajorType: MFMediaType_Video,
        guidSubtype: format,
    };
    let (input, output) = (kind(MFVideoFormat_NV12), kind(MFVideoFormat_H264));
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    let luid = gpu.luid();
    let mut address = [0; 8];
    address[..4].copy_from_slice(&luid.LowPart.to_le_bytes());
    address[4..].copy_from_slice(&luid.HighPart.to_le_bytes());
    // SAFETY: o Windows cria a lista, com `count` itens. Cada item é tomado uma vez, e a lista
    // é devolvida no fim.
    unsafe {
        let mut only = None;
        MFCreateAttributes(&mut only, 1).doing(what)?;
        if let Some(only) = &only {
            only.SetBlob(&MFT_ENUM_ADAPTER_LUID, &address).doing(what)?;
        }
        let found = MFTEnum2(
            MFT_CATEGORY_VIDEO_ENCODER,
            MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER,
            Some(&input),
            Some(&output),
            only.as_ref(),
            &mut list,
            &mut count,
        );
        if let Err(e) = found {
            tracing::warn!("sem compressor na placa: {e}");
            return Ok(Vec::new());
        }
        Ok(take_list(list, count))
    }
}

/// Toma pra nós uma lista que o Windows criou.
///
/// # Safety
/// `list` tem que vir do Media Foundation, com `count` itens, e não ser usada depois.
pub(crate) unsafe fn take_list(list: *mut Option<IMFActivate>, count: u32) -> Vec<IMFActivate> {
    if list.is_null() {
        return Vec::new();
    }
    // SAFETY: quem chama garante os `count` itens, e cada um só é tirado uma vez.
    let items = (0..count as usize)
        .filter_map(|i| unsafe { list.add(i).read() })
        .collect();
    // SAFETY: a lista veio do Windows, e acabou de ser esvaziada.
    unsafe { CoTaskMemFree(Some(list.cast_const().cast())) };
    items
}

fn friendly_name(activate: &IMFActivate) -> String {
    text(activate, &MFT_FRIENDLY_NAME_Attribute).unwrap_or_else(|| "sem nome".into())
}

/// Um texto guardado num objeto do Media Foundation.
pub(crate) fn text(from: &IMFAttributes, key: &GUID) -> Option<String> {
    // SAFETY: o espaço tem o tamanho que o Windows pediu, mais o zero do fim.
    unsafe {
        let count = from.GetStringLength(key).ok()? as usize;
        let mut letters = vec![0; count + 1];
        from.GetString(key, &mut letters, None).ok()?;
        Some(String::from_utf16_lossy(&letters[..count]))
    }
}

/// Começa a ouvir os avisos de uma peça que trabalha por eventos.
fn listen(transform: &IMFTransform) -> Result<Receiver<Event>> {
    let what = "ouvir o compressor da placa";
    let generator: IMFMediaEventGenerator = transform.cast().doing(what)?;
    let (tell, events) = mpsc::channel();
    let listener: IMFAsyncCallback = Listener {
        generator: generator.clone(),
        tell,
    }
    .into();
    // SAFETY: a peça guarda o ouvinte enquanto tiver um pedido aberto.
    unsafe { generator.BeginGetEvent(&listener, None::<&IUnknown>) }.doing(what)?;
    Ok(events)
}

/// Recebe os avisos da peça, numa thread do Windows, e passa adiante.
#[implement(IMFAsyncCallback)]
struct Listener {
    generator: IMFMediaEventGenerator,
    tell: Sender<Event>,
}

impl IMFAsyncCallback_Impl for Listener_Impl {
    fn GetParameters(&self, _: *mut u32, _: *mut u32) -> windows::core::Result<()> {
        // O padrão serve.
        Err(windows::Win32::Foundation::E_NOTIMPL.into())
    }

    fn Invoke(&self, result: Ref<IMFAsyncResult>) -> windows::core::Result<()> {
        // SAFETY: `result` é o do pedido que este mesmo objeto fez.
        let event = unsafe {
            self.generator
                .EndGetEvent(result.as_ref())
                .and_then(|event| Ok((event.GetType()?, event.GetStatus()?)))
        };
        // Um erro aqui é a peça sendo desligada: para de ouvir.
        let Ok((kind, status)) = event else {
            return Ok(());
        };
        let event = if status.is_err() {
            Event::Failed(status)
        } else if kind == METransformNeedInput.0 as u32 {
            Event::NeedInput
        } else if kind == METransformHaveOutput.0 as u32 {
            Event::HaveOutput
        } else {
            return self.again();
        };
        if self.tell.send(event).is_err() {
            return Ok(());
        }
        self.again()
    }
}

impl Listener_Impl {
    fn again(&self) -> windows::core::Result<()> {
        let listener: IMFAsyncCallback = self.to_interface();
        // SAFETY: igual ao primeiro pedido, em `listen`.
        let _ = unsafe { self.generator.BeginGetEvent(&listener, None::<&IUnknown>) };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::bars;

    /// Um engasgo do PC não pode atrasar o vídeo em um quadro pra sempre.
    #[test]
    fn um_engasgo_nao_vira_atraso_eterno() {
        let gpu = Gpu::open().unwrap();
        let size = Size::new(640, 360);
        let settings = EncoderSettings {
            size,
            fps: 30,
            bitrate: 1_000_000,
        };
        let mut encoder = Encoder::open(Some(&gpu), settings, Engine::Auto).unwrap();
        // Só os que trabalham por eventos seguram quadros.
        if !matches!(encoder.kind, Kind::Events { .. }) {
            return;
        }
        let image = bars(size, 1).convert(size, Format::Nv12);
        let out = |encoder: &mut Encoder, i: u64| {
            let frame = Frame::in_memory(image.clone(), 1_000_000 + i * 33_333);
            let out = encoder.encode(&frame, false).unwrap();
            std::thread::sleep(Duration::from_millis(20));
            out.iter().any(|e| e.time_us == frame.time_us)
        };
        assert!((0..10).filter(|i| out(&mut encoder, *i)).count() >= 9);
        // Como se um quadro tivesse demorado demais.
        encoder.lag = 1;
        let fresh = (10..40).filter(|i| out(&mut encoder, *i)).count();
        assert_eq!(encoder.lag, 0);
        assert!(fresh >= 28, "{fresh} de 30 saíram na própria chamada");
    }
}
