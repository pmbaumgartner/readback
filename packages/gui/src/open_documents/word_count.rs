//! Word counts for a tab's current revision and its suggestion previews.
use super::Tab;
use readback_core::{
    Projection, ReviewDocument,
    mdast::{self, Kind, Node},
};
use std::sync::{Arc, mpsc};

impl Tab {
    pub(crate) fn latest_word_counts(&mut self, ctx: &egui::Context) -> Option<Counts> {
        self.word_counts
            .latest(ctx, self.doc.revision(), &self.review.session.parsed)
    }

    pub(crate) fn word_counts(&mut self) -> Counts {
        self.word_counts
            .now(self.doc.revision(), &self.review.session.parsed)
    }
}

/// The words the Original and the Proposed result draw; the same with no suggestion.
#[derive(Clone, Copy)]
pub(crate) struct Counts {
    pub(crate) original: usize,
    pub(crate) proposed: usize,
    pub(crate) suggestions: bool,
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
pub(super) struct WordCounts {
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
}
