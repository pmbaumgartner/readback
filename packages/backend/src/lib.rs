//! Document services shared by the app and the CLI: paths, files, review feedback, open
//! requests, app state, the tour and the profile that places them.
//!
//! Operations fail with an `anyhow::Error` whose context names what failed. Where a caller
//! branches on why, the cause is a typed error it can downcast to: [`paths::PathError`],
//! [`files::NotUtf8`], or the `std::io::Error` the system gave.
pub mod events;
pub mod files;
mod id;
pub mod paths;
pub mod profile;
pub mod reviews;
pub mod socket;
pub mod state;
pub mod tour;
