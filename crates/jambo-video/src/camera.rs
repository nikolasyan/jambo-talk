//! A câmera, pelo Media Foundation.

use std::{
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    time::{Duration, Instant},
};

use windows::{
    core::{implement, Interface, Ref, GUID, HRESULT},
    Win32::{
        Foundation::{
            ERROR_BUSY, ERROR_DEVICE_IN_USE, ERROR_DEVICE_NOT_CONNECTED, ERROR_FILE_NOT_FOUND,
            ERROR_GEN_FAILURE, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION, E_ACCESSDENIED,
        },
        Media::MediaFoundation::*,
    },
};

use crate::{
    clock::now_us,
    encode::{take_list, text},
    error::{from_windows, Doing, Result, VideoError},
    frame::Frame,
    gpu::{start_windows_media, Gpu},
    mft,
    pace::Pace,
    sample::Unpacker,
    size::Size,
    source::{Next, Source},
};

/// Uma câmera ligada no PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    /// Não muda enquanto ela estiver na mesma porta USB. É o que guardar nos ajustes.
    pub id: String,
    pub name: String,
}

/// Uma câmera que não entrega nada por este tempo travou. Umas demoram pra acordar.
const SILENCE: Duration = Duration::from_secs(8);

/// Quanto esperar a câmera largar o quadro que estava fazendo, pra trocar de formato.
const FLUSH: Duration = Duration::from_secs(1);

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// As câmeras do PC. Não liga nenhuma.
pub fn cameras() -> Result<Vec<CameraInfo>> {
    let id = &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK;
    let name = &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME;
    let found = plugged()?.into_iter().filter_map(|camera| {
        Some(CameraInfo {
            id: text(&camera, id)?,
            name: text(&camera, name).unwrap_or_else(|| "Câmera".into()),
        })
    });
    Ok(found.collect())
}

fn plugged() -> Result<Vec<IMFActivate>> {
    let what = "procurar as câmeras";
    start_windows_media()?;
    let (mut list, mut count) = (std::ptr::null_mut(), 0);
    // SAFETY: o Windows cria a lista, com `count` itens, e `take_list` devolve ela.
    unsafe {
        let mut only = None;
        MFCreateAttributes(&mut only, 1).doing(what)?;
        let only = only.ok_or(VideoError::Stuck(what))?;
        only.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )
        .doing(what)?;
        MFEnumDeviceSources(&only, &mut list, &mut count).doing(what)?;
        Ok(take_list(list, count))
    }
}

/// Captura uma câmera.
pub struct CameraSource {
    id: Option<String>,
    want: Want,
    pace: Pace,
    live: Option<Reader>,
    /// A troca de formato falhou. Reabre na próxima volta, com o pedido novo ou, se ela não
    /// quiser, com este, que funcionava.
    reopen: Option<Want>,
}

/// O que se quer da câmera. Ela escolhe o mais perto disso que souber.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Want {
    size: Size,
    fps: u32,
}

impl CameraSource {
    /// Com `None`, a primeira que o Windows mostrar.
    pub fn new(id: Option<String>) -> Self {
        let want = Want {
            size: Size::new(1280, 720),
            fps: 30,
        };
        Self {
            id,
            want,
            pace: Pace::new(want.fps),
            live: None,
            reopen: None,
        }
    }

    fn start(&self, gpu: &Gpu, want: Want) -> Result<Reader> {
        let what = "abrir a câmera";
        let camera = plugged()?
            .into_iter()
            .find(|camera| {
                let id = text(
                    camera,
                    &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
                );
                self.id.is_none() || id == self.id
            })
            .ok_or(VideoError::CameraGone)?;
        // SAFETY: cria o objeto da câmera; quem desliga é o `Reader`.
        let source: IMFMediaSource =
            unsafe { camera.ActivateObject() }.map_err(|e| camera_error(what, &e))?;
        Reader::start(source, gpu, want).map_err(|e| gpu.explain(e))
    }
}

impl Source for CameraSource {
    fn open(&mut self, gpu: &Gpu) -> Result<()> {
        // A câmera só abre uma vez: solta a anterior antes.
        self.live = None;
        self.reopen = None;
        self.live = Some(self.start(gpu, self.want)?);
        Ok(())
    }

    fn tune(&mut self, max: Size, fps: u32) {
        let want = Want {
            size: max,
            fps: fps.max(1),
        };
        self.pace.set_fps(want.fps);
        if want == self.want {
            return;
        }
        let old = std::mem::replace(&mut self.want, want);
        if let Some(live) = &mut self.live {
            if let Err(e) = live.change(want) {
                tracing::warn!("a câmera não trocou de formato; reabrindo: {e}");
                self.reopen = Some(old);
            }
        }
    }

    fn next(&mut self, patience: Duration) -> Result<Next> {
        // Um `take` de cada vez: os dois no mesmo `if let` soltariam a câmera sempre, mesmo sem
        // nada pra reabrir.
        let reopen = self.reopen.take();
        if let Some((old, live)) = reopen.and_then(|old| Some((old, self.live.take()?))) {
            let gpu = live.gpu.clone();
            drop(live);
            // O que falhar nas duas acaba a transmissão, com o motivo.
            let new = self.start(&gpu, self.want).or_else(|e| {
                tracing::warn!("a câmera não abriu no formato novo; voltando ao de antes: {e}");
                self.start(&gpu, old)
            });
            self.live = Some(new?);
        }
        let live = self
            .live
            .as_mut()
            .ok_or(VideoError::Stuck("usar a câmera"))?;
        let until = Instant::now() + patience;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let Some(frame) = live.next(left)? else {
                return Ok(Next::Same);
            };
            // Mais quadros do que o pedido: a câmera não sabe ir mais devagar.
            if self.pace.wait(now_us()) == 0 {
                self.pace.sent(now_us());
                return Ok(Next::Frame(frame));
            }
        }
    }
}

/// Lê quadros de uma fonte do Media Foundation, em NV12.
struct Reader {
    source: IMFMediaSource,
    reader: IMFSourceReader,
    arrivals: Receiver<Arrival>,
    gpu: Gpu,
    unpacker: Option<Unpacker>,
    /// O formato em uso, na ordem em que a câmera oferece.
    native: Option<u32>,
    last: Instant,
}

/// O que o Windows entregou, na thread dele.
enum Arrival {
    Sample {
        status: HRESULT,
        flags: u32,
        sample: Option<IMFSample>,
    },
    /// Largou tudo que estava fazendo, e já aceita trocar de formato.
    Flushed,
}

// SAFETY: as peças do Media Foundation funcionam em qualquer thread do COM livre (ver
// `start_windows_media`), e cada uma aqui tem um dono só de cada vez.
unsafe impl Send for Reader {}
unsafe impl Send for Arrival {}

impl Reader {
    fn start(source: IMFMediaSource, gpu: &Gpu, want: Want) -> Result<Self> {
        let what = "abrir a câmera";
        let (tell, arrivals) = mpsc::channel();
        let listener: IMFSourceReaderCallback = Listener(tell).into();
        // SAFETY: os objetos são criados aqui, e o Windows guarda a própria referência.
        let made = unsafe {
            let mut options = None;
            MFCreateAttributes(&mut options, 5)
                .and_then(|()| options.ok_or_else(windows::core::Error::empty))
                .and_then(|options| {
                    options.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &listener)?;
                    options.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1)?;
                    options.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
                    options.SetUINT32(&MF_LOW_LATENCY, 1)?;
                    if gpu.is_hardware() && gpu.video().is_some() {
                        options.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, gpu.manager())?;
                    }
                    MFCreateSourceReaderFromMediaSource(&source, &options)
                })
        };
        let reader = match made {
            Ok(reader) => reader,
            Err(e) => {
                // SAFETY: sem leitor, ninguém mais desligaria a câmera.
                let _ = unsafe { source.Shutdown() };
                return Err(camera_error(what, &e));
            }
        };
        let mut live = Self {
            source,
            reader,
            arrivals,
            gpu: gpu.clone(),
            unpacker: None,
            native: None,
            last: Instant::now(),
        };
        let best = live.best(want)?;
        live.switch(best)?;
        live.ask()?;
        Ok(live)
    }

    /// Troca de formato com a câmera ligada, se houver um melhor pro pedido novo.
    fn change(&mut self, want: Want) -> Result<()> {
        let best = self.best(want)?;
        if self.native == Some(best) {
            return Ok(());
        }
        self.flush()?;
        self.switch(best)?;
        self.ask()
    }

    /// Sempre há um pedido de quadro no ar, e com ele a câmera recusa trocar de formato: larga
    /// ele, e joga fora o que já tinha vindo no formato velho.
    fn flush(&mut self) -> Result<()> {
        let what = "trocar o formato da câmera";
        // SAFETY: só pede. A resposta chega pelo `Listener`.
        unsafe { self.reader.Flush(VIDEO) }.map_err(|e| camera_error(what, &e))?;
        let until = Instant::now() + FLUSH;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.arrivals.recv_timeout(left) {
                Ok(Arrival::Flushed) => return Ok(()),
                Ok(Arrival::Sample { .. }) => {}
                Err(_) => return Err(VideoError::Stuck(what)),
            }
        }
    }

    /// O formato da câmera mais perto do pedido.
    fn best(&self, want: Want) -> Result<u32> {
        // SAFETY: só lê os tipos que a câmera oferece. Mil é só pra ter fim.
        let kinds = (0..1_000).map_while(|i| unsafe {
            let kind = self.reader.GetNativeMediaType(VIDEO, i);
            kind.ok()
        });
        let offers: Vec<Option<Offer>> = kinds.map(|kind| Offer::read(&kind)).collect();
        let best = pick(&offers, want).ok_or(VideoError::CameraFormat)?;
        u32::try_from(best).map_err(|_| VideoError::CameraFormat)
    }

    /// Passa pra este formato da câmera, e pede ele convertido pra NV12.
    fn switch(&mut self, index: u32) -> Result<()> {
        let what = "escolher o formato da câmera";
        self.native = None;
        // SAFETY: devolve pra câmera um tipo que ela mesma ofereceu.
        unsafe {
            self.reader
                .GetNativeMediaType(VIDEO, index)
                .and_then(|native| {
                    let reader = self.reader.cast::<IMFSourceReaderEx>()?;
                    reader.SetNativeMediaType(VIDEO, &native)
                })
                .map_err(|e| camera_error(what, &e))?;
            let output = MFCreateMediaType().doing(what)?;
            output
                .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)
                .doing(what)?;
            output
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)
                .doing(what)?;
            self.reader
                .SetCurrentMediaType(VIDEO, None, &output)
                .map_err(|e| camera_error(what, &e))?;
        }
        self.learn()?;
        self.native = Some(index);
        Ok(())
    }

    /// Lê o tamanho que ficou combinado.
    fn learn(&mut self) -> Result<()> {
        // SAFETY: só lê o tipo.
        let kind = unsafe { self.reader.GetCurrentMediaType(VIDEO) }
            .doing("escolher o formato da câmera")?;
        let size = mft::visible_size(&kind).ok_or(VideoError::CameraFormat)?;
        if size.width < 2 || size.height < 2 {
            return Err(VideoError::CameraFormat);
        }
        let mut unpacker = Unpacker::new(Some(&self.gpu), size);
        unpacker.learn(&kind);
        self.unpacker = Some(unpacker);
        Ok(())
    }

    /// Pede o próximo quadro. Ele chega pelo `Listener`.
    fn ask(&self) -> Result<()> {
        // SAFETY: no modo com aviso, os ponteiros de resposta têm que ser vazios.
        unsafe { self.reader.ReadSample(VIDEO, 0, None, None, None, None) }
            .map_err(|e| camera_error("pedir um quadro da câmera", &e))
    }

    fn next(&mut self, patience: Duration) -> Result<Option<Frame>> {
        let what = "receber a imagem da câmera";
        let until = Instant::now() + patience;
        loop {
            self.gpu.check()?;
            let left = until.saturating_duration_since(Instant::now());
            let (status, flags, sample) = match self.arrivals.recv_timeout(left) {
                Ok(Arrival::Sample {
                    status,
                    flags,
                    sample,
                }) => (status, flags, sample),
                Ok(Arrival::Flushed) => continue,
                Err(RecvTimeoutError::Timeout) if self.last.elapsed() < SILENCE => return Ok(None),
                Err(_) => return Err(VideoError::Stuck(what)),
            };
            if status.is_err() {
                return Err(self.gpu.explain(camera_error(what, &status.into())));
            }
            let has = |flag: MF_SOURCE_READER_FLAG| flags & flag.0 as u32 != 0;
            if has(MF_SOURCE_READERF_ERROR) || has(MF_SOURCE_READERF_ENDOFSTREAM) {
                return Err(VideoError::CameraGone);
            }
            if has(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED) {
                self.learn()?;
            }
            self.ask()?;
            let (Some(sample), Some(unpacker)) = (sample, &mut self.unpacker) else {
                continue;
            };
            self.last = Instant::now();
            let image = unpacker.image(&sample).map_err(|e| self.gpu.explain(e))?;
            return Ok(Some(Frame {
                image,
                time_us: taken_at(&sample),
            }));
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: apaga a luz da câmera já, sem depender de quem ainda segura algum pedaço.
        let _ = unsafe { self.source.Shutdown() };
    }
}

/// Quando a câmera capturou, se ela disser. Se não, agora.
fn taken_at(sample: &IMFSample) -> u64 {
    let now = now_us();
    // SAFETY: só lê um número.
    unsafe { sample.GetUINT64(&MFSampleExtension_DeviceTimestamp) }
        .ok()
        .map(|ticks| ticks / 10)
        // Há driver que escreve outro relógio aí.
        .filter(|time| *time <= now && now - time < 1_000_000)
        .unwrap_or(now)
}

#[implement(IMFSourceReaderCallback)]
struct Listener(Sender<Arrival>);

impl IMFSourceReaderCallback_Impl for Listener_Impl {
    fn OnReadSample(
        &self,
        status: HRESULT,
        _stream: u32,
        flags: u32,
        _time: i64,
        sample: Ref<IMFSample>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(Arrival::Sample {
            status,
            flags,
            sample: sample.cloned(),
        });
        Ok(())
    }

    fn OnFlush(&self, _: u32) -> windows::core::Result<()> {
        let _ = self.0.send(Arrival::Flushed);
        Ok(())
    }

    fn OnEvent(&self, _: u32, _: Ref<IMFMediaEvent>) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Um formato que a câmera oferece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Offer {
    size: Size,
    fps: u32,
    /// Vem sem compressão: mais nítido e mais leve de abrir.
    raw: bool,
}

impl Offer {
    fn read(kind: &IMFMediaType) -> Option<Self> {
        let (width, height) = mft::get_pair(kind, &MF_MT_FRAME_SIZE)?;
        let (count, per) = mft::get_pair(kind, &MF_MT_FRAME_RATE)?;
        // SAFETY: só lê um valor.
        let format: GUID = unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }.ok()?;
        Some(Self {
            size: Size::new(width, height),
            fps: (count + per / 2).checked_div(per)?,
            raw: [
                MFVideoFormat_NV12,
                MFVideoFormat_YUY2,
                MFVideoFormat_UYVY,
                MFVideoFormat_I420,
                MFVideoFormat_RGB24,
                MFVideoFormat_RGB32,
            ]
            .contains(&format),
        })
    }
}

/// O formato que entrega mais do que foi pedido sem trabalho à toa.
fn pick(offers: &[Option<Offer>], want: Want) -> Option<usize> {
    let wanted = u64::from(want.size.width) * u64::from(want.size.height);
    let score = |offer: &Offer| {
        let area = u64::from(offer.size.width) * u64::from(offer.size.height);
        // Quanto do pedido ele cobre, de 0 a 1.000, em pontos e em quadros por segundo.
        let points = (area * 1_000 / wanted.max(1)).min(1_000);
        let mut frames = (u64::from(offer.fps) * 1_000 / u64::from(want.fps.max(1))).min(1_000);
        // Abaixo de 15 por segundo a pessoa parece travada: só em último caso.
        if offer.fps < want.fps.min(15) {
            frames /= 4;
        }
        // Empatou: o que sobra menos, na proporção mais perto, e sem compressão.
        let extra = area.saturating_sub(wanted) / 1_000;
        let shape = (u64::from(offer.size.width) * u64::from(want.size.height))
            .abs_diff(u64::from(offer.size.height) * u64::from(want.size.width));
        let spare = offer.fps.saturating_sub(want.fps);
        (
            points * frames,
            u64::MAX - extra,
            u64::MAX - shape,
            u32::MAX - spare,
            offer.raw,
        )
    };
    offers
        .iter()
        .enumerate()
        .filter_map(|(i, offer)| Some((i, offer.as_ref().filter(|o| !o.size.is_empty())?)))
        .max_by_key(|(_, offer)| score(offer))
        .map(|(i, _)| i)
}

/// O que cada erro do Windows quer dizer pra quem está com a câmera na mão.
fn camera_error(doing: &'static str, e: &windows::core::Error) -> VideoError {
    let code = e.code();
    let any = |codes: &[HRESULT]| codes.contains(&code);
    if any(&[E_ACCESSDENIED]) {
        return VideoError::CameraBlocked;
    }
    if any(&[
        MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
        MF_E_HW_MFT_FAILED_START_STREAMING,
        ERROR_SHARING_VIOLATION.to_hresult(),
        ERROR_BUSY.to_hresult(),
        ERROR_DEVICE_IN_USE.to_hresult(),
    ]) {
        return VideoError::CameraBusy;
    }
    if any(&[
        MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
        ERROR_FILE_NOT_FOUND.to_hresult(),
        ERROR_PATH_NOT_FOUND.to_hresult(),
        ERROR_DEVICE_NOT_CONNECTED.to_hresult(),
        ERROR_GEN_FAILURE.to_hresult(),
    ]) {
        return VideoError::CameraGone;
    }
    if any(&[MF_E_INVALIDMEDIATYPE, MF_E_TOPO_CODEC_NOT_FOUND]) {
        return VideoError::CameraFormat;
    }
    from_windows(doing, e)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        likeness,
        pattern::bars,
        pixels::{Format, Pixels},
    };
    use windows::core::HSTRING;

    fn offer(width: u32, height: u32, fps: u32, raw: bool) -> Option<Offer> {
        let size = Size::new(width, height);
        Some(Offer { size, fps, raw })
    }

    #[test]
    fn escolhe_o_formato_que_a_pessoa_esperaria() {
        // Uma webcam comum: em 720p sem compressão, só vai a 10 quadros por segundo.
        let offers = [
            offer(640, 480, 30, true),
            offer(1280, 720, 10, true),
            offer(1280, 720, 30, false),
            offer(1920, 1080, 30, false),
            None,
            offer(320, 180, 60, false),
            offer(640, 360, 30, true),
            offer(640, 360, 30, false),
        ];
        for ((width, height, fps), best) in [
            ((1280, 720, 30), 2),
            ((1280, 720, 60), 2),
            ((640, 360, 30), 6),
            ((320, 180, 15), 5),
            ((1920, 1080, 30), 3),
        ] {
            let size = Size::new(width, height);
            assert_eq!(
                pick(&offers, Want { size, fps }),
                Some(best),
                "{width}x{height}@{fps}"
            );
        }
        let size = Size::new(1280, 720);
        assert_eq!(pick(&[None], Want { size, fps: 30 }), None);
        assert_eq!(pick(&[offer(0, 0, 30, true)], Want { size, fps: 30 }), None);
    }

    #[test]
    fn cada_erro_do_windows_vira_o_motivo_certo() {
        for (code, want) in [
            (E_ACCESSDENIED, VideoError::CameraBlocked),
            (
                MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
                VideoError::CameraGone,
            ),
            (
                MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED,
                VideoError::CameraBusy,
            ),
            (MF_E_HW_MFT_FAILED_START_STREAMING, VideoError::CameraBusy),
            (MF_E_INVALIDMEDIATYPE, VideoError::CameraFormat),
        ] {
            assert_eq!(camera_error("testar", &code.into()), want);
        }
    }

    #[test]
    fn camera_que_nao_existe_sumiu() {
        let gpu = Gpu::open().unwrap();
        let mut source = CameraSource::new(Some("uma câmera que não existe".into()));
        assert_eq!(source.open(&gpu), Err(VideoError::CameraGone));
        assert!(source.next(Duration::ZERO).is_err());
    }

    /// Escreve um filme de mentira na pasta do próprio teste.
    fn film(path: &std::path::Path, size: Size, count: u32) {
        start_windows_media().unwrap();
        let kind = |format: &GUID| unsafe {
            let kind = MFCreateMediaType().unwrap();
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            kind.SetGUID(&MF_MT_SUBTYPE, format).unwrap();
            kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)
                .unwrap();
            mft::set_size(&kind, size).unwrap();
            mft::set_fps(&kind, 30).unwrap();
            kind
        };
        unsafe {
            let path = HSTRING::from(path.as_os_str());
            let writer = MFCreateSinkWriterFromURL(&path, None, None).unwrap();
            let output = kind(&MFVideoFormat_H264);
            output.SetUINT32(&MF_MT_AVG_BITRATE, 4_000_000).unwrap();
            let stream = writer.AddStream(&output).unwrap();
            let input = kind(&MFVideoFormat_NV12);
            writer.SetInputMediaType(stream, &input, None).unwrap();
            writer.BeginWriting().unwrap();
            let images: Vec<Pixels> = (0..count.min(12))
                .map(|i| bars(size, i).convert(size, Format::Nv12))
                .collect();
            for i in 0..count {
                let image = &images[i as usize % images.len()];
                let sample = mft::sample_from_bytes(image.data(), u64::from(i) * 33_333).unwrap();
                sample.SetSampleDuration(333_330).unwrap();
                writer.WriteSample(stream, &sample).unwrap();
            }
            writer.Finalize().unwrap();
        }
    }

    /// Um arquivo de vídeo no papel da câmera.
    fn play(path: &std::path::Path, gpu: &Gpu, want: Want) -> Reader {
        let source: IMFMediaSource = unsafe {
            let maker = MFCreateSourceResolver().unwrap();
            let (mut kind, mut found) = (MF_OBJECT_TYPE::default(), None);
            let path = HSTRING::from(path.as_os_str());
            let flags = MF_RESOLUTION_MEDIASOURCE.0 as u32;
            maker
                .CreateObjectFromURL(&path, flags, None, &mut kind, &mut found)
                .unwrap();
            found.unwrap().cast().unwrap()
        };
        Reader::start(source, gpu, want).unwrap()
    }

    /// Com a câmera andando sempre há um pedido de quadro no ar, e trocar sem largar ele falha.
    #[test]
    fn troca_de_formato_com_a_camera_andando() {
        let size = Size::new(640, 360);
        let path = std::env::current_exe().unwrap().with_extension("troca.mp4");
        film(&path, size, 1_500);
        let gpu = Gpu::open().unwrap();
        let mut reader = play(&path, &gpu, Want { size, fps: 30 });
        let patience = Duration::from_secs(2);
        assert!(reader.next(patience).unwrap().is_some());
        for time in 0..6 {
            // O arquivo só oferece um formato: esquecer o atual obriga a trocar de verdade.
            reader.native = None;
            reader.change(Want { size, fps: 15 }).unwrap();
            assert_eq!(reader.native, Some(0));
            let frame = reader.next(patience);
            assert!(
                matches!(&frame, Ok(Some(f)) if f.size() == size),
                "troca {time}: {frame:?}"
            );
        }
        drop(reader);
        let _ = std::fs::remove_file(path);
    }

    /// Na primeira chamada de verdade a câmera caía logo depois de abrir: pedir um quadro soltava ela.
    #[test]
    fn a_camera_continua_aberta_entre_um_quadro_e_outro() {
        let size = Size::new(640, 360);
        let path = std::env::current_exe().unwrap().with_extension("segue.mp4");
        film(&path, size, 300);
        let gpu = Gpu::open().unwrap();
        let mut source = CameraSource::new(None);
        source.live = Some(play(&path, &gpu, source.want));
        for time in 0..5 {
            let until = Instant::now() + Duration::from_secs(5);
            loop {
                assert!(Instant::now() < until, "quadro {time} não veio");
                match source.next(Duration::from_millis(500)) {
                    Ok(Next::Frame(frame)) => {
                        assert_eq!(frame.size(), size);
                        break;
                    }
                    Ok(_) => {}
                    Err(e) => panic!("quadro {time}: {e}"),
                }
            }
        }
        drop(source);
        let _ = std::fs::remove_file(path);
    }

    /// Tudo que a câmera usa, menos ela: um arquivo de vídeo faz o papel da câmera.
    #[test]
    fn le_os_quadros_ate_a_fonte_sumir() {
        let size = Size::new(640, 360);
        let path = std::env::current_exe().unwrap().with_extension("filme.mp4");
        film(&path, size, 12);
        for gpu in [Gpu::open().unwrap(), Gpu::open_software().unwrap()] {
            let mut reader = play(&path, &gpu, Want { size, fps: 30 });
            let mut images: Vec<Frame> = Vec::new();
            let end = loop {
                match reader.next(Duration::from_secs(2)) {
                    Ok(Some(frame)) => images.push(frame),
                    Ok(None) => panic!("parou no quadro {}", images.len()),
                    Err(e) => break e,
                }
            };
            assert_eq!(end, VideoError::CameraGone);
            println!(
                "{}: {} quadros, na placa: {}",
                gpu.name(),
                images.len(),
                images[0].gpu().is_some()
            );
            assert_eq!(images.len(), 12);
            let first: &Pixels = &images[0].to_memory().unwrap();
            let same = likeness(first, &bars(size, 0).convert(size, Format::Nv12)).unwrap();
            assert!(same > 28.0, "{same:.1} dB");
        }
        let _ = std::fs::remove_file(path);
    }

    #[test]
    #[ignore = "abre a câmera de verdade: só com a pessoa sabendo"]
    fn camera_de_verdade() {
        let gpu = Gpu::open().unwrap();
        let mut source = CameraSource::new(None);
        source.open(&gpu).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            if let Next::Frame(frame) = source.next(Duration::from_millis(100)).unwrap() {
                println!("{frame:?}");
                return;
            }
        }
        panic!("nenhum quadro");
    }
}
