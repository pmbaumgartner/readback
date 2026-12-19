//! Durable app state: open tabs, the reviewer's preferences and the window's frame, in
//! `state.json` in the profile's data directory and remembered across launches.
use crate::files;
use anyhow::{Context, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Everything `state.json` holds; what it lacks takes its default.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct State {
    pub open_tabs: OpenTabs,
    /// Reading positions of open documents, followed by the most recently closed.
    pub reading: Vec<ReadingPosition>,
    pub preferences: Preferences,
    /// The window's frame when it last closed.
    pub window: Option<WindowFrame>,
}

/// A paragraph is located by its source offset, independent of the text layout.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ReadingPosition {
    pub path: String,
    pub offset: usize,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct OpenTabs {
    pub order: Vec<String>,
    pub active: Option<String>,
}

/// What the reviewer sets once and the app remembers.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub appearance: Appearance,
    /// The face the document's text is set in.
    pub text_face: TextFace,
    /// The document text size; the default size when none.
    pub text_size: Option<f32>,
    /// The preferred line length, shortened when the window is narrow.
    pub reading_width: ReadingWidth,
    /// The key hint strip and the keys shown beside actions.
    pub key_hints: bool,
    /// Reading focus in Review.
    pub reading_focus: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReadingWidth {
    Narrow,
    #[default]
    Standard,
    Wide,
}

/// The color scheme preference the reviewer chose in the Appearance menu: follow the
/// system's, or always light or dark (resolved to an `egui::Theme` in the GUI).
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

/// The face the reviewer chose for the document's text in the Appearance menu.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TextFace {
    /// Source Sans 3, with Companion Mono for code and Edit.
    #[default]
    Sans,
    /// Source Serif 4, with Companion Mono for code and Edit.
    Serif,
    /// Atkinson Hyperlegible Next, with Atkinson Hyperlegible Mono for code and Edit.
    Hyperlegible,
}

/// The window frame in logical points: outer position, inner size.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
pub struct WindowFrame {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

struct Shared {
    /// Serializes `state.json` reads and writes in this process.
    lock: Mutex<()>,
    path: PathBuf,
}

/// The app state store. Each call reads `state.json`, and each update writes it back.
#[derive(Clone)]
pub struct Store(Arc<Shared>);
impl Store {
    /// The state kept in `directory`, the profile's data directory.
    pub fn new(directory: &Path) -> Self {
        Self(Arc::new(Shared {
            lock: Mutex::new(()),
            path: directory.join("state.json"),
        }))
    }
    /// The saved state; the default before anything is saved.
    pub fn read(&self) -> Result<State> {
        let _lock = self.0.lock.lock();
        read(&self.0.path)
    }
    /// Change the saved state and write it back, privately and atomically.
    pub fn update(&self, change: impl FnOnce(&mut State)) -> Result<()> {
        let _lock = self.0.lock.lock();
        let mut state = read(&self.0.path)?;
        change(&mut state);
        let bytes = serde_json::to_vec(&state)?;
        let saving = || format!("Could not save {}", self.0.path.display());
        if let Some(directory) = self.0.path.parent() {
            fs::create_dir_all(directory).with_context(saving)?;
        }
        // App-owned private data: never world-readable.
        files::write_atomic(&self.0.path, &bytes, fs::Permissions::from_mode(0o600))
            .with_context(saving)
    }
}

fn read(path: &Path) -> Result<State> {
    let reading = || format!("Could not read {}", path.display());
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).with_context(reading),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(State::default()),
        Err(e) => Err(e).with_context(reading),
    }
}
