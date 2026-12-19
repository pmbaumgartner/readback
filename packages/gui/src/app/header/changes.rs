//! A read-only list of incoming changes. Opening it never settles a draft or
//! sends a message. Jumps go through the same navigator as the document.
use crate::{
    open_documents::{Surface, Tab},
    review::{
        navigation::Command,
        round::{Entry, Kind},
    },
    theme::{self, Palette, Tone, space},
    ui::{self, Button, Variant},
};
use egui::{Id, Ui};
use readback_core::ReviewDocument;

fn summary(entries: &[Entry]) -> String {
    [
        (Kind::Suggestion, "suggestion", "suggestions"),
        (Kind::Reply, "reply", "replies"),
        (Kind::Question, "question", "questions"),
        (Kind::Direct, "direct edit", "direct edits"),
    ]
    .into_iter()
    .filter_map(|(kind, one, many)| {
        let n = entries.iter().filter(|entry| entry.kind == kind).count();
        (n > 0).then(|| format!("{} {}", n, if n == 1 { one } else { many }))
    })
    .collect::<Vec<_>>()
    .join(" · ")
}

/// Return the count shown in the header, zero when the button is absent.
pub(super) fn button(ui: &mut Ui, tab: &mut Tab, fallback: usize, compact: bool) -> usize {
    if !matches!(tab.surface, Surface::Review) {
        return 0;
    }
    let recent = tab.changes_since_handoff().filter(|r| !r.is_empty());
    let count = recent.map_or(fallback, <[Entry]>::len);
    if count == 0 {
        return 0;
    }
    let id = Id::NULL.with("review-changes").with(tab.path());
    let name = "Review changes";
    let title = if recent.is_some() {
        "Since your last handoff"
    } else {
        "Waiting on you"
    };
    let label = if compact {
        name.to_string()
    } else {
        format!("{name} · {count}")
    };
    let trigger = ui.add(
        Button::new(&label)
            .name(name)
            .variant(Variant::Default)
            .open(ui::is_open(ui.ctx(), id)),
    );
    let trigger = ui::tooltip(trigger, title);
    let command = ui::Anchored::popover(id, title)
        .width(theme::DIALOG_WIDTH)
        .show(&trigger, |ui, overlay| {
            ui::title(ui, title);
            let doc = &tab.review.session.parsed;
            let waiting;
            let entries = match recent {
                Some(entries) => entries,
                None => {
                    waiting = tab
                        .review
                        .waiting_on_reviewer()
                        .map(|i| Entry::waiting(i, &doc.items[i]))
                        .collect::<Vec<_>>();
                    &waiting
                }
            };
            let command = list(ui, doc, entries, overlay.opened)?;
            overlay.close = true;
            Some(command)
        });
    if let Some(command) = command.flatten() {
        tab.review.nav.request(command);
    }
    count
}

fn list(ui: &mut Ui, doc: &ReviewDocument, entries: &[Entry], opened: bool) -> Option<Command> {
    let p = Palette::current(ui.ctx());
    ui::paragraph(ui, &summary(entries), p.text_secondary);
    if entries.iter().any(|e| e.kind == Kind::Direct) {
        ui::paragraph(
            ui,
            "Text changed on disk outside suggestions.",
            p.tone(Tone::Warning).ink,
        );
    }
    ui.add_space(space::S3);
    let mut selected = None;
    egui::ScrollArea::vertical()
        .min_scrolled_height(theme::CONTROL)
        .max_height(
            ui.available_height()
                .min(ui.ctx().content_rect().height() * theme::DIALOG_HEIGHT),
        )
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for (index, entry) in entries.iter().enumerate() {
                if index > 0 {
                    ui.add_space(space::S3);
                    ui::rule(ui, ui.available_width(), p.border_muted);
                    ui.add_space(space::S3);
                }
                let kind = match entry.kind {
                    Kind::Suggestion => "Suggestion",
                    Kind::Reply => "Reply",
                    Kind::Question => "Question",
                    Kind::Direct => "Direct edit",
                };
                let section = doc
                    .section_at(entry.at)
                    .filter(|s| s.level > 0)
                    .map_or("Document", |s| &s.title);
                ui::paragraph(ui, &format!("{kind} · {section}"), p.text_secondary);
                ui::paragraph(ui, &entry.detail, p.text);
                let label = if index == 0 {
                    "Review first change".into()
                } else {
                    format!("Review change {}", index + 1)
                };
                let response = ui.add(Button::new(&label).small());
                if index == 0 && opened {
                    response.request_focus();
                }
                if response.clicked() {
                    selected = Some(entry.target);
                }
            }
        });
    selected
}
