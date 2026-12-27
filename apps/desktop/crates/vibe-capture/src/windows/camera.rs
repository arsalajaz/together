//! Cameras with Media Foundation, and the permissions for cameras and microphones.

use super::{Com, Portable, explain};
use crate::pixels::nv12_to_i420;
use crate::{Access, CameraHandlers, CameraInfo, CaptureEnd, CaptureError, VideoFrame};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use vibe_render::{Colour, Matrix};
use windows::Devices::Enumeration::{DeviceAccessInformation, DeviceAccessStatus, DeviceClass};
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFMediaSource, IMFSourceReader, MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK, MF_E_HW_MFT_FAILED_START_STREAMING,
    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE,
    MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_YUV_MATRIX,
    MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, MF_SOURCE_READER_FIRST_VIDEO_STREAM,
    MF_SOURCE_READERF_ENDOFSTREAM, MF_VERSION, MFCreateAttributes, MFCreateMediaType,
    MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFMediaType_Video, MFSTARTUP_LITE,
    MFShutdown, MFStartup, MFVideoFormat_NV12, MFVideoTransferMatrix_BT601,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::core::{GUID, PWSTR};

const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
const SIZE: (u32, u32) = (1280, 720);
const FPS: u32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Camera,
    Microphone,
}

impl Device {
    /// Windows does not ask for desktop apps: there is one switch for all of them.
    pub fn access(self) -> Access {
        let class = match self {
            Self::Camera => DeviceClass::VideoCapture,
            Self::Microphone => DeviceClass::AudioCapture,
        };
        let status = DeviceAccessInformation::CreateFromDeviceClass(class)
            .and_then(|information| information.CurrentStatus());
        match status {
            Ok(DeviceAccessStatus::DeniedByUser | DeviceAccessStatus::DeniedBySystem) => {
                Access::Denied
            }
            _ => Access::Granted,
        }
    }

    pub async fn request_access(self) -> Access {
        self.access()
    }
}

/// Media Foundation for the current thread, for as long as this lives.
struct MediaFoundation {
    _com: Com,
}

impl MediaFoundation {
    fn new() -> windows::core::Result<Self> {
        let com = Com::new();
        // SAFETY: balanced by `drop`.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE)? };
        Ok(Self { _com: com })
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        // SAFETY: belongs to the call in `new`.
        let _ = unsafe { MFShutdown() };
    }
}

fn devices() -> windows::core::Result<Vec<IMFActivate>> {
    // SAFETY: the system allocates the list, whose references are taken over one by one.
    unsafe {
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
        attributes.SetGUID(
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID,
        )?;
        let (mut list, mut count) = (std::ptr::null_mut(), 0);
        MFEnumDeviceSources(&attributes, &mut list, &mut count)?;
        let devices = (0..count as usize)
            .filter_map(|i| (*list.add(i)).take())
            .collect();
        CoTaskMemFree(Some(list.cast()));
        Ok(devices)
    }
}

fn text(device: &IMFActivate, key: &GUID) -> Option<String> {
    // SAFETY: the system allocates the text, which is copied and freed here.
    unsafe {
        let (mut text, mut length) = (PWSTR::null(), 0);
        device
            .GetAllocatedString(key, &mut text, &mut length)
            .ok()?;
        let copy = text.to_string().ok();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

fn info(device: &IMFActivate) -> Option<CameraInfo> {
    Some(CameraInfo {
        id: text(
            device,
            &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
        )?,
        name: text(device, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME)?,
    })
}

/// The cameras that are connected now. The first one is used when no other is chosen.
pub fn cameras() -> Vec<CameraInfo> {
    let list = MediaFoundation::new()
        .and_then(|_running| Ok(devices()?.iter().filter_map(info).collect::<Vec<_>>()));
    list.unwrap_or_default()
}

/// A camera that is on. Dropping it turns it off.
pub struct CameraCapture {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl CameraCapture {
    /// Turns on the camera with this id, or the first one. Takes a moment, and blocks: not for
    /// the main thread.
    pub fn start(id: Option<&str>, handlers: CameraHandlers) -> Result<Self, CaptureError> {
        if Device::Camera.access() == Access::Denied {
            return Err(CaptureError::Denied);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, started) = mpsc::channel();
        let id = id.map(str::to_owned);
        let thread = std::thread::Builder::new()
            .name("vibe-camera".into())
            .spawn({
                let stop = stop.clone();
                move || run(id.as_deref(), &handlers, &stop, &tx)
            })
            .map_err(|error| CaptureError::System(error.kind().to_string()))?;
        let camera = Self {
            stop,
            thread: Some(thread),
        };
        match started.recv_timeout(Duration::from_secs(10)) {
            Ok(result) => result.map(|()| camera),
            Err(_) => Err(CaptureError::System("no answer".into())),
        }
    }
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

struct Open {
    reader: IMFSourceReader,
    source: IMFMediaSource,
    size: (u32, u32),
    stride: usize,
    colour: Colour,
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: turns the camera off. Nothing uses the source after this.
        let _ = unsafe { self.source.Shutdown() };
    }
}

fn run(
    id: Option<&str>,
    handlers: &CameraHandlers,
    stop: &AtomicBool,
    started: &mpsc::Sender<Result<(), CaptureError>>,
) {
    let opened = MediaFoundation::new()
        .map_err(explain)
        .and_then(|running| Ok((running, open(id)?)));
    // Dropped in reverse: the camera first, then Media Foundation.
    let (_running, camera) = match opened {
        Ok((running, camera)) => (running, Portable(camera)),
        Err(error) => {
            let _ = started.send(Err(error));
            return;
        }
    };
    let _ = started.send(Ok(()));
    while !stop.load(Ordering::Relaxed) {
        match read(&camera.0) {
            Ok(Some(frame)) => (handlers.picture)(frame),
            Ok(None) => {}
            Err(error) => {
                tracing::info!(code = %error.code(), "the camera ended");
                let gone = [
                    MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
                    MF_E_HW_MFT_FAILED_START_STREAMING,
                ];
                drop(camera);
                (handlers.ended)(if gone.contains(&error.code()) {
                    CaptureEnd::SourceGone
                } else {
                    CaptureEnd::Failed
                });
                return;
            }
        }
    }
}

fn open(id: Option<&str>) -> Result<Open, CaptureError> {
    let devices = devices().map_err(explain)?;
    let wanted =
        |device: &IMFActivate| id.is_none_or(|id| info(device).is_some_and(|info| info.id == id));
    let device = devices
        .iter()
        .find(|d| wanted(d))
        .ok_or(CaptureError::NotFound)?;
    configure(device).map_err(explain)
}

fn configure(device: &IMFActivate) -> windows::core::Result<Open> {
    let pair = |(a, b): (u32, u32)| u64::from(a) << 32 | u64::from(b);
    // SAFETY: the objects are used as their documentation shows, on one thread.
    unsafe {
        let source: IMFMediaSource = device.ActivateObject()?;
        let mut attributes = None;
        MFCreateAttributes(&mut attributes, 1)?;
        let attributes = attributes.ok_or_else(windows::core::Error::empty)?;
        // Decodes and converts whatever the camera sends.
        attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        let reader = MFCreateSourceReaderFromMediaSource(&source, &attributes)?;
        let wanted = MFCreateMediaType()?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        wanted.SetUINT64(&MF_MT_FRAME_SIZE, pair(SIZE))?;
        wanted.SetUINT64(&MF_MT_FRAME_RATE, pair((FPS, 1)))?;
        reader.SetCurrentMediaType(STREAM, None, &wanted)?;
        let actual = reader.GetCurrentMediaType(STREAM)?;
        let size = actual.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let size = ((size >> 32) as u32, size as u32);
        let stride = actual.GetUINT32(&MF_MT_DEFAULT_STRIDE).unwrap_or(size.0);
        let bt601 = MFVideoTransferMatrix_BT601.0 as u32;
        let matrix = match actual.GetUINT32(&MF_MT_YUV_MATRIX) {
            Ok(value) if value == bt601 => Matrix::Bt601,
            _ => Matrix::Bt709,
        };
        Ok(Open {
            reader,
            source,
            size,
            stride: stride as usize,
            colour: Colour {
                matrix,
                full_range: false,
            },
        })
    }
}

fn read(camera: &Open) -> windows::core::Result<Option<VideoFrame>> {
    // SAFETY: the buffer is only read between `Lock` and `Unlock`.
    unsafe {
        let (mut flags, mut sample) = (0, None);
        camera
            .reader
            .ReadSample(STREAM, 0, None, Some(&mut flags), None, Some(&mut sample))?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Err(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED.into());
        }
        let Some(sample) = sample else {
            return Ok(None);
        };
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut data, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut data, None, Some(&mut length))?;
        let bytes = std::slice::from_raw_parts(data, length as usize);
        let planes = nv12_to_i420(bytes, camera.stride, camera.size);
        buffer.Unlock()?;
        Ok(planes.map(|mut planes| {
            planes.colour = camera.colour;
            VideoFrame::from_planes(Arc::new(planes), Instant::now())
        }))
    }
}
