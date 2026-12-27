//! Sharing a window or display with ScreenCaptureKit (macOS 14 and later).
//!
//! The choice is made in the system's own picker. It shows live previews, and the person who
//! picks something there allows exactly that: the app never gets to see a list of all windows
//! and needs no permission to record the whole screen.

use super::Portable;
use crate::screen::fit;
use crate::{
    CaptureEnd, CaptureError, Reshaping, Screen, ScreenHandlers, ScreenOptions, SourceKind,
    VideoFrame,
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use futures_channel::oneshot;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send, sel};
use objc2_core_audio_types::{AudioBuffer, AudioBufferList};
use objc2_core_foundation::CFRetained;
use objc2_core_media::{CMBlockBuffer, CMSampleBuffer, CMTime};
use objc2_core_video::{
    kCVImageBufferYCbCrMatrix_ITU_R_709_2, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCContentSharingPicker, SCContentSharingPickerConfiguration,
    SCContentSharingPickerMode, SCContentSharingPickerObserver, SCFrameStatus,
    SCShareableContentStyle, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamErrorCode,
    SCStreamFrameInfoContentRect, SCStreamFrameInfoContentScale, SCStreamFrameInfoScaleFactor,
    SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType,
};
use parking_lot::Mutex;
use std::pin::Pin;
use std::ptr::NonNull;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Instant;
use vibe_render::PixelBuffer;

/// Frames the system may hand out at the same time: one on the way through the encoder, one that
/// is repeated while nothing moves, and some to draw into.
const BUFFERS: isize = 6;

/// What the person picked. Nothing is captured yet.
#[derive(Clone)]
pub struct ScreenPick {
    filter: Portable<Retained<SCContentFilter>>,
    kind: SourceKind,
}

impl ScreenPick {
    pub fn kind(&self) -> SourceKind {
        self.kind
    }

    /// The name of the app that is shared, where the system tells (macOS 15.2).
    pub fn app_name(&self) -> Option<String> {
        let filter = &self.filter.0;
        if !filter.respondsToSelector(sel!(includedWindows)) {
            return None;
        }
        // SAFETY: the method exists, as just checked, and only reads.
        unsafe {
            let window = filter.includedWindows().firstObject()?;
            let name = window.owningApplication()?.applicationName().to_string();
            (!name.is_empty()).then_some(name)
        }
    }

    /// In pixels.
    fn size(&self) -> (f64, f64) {
        // SAFETY: these only read, on macOS 14, which `pick` made sure of.
        let (rect, scale) =
            unsafe { (self.filter.0.contentRect(), self.filter.0.pointPixelScale()) };
        (
            (rect.size.width * f64::from(scale)).max(2.0),
            (rect.size.height * f64::from(scale)).max(2.0),
        )
    }
}

type Answer = Result<Portable<Retained<SCContentFilter>>, CaptureError>;

struct ObserverState {
    answer: Mutex<Option<oneshot::Sender<Answer>>>,
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this one does not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = ObserverState]
    struct Observer;

    // SAFETY: nothing is asked of implementors.
    unsafe impl NSObjectProtocol for Observer {}

    // SAFETY: the signatures are the ones of the protocol.
    unsafe impl SCContentSharingPickerObserver for Observer {
        #[unsafe(method(contentSharingPicker:didCancelForStream:))]
        unsafe fn cancelled(&self, _: &SCContentSharingPicker, _: Option<&SCStream>) {
            self.answer(Err(CaptureError::Cancelled));
        }

        #[unsafe(method(contentSharingPicker:didUpdateWithFilter:forStream:))]
        unsafe fn picked(
            &self,
            _: &SCContentSharingPicker,
            filter: &SCContentFilter,
            _: Option<&SCStream>,
        ) {
            use objc2::Message;
            self.answer(Ok(Portable(filter.retain())));
        }

        #[unsafe(method(contentSharingPickerStartDidFailWithError:))]
        unsafe fn failed(&self, error: &NSError) {
            self.answer(Err(explain(error)));
        }
    }
);

impl Observer {
    fn answer(&self, answer: Answer) {
        if let Some(waiting) = self.ivars().answer.lock().take() {
            let _ = waiting.send(answer);
        }
    }
}

/// The open picker. Dropping it closes it, as far as the system allows.
pub struct Picking {
    kind: SourceKind,
    observer: Portable<Retained<Observer>>,
    answer: oneshot::Receiver<Answer>,
}

/// Opens the system's picker for one window or one display. Call it on the main thread.
pub fn pick(kind: SourceKind) -> Result<Picking, CaptureError> {
    if AnyClass::get(c"SCContentSharingPicker").is_none() {
        return Err(CaptureError::Unsupported);
    }
    let (tx, answer) = oneshot::channel();
    let observer = Observer::alloc().set_ivars(ObserverState {
        answer: Mutex::new(Some(tx)),
    });
    // SAFETY: `init` of NSObject. The picker is a shared object made for this.
    let observer: Retained<Observer> = unsafe { msg_send![super(observer), init] };
    let (mode, style) = match kind {
        SourceKind::Window => (
            SCContentSharingPickerMode::SingleWindow,
            SCShareableContentStyle::Window,
        ),
        SourceKind::Display => (
            SCContentSharingPickerMode::SingleDisplay,
            SCShareableContentStyle::Display,
        ),
    };
    // SAFETY: the picker lives as long as the app, and the observer until it is removed.
    unsafe {
        let picker = SCContentSharingPicker::sharedPicker();
        let configuration: Retained<SCContentSharingPickerConfiguration> =
            SCContentSharingPickerConfiguration::new();
        configuration.setAllowedPickerModes(mode);
        // Vibe showing itself would be a tunnel of windows in windows.
        if let Some(own) = objc2_foundation::NSBundle::mainBundle().bundleIdentifier() {
            configuration.setExcludedBundleIDs(&NSArray::from_retained_slice(&[own]));
        }
        // A new choice goes through the app, which says what is shared.
        configuration.setAllowsChangingSelectedContent(false);
        picker.setDefaultConfiguration(&configuration);
        picker.addObserver(ProtocolObject::from_ref(&*observer));
        picker.setActive(true);
        picker.presentPickerUsingContentStyle(style);
    }
    Ok(Picking {
        kind,
        observer: Portable(observer),
        answer,
    })
}

impl Future for Picking {
    type Output = Result<ScreenPick, CaptureError>;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let kind = self.kind;
        Pin::new(&mut self.answer).poll(cx).map(|answer| {
            let filter = answer.unwrap_or(Err(CaptureError::Cancelled))?;
            Ok(ScreenPick { filter, kind })
        })
    }
}

impl Drop for Picking {
    fn drop(&mut self) {
        // SAFETY: as in `pick`.
        unsafe {
            let picker = SCContentSharingPicker::sharedPicker();
            picker.removeObserver(ProtocolObject::from_ref(&*self.observer.0));
            picker.setActive(false);
        }
    }
}

// --- The capture --------------------------------------------------------------------------

struct Shared {
    /// `None` after the capture was dropped: whatever the system still delivers goes nowhere.
    handlers: Mutex<Option<ScreenHandlers>>,
    form: Mutex<Form>,
}

/// What frames look like now.
#[derive(Clone, Copy, PartialEq)]
struct Form {
    options: ScreenOptions,
    /// How large the window or display is, in pixels.
    source: (f64, f64),
    /// How large its frames are.
    size: (u32, u32),
}

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and this one does not implement Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Arc<Shared>]
    struct Receiver;

    // SAFETY: nothing is asked of implementors.
    unsafe impl NSObjectProtocol for Receiver {}

    // SAFETY: the signature is the one of the protocol.
    unsafe impl SCStreamOutput for Receiver {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        unsafe fn received(&self, stream: &SCStream, sample: &CMSampleBuffer, kind: SCStreamOutputType) {
            autoreleasepool(|_| match kind {
                SCStreamOutputType::Screen => self.picture(stream, sample),
                SCStreamOutputType::Audio => self.sound(sample),
                _ => {}
            });
        }
    }

    // SAFETY: the signature is the one of the protocol.
    unsafe impl SCStreamDelegate for Receiver {
        #[unsafe(method(stream:didStopWithError:))]
        unsafe fn stopped(&self, _: &SCStream, error: &NSError) {
            tracing::info!(code = error.code(), "the system ended the screen capture");
            let reason = match SCStreamErrorCode(error.code()) {
                SCStreamErrorCode::UserStopped => CaptureEnd::StoppedBySystemMenu,
                SCStreamErrorCode::NoCaptureSource | SCStreamErrorCode::NoWindowList
                | SCStreamErrorCode::NoDisplayList | SCStreamErrorCode::SystemStoppedStream => {
                    CaptureEnd::SourceGone
                }
                _ => CaptureEnd::Failed,
            };
            // Out of the lock first: whoever hears this may drop the capture right away.
            let handlers = self.ivars().handlers.lock().take();
            if let Some(handlers) = handlers {
                (handlers.ended)(reason);
            }
        }
    }
);

impl Receiver {
    fn picture(&self, stream: &SCStream, sample: &CMSampleBuffer) {
        // SAFETY: the sample is live during this call, and its attachments are only read.
        let (info, image) = unsafe {
            (
                sample.sample_attachments_array(false),
                sample.image_buffer(),
            )
        };
        let Some(info) = info.filter(|array| array.count() > 0) else {
            return;
        };
        // SAFETY: the system puts one dictionary per sample there, with its own keys.
        let info: &NSDictionary<NSString, AnyObject> = unsafe { &*info.value_at_index(0).cast() };
        // SAFETY: constants of the framework.
        let (status, rect, content_scale, scale_factor) = unsafe {
            (
                SCStreamFrameInfoStatus,
                SCStreamFrameInfoContentRect,
                SCStreamFrameInfoContentScale,
                SCStreamFrameInfoScaleFactor,
            )
        };
        let number = |key: &NSString| {
            let value = info.objectForKey(key)?;
            Some(value.downcast_ref::<NSNumber>()?.as_f64())
        };
        // Other kinds only say that nothing changed, or that the window is hidden.
        if number(status) != Some(SCFrameStatus::Complete.0 as f64) {
            return;
        }
        if let (Some(rect), Some(content), Some(points)) = (
            rect_of(info, rect),
            number(content_scale),
            number(scale_factor),
        ) && content > 0.0
        {
            self.follow_size(
                stream,
                (rect.0 / content * points, rect.1 / content * points),
            );
        }
        let Some(buffer) = image else {
            return;
        };
        let frame = VideoFrame::from_buffer(PixelBuffer::new(buffer), Instant::now());
        if let Some(handlers) = &*self.ivars().handlers.lock() {
            (handlers.picture)(frame);
        }
    }

    /// A window that changes its shape gets frames of that shape, instead of black bars.
    fn follow_size(&self, stream: &SCStream, source: (f64, f64)) {
        if source.0 < 2.0 || source.1 < 2.0 {
            return;
        }
        let mut form = self.ivars().form.lock();
        form.source = source;
        let (size, wanted) = (form.size, fit(source, form.options.max_size));
        // Rounding moves it by a pixel or two all the time.
        if wanted.0.abs_diff(size.0) <= 4 && wanted.1.abs_diff(size.1) <= 4 {
            return;
        }
        form.size = wanted;
        // SAFETY: the stream runs; it takes over the new configuration when it can.
        unsafe {
            stream
                .updateConfiguration_completionHandler(&configuration(form.options, wanted), None);
        }
    }

    fn sound(&self, sample: &CMSampleBuffer) {
        if let Some(handlers) = &*self.ivars().handlers.lock()
            && let Some(samples) = interleaved(sample)
        {
            (handlers.sound)(&samples);
        }
    }
}

fn rect_of(info: &NSDictionary<NSString, AnyObject>, key: &NSString) -> Option<(f64, f64)> {
    // A CGRect as a dictionary of its four numbers.
    let value = info.objectForKey(key)?;
    let parts = value.downcast_ref::<NSDictionary>()?;
    let side = |name: &str| {
        let value = parts.objectForKey(&NSString::from_str(name))?;
        Some(value.downcast_ref::<NSNumber>()?.as_f64())
    };
    Some((side("Width")?, side("Height")?))
}

/// The samples as the media engine takes them: 16 bits, left and right in turns.
fn interleaved(sample: &CMSampleBuffer) -> Option<Vec<i16>> {
    /// Room for the two buffers that stereo in separate channels has.
    #[repr(C)]
    struct Stereo {
        list: AudioBufferList,
        second: AudioBuffer,
    }
    // SAFETY: numbers and pointers, for which zero is a valid value.
    let mut buffers: Stereo = unsafe { std::mem::zeroed() };
    let mut owner: *mut CMBlockBuffer = std::ptr::null_mut();
    // SAFETY: the list has room for as many bytes as stated, and `owner` keeps its data alive.
    let status = unsafe {
        sample.audio_buffer_list_with_retained_block_buffer(
            std::ptr::null_mut(),
            (&raw mut buffers).cast(),
            size_of::<Stereo>(),
            None,
            None,
            0,
            &raw mut owner,
        )
    };
    // SAFETY: a new reference from the call above, released when this ends.
    let _owner = NonNull::new(owner).map(|owner| unsafe { CFRetained::from_raw(owner) })?;
    if status != 0 {
        return None;
    }
    let channel = |buffer: &AudioBuffer| {
        let count = buffer.mDataByteSize as usize / size_of::<f32>();
        // SAFETY: the system filled that many bytes with 32 bit samples, its only format here.
        (!buffer.mData.is_null())
            .then(|| unsafe { std::slice::from_raw_parts(buffer.mData.cast::<f32>(), count) })
    };
    let first = channel(&buffers.list.mBuffers[0])?;
    let to_i16 = |sample: f32| (sample.clamp(-1.0, 1.0) * 32_767.0) as i16;
    if buffers.list.mBuffers[0].mNumberChannels == 2 {
        return Some(first.iter().copied().map(to_i16).collect());
    }
    let second = if buffers.list.mNumberBuffers > 1 {
        channel(&buffers.second)?
    } else {
        first // One channel: the same on both sides.
    };
    let pairs = first.iter().zip(second);
    Some(pairs.flat_map(|(l, r)| [to_i16(*l), to_i16(*r)]).collect())
}

fn configuration(options: ScreenOptions, size: (u32, u32)) -> Retained<SCStreamConfiguration> {
    // SAFETY: plain settings of an object that nobody else has yet.
    unsafe {
        let configuration = SCStreamConfiguration::new();
        configuration.setWidth(size.0 as usize);
        configuration.setHeight(size.1 as usize);
        configuration.setMinimumFrameInterval(CMTime::new(1, options.fps as i32));
        configuration.setPixelFormat(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        configuration.setColorMatrix(kCVImageBufferYCbCrMatrix_ITU_R_709_2);
        configuration.setQueueDepth(BUFFERS);
        configuration.setShowsCursor(true);
        configuration.setCapturesAudio(options.sound);
        // The voices of the call, and the film somebody else shares, come from this app.
        configuration.setExcludesCurrentProcessAudio(true);
        configuration.setSampleRate(48_000);
        configuration.setChannelCount(2);
        configuration
    }
}

/// A running capture. Dropping it stops it: no frame or sound arrives after that.
pub struct ScreenCapture {
    stream: Portable<Retained<SCStream>>,
    receiver: Portable<Retained<Receiver>>,
}

impl ScreenCapture {
    pub async fn start(
        pick: ScreenPick,
        options: ScreenOptions,
        handlers: ScreenHandlers,
    ) -> Result<Self, CaptureError> {
        let (capture, started) = Self::begin(&pick, options, handlers)?;
        accepted(started.await).map(|()| capture)
    }

    fn begin(
        pick: &ScreenPick,
        options: ScreenOptions,
        handlers: ScreenHandlers,
    ) -> Result<(Self, Answered), CaptureError> {
        let source = pick.size();
        let size = fit(source, options.max_size);
        let receiver = Receiver::alloc().set_ivars(Arc::new(Shared {
            handlers: Mutex::new(Some(handlers)),
            form: Mutex::new(Form {
                options,
                source,
                size,
            }),
        }));
        // SAFETY: `init` of NSObject.
        let receiver: Retained<Receiver> = unsafe { msg_send![super(receiver), init] };
        // One queue for both: a sample is handled before the next one comes.
        let queue = DispatchQueue::new("app.vibe.screen", None);
        let output: &ProtocolObject<dyn SCStreamOutput> = ProtocolObject::from_ref(&*receiver);
        // SAFETY: the stream keeps the queue; `receiver` is kept by the capture.
        let stream = unsafe {
            let stream = SCStream::initWithFilter_configuration_delegate(
                SCStream::alloc(),
                &pick.filter.0,
                &configuration(options, size),
                Some(ProtocolObject::from_ref(&*receiver)),
            );
            let mut kinds = vec![SCStreamOutputType::Screen];
            kinds.extend(options.sound.then_some(SCStreamOutputType::Audio));
            for kind in kinds {
                stream
                    .addStreamOutput_type_sampleHandlerQueue_error(output, kind, Some(&queue))
                    .map_err(|error| explain(&error))?;
            }
            stream
        };
        let (done, started) = answer();
        // SAFETY: about the block see `answer`.
        unsafe { stream.startCaptureWithCompletionHandler(Some(&done)) };
        let capture = Self {
            stream: Portable(stream),
            receiver: Portable(receiver),
        };
        Ok((capture, started))
    }
}

/// Gets what the system says when it has done something: nothing, or why it could not.
type Answered = oneshot::Receiver<Option<CaptureError>>;

fn accepted(answer: Result<Option<CaptureError>, oneshot::Canceled>) -> Result<(), CaptureError> {
    match answer {
        Ok(None) => Ok(()),
        Ok(Some(error)) => Err(error),
        Err(_) => Err(CaptureError::System("no answer".into())),
    }
}

/// A block that the system calls with an error or null, from any thread: it holds a mutex and a
/// channel.
fn answer() -> (RcBlock<dyn Fn(*mut NSError)>, Answered) {
    let (tx, answered) = oneshot::channel();
    let tx = Mutex::new(Some(tx));
    let done = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: null, or an error that lives during this call.
        let error = unsafe { error.as_ref() }.map(explain);
        if let Some(tx) = tx.lock().take() {
            let _ = tx.send(error);
        }
    });
    (done, answered)
}

impl Screen for ScreenCapture {
    fn reshape(&mut self, max_size: (u32, u32), fps: u32) -> Reshaping {
        let shared = self.receiver.0.ivars().clone();
        let (before, wanted) = {
            let mut form = shared.form.lock();
            let before = *form;
            form.options.max_size = max_size;
            form.options.fps = fps;
            form.size = fit(form.source, max_size);
            (before, *form)
        };
        let (done, answered) = answer();
        let configuration = configuration(wanted.options, wanted.size);
        // SAFETY: the stream runs, or says that it does not. About the block see `answer`.
        unsafe {
            self.stream
                .0
                .updateConfiguration_completionHandler(&configuration, Some(&done));
        }
        Box::pin(async move {
            let result = accepted(answered.await);
            if result.is_err() {
                let mut form = shared.form.lock();
                // Unless something else has changed it since.
                if *form == wanted {
                    *form = before;
                }
            }
            result
        })
    }
}

impl Drop for ScreenCapture {
    fn drop(&mut self) {
        // Waits for a sample that is being handled; none is handled after this.
        *self.receiver.0.ivars().handlers.lock() = None;
        // SAFETY: stopping a stream that has stopped already is only reported as an error.
        unsafe { self.stream.0.stopCaptureWithCompletionHandler(None) };
    }
}

fn explain(error: &NSError) -> CaptureError {
    match SCStreamErrorCode(error.code()) {
        SCStreamErrorCode::UserDeclined => CaptureError::Denied,
        SCStreamErrorCode::NoCaptureSource => CaptureError::NotFound,
        SCStreamErrorCode::UserStopped => CaptureError::Cancelled,
        _ => CaptureError::System(format!("{} {}", error.domain(), error.code())),
    }
}
