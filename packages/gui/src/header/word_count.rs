//! The header's word count: the words the view draws, as a button that opens a popover
//! with how many words the document draws and how long
//! it takes to read; with suggestions pending, the Original's and the Proposed result's
//! counts and the difference; with a selection, the selection's.
use crate::{
    icons::Icon,
    open_documents::Tab,
    theme::{Palette, space, text, weight},
    ui::{self, Button},
};
use egui::{Id, Ui};
use readback_core::Projection;

/// The reading speed the reading time assumes, in words a minute.
const WORDS_PER_MINUTE: usize = 230;

const NAME: &str = "Word count";

/// "1 word", "1,234 words".
fn words(n: usize) -> String {
    let digits = n.to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let unit = if n == 1 { "word" } else { "words" };
    format!("{grouped} {unit}")
}

/// "+12 words", "−210 words" or "No change".
fn difference(from: usize, to: usize) -> String {
    match to.cmp(&from) {
        std::cmp::Ordering::Equal => "No change".to_owned(),
        std::cmp::Ordering::Greater => format!("+{}", words(to - from)),
        std::cmp::Ordering::Less => format!("\u{2212}{}", words(from - to)),
    }
}

/// "6 min read", at [`WORDS_PER_MINUTE`].
fn reading_time(words: usize) -> String {
    format!("{} min read", words.div_ceil(WORDS_PER_MINUTE))
}

/// The words the view draws, as the header's word count reads: the Proposed result's in
/// its preview, otherwise the Original's; none until the document is first counted.
fn label(ctx: &egui::Context, tab: &mut Tab) -> Option<String> {
    let counts = tab.latest_word_counts(ctx)?;
    Some(words(if tab.view() == Some(Projection::Proposed) {
        counts.proposed
    } else {
        counts.original
    }))
}

/// Draw the button and popover, returning the full label for header layout.
pub(super) fn button(ui: &mut Ui, tab: &mut Tab, icon_only: bool) -> Option<String> {
    let id = Id::NULL.with("word-count");
    let open = ui::is_open(ui.ctx(), id);
    let full = label(ui.ctx(), tab);
    let name = full
        .as_ref()
        .map_or_else(|| NAME.to_owned(), |l| format!("{NAME}: {l}"));
    let label = full.as_deref().unwrap_or(NAME);
    let button = if icon_only {
        Button::icon_only(Icon::Hash, NAME)
    } else {
        Button::new(label).variant(ui::Variant::Ghost).name(&name)
    };
    let trigger = ui.add(button.open(open));
    let trigger = ui::tooltip(trigger, NAME);
    ui::Anchored::popover(id, NAME).show(&trigger, |ui, overlay| {
        let p = Palette::current(ui.ctx());
        ui::Text::of(NAME, text::MD, weight::SEMIBOLD, p.text).show(ui);
        ui.add_space(space::S4);
        let counts = tab.word_counts();
        let mut rows: Vec<(&str, String, Option<String>)> = vec![];
        if let Some(n) = tab.shown_review().selection_words() {
            rows.push(("Selection", words(n), None));
        }
        if counts.suggestions {
            for (label, n) in [
                ("Original", counts.original),
                ("Proposed result", counts.proposed),
            ] {
                rows.push((label, words(n), Some(reading_time(n))));
            }
            rows.push((
                "Difference",
                difference(counts.original, counts.proposed),
                None,
            ));
        } else {
            let n = counts.original;
            rows.push(("Document", words(n), Some(reading_time(n))));
        }
        egui::Grid::new(id.with("rows"))
            .num_columns(3)
            .spacing(egui::vec2(space::S5, space::S4))
            .show(ui, |ui| {
                for (label, count, time) in rows {
                    ui::Text::of(label, text::MD, weight::REGULAR, p.text_secondary).show(ui);
                    ui::Text::of(&count, text::MD, weight::MEDIUM, p.text).show(ui);
                    if let Some(time) = time {
                        ui::Text::of(&time, text::MD, weight::REGULAR, p.text_secondary).show(ui);
                    }
                    ui.end_row();
                }
            });
        ui.add_space(space::S4);
        let keys = crate::shortcuts::label(&crate::shortcuts::COPY_CLEAN);
        if ui::menu_item(ui, "Copy clean Markdown", Some(&keys)).clicked() {
            super::copy_clean(ui.ctx(), tab);
            overlay.close = true;
        }
        if counts.suggestions {
            let view = super::view_label(Some(tab.copy_projection()));
            ui::paragraph(
                ui,
                &format!("Copies {view} without comments."),
                p.text_muted,
            );
        }
    });
    full
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_read_with_their_unit_and_sign() {
        assert_eq!(words(1), "1 word");
        assert_eq!(words(1234567), "1,234,567 words");
        assert_eq!(difference(1300, 1090), "\u{2212}210 words");
        assert_eq!(difference(8, 10), "+2 words");
        assert_eq!(reading_time(WORDS_PER_MINUTE + 1), "2 min read");
    }
}
