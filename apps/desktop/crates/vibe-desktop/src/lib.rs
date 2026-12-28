//! Vibe for macOS and Windows: the interface, drawn with GPUI.

pub mod app;
pub mod assets;
pub mod background;
pub mod clipboard;
mod clock;
pub mod core;
pub mod devices;
mod files;
mod home;
pub mod layout;
pub mod links;
pub mod native_window;
pub mod photos;
pub mod power;
pub mod preferences;
pub mod room;
pub mod runtime;
pub mod system_share;
pub mod theme;
#[cfg(target_os = "windows")]
pub mod tray;
pub mod ui;
pub mod updates;
mod words;
