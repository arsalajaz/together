//! The sound of one app, or of all but this one, with WASAPI's process loopback. Which speakers
//! Windows plays through, and playing through those that WebRTC cannot open.

use super::{Com, explain};
use crate::CaptureError;
use std::mem::ManuallyDrop;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Foundation::Metadata::ApiInformation;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
    AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, AUDIOCLIENT_ACTIVATION_PARAMS,
    AUDIOCLIENT_ACTIVATION_PARAMS_0, AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
    AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS, ActivateAudioInterfaceAsync,
    IActivateAudioInterfaceAsyncOperation, IActivateAudioInterfaceCompletionHandler,
    IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
    IAudioRenderClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::StructuredStorage::{
    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
};
use windows::Win32::System::Com::{BLOB, CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    WaitForSingleObject,
};
use windows::Win32::System::Variant::VT_BLOB;
use windows::core::{HSTRING, IUnknown, Interface, Ref, implement, w};

const WAVE_FORMAT_PCM: u16 = 1;

/// What everything here records and plays. Windows converts it.
const STEREO: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: WAVE_FORMAT_PCM,
    nChannels: 2,
    nSamplesPerSec: 48_000,
    nAvgBytesPerSec: 48_000 * 4,
    nBlockAlign: 4,
    wBitsPerSample: 16,
    cbSize: 0,
};

/// Windows 10 version 2004 brought the sound of single apps. Without it there would only be the
/// whole computer's, with everybody's voices in it.
pub fn can_isolate_sound() -> bool {
    let contract = HSTRING::from("Windows.Foundation.UniversalApiContract");
    ApiInformation::IsApiContractPresentByMajor(&contract, 10).unwrap_or(false)
}

/// The id of the speakers that other programs play through. Windows has a second default, only
/// for calls, which can be another device: somebody who hears everything else in their headphones
/// would not hear the call there.
pub fn default_speakers() -> Option<String> {
    let _com = Com::new();
    // SAFETY: plain calls into COM, which `_com` keeps running. The text is copied before it is
    // released, and nothing else points to it.
    let id = unsafe {
        let devices: windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
        devices
            .and_then(|devices| devices.GetDefaultAudioEndpoint(eRender, eConsole))
            .and_then(|device| device.GetId())
            .map(|id| {
                let text = id.to_string();
                CoTaskMemFree(Some(id.0.cast()));
                text
            })
    };
    // An error: there are none.
    id.ok()?.ok()
}

#[derive(Debug, Clone, Copy)]
pub enum Processes {
    /// This one, and those it started.
    Only(u32),
    AllBut(u32),
}

/// A thread that has a device open. Dropping it ends both.
struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    /// `open` and `go_on` run on the thread; `go_on` again and again, until it fails. It must not
    /// take long: whoever drops this waits for it.
    fn start<T>(
        name: &'static str,
        open: impl FnOnce() -> windows::core::Result<T> + Send + 'static,
        mut go_on: impl FnMut(&mut T) -> windows::core::Result<()> + Send + 'static,
    ) -> Result<Self, CaptureError> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn({
                let stop = stop.clone();
                move || {
                    let _com = Com::new();
                    let mut device = match open() {
                        Ok(device) => device,
                        Err(error) => {
                            let _ = tx.send(Err(explain(error)));
                            return;
                        }
                    };
                    let _ = tx.send(Ok(()));
                    while !stop.load(Ordering::Relaxed) {
                        if let Err(error) = go_on(&mut device) {
                            tracing::warn!(code = %error.code(), "{name} ended");
                            return;
                        }
                    }
                }
            })
            .map_err(|error| CaptureError::System(error.kind().to_string()))?;
        let running = Self {
            stop,
            thread: Some(thread),
        };
        match started.recv_timeout(Duration::from_secs(5)) {
            Ok(result) => result.map(|()| running),
            Err(_) => Err(CaptureError::System("no answer".into())),
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Speakers that play what they are given. For those that WebRTC does not open: it asks for
/// stereo or mono at a few rates, without letting Windows convert them, and Windows then refuses
/// everything that is not what the speakers are set to. So surround sound and 192 kHz fail.
/// Other programs can go on using them. Dropping it closes them.
pub struct Speaker(Running);

impl Speaker {
    /// `next` fills ten milliseconds at a time, 48 kHz and two channels, or returns false when
    /// there is nothing to play. It runs on a thread that must not wait for long.
    pub fn open(
        id: &str,
        mut next: impl FnMut(&mut [i16]) -> bool + Send + 'static,
    ) -> Result<Self, CaptureError> {
        let id = HSTRING::from(id);
        let open = move || Output::open(&id);
        let running = Running::start("vibe-speakers", open, move |output| output.write(&mut next));
        running.map(Self)
    }

    /// False after they were unplugged, or after somebody changed how Windows uses them.
    pub fn is_playing(&self) -> bool {
        self.0.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

/// Belongs to the thread that opened it.
struct Output {
    audio: IAudioClient,
    render: IAudioRenderClient,
    ready: HANDLE,
    /// In frames, as the two channels of one moment are called.
    size: u32,
    /// Tells Windows that this thread must not come late.
    hurry: Option<HANDLE>,
}

impl Output {
    /// Ten milliseconds.
    const PART: u32 = 480;

    fn open(id: &HSTRING) -> windows::core::Result<Self> {
        // SAFETY: plain calls into COM, which the thread keeps running. The format and the event
        // live during the calls that take them; the client keeps its own copies.
        unsafe {
            let devices: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let audio: IAudioClient = devices.GetDevice(id)?.Activate(CLSCTX_ALL, None)?;
            if let Ok(set) = audio.GetMixFormat() {
                // Not a reference: the structure is packed.
                let (channels, rate) = ((*set).nChannels, (*set).nSamplesPerSec);
                CoTaskMemFree(Some(set.cast()));
                tracing::info!(channels, rate, "opening the speakers without WebRTC");
            }
            audio.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                    | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                300_000, // 30 ms.
                0,
                &STEREO,
                None,
            )?;
            let mut output = Self {
                size: audio.GetBufferSize()?,
                render: audio.GetService()?,
                audio,
                ready: CreateEventW(None, false, false, None)?,
                hurry: None,
            };
            output.audio.SetEventHandle(output.ready)?;
            // Begins with silence, so that the first sound has time to come.
            output.render.GetBuffer(output.size)?;
            let silent = AUDCLNT_BUFFERFLAGS_SILENT.0 as u32;
            output.render.ReleaseBuffer(output.size, silent)?;
            output.audio.Start()?;
            output.hurry = AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut 0).ok();
            Ok(output)
        }
    }

    /// Waits until there is room, for a moment, and fills it.
    fn write(&mut self, next: &mut impl FnMut(&mut [i16]) -> bool) -> windows::core::Result<()> {
        // SAFETY: the event is open until this is dropped.
        let there_is_room = unsafe { WaitForSingleObject(self.ready, 100) } == WAIT_OBJECT_0;
        // SAFETY: Windows lends room for `PART` frames of two samples each, aligned as frames are,
        // until `ReleaseBuffer`. It is zeroed before it is used as samples.
        unsafe {
            // Asked also when nothing happened: this is how it says that the device is gone.
            let mut room = self.size.saturating_sub(self.audio.GetCurrentPadding()?);
            while there_is_room && room >= Self::PART {
                let data = self.render.GetBuffer(Self::PART)?.cast::<i16>();
                let count = Self::PART as usize * 2;
                data.write_bytes(0, count);
                let filled = next(std::slice::from_raw_parts_mut(data, count));
                let silent = AUDCLNT_BUFFERFLAGS_SILENT.0 as u32;
                let flags = if filled { 0 } else { silent };
                self.render.ReleaseBuffer(Self::PART, flags)?;
                room -= Self::PART;
            }
        }
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: both handles were opened in `open`, on this thread, and are not used after this.
        unsafe {
            let _ = self.audio.Stop();
            let _ = CloseHandle(self.ready);
            if let Some(hurry) = self.hurry {
                let _ = AvRevertMmThreadCharacteristics(hurry);
            }
        }
    }
}

/// Dropping it stops it.
pub struct Loopback(#[expect(dead_code, reason = "runs until it is dropped")] Running);

impl Loopback {
    pub fn start(
        processes: Processes,
        on_sound: impl Fn(&[i16]) + Send + 'static,
    ) -> Result<Self, CaptureError> {
        let open = move || Client::open(processes);
        let running = Running::start("vibe-shared-sound", open, move |client| {
            client.read(&on_sound)
        });
        running.map(Self)
    }
}

struct Client {
    audio: IAudioClient,
    capture: IAudioCaptureClient,
    ready: HANDLE,
}

impl Client {
    fn open(processes: Processes) -> windows::core::Result<Self> {
        let audio = activate(processes)?;
        // SAFETY: the format and the event live during the calls that take them; the client
        // keeps its own copies.
        unsafe {
            audio.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK
                    | AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                    | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
                200_000, // 20 ms.
                0,
                &STEREO,
                None,
            )?;
            let ready = CreateEventW(None, false, false, None)?;
            let client = Self {
                capture: audio.GetService()?,
                audio,
                ready,
            };
            client.audio.SetEventHandle(client.ready)?;
            client.audio.Start()?;
            Ok(client)
        }
    }

    /// Waits for sound, for a moment, and hands on all there is.
    fn read(&self, on_sound: &impl Fn(&[i16])) -> windows::core::Result<()> {
        // SAFETY: the event is open until this is dropped.
        if unsafe { WaitForSingleObject(self.ready, 100) } != WAIT_OBJECT_0 {
            return Ok(()); // Nothing plays.
        }
        // SAFETY: the buffer is used only between `GetBuffer` and `ReleaseBuffer`.
        unsafe {
            while self.capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                let count = frames as usize * 2;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    on_sound(&vec![0; count]);
                } else {
                    on_sound(std::slice::from_raw_parts(data.cast::<i16>(), count));
                }
                self.capture.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: the event was opened in `open` and is not used after this.
        unsafe {
            let _ = self.audio.Stop();
            let _ = CloseHandle(self.ready);
        }
    }
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Activated(mpsc::Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Activated_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<'_, IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

fn activate(processes: Processes) -> windows::core::Result<IAudioClient> {
    let (process, mode) = match processes {
        Processes::Only(id) => (id, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE),
        Processes::AllBut(id) => (id, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE),
    };
    let mut parameters = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: mode,
            },
        },
    };
    // Never dropped as a PROPVARIANT: that would free `parameters`, which is on the stack.
    let variant = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                        pBlobData: (&raw mut parameters).cast(),
                    },
                },
                ..Default::default()
            }),
        },
    });
    let (tx, done) = mpsc::channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Activated(tx).into();
    // SAFETY: the parameters live until the activation has finished, which is waited for.
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&raw const *variant),
            &handler,
        )?;
        let _ = done.recv();
        let mut result = Default::default();
        let mut client: Option<IUnknown> = None;
        operation.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        client
            .ok_or_else(windows::core::Error::empty)?
            .cast::<IAudioClient>()
    }
}
