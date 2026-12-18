pub mod app;
mod bindings;
pub(crate) mod change;
pub mod close;
pub mod document;
pub mod edit;
pub(crate) mod find;
pub(crate) mod header;
pub(crate) mod icons;
pub mod open_documents;
pub(crate) mod outline;
pub mod platform;
pub(crate) mod preferences;
pub(crate) mod preview;
pub(crate) mod prose;
pub(crate) mod rects;
pub mod review;
pub mod shell;
pub mod shortcuts;
pub(crate) mod sidebar;
pub(crate) mod tabs;
pub mod theme;
pub(crate) mod ui;
pub(crate) mod words;

pub use app::App;

/// The active keyboard mode. A read-only suggestion preview stays in Review.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Review,
    Edit,
}

/// Which way a step goes: towards the start of the document or its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Back,
    Forward,
}

mod widget_id;
