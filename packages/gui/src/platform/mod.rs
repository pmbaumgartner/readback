//! Desktop integration for the window, menu bar, file picker, Reduce Motion,
//! logging, macOS open requests and quitting.
#[cfg(target_os = "macos")]
pub mod apple_events;
pub mod geometry;
pub mod log_file;
pub mod menu;
pub mod motion;
pub(crate) mod picker;
#[cfg(target_os = "macos")]
pub mod quit;
pub mod screens;
