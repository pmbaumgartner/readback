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
use readback_core::{
    Projection, ReviewDocument,
    mdast::{self, Kind, Node},
};
use std::sync::{Arc, mpsc};

/// The reading speed the reading time assumes, in words a minute.
const WORDS_PER_MINUTE: usize = 230;

const NAME: &str = "Word count";

/// The words the Original and the Proposed result draw; the same with no suggestion.
#[derive(Clone, Copy)]
pub(crate) struct Counts {
    original: usize,
    proposed: usize,
    suggestions: bool,
}

impl Counts {
    fn of(doc: &ReviewDocument) -> Self {
        // With no suggestions, Review has already parsed exactly what we count.
        if doc
            .clean
            .marks
            .iter()
            .all(|m| m.kind == readback_core::MarkKind::Highlight)
        {
            let words = block_words(&doc.mdast);
            return Self {
                original: words,
                proposed: words,
                suggestions: false,
            };
        }
        let original = doc.clean.project(Projection::Original).text;
        let proposed = doc.clean.project(Projection::Proposed).text;
        let original_words = drawn_words(&original);
        let suggestions = original != proposed;
        Self {
            original: original_words,
            proposed: if suggestions {
                drawn_words(&proposed)
            } else {
                original_words
            },
            suggestions,
        }
    }
}

/// A tab's word counts: the last revision counted, which the header keeps showing while a
/// newer one is counted on a thread of its own, so counting never holds up a frame.
#[derive(Default)]
pub(crate) struct WordCounts {
    current: Option<(u64, Counts)>,
    pending: Option<(u64, mpsc::Receiver<Counts>)>,
}

impl WordCounts {
    /// Take the pending count once it has arrived, or once it never will.
    fn poll(&mut self) {
        let Some((at, pending)) = &self.pending else {
            return;
        };
        match pending.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Ok(counts) => self.current = Some((*at, counts)),
            Err(mpsc::TryRecvError::Disconnected) => {}
        }
        self.pending = None;
    }

    /// The counts of the document at `revision`, counted here if they are not yet.
    fn now(&mut self, revision: u64, doc: &ReviewDocument) -> Counts {
        self.poll();
        match self.current {
            Some((at, counts)) if at == revision => counts,
            _ => {
                let counts = Counts::of(doc);
                self.current = Some((revision, counts));
                self.pending = None;
                counts
            }
        }
    }

    /// The latest counts, none before the first: `doc` at `revision` is counted on a
    /// thread that repaints `ctx` when done, or here if no thread starts.
    fn latest(
        &mut self,
        ctx: &egui::Context,
        revision: u64,
        doc: &Arc<ReviewDocument>,
    ) -> Option<Counts> {
        self.poll();
        let counted = self.current.is_some_and(|(at, _)| at == revision);
        let counting = self.pending.as_ref().is_some_and(|(at, _)| *at == revision);
        if !counted && !counting {
            let (done, pending) = mpsc::channel();
            let (source, ctx) = (Arc::clone(doc), ctx.clone());
            let spawned = std::thread::Builder::new()
                .name("readback-words".into())
                .spawn(move || {
                    // A newer revision drops the receiver; its count is not wanted.
                    let _ = done.send(Counts::of(&source));
                    ctx.request_repaint();
                });
            match spawned {
                Ok(_) => self.pending = Some((revision, pending)),
                Err(e) => {
                    log::warn!("Could not count words in the background: {e}");
                    return Some(self.now(revision, doc));
                }
            }
        }
        self.current.map(|(_, counts)| counts)
    }
}

/// How many words Review draws for `markdown`, as the suggestion previews draw a
/// projection: the words in each run of text it lays out. List markers, checkboxes,
/// footnote definitions' numbers, frontmatter and the images a paragraph holds alone are
/// drawn, but not as text.
fn drawn_words(markdown: &str) -> usize {
    // Review shows text the parser fails on as its source.
    mdast::parse(markdown).map_or_else(|| count(markdown), |tree| block_words(&tree))
}

/// The words in `text`, drawn as one run.
fn count(text: &str) -> usize {
    crate::words::words(text).count()
}

/// The words a block draws, each of its runs counted whole, as Review lays them out.
fn block_words(n: &Node) -> usize {
    let run = |nodes: &[Node]| {
        let mut text = String::new();
        for n in nodes {
            inline_text(n, &mut text);
        }
        count(&text)
    };
    let children = || n.children.iter().map(block_words).sum::<usize>();
    match &n.kind {
        Kind::Paragraph if only_images(n) => 0,
        Kind::Paragraph | Kind::Heading { .. } => run(&n.children),
        Kind::Code { value, .. } => count(value),
        Kind::Html { value, .. } => count(&value.replace('\n', " ")),
        Kind::Alert { kind } => count(kind.title()) + children(),
        Kind::Table { .. } => (n.children.iter())
            .flat_map(|row| &row.children)
            .map(|cell| run(&cell.children))
            .sum(),
        _ => children(),
    }
}

/// Whether a paragraph holds only images, which Review draws as images of their own.
fn only_images(n: &Node) -> bool {
    !n.children.is_empty()
        && n.children.iter().all(|c| match &c.kind {
            Kind::Image { .. } => true,
            Kind::Text { value } => value.trim().is_empty(),
            _ => false,
        })
}

/// Append the text an inline node draws: line breaks in text as spaces, an image as its
/// placeholder, a footnote reference as its number.
fn inline_text(n: &Node, out: &mut String) {
    match &n.kind {
        Kind::Text { value } | Kind::InlineCode { value } | Kind::Html { value, .. } => {
            out.push_str(&value.replace('\n', " "));
        }
        Kind::Break => out.push('\n'),
        Kind::Image { alt, .. } => out.push_str(&format!("[image: {alt}]")),
        // Its number: any digits join the words beside them alike.
        Kind::FootnoteReference { .. } => out.push('1'),
        _ => {
            for c in &n.children {
                inline_text(c, out);
            }
        }
    }
}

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
    let counts = tab
        .word_counts
        .latest(ctx, tab.doc.revision(), &tab.review.session.parsed)?;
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
        let counts = tab
            .word_counts
            .now(tab.doc.revision(), &tab.review.session.parsed);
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
    fn counts_the_text_review_draws() {
        let markdown = "---\ntitle: Not drawn\n---\n\n# Title\n\n> [!NOTE]\n> Body\n\n\
            ![alone here](missing.png)\n\n\
            An ![alt text](x.png) inline, foo**bar** and `x`y, see[^n].\n\n\
            3. Three\n4. Four\n\n[^n]: Defined.\n";
        // Title; Note, Body; An, image, alt, text, inline, foobar, and, xy, see1; Three,
        // Four; Defined.
        assert_eq!(drawn_words(markdown), 15);
    }

    #[test]
    fn counts_read_with_their_unit_and_sign() {
        assert_eq!(words(1), "1 word");
        assert_eq!(words(1234567), "1,234,567 words");
        assert_eq!(difference(1300, 1090), "\u{2212}210 words");
        assert_eq!(difference(8, 10), "+2 words");
        assert_eq!(reading_time(WORDS_PER_MINUTE + 1), "2 min read");
    }
}
