//! The shortcut strip at the window's foot, shortcut help (?) and key hints.
pub use crate::bindings::*;
use crate::{
    Mode,
    icons::Icon,
    theme::{
        HELP_KEYS_WIDTH, KEY_HINTS_ONE_ROW, Palette, STATUS_BAR, panel_scroll, space, text, weight,
    },
    ui::{self, Button},
};
use egui::{Context, Id, Key, KeyboardShortcut, Modifiers, Role, Sense, Ui, WidgetInfo, vec2};

/// The shortcut help dialog's title, also its accessible name.
pub const HELP_TITLE: &str = "Review keyboard shortcuts";

/// The action that opens the tour, in the empty window and shortcut help.
pub const TOUR: &str = "Take the tour";

const HELP_DESCRIPTION: &str = "Use Review to read, check tasks and leave feedback. Type in Edit to change the Markdown. Comment and label act on the selected text or the current block.";

/// A help row's keys: table shortcuts, a run of them, or keys the text editor reads as
/// it types, each alternative a sequence.
enum Keys {
    Any(&'static [KeyboardShortcut]),
    Run(KeyboardShortcut, KeyboardShortcut),
    Typed(&'static [&'static [&'static str]]),
}

impl Keys {
    /// The alternatives, each the keys pressed one after another.
    fn caps(&self) -> Vec<Vec<String>> {
        match self {
            Self::Any(shortcuts) => shortcuts.iter().map(|s| vec![label(s)]).collect(),
            Self::Run(first, last) => {
                vec![vec![format!("{}\u{2013}{}", label(first), label(last))]]
            }
            Self::Typed(typed) => typed
                .iter()
                .map(|keys| keys.iter().map(|&k| k.to_owned()).collect())
                .collect(),
        }
    }
}

/// Shortcut help: each scope's keys and what they do.
const HELP: &[(&str, &[(Keys, &str)])] = &[
    (
        "Review document",
        &[
            (
                Keys::Any(&[NEXT_BLOCK, PREVIOUS_BLOCK]),
                "Next / previous block",
            ),
            (
                Keys::Any(&[TOGGLE_TASK]),
                "Check or uncheck the current task and save",
            ),
            (
                Keys::Any(&[NEXT_ITEM, PREVIOUS_ITEM]),
                "Next / previous review item",
            ),
            (
                Keys::Any(&[NEXT_SENTENCE, PREVIOUS_SENTENCE]),
                "Select the next / previous sentence, from the caret or the current block",
            ),
            (
                Keys::Any(&[COMMENT]),
                "Comment on selection, otherwise the current block; C also works",
            ),
            (
                Keys::Any(&[LABEL[0]]),
                "Label selection, otherwise the current block; L also works",
            ),
            (
                Keys::Any(&[READING_FOCUS]),
                "Toggle reading focus (keep one line still and fade the rest)",
            ),
            (
                Keys::Any(&[NEXT_LINE, PREVIOUS_LINE]),
                "Next / previous line in reading focus",
            ),
            (
                Keys::Any(&[BACK, FORWARD]),
                "Go back / forward through heading and link jumps",
            ),
            (Keys::Any(&[HELP_KEY]), "Open / close these shortcuts"),
            (
                Keys::Any(&[FIND]),
                "Find in the document; Enter / Shift+Enter for the next / previous match; the same keys in find or Escape close it",
            ),
            (
                Keys::Any(&[FIND_NEXT, FIND_PREVIOUS]),
                "Next / previous match while find is open",
            ),
            (
                Keys::Any(&[UNDO, REDO]),
                "Undo / redo a saved Review action, outside text fields",
            ),
        ],
    ),
    (
        "Focused comment card",
        &[(Keys::Any(&[REPLY]), "Reply to the focused comment thread")],
    ),
    (
        "Comment composer",
        &[
            (
                Keys::Any(&[SAVE_COMMENT]),
                "Save the comment or reply being edited",
            ),
            (
                Keys::Typed(&[&["Escape"]]),
                "Cancel editing the comment or reply",
            ),
        ],
    ),
    (
        "Review selection",
        &[
            (
                Keys::Any(&[LABEL[1]]),
                "Label selection, otherwise current block in Review",
            ),
            (
                Keys::Any(&CONTEXT_MENU),
                "Open the Review context menu to add a comment",
            ),
            (
                Keys::Any(&[COPY_MARKDOWN]),
                "Copy the selection's Markdown source, in Review and the previews",
            ),
        ],
    ),
    (
        "Quick labels",
        &[(
            Keys::Run(LABEL_NUMBERS[0], LABEL_NUMBERS[3]),
            "Apply the numbered label",
        )],
    ),
    (
        "Edit source",
        &[
            (
                Keys::Typed(&[&["Tab"], &["Shift + Tab"]]),
                "Indent or outdent the line; a list item nests",
            ),
            (
                Keys::Any(&[INDENT, OUTDENT]),
                "Indent / outdent the line, as Tab / Shift+Tab do",
            ),
            (
                Keys::Typed(&[&["Enter"]]),
                "Continue a list or quote on the next line",
            ),
            (
                Keys::Typed(&[&["Backspace"]]),
                "Right after a list or quote marker, remove it",
            ),
            (
                Keys::Any(&[FIND]),
                "Find and replace in the source; the same keys in find or Escape close it",
            ),
            (
                Keys::Any(&[REPLACE]),
                "Find and replace, starting at Replace",
            ),
            (
                Keys::Any(&[FIND_NEXT, FIND_PREVIOUS]),
                "Next / previous match while find is open",
            ),
            (
                Keys::Typed(&[&["Esc", "Tab"]]),
                "Move focus out of the source editor",
            ),
        ],
    ),
    (
        "Global",
        &[
            (Keys::Any(&[OPEN]), "Open Markdown files in new tabs"),
            (Keys::Any(&[REOPEN_TAB]), "Reopen the last closed tab"),
            (
                Keys::Any(&[GO_TO_HEADING]),
                "Go to a heading in Review or Edit",
            ),
            (
                Keys::Any(&[DISTRACTION_FREE]),
                "Hide / show the header, sidebar and key hints",
            ),
            (
                Keys::Any(&[COPY_CLEAN]),
                "Copy clean Markdown (Proposed result, or Original in its preview)",
            ),
            (Keys::Any(&[SWITCH_MODE]), "Switch between Review and Edit"),
            (Keys::Any(&[SAVE]), "Save the document"),
            (
                Keys::Any(&[TEXT_BIGGER[0], TEXT_SMALLER]),
                "Make the document text bigger / smaller",
            ),
            (
                Keys::Any(&[TEXT_DEFAULT]),
                "Return the document text to its default size",
            ),
            (
                Keys::Any(&[CLOSE_TAB]),
                "Close the active document, or the window when none is open",
            ),
            (Keys::Any(&[QUIT]), "Save unsaved changes and quit Readback"),
            (
                Keys::Any(&[NEXT_TAB[0], PREVIOUS_TAB[0]]),
                "Next / previous tab",
            ),
            (
                Keys::Any(&[NEXT_TAB[1], PREVIOUS_TAB[1]]),
                "Next / previous tab",
            ),
            (Keys::Run(GO_TO_TAB[0], GO_TO_TAB[7]), "Go to that tab"),
            (Keys::Any(&[GO_TO_TAB[8]]), "Go to the last tab"),
            (
                Keys::Typed(&[&["Escape"]]),
                "Close shortcut help or the current menu / dialog",
            ),
        ],
    ),
];

/// The strip's groups: keys, then what they do. Review's single-letter keys type
/// text in Edit, so Edit lists only its own keys.
const REVIEW_STRIP: &[(&str, &[KeyboardShortcut])] = &[
    ("block", &[PREVIOUS_BLOCK, NEXT_BLOCK]),
    ("review item", &[PREVIOUS_ITEM, NEXT_ITEM]),
    ("comment", &[COMMENT]),
    ("label", &[LABEL[0]]),
    ("focus", &[READING_FOCUS]),
    ("find", &[FIND]),
    ("edit", &[SWITCH_MODE]),
    ("all keys", &[HELP_KEY]),
];
const EDIT_STRIP: &[(&str, &[KeyboardShortcut])] = &[("find", &[FIND]), ("review", &[SWITCH_MODE])];

fn help_id() -> Id {
    Id::NULL.with("readback-shortcut-help")
}

/// Whether the reviewer asked for key hints: the strip, and keys beside actions.
pub fn hints_enabled(ctx: &Context) -> bool {
    crate::preferences::get(ctx).key_hints
}

/// The header's keyboard button: opens and closes shortcut help, which holds the key
/// hints switch.
pub fn button(ui: &mut Ui) {
    let open = ui::is_open(ui.ctx(), help_id());
    let trigger = ui.add(Button::icon_only(Icon::Keyboard, "Keyboard shortcuts").open(open));
    if ui::key_tooltip(trigger, "Keyboard shortcuts", &label(&HELP_KEY)).clicked() {
        ui::toggle(ui.ctx(), help_id());
    }
}

/// `?` opens and closes shortcut help in Review, outside text fields and other dialogs;
/// then the dialog, which closes with the last document. True when help asks for the tour.
pub fn help(ctx: &Context, mode: Option<Mode>) -> bool {
    let mut tour = false;
    let open = ui::is_open(ctx, help_id());
    let typing = ctx.text_edit_focused() && !open;
    let other_dialog = !open && ctx.memory(|m| m.top_modal_layer()).is_some();
    // `?` takes Shift on most layouts.
    if mode == Some(Mode::Review)
        && !typing
        && !other_dialog
        && ctx.input_mut(|i| i.consume_shortcut(&HELP_KEY))
    {
        ui::toggle(ctx, help_id());
    }
    ui::dialog(
        ctx,
        help_id(),
        mode.is_some() && ui::is_open(ctx, help_id()),
        (ui::ModalKind::ShortcutHelp, HELP_TITLE),
        |ui, overlay| help_body(ui, overlay, &mut tour),
    );
    tour
}

fn help_body(ui: &mut Ui, overlay: &mut ui::Overlay, tour: &mut bool) {
    let p = Palette::current(ui.ctx());
    ui.horizontal(|ui| {
        ui::title(ui, HELP_TITLE);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let close = ui.add(Button::icon_only(Icon::X, "Close").small());
            if ui::key_tooltip(close, "Close", "Esc").clicked() {
                overlay.close = true;
            }
            if ui.add(Button::new(TOUR).small()).clicked() {
                *tour = true;
                overlay.close = true;
            }
        });
    });
    ui.add_space(space::S2);
    let on = hints_enabled(ui.ctx());
    if ui::switch_row(ui, "Show key hints", on).clicked() {
        crate::preferences::update(ui.ctx(), |p| p.key_hints = !on);
    }
    ui.add_space(space::S2);
    let (filter, reset) = help_search(ui, overlay.opened);
    ui.add_space(space::S4);
    ui.spacing_mut().scroll = panel_scroll();
    let mut list = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if reset {
        list = list.vertical_scroll_offset(0.0);
    }
    list.show(ui, |ui| help_results(ui, p, &filter));
}

/// The filter belongs to this opening of the dialog. Changing it also resets the list.
fn help_search(ui: &mut Ui, opened: bool) -> (String, bool) {
    let id = help_id().with("search");
    let mut query = ui
        .data_mut(|d| d.remove_temp::<String>(id))
        .unwrap_or_default();
    if opened {
        query.clear();
    }
    // Escape clears a filter first. An empty filter leaves Escape to the dialog.
    let clear = !query.is_empty() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    if clear {
        query.clear();
    }
    let edit = egui::TextEdit::singleline(&mut query)
        .id(id)
        .hint_text("Search by action or key");
    let field = ui::text_field(ui, edit, ui.available_width(), false);
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label("Search shortcuts"));
    if opened || clear {
        field.request_focus();
    }
    let filter = query.trim().to_lowercase();
    ui.data_mut(|d| d.insert_temp(id, query));
    (filter, opened || clear || field.changed())
}

fn help_results(ui: &mut Ui, p: &Palette, filter: &str) {
    if filter.is_empty() {
        ui::paragraph(ui, HELP_DESCRIPTION, p.text_secondary);
        ui::paragraph(
            ui,
            concat!("Readback Desktop ", env!("CARGO_PKG_VERSION")),
            p.text_secondary,
        );
    }
    let chord = searchable_key(filter);
    let mut found = false;
    for (scope, rows) in HELP {
        let mut heading = true;
        for (keys, action) in *rows {
            let caps = keys.caps();
            let matches = filter.is_empty()
                || action.to_lowercase().contains(filter)
                || (!chord.is_empty()
                    && caps
                        .iter()
                        .any(|sequence| searchable_key(&sequence.join(" ")).contains(&chord)));
            if !matches {
                continue;
            }
            if heading {
                ui.add_space(space::S5);
                ui::Text::of(scope, text::MD, weight::SEMIBOLD, p.text).show(ui);
                ui.add_space(space::S2);
                ui::rule(ui, ui.available_width(), p.border_muted);
                heading = false;
            }
            help_row(ui, p, &caps, action);
            found = true;
        }
    }
    if !found {
        ui::Text::body("No matching shortcuts", p.text_muted)
            .role(Role::Status)
            .show(ui);
    }
}

/// Match a typed chord against its displayed symbols or its modifier names.
fn searchable_key(keys: &str) -> String {
    keys.to_lowercase()
        .replace('⌘', "cmd")
        .replace("command", "cmd")
        .replace('⌃', "ctrl")
        .replace("control", "ctrl")
        .replace('⌥', "alt")
        .replace("option", "alt")
        .replace('⇧', "shift")
        .replace('↵', "enter")
        .replace("escape", "esc")
        .replace([' ', '+'], "")
}

/// Action on the left and key caps on the right. Assistive technology reads
/// alternatives "a / b" and a sequence "a, then b".
fn help_row(ui: &mut Ui, p: &Palette, keys: &[Vec<String>], action: &str) {
    let width = ui.available_width() - HELP_KEYS_WIDTH - space::S4;
    let action_galley = ui::Text::body(action, p.text_secondary)
        .wrap(width)
        .galley(ui);
    ui.add_space(space::S2);
    let row = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(space::S4, 0.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, action_galley.size().y), Sense::hover());
        ui.painter()
            .galley(rect.min, action_galley, p.text_secondary);
        ui.allocate_ui_with_layout(
            vec2(HELP_KEYS_WIDTH, 0.0),
            egui::Layout::right_to_left(egui::Align::Center).with_main_wrap(true),
            |ui| {
                ui.set_width(HELP_KEYS_WIDTH);
                ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
                for (i, alternative) in keys.iter().rev().enumerate() {
                    if i > 0 {
                        ui::Text::of("/", text::SM, weight::REGULAR, p.text_muted).show(ui);
                    }
                    for (j, key) in alternative.iter().rev().enumerate() {
                        if j > 0 {
                            ui::Text::of("then", text::SM, weight::REGULAR, p.text_muted).show(ui);
                        }
                        ui::kbd(ui, key);
                    }
                }
            },
        );
    });
    let keys: Vec<String> = keys
        .iter()
        .map(|sequence| sequence.join(", then "))
        .collect();
    let label = format!("{}: {action}", keys.join(" / "));
    row.response
        .widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    ui.add_space(space::S2);
}

/// The strip of the current mode's main shortcuts, shown while key hints are on.
pub fn strip(ui: &mut Ui, mode: Mode) {
    let p = Palette::current(ui.ctx());
    let groups = match mode {
        Mode::Review => REVIEW_STRIP,
        Mode::Edit => EDIT_STRIP,
    };
    let per_row = if ui.available_width() < KEY_HINTS_ONE_ROW {
        4
    } else {
        groups.len()
    };
    let rows = groups.chunks(per_row);
    egui::Panel::bottom("shortcut-strip")
        .exact_size(STATUS_BAR * rows.len() as f32)
        .frame(ui::bar(p.surface_subtle, p.border_muted, space::S5, 0.0))
        .show(ui, |ui| {
            ui::part(ui, (Role::Group, "Key hints"), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in rows {
                    hint_row(ui, p, row);
                }
            });
        });
}

fn hint_row(ui: &mut Ui, p: &Palette, row: &[(&str, &[KeyboardShortcut])]) {
    let size = vec2(ui.available_width(), STATUS_BAR);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.spacing_mut().item_spacing.x = space::S6;
        for (does, caps) in row {
            let labels: Vec<_> = caps.iter().map(label).collect();
            let name = format!("{} {does}", labels.join(" "));
            ui::part(ui, (Role::Group, &name), |ui| {
                ui.spacing_mut().item_spacing.x = space::S2;
                for key in labels {
                    ui::kbd(ui, &key);
                }
                ui::Text::of(does, text::XS, weight::REGULAR, p.text_muted).show(ui);
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_search_accepts_symbols_and_modifier_names() {
        for (shown, typed) in [
            ("Ctrl+Shift+Tab", "control shift tab"),
            ("⌘↵", "Command + Enter"),
            ("⌥⌘F", "Option Cmd F"),
            ("Esc", "Escape"),
        ] {
            assert_eq!(searchable_key(shown), searchable_key(typed));
        }
    }
}
