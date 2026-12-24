//! The app's integration tests, one module per file, linked into one test binary.
// Tests and their helpers fail by panicking; clippy.toml allows it only inside #[test].
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unreachable
)]
mod accessibility;
mod common;
mod diagrams;
mod edit_flow;
mod feedback;
mod header;
mod navigation;
mod open_documents;
mod perf;
mod rail;
mod rendering;
mod review_flow;
mod saving;
mod screenshots;
mod source_editor;
mod tasks;
