//! Keeps the computer awake while people talk or watch.

/// While it lives, the display stays on, the computer does not fall asleep by itself, and the
/// app keeps its full speed behind other windows. (macOS slows hidden apps down: in a test
/// their timers ran 17% late, which a call would not survive well.)
pub struct StayAwake {
    #[cfg(target_os = "macos")]
    activity:
        objc2::rc::Retained<objc2::runtime::ProtocolObject<dyn objc2::runtime::NSObjectProtocol>>,
}

impl StayAwake {
    /// Call it on the main thread. `reason` appears in the system's own power reports.
    #[cfg(target_os = "macos")]
    pub fn new(reason: &str) -> Self {
        use objc2_foundation::{NSActivityOptions, NSProcessInfo, NSString};
        let options = NSActivityOptions::UserInitiated
            | NSActivityOptions::LatencyCritical
            | NSActivityOptions::IdleDisplaySleepDisabled;
        let activity = NSProcessInfo::processInfo()
            .beginActivityWithOptions_reason(options, &NSString::from_str(reason));
        Self { activity }
    }

    #[cfg(target_os = "windows")]
    pub fn new(_reason: &str) -> Self {
        use windows::Win32::System::Power::{
            ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState,
        };
        // SAFETY: only changes a flag of this thread.
        unsafe {
            SetThreadExecutionState(ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED)
        };
        Self {}
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    pub fn new(_reason: &str) -> Self {
        Self {}
    }
}

impl Drop for StayAwake {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        // SAFETY: the activity comes from `beginActivityWithOptions_reason` and ends once.
        unsafe {
            objc2_foundation::NSProcessInfo::processInfo().endActivity(&self.activity);
        }
        #[cfg(target_os = "windows")]
        // SAFETY: only changes a flag of this thread.
        unsafe {
            use windows::Win32::System::Power::{ES_CONTINUOUS, SetThreadExecutionState};
            SetThreadExecutionState(ES_CONTINUOUS);
        }
    }
}
