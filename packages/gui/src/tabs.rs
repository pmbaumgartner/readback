//! The open documents: the sidebar's list, and the keys that move between and close tabs.
use crate::bindings::{CLOSE_TAB, GO_TO_TAB, NEXT_TAB, PREVIOUS_TAB, consume_exact};
use crate::{
    document::SaveState,
    icons::Icon,
    open_documents::{OpenDocuments, Tab},
    theme::{CONTROL, Palette, Tone, WAITING_BUBBLE, space, text, weight},
    ui::{self, Button},
};
use egui::{Color32, Role, Sense, Ui, pos2, vec2};

/// What the reviewer asked of the tabs.
pub(crate) enum TabAction {
    Activate(usize),
    Close(usize),
}

/// A tab's save state, when it is worth showing, and whether it needs attention.
fn status(tab: &Tab) -> Option<(&'static str, bool)> {
    let state = tab.doc.state();
    let label = match state {
        SaveState::Saved if tab.external_changed => return Some(("changed on disk", true)),
        SaveState::Saved => return None,
        SaveState::Saving => "saving",
        SaveState::Failed => "error",
        SaveState::Changed => "changed",
        SaveState::Conflict => "conflict",
        SaveState::Paused => "paused",
    };
    Some((label, state.needs_attention()))
}

fn waiting_on_reviewer(tab: &Tab) -> usize {
    if tab.review_approved() {
        0
    } else {
        tab.review.waiting_on_reviewer().count()
    }
}

/// The parent folder's name, shown when two open documents share a file name.
fn folder(tab: &Tab) -> String {
    tab.path().parent().map_or_else(String::new, ui::file_name)
}

/// The open documents, one row each with its state, waiting count and close button. A
/// row's accessible name carries its save state's word, and its description the count.
pub(crate) fn list(ui: &mut Ui, open_documents: &OpenDocuments, p: &Palette) -> Option<TabAction> {
    let mut action = None;
    let names: Vec<String> = open_documents.tabs().iter().map(Tab::name).collect();
    for (i, tab) in open_documents.tabs().iter().enumerate() {
        let name = &names[i];
        let shared = names.iter().filter(|n| *n == name).count() > 1;
        let label = if shared {
            format!("{name} — {}", folder(tab))
        } else {
            name.clone()
        };
        let active = open_documents.active_index() == Some(i);
        let waiting = waiting_on_reviewer(tab);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), CONTROL), Sense::hover());
        let close_size = vec2(CONTROL, CONTROL);
        let close_rect =
            egui::Rect::from_min_size(pos2(row.max.x - CONTROL, row.min.y), close_size);
        let tab_rect = egui::Rect::from_min_max(row.min, pos2(close_rect.min.x, row.max.y));
        let name = match status(tab) {
            Some((word, _)) => format!("{label}, {word}"),
            None => label.clone(),
        };
        let id = egui::Id::NULL.with(("tab", tab.path()));
        let (response, ink) = ui::nav_row(ui, id, (row, tab_rect), (Role::Tab, &name), active);
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_selected(active);
            if waiting > 0 {
                node.set_description(format!("{waiting} waiting on you"));
            }
        });
        if response
            .on_hover_text(tab.path().display().to_string())
            .clicked()
        {
            action = Some(TabAction::Activate(i));
        }
        paint_row(ui, p, tab, (tab_rect, ink, shared));
        let mut close = ui.new_child(egui::UiBuilder::new().max_rect(close_rect));
        let name = format!("Close {label}");
        let button = close.add(Button::icon_only(Icon::X, &name).small());
        if ui::tooltip(button, &name).clicked() {
            action = Some(TabAction::Close(i));
        }
    }
    action
}

/// A row's name (and folder, for a shared name), save-state dot and waiting count.
fn paint_row(ui: &Ui, p: &Palette, tab: &Tab, (rect, ink, shared): (egui::Rect, Color32, bool)) {
    let painter = ui.painter();
    let mut right = rect.max.x - space::S4;
    let count = waiting_on_reviewer(tab);
    if count > 0 {
        let tone = p.tone(Tone::Comment);
        let number =
            ui::Text::of(&count.to_string(), text::SM, weight::SEMIBOLD, tone.ink).galley(ui);
        right -= number.size().x;
        painter.galley(
            pos2(right, rect.center().y - number.size().y / 2.0),
            number,
            tone.ink,
        );
        right -= space::S2 + WAITING_BUBBLE.x / 2.0;
        ui::waiting_mark(ui, pos2(right, rect.center().y), tone.tone);
        right -= WAITING_BUBBLE.x / 2.0 + space::S4;
    }
    // Always in place, so the name never shifts as saves come and go.
    let dot = ui::Text::of("●", text::MD, weight::REGULAR, p.text_secondary).galley(ui);
    right -= dot.size().x;
    if let Some((_, attention)) = status(tab) {
        let color = if attention {
            p.tone(Tone::Warning).tone
        } else {
            p.text_secondary
        };
        painter.galley(
            pos2(right, rect.center().y - dot.size().y / 2.0),
            dot,
            color,
        );
    }
    right -= space::S4;
    let left = rect.min.x + space::S4;
    let mut name = ui::Text::of(&tab.name(), text::MD, weight::REGULAR, ink);
    if shared {
        name = name.span(
            &format!(" — {}", folder(tab)),
            weight::REGULAR,
            p.text_muted,
        );
    }
    let galley = name.truncate((right - left).max(0.0)).galley(ui);
    painter.galley(
        pos2(left, rect.center().y - galley.size().y / 2.0),
        galley,
        ink,
    );
}

/// Ctrl+Tab and Cmd+Shift+] or [ cycle tabs, Cmd+1 to 8 pick one, Cmd+9 the last, and Cmd+W
/// closes the active one.
pub(crate) fn keys(ui: &Ui, open_documents: &OpenDocuments) -> Option<TabAction> {
    let n = open_documents.tabs().len();
    let active = open_documents.active_index()?;
    ui.input_mut(|i| {
        if i.consume_shortcut(&CLOSE_TAB) {
            return Some(TabAction::Close(active));
        }
        // Exactly: Ctrl+Tab would otherwise take Ctrl+Shift+Tab too.
        if NEXT_TAB.iter().any(|&s| consume_exact(i, s)) {
            return Some(TabAction::Activate((active + 1) % n));
        }
        if PREVIOUS_TAB.iter().any(|&s| consume_exact(i, s)) {
            return Some(TabAction::Activate((active + n - 1) % n));
        }
        let picked = GO_TO_TAB.iter().position(|s| i.consume_shortcut(s))?;
        let index = if picked == 8 { n - 1 } else { picked };
        (index < n).then_some(TabAction::Activate(index))
    })
}
