//! The app's menu commands. On macOS a native menu bar (app, File, Edit, View and
//! Window, Help) takes the key equivalents of its items, and AppKit handles Hide, Minimize
//! and the like itself. Help's tour asks the window for it; every other item comes back as
//! the egui input its key would have given. Elsewhere the window has no menu bar, and
//! keys reach egui directly.
use egui::{Context, RawInput};

pub enum Action {
    Tour,
}

pub struct Menu {
    #[cfg(target_os = "macos")]
    bar: Option<native::Bar>,
}

impl Menu {
    /// Build the menu bar where there is one. Call once, after the window system has
    /// started; `ctx` repaints when an item is chosen.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(unused_variables, reason = "no menu bar")
    )]
    pub fn install(ctx: &Context, name: &str) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            bar: native::install(ctx, name)
                .inspect_err(|e| log::error!("The menu bar could not be built: {e}"))
                .ok(),
        }
    }

    /// Add the menu items chosen since the last frame to `raw_input`, as the input their
    /// keys would have given; returns the actions the shell takes itself, such as the tour.
    #[cfg_attr(
        not(target_os = "macos"),
        expect(unused_variables, reason = "no menu bar")
    )]
    pub fn input(&self, raw_input: &mut RawInput) -> Vec<Action> {
        #[allow(unused_mut)]
        let mut actions = Vec::new();
        #[cfg(target_os = "macos")]
        for item in self.bar.iter().flat_map(native::Bar::chosen) {
            if item == native::Item::Tour {
                actions.push(Action::Tour);
            }
            raw_input.events.extend(item.events(clipboard_text));
        }
        actions
    }
}

/// The clipboard's text, as a paste would insert it.
#[cfg(target_os = "macos")]
fn clipboard_text() -> Option<String> {
    arboard::Clipboard::new().ok()?.get_text().ok()
}

/// The menu bar's items, for tests that choose one as the shell would hand it over.
#[cfg(target_os = "macos")]
pub use native::Item;

#[cfg(target_os = "macos")]
mod native {
    use crate::bindings::{
        CLOSE_TAB, COPY, COPY_CLEAN, COPY_MARKDOWN, CUT, DISTRACTION_FREE, GO_TO_HEADING, OPEN,
        PASTE, QUIT, REDO, REOPEN_TAB, SELECT_ALL, SWITCH_MODE, TEXT_BIGGER, TEXT_DEFAULT,
        TEXT_SMALLER, UNDO,
    };
    use egui::{Context, Event, Key, KeyboardShortcut};
    use muda::{
        AboutMetadata, Menu, MenuId, MenuItem, PredefinedMenuItem, Submenu,
        accelerator::{Accelerator, Code, Modifiers as Keys},
    };
    use std::sync::mpsc;

    /// A menu item the window acts on: a shortcut the window reads as its key, the
    /// system's Cut, Copy and Paste, or the tour, which has no key.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Item {
        Key(KeyboardShortcut),
        Cut,
        Copy,
        Paste,
        Tour,
    }

    impl Item {
        /// The input the item gives egui, as its key would have had the menu not taken it.
        /// Paste carries the clipboard's text.
        pub fn events(self, clipboard: impl FnOnce() -> Option<String>) -> Vec<Event> {
            match self {
                Self::Key(shortcut) => key(shortcut),
                Self::Cut => vec![Event::Cut],
                Self::Copy => vec![Event::Copy],
                Self::Paste => clipboard().map(Event::Paste).into_iter().collect(),
                Self::Tour => vec![],
            }
        }

        /// The key equivalent the menu bar shows and takes, if any.
        fn shortcut(self) -> Option<KeyboardShortcut> {
            match self {
                Self::Key(shortcut) => Some(shortcut),
                Self::Cut => Some(CUT),
                Self::Copy => Some(COPY),
                Self::Paste => Some(PASTE),
                Self::Tour => None,
            }
        }
    }

    /// A shortcut pressed and released.
    fn key(shortcut: KeyboardShortcut) -> Vec<Event> {
        let KeyboardShortcut {
            mut modifiers,
            logical_key: key,
        } = shortcut;
        // As egui-winit reports Cmd on macOS.
        modifiers.mac_cmd |= modifiers.command;
        [true, false]
            .into_iter()
            .map(|pressed| Event::Key {
                key,
                physical_key: Some(key),
                pressed,
                repeat: false,
                modifiers,
            })
            .collect()
    }

    /// A shortcut as the menu bar's key equivalent.
    fn accelerator(shortcut: KeyboardShortcut) -> Option<Accelerator> {
        let KeyboardShortcut {
            modifiers: m,
            logical_key: key,
        } = shortcut;
        let mut keys = Keys::empty();
        for (on, flag) in [
            (m.command || m.mac_cmd, Keys::META),
            (m.ctrl, Keys::CONTROL),
            (m.alt, Keys::ALT),
            (m.shift, Keys::SHIFT),
        ] {
            if on {
                keys |= flag;
            }
        }
        let code = match key {
            Key::A => Code::KeyA,
            Key::C => Code::KeyC,
            Key::D => Code::KeyD,
            Key::E => Code::KeyE,
            Key::O => Code::KeyO,
            Key::P => Code::KeyP,
            Key::Q => Code::KeyQ,
            Key::T => Code::KeyT,
            Key::V => Code::KeyV,
            Key::W => Code::KeyW,
            Key::X => Code::KeyX,
            Key::Z => Code::KeyZ,
            Key::Equals => Code::Equal,
            Key::Minus => Code::Minus,
            Key::Num0 => Code::Digit0,
            _ => return None,
        };
        Some(Accelerator::new(keys, code))
    }

    /// The installed menu bar and what its items are.
    pub(super) struct Bar {
        /// Kept alive for as long as the app runs.
        _menu: Menu,
        items: Vec<(MenuId, Item)>,
        chosen: mpsc::Receiver<MenuId>,
    }

    impl Bar {
        /// The items chosen since the last call, in order.
        pub(super) fn chosen(&self) -> Vec<Item> {
            self.chosen
                .try_iter()
                .filter_map(|id| {
                    self.items
                        .iter()
                        .find(|(menu_id, _)| *menu_id == id)
                        .map(|(_, item)| *item)
                })
                .collect()
        }
    }

    /// Build the menu bar and make it the app's; `ctx` repaints when an item is chosen.
    /// Call once, after AppKit has started.
    pub(super) fn install(ctx: &Context, name: &str) -> muda::Result<Bar> {
        let mut items = vec![];
        let mut item = |text: &str, item: Item| {
            let entry = MenuItem::new(text, true, item.shortcut().and_then(accelerator));
            items.push((entry.id().clone(), item));
            entry
        };
        let quit = item(&format!("Quit {name}"), Item::Key(QUIT));
        let open = item("Open…", Item::Key(OPEN));
        let reopen = item("Reopen Closed Tab", Item::Key(REOPEN_TAB));
        let close = item("Close Tab", Item::Key(CLOSE_TAB));
        let undo = item("Undo", Item::Key(UNDO));
        let redo = item("Redo", Item::Key(REDO));
        let cut = item("Cut", Item::Cut);
        let copy = item("Copy", Item::Copy);
        let copy_markdown = item("Copy as Markdown", Item::Key(COPY_MARKDOWN));
        let clean = item("Copy Clean Markdown", Item::Key(COPY_CLEAN));
        let paste = item("Paste", Item::Paste);
        let select_all = item("Select All", Item::Key(SELECT_ALL));
        let switch = item("Switch Review and Edit", Item::Key(SWITCH_MODE));
        let quiet = item("Toggle Distraction-Free View", Item::Key(DISTRACTION_FREE));
        let heading = item("Go to Heading…", Item::Key(GO_TO_HEADING));
        let bigger = item("Make Text Bigger", Item::Key(TEXT_BIGGER[0]));
        let smaller = item("Make Text Smaller", Item::Key(TEXT_SMALLER));
        let default = item("Make Text Normal Size", Item::Key(TEXT_DEFAULT));
        let tour = item(&format!("{name} Tour"), Item::Tour);
        let about = AboutMetadata {
            name: Some(format!("{name} Desktop")),
            version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            ..Default::default()
        };
        let separator = PredefinedMenuItem::separator;
        let app = Submenu::with_items(
            name,
            true,
            &[
                &PredefinedMenuItem::about(None, Some(about)),
                &separator(),
                &PredefinedMenuItem::hide(None),
                &PredefinedMenuItem::hide_others(None),
                &PredefinedMenuItem::show_all(None),
                &separator(),
                &quit,
            ],
        )?;
        let file = Submenu::with_items("File", true, &[&open, &reopen, &separator(), &close])?;
        let edit = Submenu::with_items(
            "Edit",
            true,
            &[
                &undo,
                &redo,
                &separator(),
                &cut,
                &copy,
                &copy_markdown,
                &clean,
                &paste,
                &select_all,
            ],
        )?;
        let view = Submenu::with_items(
            "View",
            true,
            &[
                &switch,
                &quiet,
                &heading,
                &separator(),
                &bigger,
                &smaller,
                &default,
            ],
        )?;
        let window = Submenu::with_items(
            "Window",
            true,
            &[
                &PredefinedMenuItem::minimize(None),
                &PredefinedMenuItem::zoom(Some("Zoom")),
            ],
        )?;
        let help = Submenu::with_items("Help", true, &[&tour])?;
        let menu = Menu::with_items(&[&app, &file, &edit, &view, &window, &help])?;
        menu.init_for_nsapp();
        window.set_as_windows_menu_for_nsapp();
        help.set_as_help_menu_for_nsapp();
        let (sender, chosen) = mpsc::channel();
        let ctx = ctx.clone();
        muda::MenuEvent::set_event_handler(Some(move |event: muda::MenuEvent| {
            if sender.send(event.id).is_ok() {
                ctx.request_repaint();
            }
        }));
        Ok(Bar {
            _menu: menu,
            items,
            chosen,
        })
    }
    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn menu_accelerators_are_supported() {
            for shortcut in [
                OPEN,
                REOPEN_TAB,
                GO_TO_HEADING,
                DISTRACTION_FREE,
                COPY_CLEAN,
                CLOSE_TAB,
                QUIT,
                UNDO,
                REDO,
                COPY_MARKDOWN,
                SWITCH_MODE,
                TEXT_BIGGER[0],
                TEXT_SMALLER,
                TEXT_DEFAULT,
                CUT,
                COPY,
                PASTE,
                SELECT_ALL,
            ] {
                assert!(accelerator(shortcut).is_some(), "{shortcut:?}");
            }
            assert!(
                accelerator(KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::F1)).is_none()
            );
        }
    }
}
