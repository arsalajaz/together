//! Sharing a window or display with Windows Graphics Capture.
//!
//! The system's own chooser does not say which process a window belongs to, and without that its
//! sound cannot be told apart. So the app shows a list itself.

use super::sound::{Loopback, Processes};
use super::{Portable, explain};
use crate::pixels::{Bgra, bgra_to_i420};
use crate::screen::fit;
use crate::{
    CaptureEnd, CaptureError, Reshaping, Screen, ScreenHandlers, ScreenOptions, SourceKind,
    VideoFrame,
};
use parking_lot::Mutex;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{
    Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_SDK_VERSION,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice, ID3D11Device,
    ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GWL_EXSTYLE, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, Interface, factory, w};

#[derive(Debug, Clone, Copy)]
enum Target {
    /// Handles, as numbers so that they can move between threads.
    Window(isize),
    Display(isize),
}

/// Something that can be shared. Nothing is captured yet.
#[derive(Debug, Clone)]
pub struct ScreenPick {
    target: Target,
    process: u32,
    title: String,
}

impl ScreenPick {
    pub fn kind(&self) -> SourceKind {
        match self.target {
            Target::Window(_) => SourceKind::Window,
            Target::Display(_) => SourceKind::Display,
        }
    }

    /// The window's title, or "Display 1". For this person only: never logged or sent.
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn app_name(&self) -> Option<String> {
        None
    }

    fn item(&self) -> windows::core::Result<GraphicsCaptureItem> {
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        // SAFETY: the system checks the handles, which may be out of date by now.
        unsafe {
            match self.target {
                Target::Window(handle) => interop.CreateForWindow(HWND(handle as *mut _)),
                Target::Display(handle) => interop.CreateForMonitor(HMONITOR(handle as *mut _)),
            }
        }
    }
}

/// Everything that can be shared now, except Vibe's own windows. Windows come first to last as
/// they lie on the screen.
pub fn sources(kind: SourceKind) -> Vec<ScreenPick> {
    let mut found: Vec<ScreenPick> = Vec::new();
    let out = LPARAM(&raw mut found as isize);
    // SAFETY: both functions call back only while they run, with `found` as it was given.
    unsafe {
        match kind {
            SourceKind::Window => {
                let _ = EnumWindows(Some(add_window), out);
            }
            SourceKind::Display => {
                let _ = EnumDisplayMonitors(None, None, Some(add_display), out);
            }
        }
    }
    found
}

unsafe extern "system" fn add_window(window: HWND, out: LPARAM) -> BOOL {
    // SAFETY: `sources` passes its list. The other calls only read.
    unsafe {
        let found = &mut *(out.0 as *mut Vec<ScreenPick>);
        // Apps from the Store lie in a frame that belongs to the system. The sound is theirs.
        let app = FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), None);
        let mut process = 0;
        GetWindowThreadProcessId(app.unwrap_or(window), Some(&mut process));
        let mut cloaked = 0u32; // Set for windows on other desktops, and suspended apps.
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        let tool = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        let mut text = [0; 256];
        let length = GetWindowTextW(window, &mut text);
        let shown = IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool();
        if shown && !tool && cloaked == 0 && length > 0 && process != GetCurrentProcessId() {
            found.push(ScreenPick {
                target: Target::Window(window.0 as isize),
                process,
                title: String::from_utf16_lossy(&text[..length as usize]),
            });
        }
    }
    true.into()
}

unsafe extern "system" fn add_display(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    out: LPARAM,
) -> BOOL {
    // SAFETY: `sources` passes its list.
    let found = unsafe { &mut *(out.0 as *mut Vec<ScreenPick>) };
    let title = format!("Display {}", found.len() + 1);
    found.push(ScreenPick {
        target: Target::Display(monitor.0 as isize),
        process: 0,
        title,
    });
    true.into()
}

/// Copies frames from the graphics card. Used by one frame at a time.
struct Reader {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    /// A texture that the processor can read, and its size.
    staging: Option<(ID3D11Texture2D, (u32, u32))>,
    options: Arc<Mutex<ScreenOptions>>,
    pool_size: SizeInt32,
    due: Instant,
}

/// A running capture. Dropping it stops it: no frame or sound arrives after that.
pub struct ScreenCapture {
    /// Tells when the window or display is gone.
    _item: GraphicsCaptureItem,
    session: GraphicsCaptureSession,
    pool: Direct3D11CaptureFramePool,
    handlers: Arc<Mutex<Option<ScreenHandlers>>>,
    /// The next frame follows these.
    options: Arc<Mutex<ScreenOptions>>,
    _sound: Option<Loopback>,
}

impl ScreenCapture {
    pub async fn start(
        pick: ScreenPick,
        options: ScreenOptions,
        handlers: ScreenHandlers,
    ) -> Result<Self, CaptureError> {
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return Err(CaptureError::Unsupported);
        }
        let handlers = Arc::new(Mutex::new(Some(handlers)));
        let sound = options
            .sound
            .then(|| {
                let processes = match pick.kind() {
                    SourceKind::Window => Processes::Only(pick.process),
                    // SAFETY: only reads a number.
                    SourceKind::Display => Processes::AllBut(unsafe { GetCurrentProcessId() }),
                };
                let handlers = handlers.clone();
                Loopback::start(processes, move |samples| {
                    if let Some(handlers) = &*handlers.lock() {
                        (handlers.sound)(samples);
                    }
                })
            })
            .transpose()?;
        let item = pick.item().map_err(explain)?;
        let options = Arc::new(Mutex::new(options));
        let (session, pool) = open(&item, &options, &handlers).map_err(explain)?;
        Ok(Self {
            _item: item,
            session,
            pool,
            handlers,
            options,
            _sound: sound,
        })
    }
}

impl Screen for ScreenCapture {
    fn reshape(&mut self, max_size: (u32, u32), fps: u32) -> Reshaping {
        let mut options = self.options.lock();
        options.max_size = max_size;
        options.fps = fps;
        Box::pin(std::future::ready(Ok(())))
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        // Waits for a frame that is being handled; none is handled after this.
        *self.handlers.lock() = None;
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

fn open(
    item: &GraphicsCaptureItem,
    options: &Arc<Mutex<ScreenOptions>>,
    handlers: &Arc<Mutex<Option<ScreenHandlers>>>,
) -> windows::core::Result<(GraphicsCaptureSession, Direct3D11CaptureFramePool)> {
    let (device, context) = graphics_card()?;
    // SAFETY: a wrapper around the same device.
    let shared: IDirect3DDevice =
        unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>()?)?.cast()? };
    let size = item.Size()?;
    let format = DirectXPixelFormat::B8G8R8A8UIntNormalized;
    let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&shared, format, 2, size)?;
    let session = pool.CreateCaptureSession(item)?;
    // Asking for no border needs newer versions, and may be refused. Then there is one.
    let _ = session.SetIsBorderRequired(false);

    let reader = Mutex::new(Portable(Reader {
        device,
        context,
        staging: None,
        options: options.clone(),
        pool_size: size,
        due: Instant::now(),
    }));
    let to = handlers.clone();
    let shared = Portable(shared);
    pool.FrameArrived(&TypedEventHandler::new(
        move |pool: windows::core::Ref<'_, Direct3D11CaptureFramePool>, _| {
            let shared = &shared;
            if let Some(pool) = pool.as_ref() {
                match reader.lock().0.read(pool, &shared.0, format) {
                    Ok(Some(frame)) => {
                        if let Some(handlers) = &*to.lock() {
                            (handlers.picture)(frame);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        tracing::debug!(code = %error.code(), "a frame was not readable");
                    }
                }
            }
            Ok(())
        },
    ))?;
    let to = handlers.clone();
    item.Closed(&TypedEventHandler::new(move |_, _| {
        // Out of the lock first: whoever hears this may drop the capture right away.
        let handlers = to.lock().take();
        if let Some(handlers) = handlers {
            (handlers.ended)(CaptureEnd::SourceGone);
        }
        Ok(())
    }))?;
    session.StartCapture()?;
    Ok((session, pool))
}

fn graphics_card() -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: fills in the two references it is given.
    unsafe {
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
    }
    device.zip(context).ok_or_else(windows::core::Error::empty)
}

impl Reader {
    fn read(
        &mut self,
        pool: &Direct3D11CaptureFramePool,
        device: &IDirect3DDevice,
        format: DirectXPixelFormat,
    ) -> windows::core::Result<Option<VideoFrame>> {
        let frame = pool.TryGetNextFrame()?;
        let now = Instant::now();
        let step = Duration::from_secs(1) / self.options.lock().fps.max(1);
        // Fast displays bring more than wanted. A quarter early is still in time.
        if now + step / 4 < self.due {
            frame.Close()?;
            return Ok(None);
        }
        self.due = (self.due + step).max(now);

        let content = frame.ContentSize()?;
        let (width, height) = (
            content.Width.min(self.pool_size.Width).max(0) as u32,
            content.Height.min(self.pool_size.Height).max(0) as u32,
        );
        let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
        // SAFETY: the surface of a captured frame is a texture of our device.
        let texture: ID3D11Texture2D = unsafe { access.GetInterface()? };
        let picture = self.copy(&texture, (width, height));
        frame.Close()?;
        if content != self.pool_size && content.Width > 1 && content.Height > 1 {
            // The window has another size now. The next frames are drawn for it.
            pool.Recreate(device, format, 2, content)?;
            self.pool_size = content;
        }
        picture
    }

    fn copy(
        &mut self,
        texture: &ID3D11Texture2D,
        (width, height): (u32, u32),
    ) -> windows::core::Result<Option<VideoFrame>> {
        // SAFETY: the textures belong to this device, and the mapped memory is only read until
        // it is unmapped.
        unsafe {
            let mut description = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut description);
            let size = (description.Width, description.Height);
            if self.staging.as_ref().is_none_or(|(_, old)| *old != size) {
                description.Usage = D3D11_USAGE_STAGING;
                description.BindFlags = 0;
                description.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
                description.MiscFlags = 0;
                let mut staging = None;
                self.device
                    .CreateTexture2D(&description, None, Some(&mut staging))?;
                self.staging = staging.map(|staging| (staging, size));
            }
            let Some((staging, _)) = &self.staging else {
                return Ok(None);
            };
            self.context.CopyResource(staging, texture);
            let mut mapped = Default::default();
            self.context
                .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let stride = mapped.RowPitch as usize;
            let data =
                std::slice::from_raw_parts(mapped.pData.cast::<u8>(), stride * size.1 as usize);
            let source = Bgra {
                data,
                stride,
                width: width as usize,
                height: height as usize,
            };
            let target = fit(
                (f64::from(width).max(2.0), f64::from(height).max(2.0)),
                self.options.lock().max_size,
            );
            let planes = bgra_to_i420(source, target);
            self.context.Unmap(staging, 0);
            Ok(planes.map(|planes| VideoFrame::from_planes(Arc::new(planes), Instant::now())))
        }
    }
}
