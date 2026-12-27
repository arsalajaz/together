//! Cameras with AVFoundation, and the permissions for cameras and microphones.

use super::Portable;
use crate::{Access, CameraHandlers, CameraInfo, CaptureEnd, CaptureError, VideoFrame};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use futures_channel::oneshot;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceDiscoverySession,
    AVCaptureDeviceInput, AVCaptureDevicePosition, AVCaptureDeviceTypeBuiltInWideAngleCamera,
    AVCaptureDeviceTypeContinuityCamera, AVCaptureDeviceTypeExternal,
    AVCaptureDeviceWasDisconnectedNotification, AVCaptureOutput, AVCaptureSession,
    AVCaptureSessionPreset640x480, AVCaptureSessionPreset1280x720,
    AVCaptureSessionRuntimeErrorNotification, AVCaptureVideoDataOutput,
    AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeAudio, AVMediaTypeVideo,
};
use objc2_core_foundation::CFString;
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSNotification, NSNotificationCenter, NSNumber, NSString,
};
use parking_lot::Mutex;
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Instant;
use vibe_render::PixelBuffer;

const FPS: i32 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Camera,
    Microphone,
}

impl Device {
    fn media_type(self) -> &'static NSString {
        // SAFETY: constants that the framework defines on every supported system.
        let media_type = unsafe {
            match self {
                Self::Camera => AVMediaTypeVideo,
                Self::Microphone => AVMediaTypeAudio,
            }
        };
        media_type.expect("AVFoundation names its media types")
    }

    /// Does not make the system ask.
    pub fn access(self) -> Access {
        // SAFETY: only reads a setting.
        match unsafe { AVCaptureDevice::authorizationStatusForMediaType(self.media_type()) } {
            AVAuthorizationStatus::Authorized => Access::Granted,
            AVAuthorizationStatus::NotDetermined => Access::NotAsked,
            _ => Access::Denied,
        }
    }

    /// Makes the system ask, if it has not yet. Waits for the answer.
    pub async fn request_access(self) -> Access {
        if self.access() == Access::NotAsked {
            let (tx, rx) = oneshot::channel();
            let tx = Mutex::new(Some(tx));
            {
                let done = RcBlock::new(move |_: Bool| {
                    if let Some(tx) = tx.lock().take() {
                        let _ = tx.send(());
                    }
                });
                // SAFETY: the block may be called from any thread. The app's Info.plist says
                // what the device is for; without that the system would end the app.
                unsafe {
                    AVCaptureDevice::requestAccessForMediaType_completionHandler(
                        self.media_type(),
                        &done,
                    );
                }
            }
            let _ = rx.await;
        }
        self.access()
    }
}

/// The cameras that are connected now, the built-in ones first.
pub fn cameras() -> Vec<CameraInfo> {
    // SAFETY: constants, and an object that only lists devices.
    let devices = unsafe {
        let kinds = NSArray::from_slice(&[
            AVCaptureDeviceTypeBuiltInWideAngleCamera,
            AVCaptureDeviceTypeExternal,
            AVCaptureDeviceTypeContinuityCamera,
        ]);
        AVCaptureDeviceDiscoverySession::discoverySessionWithDeviceTypes_mediaType_position(
            &kinds,
            Some(Device::Camera.media_type()),
            AVCaptureDevicePosition::Unspecified,
        )
        .devices()
    };
    // SAFETY: only reads two names.
    let info = |device: &AVCaptureDevice| unsafe {
        CameraInfo {
            id: device.uniqueID().to_string(),
            name: device.localizedName().to_string(),
        }
    };
    // SAFETY: only asks for an object.
    let default =
        unsafe { AVCaptureDevice::defaultDeviceWithMediaType(Device::Camera.media_type()) };
    let default = default.as_deref().map(info);
    let mut found: Vec<_> = devices.iter().map(|device| info(&device)).collect();
    // Stable: the others stay as the system sorts them.
    found.sort_by_key(|camera| Some(camera) != default.as_ref());
    found
}

type Handlers = Arc<Mutex<Option<CameraHandlers>>>;

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this one does not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Handlers]
    struct Receiver;

    // SAFETY: nothing is asked of implementors.
    unsafe impl NSObjectProtocol for Receiver {}

    // SAFETY: the signature is the one of the protocol.
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Receiver {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        unsafe fn received(
            &self,
            _: &AVCaptureOutput,
            sample: &CMSampleBuffer,
            _: &AVCaptureConnection,
        ) {
            autoreleasepool(|_| {
                // SAFETY: the sample is live during this call.
                let buffer = unsafe { sample.image_buffer() };
                if let Some(handlers) = &*self.ivars().lock()
                    && let Some(buffer) = buffer
                {
                    let buffer = PixelBuffer::new(buffer);
                    (handlers.picture)(VideoFrame::from_buffer(buffer, Instant::now()));
                }
            });
        }
    }
);

/// A camera that is on, with its light. Dropping it turns it off.
pub struct CameraCapture {
    session: Portable<Retained<AVCaptureSession>>,
    handlers: Handlers,
    observers: Vec<Portable<Retained<ProtocolObject<dyn NSObjectProtocol>>>>,
    _receiver: Portable<Retained<Receiver>>,
}

impl CameraCapture {
    /// Turns on the camera with this id, or the system's preferred one. Needs access, takes a
    /// moment, and blocks: not for the main thread.
    pub fn start(id: Option<&str>, handlers: CameraHandlers) -> Result<Self, CaptureError> {
        if Device::Camera.access() != Access::Granted {
            return Err(CaptureError::Denied);
        }
        // SAFETY: the objects are used as their documentation shows, on one thread.
        unsafe {
            let device = match id {
                Some(id) => AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)),
                None => AVCaptureDevice::defaultDeviceWithMediaType(Device::Camera.media_type()),
            }
            .ok_or(CaptureError::NotFound)?;
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
                .map_err(|e| CaptureError::System(format!("{} {}", e.domain(), e.code())))?;
            let session = AVCaptureSession::new();
            let output = AVCaptureVideoDataOutput::new();
            session.beginConfiguration();
            for preset in [
                AVCaptureSessionPreset1280x720,
                AVCaptureSessionPreset640x480,
            ] {
                if device.supportsAVCaptureSessionPreset(preset) {
                    session.setSessionPreset(preset);
                    break;
                }
            }
            if !session.canAddInput(&input) || !session.canAddOutput(&output) {
                return Err(CaptureError::Unsupported);
            }
            session.addInput(&input);
            session.addOutput(&output);

            let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
            let key: &CFString = kCVPixelBufferPixelFormatTypeKey;
            let key: &NSString = &*std::ptr::from_ref(key).cast(); // The two are bridged.
            let settings: Retained<NSDictionary<NSString, AnyObject>> =
                NSDictionary::from_slices(&[key], &[format.as_ref()]);
            output.setVideoSettings(Some(&settings));
            output.setAlwaysDiscardsLateVideoFrames(true);

            let handlers = Arc::new(Mutex::new(Some(handlers)));
            let receiver = Receiver::alloc().set_ivars(handlers.clone());
            let receiver: Retained<Receiver> = msg_send![super(receiver), init];
            let queue = DispatchQueue::new("app.vibe.camera", None);
            output.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*receiver)),
                Some(&queue),
            );
            session.commitConfiguration();
            limit_frame_rate(&device);

            let observers = vec![
                Portable(end_on(
                    AVCaptureDeviceWasDisconnectedNotification,
                    &device,
                    CaptureEnd::SourceGone,
                    handlers.clone(),
                )),
                Portable(end_on(
                    AVCaptureSessionRuntimeErrorNotification,
                    &session,
                    CaptureEnd::Failed,
                    handlers.clone(),
                )),
            ];
            session.startRunning();
            let capture = Self {
                session: Portable(session),
                handlers,
                observers,
                _receiver: Portable(receiver),
            };
            // Dropping it cleans up when it did not start.
            if capture.session.0.isRunning() {
                Ok(capture)
            } else {
                Err(CaptureError::System("the camera did not start".into()))
            }
        }
    }
}

/// Some cameras offer 60 frames, which only costs processing time in a call.
///
/// # Safety
/// The device must be in use by a session of this app.
unsafe fn limit_frame_rate(device: &AVCaptureDevice) {
    // SAFETY: setting a rate that the active format does not have raises an exception, so it
    // is only set when the format has it.
    unsafe {
        let ranges = device.activeFormat().videoSupportedFrameRateRanges();
        let supported = ranges.iter().any(|range| {
            range.minFrameRate() <= f64::from(FPS) && f64::from(FPS) <= range.maxFrameRate()
        });
        if supported && device.lockForConfiguration().is_ok() {
            device.setActiveVideoMinFrameDuration(CMTime::new(1, FPS));
            device.unlockForConfiguration();
        }
    }
}

/// # Safety
/// `name` must be a notification that `object` sends.
unsafe fn end_on(
    name: &NSString,
    object: &AnyObject,
    reason: CaptureEnd,
    handlers: Handlers,
) -> Retained<ProtocolObject<dyn NSObjectProtocol>> {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| {
        // Out of the lock first: whoever hears this may drop the camera right away.
        let handlers = handlers.lock().take();
        if let Some(handlers) = handlers {
            (handlers.ended)(reason);
        }
    });
    // SAFETY: the block may be called from any thread: it holds a mutex.
    unsafe {
        NSNotificationCenter::defaultCenter().addObserverForName_object_queue_usingBlock(
            Some(name),
            Some(object),
            None,
            &block,
        )
    }
}

impl Drop for CameraCapture {
    fn drop(&mut self) {
        *self.handlers.lock() = None;
        let center = NSNotificationCenter::defaultCenter();
        for observer in &self.observers {
            // SAFETY: the object came from this center.
            unsafe { center.removeObserver((*observer.0).as_ref()) };
        }
        // SAFETY: may be called in any state. Returns when the camera is off.
        unsafe { self.session.0.stopRunning() };
    }
}
