//! A tela inteira copiada direto da área de trabalho (Desktop Duplication), sem borda amarela.
//!
//! O caminho normal, em [`crate::screen`], põe uma borda amarela em volta do que é capturado, e
//! o Windows 10 não deixa tirar. Lá, a tela inteira vem por aqui, como vinha na v0.1.3. Janela
//! não dá: este caminho só conhece monitores.
//!
//! O cursor não vem na imagem: é desenhado por cima, numa cópia.

use std::sync::Arc;

use windows::{
    core::Interface,
    Win32::{
        Foundation::E_ACCESSDENIED,
        Graphics::{
            Direct3D11::{
                ID3D11Texture2D, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_RESOURCE_MISC_GDI_COMPATIBLE, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT,
            },
            Dxgi::{
                Common::{
                    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_MODE_ROTATION_IDENTITY,
                    DXGI_MODE_ROTATION_UNSPECIFIED, DXGI_SAMPLE_DESC,
                },
                IDXGIDevice, IDXGIOutput1, IDXGIOutputDuplication, IDXGISurface1,
                DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_INVALID_CALL, DXGI_ERROR_WAIT_TIMEOUT,
                DXGI_OUTDUPL_FRAME_INFO,
            },
            Gdi::DeleteObject,
        },
        UI::WindowsAndMessaging::{
            DrawIconEx, GetCursorInfo, GetIconInfo, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, HCURSOR,
            ICONINFO,
        },
    },
};

use crate::{
    clock::now_us,
    error::{from_windows, Doing, VideoError},
    frame::{Frame, Image, Texture},
    gpu::Gpu,
    pixels::Format,
    size::Size,
};

/// Cópias que podem estar em uso ao mesmo tempo por quem comprime e mostra.
const COPIES: usize = 6;

/// Por que não deu.
#[derive(Debug)]
pub(crate) enum Trouble {
    /// A resolução mudou, um jogo tomou a tela ou o Windows mostrou o pedido de administrador:
    /// é só abrir de novo.
    Lost,
    /// O Windows está mostrando uma tela dele, que ninguém pode ver. Passa sozinho.
    Hidden,
    Other(VideoError),
}

impl From<VideoError> for Trouble {
    fn from(e: VideoError) -> Self {
        Self::Other(e)
    }
}

pub(crate) struct Desktop {
    gpu: Gpu,
    copier: IDXGIOutputDuplication,
    /// O canto deste monitor na área de trabalho.
    corner: (i32, i32),
    size: Size,
    /// A última imagem, sem o cursor.
    clean: ID3D11Texture2D,
    ready: bool,
    /// Mudou algo que ainda não foi entregue.
    dirty: bool,
    cursor: bool,
    /// As cópias já feitas. Uma está livre quando só esta lista tem o `Arc` dela.
    copies: Vec<(ID3D11Texture2D, Arc<()>)>,
}

// SAFETY: o dispositivo aceita qualquer thread (`Gpu::wrap`), e o copiador só é usado por uma
// de cada vez, a de quem tem o `Desktop`.
unsafe impl Send for Desktop {}

impl Desktop {
    /// `monitor` é o número do Windows (`HMONITOR`).
    pub fn open(gpu: &Gpu, monitor: isize, cursor: bool) -> Result<Self, Trouble> {
        let what = "copiar a área de trabalho";
        // SAFETY: chamadas simples num dispositivo aberto.
        unsafe {
            let device: IDXGIDevice = gpu.device().cast().doing(what)?;
            let adapter = device.GetAdapter().doing(what)?;
            // O monitor pode estar ligado em outra placa, que esta não consegue copiar.
            let (output, area) = (0..)
                .map_while(|number| adapter.EnumOutputs(number).ok())
                .find_map(|output| {
                    let about = output.GetDesc().ok()?;
                    (about.Monitor.0 as isize == monitor)
                        .then_some((output, about.DesktopCoordinates))
                })
                .ok_or(VideoError::Unsupported("este monitor na placa principal"))?;
            let output: IDXGIOutput1 = output.cast().doing(what)?;
            let copier = output.DuplicateOutput(gpu.device()).map_err(|e| {
                if e.code() == E_ACCESSDENIED {
                    Trouble::Hidden
                } else {
                    from_windows(what, &e).into()
                }
            })?;
            let about = copier.GetDesc();
            // Num monitor em pé, a imagem viria deitada.
            let upright = [DXGI_MODE_ROTATION_IDENTITY, DXGI_MODE_ROTATION_UNSPECIFIED];
            if !upright.contains(&about.Rotation) {
                return Err(VideoError::Unsupported("a cópia de um monitor virado").into());
            }
            let size = Size::new(about.ModeDesc.Width, about.ModeDesc.Height);
            Ok(Self {
                clean: blank(gpu, size)?,
                gpu: gpu.clone(),
                copier,
                corner: (area.left, area.top),
                size,
                ready: false,
                dirty: false,
                cursor,
                copies: Vec::new(),
            })
        }
    }

    pub fn gpu(&self) -> &Gpu {
        &self.gpu
    }

    /// O que mudou desde a última vez. Não espera: esperar aqui prenderia a placa.
    pub fn newest(&mut self) -> Result<Option<Frame>, Trouble> {
        let what = "receber a imagem da área de trabalho";
        let (mut about, mut image) = (DXGI_OUTDUPL_FRAME_INFO::default(), None);
        // SAFETY: os ponteiros são de variáveis daqui. A imagem só é lida antes do
        // `ReleaseFrame`, e a cópia tem o mesmo tamanho e formato dela.
        unsafe {
            match self.copier.AcquireNextFrame(0, &mut about, &mut image) {
                Ok(()) => {
                    let copied = self.keep(&about, image);
                    let _ = self.copier.ReleaseFrame();
                    copied?;
                }
                Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => {}
                Err(e) if [DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_INVALID_CALL].contains(&e.code()) => {
                    return Err(Trouble::Lost);
                }
                Err(e) => return Err(from_windows(what, &e).into()),
            }
        }
        if !self.dirty || !self.ready {
            return Ok(None);
        }
        let Some((copy, token)) = self.free_copy()? else {
            return Ok(None);
        };
        // SAFETY: as duas são desta placa, com o mesmo tamanho e formato.
        unsafe { self.gpu.context().CopyResource(&copy, &self.clean) };
        if self.cursor {
            self.draw_cursor(&copy);
        }
        self.dirty = false;
        Ok(Some(Frame {
            image: Image::Texture(Texture::wrap(
                &self.gpu,
                copy,
                self.size,
                Format::Bgra,
                Some(Box::new(token)),
            )),
            time_us: now_us(),
        }))
    }

    /// Guarda a imagem que chegou, antes de devolver ela pro Windows.
    fn keep(
        &mut self,
        about: &DXGI_OUTDUPL_FRAME_INFO,
        image: Option<windows::Win32::Graphics::Dxgi::IDXGIResource>,
    ) -> Result<(), Trouble> {
        // Zero: só o cursor mudou. O primeiro de todos também vem assim, e todo preto: o de
        // verdade chega logo depois.
        if about.LastPresentTime != 0 {
            if let Some(image) = image {
                let image: ID3D11Texture2D = image.cast().doing("ler a área de trabalho")?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                // SAFETY: a textura vale até o `ReleaseFrame`, que vem depois.
                unsafe {
                    image.GetDesc(&mut desc);
                    let same = (desc.Width, desc.Height) == (self.size.width, self.size.height)
                        && desc.Format == DXGI_FORMAT_B8G8R8A8_UNORM;
                    if !same {
                        return Err(VideoError::Unsupported("este formato de tela").into());
                    }
                    self.gpu.context().CopyResource(&self.clean, &image);
                }
                (self.ready, self.dirty) = (true, true);
            }
        }
        self.dirty |= self.cursor && about.LastMouseUpdateTime != 0;
        Ok(())
    }

    /// `None` se todas estão em uso: quem recebe está atrasado, e este quadro espera.
    fn free_copy(&mut self) -> Result<Option<(ID3D11Texture2D, Arc<()>)>, Trouble> {
        let free = |(_, token): &&(ID3D11Texture2D, Arc<()>)| Arc::strong_count(token) == 1;
        if let Some(found) = self.copies.iter().find(free) {
            return Ok(Some(found.clone()));
        }
        if self.copies.len() == COPIES {
            return Ok(None);
        }
        let made = (blank(&self.gpu, self.size)?, Arc::new(()));
        self.copies.push(made.clone());
        Ok(Some(made))
    }

    /// Sem o cursor a imagem ainda serve: um erro aqui não para nada.
    fn draw_cursor(&self, onto: &ID3D11Texture2D) {
        let mut about = CURSORINFO {
            cbSize: size_of::<CURSORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: `about` diz o próprio tamanho.
        let known = unsafe { GetCursorInfo(&mut about) }.is_ok();
        if !known || about.flags != CURSOR_SHOWING {
            return;
        }
        let (dx, dy) = tip(about.hCursor);
        let x = about.ptScreenPos.x - self.corner.0 - dx;
        let y = about.ptScreenPos.y - self.corner.1 - dy;
        // Em outro monitor. O maior cursor do Windows tem 256.
        let inside = |at: i32, side: u32| at > -256 && at < side as i32;
        if !inside(x, self.size.width) || !inside(y, self.size.height) {
            return;
        }
        // SAFETY: a textura foi feita pra aceitar o desenho do Windows, e ele é fechado aqui.
        unsafe {
            let Ok(surface) = onto.cast::<IDXGISurface1>() else {
                return;
            };
            if let Ok(paper) = surface.GetDC(false) {
                let _ = DrawIconEx(paper, x, y, about.hCursor.into(), 0, 0, 0, None, DI_NORMAL);
                let _ = surface.ReleaseDC(None);
            }
        }
    }
}

/// Onde fica a ponta do cursor, dentro do desenho dele.
fn tip(cursor: HCURSOR) -> (i32, i32) {
    let mut about = ICONINFO::default();
    // SAFETY: as duas imagens que o Windows cria aqui são nossas, e são soltas em seguida.
    unsafe {
        if GetIconInfo(cursor.into(), &mut about).is_err() {
            return (0, 0);
        }
        for image in [about.hbmMask, about.hbmColor] {
            if !image.is_invalid() {
                let _ = DeleteObject(image.into());
            }
        }
    }
    (about.xHotspot as i32, about.yHotspot as i32)
}

/// Uma textura vazia em que o Windows consegue desenhar o cursor.
fn blank(gpu: &Gpu, size: Size) -> Result<ID3D11Texture2D, VideoError> {
    let what = "guardar a imagem da área de trabalho";
    let desc = D3D11_TEXTURE2D_DESC {
        Width: size.width,
        Height: size.height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_RENDER_TARGET | D3D11_BIND_SHADER_RESOURCE).0 as u32,
        CPUAccessFlags: 0,
        MiscFlags: D3D11_RESOURCE_MISC_GDI_COMPATIBLE.0 as u32,
    };
    let mut made = None;
    // SAFETY: a descrição e a resposta são variáveis daqui.
    unsafe { gpu.device().CreateTexture2D(&desc, None, Some(&mut made)) }.doing(what)?;
    made.ok_or(VideoError::Unsupported("uma cópia da área de trabalho"))
}
