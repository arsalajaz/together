//! Why a device does not work, in the terms that decide what the person can do about it.

/// What the system lets this app use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Granted,
    /// The person said no, now or earlier, or an administrator did. Only the system's settings
    /// change that.
    Denied,
    /// The system will ask when the device is used.
    NotAsked,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CaptureError {
    /// The person closed the chooser. Not a failure.
    #[error("nothing was chosen")]
    Cancelled,
    #[error("the system does not allow it")]
    Denied,
    #[error("the device is gone")]
    NotFound,
    /// This version of the system cannot do it.
    #[error("not supported by this system")]
    Unsupported,
    /// What the system reports, for the log. Contains no names of windows or devices.
    #[error("the system reports {0}")]
    System(String),
}

/// Why a capture ended without being asked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureEnd {
    /// The person stopped it from the system's own menu.
    StoppedBySystemMenu,
    /// The window was closed, or the display or camera was unplugged.
    SourceGone,
    /// Anything else.
    Failed,
}
