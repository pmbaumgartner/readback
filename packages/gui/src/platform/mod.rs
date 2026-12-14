//! The desktop around the window: logs, the menu bar, Reduce Motion, the window's
//! remembered frame, the documents and window macOS asks the app to open, and quitting.
#[cfg(target_os = "macos")]
pub mod apple_events;
pub mod geometry;
pub mod log_file;
pub mod menu;
pub mod motion;
#[cfg(target_os = "macos")]
pub mod quit;
pub mod screens;
