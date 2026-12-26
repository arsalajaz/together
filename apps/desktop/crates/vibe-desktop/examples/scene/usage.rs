//! What the process uses: processor time and memory, as the system counts them.

#[derive(Debug, Clone, Copy, Default)]
pub struct Usage {
    cpu_seconds: f64,
    /// macOS: the footprint that Activity Monitor shows, video buffers included.
    pub memory_mb: f64,
}

impl Usage {
    #[cfg(target_os = "macos")]
    pub fn now() -> Self {
        // SAFETY: both calls only fill in the structure they are given.
        unsafe {
            let mut time: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut time);
            let mut info: libc::rusage_info_v2 = std::mem::zeroed();
            libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, (&raw mut info).cast());
            let seconds = |t: libc::timeval| t.tv_sec as f64 + f64::from(t.tv_usec) / 1e6;
            Self {
                cpu_seconds: seconds(time.ru_utime) + seconds(time.ru_stime),
                memory_mb: info.ri_phys_footprint as f64 / 1_048_576.0,
            }
        }
    }

    /// Use the Task Manager there, for now.
    #[cfg(not(target_os = "macos"))]
    pub fn now() -> Self {
        Self::default()
    }

    pub fn cpu_percent_since(&self, before: &Self, seconds: f64) -> f64 {
        (self.cpu_seconds - before.cpu_seconds) * 100.0 / seconds
    }
}

/// Whether any part of the app's window can be seen.
#[cfg(target_os = "macos")]
pub fn window_is_visible() -> bool {
    use objc2_app_kit::{NSApplication, NSWindowOcclusionState};
    objc2::MainThreadMarker::new().is_none_or(|main| {
        let windows = NSApplication::sharedApplication(main).windows();
        windows.iter().any(|window| {
            window
                .occlusionState()
                .contains(NSWindowOcclusionState::Visible)
        })
    })
}

#[cfg(not(target_os = "macos"))]
pub fn window_is_visible() -> bool {
    true
}
