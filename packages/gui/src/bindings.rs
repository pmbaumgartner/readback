//! Key bindings for input handlers, the native menu, help and tooltips.
use egui::{Key, KeyboardShortcut, ModifierNames, Modifiers};

const fn bare(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::NONE, key)
}
const fn command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}
const fn command_shift(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), key)
}
const fn command_alt(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::ALT), key)
}

pub const CUT: KeyboardShortcut = command(Key::X);
pub const COPY: KeyboardShortcut = command(Key::C);
pub const PASTE: KeyboardShortcut = command(Key::V);
pub const SELECT_ALL: KeyboardShortcut = command(Key::A);

pub const NEXT_BLOCK: KeyboardShortcut = bare(Key::J);
pub const PREVIOUS_BLOCK: KeyboardShortcut = bare(Key::K);
pub const NEXT_ITEM: KeyboardShortcut = bare(Key::Period);
pub const PREVIOUS_ITEM: KeyboardShortcut = bare(Key::Comma);
pub const NEXT_SENTENCE: KeyboardShortcut = bare(Key::S);
pub const PREVIOUS_SENTENCE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::S);
pub const READING_FOCUS: KeyboardShortcut = bare(Key::F);
pub const TOGGLE_TASK: KeyboardShortcut = KeyboardShortcut::new(Modifiers::SHIFT, Key::T);
pub const NEXT_LINE: KeyboardShortcut = bare(Key::ArrowDown);
pub const PREVIOUS_LINE: KeyboardShortcut = bare(Key::ArrowUp);
/// The same chord as [`OUTDENT`], which only Edit's source editor reads.
pub const BACK: KeyboardShortcut = command(Key::OpenBracket);
pub const FORWARD: KeyboardShortcut = command(Key::CloseBracket);
pub const GO_TO_HEADING: KeyboardShortcut = command(Key::P);
pub const REOPEN_TAB: KeyboardShortcut = command_shift(Key::T);
pub const DISTRACTION_FREE: KeyboardShortcut = command_shift(Key::D);
pub const COPY_CLEAN: KeyboardShortcut = command_alt(Key::C);
pub const HELP_KEY: KeyboardShortcut = bare(Key::Questionmark);
pub const COMMENT: KeyboardShortcut = bare(Key::C);
/// The bare key, then the chord that also works where a letter would type.
pub const LABEL: [KeyboardShortcut; 2] = [bare(Key::L), command_alt(Key::L)];
pub const CONTEXT_MENU: [KeyboardShortcut; 2] = [
    bare(Key::Menu),
    KeyboardShortcut::new(Modifiers::SHIFT, Key::F10),
];
/// The label menu's keys, one per quick label.
pub const LABEL_NUMBERS: [KeyboardShortcut; 4] = [
    bare(Key::Num1),
    bare(Key::Num2),
    bare(Key::Num3),
    bare(Key::Num4),
];
pub const REPLY: KeyboardShortcut = bare(Key::R);
pub const SAVE_COMMENT: KeyboardShortcut = command(Key::Enter);
pub const COPY_MARKDOWN: KeyboardShortcut = command_shift(Key::C);
pub const FIND: KeyboardShortcut = command(Key::F);
pub const REPLACE: KeyboardShortcut = command_alt(Key::F);
pub const FIND_NEXT: KeyboardShortcut = command(Key::G);
pub const FIND_PREVIOUS: KeyboardShortcut = command_shift(Key::G);
pub const INDENT: KeyboardShortcut = command(Key::CloseBracket);
pub const OUTDENT: KeyboardShortcut = command(Key::OpenBracket);
pub const OPEN: KeyboardShortcut = command(Key::O);
pub const QUIT: KeyboardShortcut = command(Key::Q);
pub const SAVE: KeyboardShortcut = command(Key::S);
pub const SWITCH_MODE: KeyboardShortcut = command(Key::E);
pub const UNDO: KeyboardShortcut = command(Key::Z);
pub const REDO: KeyboardShortcut = command_shift(Key::Z);
/// `=` and `+` share a key on most layouts.
pub const TEXT_BIGGER: [KeyboardShortcut; 2] = [command(Key::Equals), command(Key::Plus)];
pub const TEXT_SMALLER: KeyboardShortcut = command(Key::Minus);
pub const TEXT_DEFAULT: KeyboardShortcut = command(Key::Num0);
pub const CLOSE_TAB: KeyboardShortcut = command(Key::W);
pub const NEXT_TAB: [KeyboardShortcut; 2] = [
    KeyboardShortcut::new(Modifiers::CTRL, Key::Tab),
    command_shift(Key::CloseBracket),
];
pub const PREVIOUS_TAB: [KeyboardShortcut; 2] = [
    KeyboardShortcut::new(Modifiers::CTRL.plus(Modifiers::SHIFT), Key::Tab),
    command_shift(Key::OpenBracket),
];
/// The first eight pick that tab; the ninth picks the last.
pub const GO_TO_TAB: [KeyboardShortcut; 9] = [
    command(Key::Num1),
    command(Key::Num2),
    command(Key::Num3),
    command(Key::Num4),
    command(Key::Num5),
    command(Key::Num6),
    command(Key::Num7),
    command(Key::Num8),
    command(Key::Num9),
];

/// Take a press of exactly this shortcut, without the extra Shift or Alt that
/// `consume_shortcut` lets through: Open and Quit must not answer to another chord.
pub fn consume_exact(i: &mut egui::InputState, shortcut: KeyboardShortcut) -> bool {
    let mut found = false;
    i.events.retain(|e| {
        let hit = is(e, shortcut);
        found |= hit;
        !hit
    });
    found
}

/// Whether the event presses exactly this shortcut, as [`consume_exact`] takes it.
pub fn is(event: &egui::Event, shortcut: KeyboardShortcut) -> bool {
    matches!(event, egui::Event::Key { key, modifiers, pressed: true, .. }
        if exactly(*key, *modifiers, shortcut))
}

/// Whether a key with these modifiers is exactly this shortcut.
pub fn exactly(key: Key, modifiers: Modifiers, shortcut: KeyboardShortcut) -> bool {
    key == shortcut.logical_key && modifiers.matches_exact(shortcut.modifiers)
}

/// A shortcut as this platform writes it: \u{2303}\u{2325}\u{21e7}\u{2318} on macOS,
/// Ctrl+, Alt+ and Shift+ elsewhere. A bare letter is written as typed.
pub fn label(shortcut: &KeyboardShortcut) -> String {
    let mac = cfg!(target_os = "macos");
    let key = shortcut.logical_key;
    let key_text = match key {
        Key::Enter if mac => "\u{21b5}",
        Key::Menu => "Context Menu",
        Key::Minus => "-",
        _ => key.symbol_or_name(),
    };
    if shortcut.modifiers.is_none() {
        return key_text.to_lowercase();
    }
    let names = if mac {
        ModifierNames::SYMBOLS
    } else {
        ModifierNames::NAMES
    };
    names.format(&shortcut.modifiers, mac) + names.concat + key_text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo_consume_only_their_own_chord() {
        let press = |shortcut: KeyboardShortcut| egui::Event::Key {
            key: shortcut.logical_key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: shortcut.modifiers,
        };
        let mut input = egui::InputState::default();
        input.events.extend([press(REDO), press(UNDO)]);
        assert!(consume_exact(&mut input, UNDO));
        assert!(!consume_exact(&mut input, UNDO));
        assert!(consume_exact(&mut input, REDO));
        assert!(input.events.is_empty());
    }

    #[test]
    fn labels_write_this_platforms_modifiers_and_bare_keys_as_typed() {
        let mac = cfg!(target_os = "macos");
        let cases = [
            (NEXT_BLOCK, "j", "j"),
            (HELP_KEY, "?", "?"),
            (REPLACE, "\u{2325}\u{2318}F", "Ctrl+Alt+F"),
            (REDO, "\u{21e7}\u{2318}Z", "Ctrl+Shift+Z"),
            (SAVE_COMMENT, "\u{2318}\u{21b5}", "Ctrl+Enter"),
            (PREVIOUS_TAB[0], "\u{2303}\u{21e7}Tab", "Ctrl+Shift+Tab"),
            (TEXT_SMALLER, "\u{2318}-", "Ctrl+-"),
        ];
        for (shortcut, on_mac, elsewhere) in cases {
            assert_eq!(label(&shortcut), if mac { on_mac } else { elsewhere });
        }
    }
}
