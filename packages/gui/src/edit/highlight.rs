//! Markdown and CriticMarkup coloring for the source editor, after markdown-source.css:
//! markers recede, weight carries structure, review markup takes Review's tones.
//! The colors come from the document's parse, the one Review draws: the tree of its clean
//! text, mapped back to the source, under the parts of its review markup. A line is
//! colored when it shows and kept until the text or the parse changes. Text edited since
//! the parse keeps the colors it had until the next parse arrives.
use super::spell::Spell;
use crate::{
    prose::Prose,
    theme::{Palette, Tone, face, stroke, weight},
    words::words,
};
use egui::{Color32, Stroke, TextFormat, text::LayoutJob};
use readback_core::{
    MarkupPart, ReviewDocument,
    mdast::{self, Kind, Node},
};
use std::{collections::HashMap, ops::Range, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub(super) enum Ink {
    #[default]
    Text,
    Secondary,
    Muted,
    Accent,
    Tone(Tone),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub(super) enum Fill {
    #[default]
    None,
    Code,
    Highlight,
    Tone(Tone),
}
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent text style flags"
)]
pub(super) struct Key {
    weight: u8,
    italic: bool,
    strike: bool,
    ink: Ink,
    fill: Fill,
    misspelled: bool,
    /// Prose that spellcheck reads.
    prose: bool,
}
const MARKER: Key = Key {
    weight: 0,
    italic: false,
    strike: false,
    ink: Ink::Muted,
    fill: Fill::None,
    misspelled: false,
    prose: false,
};
const PROSE: Key = Key {
    ink: Ink::Text,
    prose: true,
    ..MARKER
};

/// A line's styled runs: (byte length, key).
pub(crate) type Runs = Vec<(u32, Key)>;

struct Scanned {
    /// The line's length in bytes.
    len: usize,
    runs: Arc<Runs>,
    generation: u64,
}

/// What the text has changed by since the parse: at `at`, `removed` bytes of the parsed
/// text gave way to `inserted` bytes. Several edits count as one that spans them.
#[derive(Clone, Copy)]
struct Edited {
    at: usize,
    removed: usize,
    inserted: usize,
}

impl Edited {
    /// This edit and then another, made in the text this one left.
    fn then(self, next: Self) -> Self {
        let at = self.at.min(next.at);
        // Where the two end in the text between them.
        let end = (self.at + self.inserted).max(next.at + next.removed);
        Self {
            at,
            removed: end - self.inserted + self.removed - at,
            inserted: end - next.removed + next.inserted - at,
        }
    }
}

/// Colors lines from the document's parse, and keeps each line's runs while the text and
/// the parse stay as they are.
#[derive(Default)]
pub(super) struct Highlighter {
    /// The parse the colors come from. Before the first arrives the text is plain.
    parse: Option<Arc<ReviewDocument>>,
    /// What the text has changed by since the parse.
    edited: Option<Edited>,
    /// Lines' runs, by where each line starts.
    cache: HashMap<usize, Scanned>,
    /// Bumped by each frame; once the cache grows, entries the last frame did not use go.
    generation: u64,
    /// The text size jobs are set at.
    pub(crate) prose: Prose,
    spell: Spell,
}

struct Scan<'a> {
    out: Runs,
    spell: &'a mut Spell,
}
impl Scan<'_> {
    fn push(&mut self, len: usize, key: Key) {
        if len == 0 {
            return;
        }
        if let Some(last) = self.out.last_mut()
            && last.1 == key
        {
            last.0 += len as u32;
            return;
        }
        self.out.push((len as u32, key));
    }
    /// Prose: split misspelled words out.
    fn prose(&mut self, text: &str, key: Key) {
        if !key.prose {
            self.push(text.len(), key);
            return;
        }
        let mut at = 0;
        for word in words(text) {
            let (a, b) = (word.start, word.end);
            if !self.spell.correct(&text[a..b]) {
                self.push(a - at, key);
                self.push(
                    b - a,
                    Key {
                        misspelled: true,
                        ..key
                    },
                );
                at = b;
            }
        }
        self.push(text.len() - at, key);
    }
}

/// Colors the source bytes from `from` on of a parsed document.
struct Painter<'a> {
    parse: &'a ReviewDocument,
    from: usize,
    /// The clean text's bytes that those source bytes hold.
    clean: Range<usize>,
    keys: Vec<Key>,
}

impl Painter<'_> {
    /// Give the clean bytes `from..to` a key, where the source bytes hold them.
    fn fill(&mut self, (from, to): (usize, usize), key: Key) {
        let to_source = &self.parse.clean.to_source;
        for at in from.max(self.clean.start)..to.min(self.clean.end) {
            let byte = to_source.get(at).and_then(|s| s.checked_sub(self.from));
            if let Some(k) = byte.and_then(|i| self.keys.get_mut(i)) {
                *k = key;
            }
        }
    }

    /// Color a node and its children. What no node covers, such as a node's delimiters,
    /// a quote's markers or a fence, stays a marker.
    fn node(&mut self, n: &Node, mut key: Key) {
        let text = self.parse.clean.text.as_str();
        let (from, to) = n.span;
        match &n.kind {
            Kind::Frontmatter => return self.frontmatter(text, n.span),
            // A literal node's pieces are its own text: not the line breaks' indentation
            // or quote markers its span runs over.
            Kind::Text { .. } => {
                for piece in &n.pieces {
                    self.fill(piece.span, key);
                }
                for (backslash, _) in mdast::escapes(n, text) {
                    self.fill((backslash, backslash + 1), MARKER);
                }
                return;
            }
            Kind::InlineCode { .. } | Kind::Code { .. } => {
                let code = Key {
                    fill: Fill::Code,
                    prose: false,
                    ..key
                };
                for piece in &n.pieces {
                    self.fill(piece.span, code);
                }
                return;
            }
            Kind::Image { alt, .. } => {
                let start = from + 2;
                if text
                    .get(start..)
                    .is_some_and(|s| s.starts_with(alt.as_str()))
                {
                    let key = Key {
                        ink: Ink::Accent,
                        ..key
                    };
                    self.fill((start, start + alt.len()), key);
                }
                return;
            }
            Kind::FootnoteReference { .. } => {
                let key = Key {
                    ink: Ink::Accent,
                    prose: false,
                    ..key
                };
                return self.fill(n.span, key);
            }
            Kind::Heading { depth } => key.weight = if *depth >= 5 { 1 } else { 2 },
            Kind::Blockquote | Kind::Alert { .. } => key.ink = Ink::Secondary,
            Kind::Strong => key.weight = key.weight.max(1),
            Kind::Emphasis => key.italic = true,
            Kind::Delete => key.strike = true,
            Kind::Link { .. } => {
                // A bare URL is all link and no prose; a link's label is prose.
                let bare = n.children.first().is_some_and(|c| c.span.0 == from);
                key = if bare {
                    Key {
                        ink: Ink::Muted,
                        prose: false,
                        ..key
                    }
                } else {
                    Key {
                        ink: Ink::Accent,
                        ..key
                    }
                };
            }
            Kind::ListItem { checked: Some(_) } => {
                let body = n.children.first().map_or(to, |c| c.span.0);
                if let Some(i) = text.get(from..body).and_then(|s| s.find('[')) {
                    let key = Key {
                        ink: Ink::Accent,
                        ..Key::default()
                    };
                    self.fill((from + i, from + i + 3), key);
                }
            }
            _ => {}
        }
        let first = n.children.partition_point(|c| c.span.1 <= self.clean.start);
        for child in &n.children[first..] {
            if child.span.0 >= self.clean.end {
                break;
            }
            self.node(child, key);
        }
    }

    /// Frontmatter: its rules are markers, and each line's key stands apart from its value.
    fn frontmatter(&mut self, text: &str, (from, to): (usize, usize)) {
        // From the start of the first line the source bytes hold.
        let start = (text.get(from..self.clean.start.max(from).min(to)))
            .and_then(|above| above.rfind('\n'))
            .map_or(from, |i| from + i + 1);
        let mut at = start;
        for line in text.get(start..to).unwrap_or("").split_inclusive('\n') {
            if at >= self.clean.end {
                break;
            }
            let content = line.trim_end_matches(['\r', '\n']);
            if content.trim_start_matches('\u{feff}') != "---" {
                let colon = content.find(':').unwrap_or(0);
                let name = Key {
                    ink: Ink::Secondary,
                    ..Key::default()
                };
                self.fill((at, at + colon), name);
                self.fill((at + colon, at + content.len()), Key::default());
            }
            at += line.len();
        }
    }
}

/// The keys of the source bytes `source` of a parsed document: its Markdown, then its
/// review markup over that.
fn paint(parse: &ReviewDocument, source: Range<usize>) -> Vec<Key> {
    let to_source = &parse.clean.to_source;
    let clean = to_source.partition_point(|s| *s < source.start)
        ..to_source.partition_point(|s| *s < source.end);
    let mut painter = Painter {
        parse,
        from: source.start,
        clean,
        keys: vec![MARKER; source.len()],
    };
    painter.node(&parse.mdast, PROSE);
    let mut keys = painter.keys;
    let within = |byte: usize| byte.min(source.end).saturating_sub(source.start);
    let first = (parse.markup_parts).partition_point(|(r, _)| r.end <= source.start);
    for (range, part) in &parse.markup_parts[first..] {
        if range.start >= source.end {
            break;
        }
        let keys = &mut keys[within(range.start)..within(range.end)];
        let (ink, fill) = match part {
            MarkupPart::Marker => {
                keys.fill(MARKER);
                continue;
            }
            MarkupPart::Addition => (Some(Ink::Tone(Tone::Success)), Fill::Tone(Tone::Success)),
            MarkupPart::Deletion => (Some(Ink::Tone(Tone::Danger)), Fill::Tone(Tone::Danger)),
            MarkupPart::Comment => (Some(Ink::Tone(Tone::Comment)), Fill::Tone(Tone::Comment)),
            // A highlight keeps the text's ink.
            MarkupPart::Highlight => (None, Fill::Highlight),
        };
        for key in keys {
            *key = Key {
                ink: ink.unwrap_or(key.ink),
                fill,
                prose: false,
                ..*key
            };
        }
    }
    keys
}

/// A line's keys from a parse. `line` is its bytes in the text as it is now, which
/// `edited` relates to the parsed text: what lies before the edit is where it was, what
/// lies after it has moved, and the edit's own text takes the color before it.
fn keys(parse: &ReviewDocument, edited: Option<Edited>, line: Range<usize>) -> Vec<Key> {
    let Some(edit) = edited else {
        return paint(parse, line);
    };
    let end = edit.at + edit.inserted;
    let before = line.start.min(edit.at)..line.end.min(edit.at);
    let after = line.start.max(end)..line.end.max(end);
    let own = line.len() - before.len() - after.len();
    let mut keys = paint(parse, before);
    let last = keys.last().copied().unwrap_or(PROSE);
    keys.extend(std::iter::repeat_n(last, own));
    let parsed = |byte: usize| byte - edit.inserted + edit.removed;
    keys.extend(paint(parse, parsed(after.start)..parsed(after.end)));
    keys
}

impl Highlighter {
    /// Color from a parse of the text as it is now.
    pub(crate) fn set_parse(&mut self, parse: &Arc<ReviewDocument>) {
        let same = self.parse.as_ref().is_some_and(|p| Arc::ptr_eq(p, parse));
        if same && self.edited.is_none() {
            return;
        }
        self.parse = Some(parse.clone());
        self.edited = None;
        self.cache.clear();
    }

    /// The text changed: `inserted` bytes are where `removed` were, at `at`.
    pub(crate) fn edited(&mut self, at: usize, removed: usize, inserted: usize) {
        let edit = Edited {
            at,
            removed,
            inserted,
        };
        self.edited = Some(self.edited.map_or(edit, |before| before.then(edit)));
        self.cache.clear();
    }

    /// A line's runs: `line` is its bytes in `text`, without its line break.
    pub(crate) fn scan(&mut self, text: &str, line: Range<usize>) -> Arc<Runs> {
        let generation = self.generation;
        if let Some(scanned) = self.cache.get_mut(&line.start)
            && scanned.len == line.len()
        {
            scanned.generation = generation;
            return scanned.runs.clone();
        }
        let content = &text[line.clone()];
        let keys = match &self.parse {
            Some(parse) => keys(parse, self.edited, line.clone()),
            None => vec![Key::default(); content.len()],
        };
        let mut scan = Scan {
            out: vec![],
            spell: &mut self.spell,
        };
        let mut at = 0;
        while at < keys.len() {
            let key = keys[at];
            let mut end = (keys[at..].iter())
                .position(|k| *k != key)
                .map_or(keys.len(), |n| at + n);
            while !content.is_char_boundary(end) {
                end += 1;
            }
            scan.prose(&content[at..end], key);
            at = end;
        }
        let runs = Arc::new(scan.out);
        let scanned = Scanned {
            len: line.len(),
            runs: runs.clone(),
            generation,
        };
        self.cache.insert(line.start, scanned);
        runs
    }

    /// One line's layout job, for an editor that lays out a line at a time, and its
    /// fills: the chars each covers and its color. The job carries no backgrounds, since
    /// epaint draws a section's background below the line box when the line height
    /// exceeds the font's; the editor fills the glyph boxes itself.
    pub(crate) fn line_job(
        &mut self,
        text: &str,
        line: Range<usize>,
        p: &Palette,
    ) -> (LayoutJob, Vec<(Range<usize>, Color32)>) {
        let prose = self.prose;
        let runs = self.scan(text, line.clone());
        let line = &text[line];
        let mut job = LayoutJob {
            text: line.to_owned(),
            ..Default::default()
        };
        let mut fills: Vec<(Range<usize>, Color32)> = vec![];
        let (mut at, mut chars) = (0, 0);
        for &(len, key) in runs.iter() {
            let end = at + len as usize;
            let next = chars + line[at..end].chars().count();
            if let Some(color) = fill(key.fill, p) {
                match fills.last_mut() {
                    Some((r, c)) if *c == color && r.end == chars => r.end = next,
                    _ => fills.push((chars..next, color)),
                }
            }
            chars = next;
            job.sections.push(egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: egui::text::ByteIndex(at)..egui::text::ByteIndex(end),
                format: format(key, p, prose),
            });
            at = end;
        }
        if job.sections.is_empty() {
            job.sections.push(egui::text::LayoutSection {
                leading_space: 0.0,
                byte_range: egui::text::ByteIndex(0)..egui::text::ByteIndex(0),
                format: format(Key::default(), p, prose),
            });
        }
        (job, fills)
    }

    /// Start a frame of line_job calls: once the cache holds more than keep scans, those
    /// the last frame did not use go.
    pub(crate) fn sweep(&mut self, keep: usize) {
        if self.cache.len() > keep {
            let generation = self.generation;
            self.cache.retain(|_, s| s.generation == generation);
        }
        self.generation += 1;
    }
}

fn fill(fill: Fill, p: &Palette) -> Option<Color32> {
    match fill {
        Fill::None => None,
        Fill::Code => Some(p.surface_subtle),
        Fill::Highlight => Some(p.comment_highlight),
        Fill::Tone(tone) => Some(p.tone(tone).tint),
    }
}

fn format(key: Key, p: &Palette, prose: Prose) -> TextFormat {
    let weight = match key.weight {
        0 => weight::REGULAR,
        1 => weight::SEMIBOLD,
        _ => weight::BOLD,
    };
    let (font_id, coords) = face(prose.mono_font(), prose.size, weight, key.italic);
    let color = match key.ink {
        Ink::Text => p.text,
        Ink::Secondary => p.text_secondary,
        Ink::Muted => p.text_muted,
        Ink::Accent => p.accent,
        Ink::Tone(tone) => p.tone(tone).ink,
    };
    TextFormat {
        font_id,
        coords,
        color,
        line_height: Some(prose.line_height()),
        strikethrough: if key.strike {
            Stroke::new(stroke::STRIKE, color)
        } else {
            Stroke::NONE
        },
        underline: if key.misspelled {
            Stroke::new(stroke::STRIKE, p.tone(Tone::Danger).tone)
        } else {
            Stroke::NONE
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        change::tests::{change, edits, text, text_of},
        edit::lines::Lines,
    };
    use proptest::prelude::*;
    use readback_core::review_document;

    /// Each line's runs as the highlighter holds them.
    fn runs(h: &mut Highlighter, text: &str) -> Vec<(String, Key)> {
        let mut out: Vec<(String, Key)> = vec![];
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            let content = line.trim_end_matches(['\r', '\n']);
            let mut at = start;
            for &(len, key) in h.scan(text, start..start + content.len()).iter() {
                out.push((text[at..at + len as usize].to_owned(), key));
                at += len as usize;
            }
            start += line.len();
        }
        out
    }

    fn parsed(text: &str) -> Highlighter {
        let mut h = Highlighter::default();
        h.set_parse(&Arc::new(review_document(text)));
        h
    }

    fn kinds(text: &str) -> Vec<(String, Key)> {
        runs(&mut parsed(text), text)
    }

    /// The key of the first run that holds `needle`.
    fn key(runs: &[(String, Key)], needle: &str) -> Key {
        let run = runs.iter().find(|(s, _)| s.contains(needle));
        run.unwrap_or_else(|| panic!("no run holds {needle:?} in {runs:?}"))
            .1
    }

    #[test]
    fn colors_follow_the_parse_across_lines() {
        let comment = Fill::Tone(Tone::Comment);
        let runs = kinds("A {>>first line\nsecond line<<} here.\n");
        assert_eq!(key(&runs, "first line").fill, comment);
        assert_eq!(key(&runs, "second line").fill, comment);
        assert_eq!(key(&runs, "<<}"), MARKER);
        let runs = kinds("Keep {++this\nand that++} text.\n");
        assert_eq!(key(&runs, "and that").fill, Fill::Tone(Tone::Success));

        let runs = kinds("para\n\n    *code* line\n");
        let code = key(&runs, "code");
        assert_eq!(
            (code.fill, code.italic),
            (Fill::Code, false),
            "indented code"
        );
        assert_eq!(
            key(&kinds("Title\n=====\n"), "Title").weight,
            2,
            "a setext heading"
        );
        let runs = kinds("some *emphasis\ncontinues* here\n");
        assert!(key(&runs, "emphasis").italic && key(&runs, "continues").italic);
        let runs = kinds("[a link\ntext](https://e.com)\n");
        assert_eq!(key(&runs, "a link").ink, Ink::Accent);
        assert_eq!(key(&runs, "text").ink, Ink::Accent);
        let runs = kinds("\u{60}code *x*\nspan\u{60} after\n");
        assert_eq!(key(&runs, "x").fill, Fill::Code);
        assert!(!key(&runs, "x").italic, "a code span over a line break");
        let runs = kinds("<!--\n*not em*\n-->\n");
        assert!(!key(&runs, "not em").italic, "an HTML comment");
        let runs = kinds("[text][ref]\n\n[ref]: https://e.com\n");
        assert_eq!(key(&runs, "text").ink, Ink::Accent, "a reference link");
        let runs = kinds("---\ntitle: x\n\n# Heading\n");
        assert_eq!(
            key(&runs, "Heading").weight,
            2,
            "frontmatter nothing closes"
        );
        assert!(key(&kinds("| not a table\n"), "|").prose);

        // A quote's marker on a paragraph's second line is no part of its text.
        let runs = kinds("> one\n> two\n");
        assert_eq!(runs.iter().filter(|(_, k)| *k == MARKER).count(), 2);
        // Code in a fence in a quote, and neither fence.
        let runs = kinds("> \u{60}\u{60}\u{60}\n> wrod\n> \u{60}\u{60}\u{60}\nafter\n");
        assert_eq!(key(&runs, "wrod").fill, Fill::Code);
        assert!(
            runs.iter()
                .all(|(s, k)| !s.contains('\u{60}') || *k == MARKER)
        );
        assert_eq!(key(&runs, "after").fill, Fill::None);
    }

    #[test]
    fn text_edited_since_the_parse_keeps_its_colors() {
        let before = "# Title\n\nsome *em* and \u{60}code\u{60}\n";
        let mut h = parsed(before);
        // Typed into the heading: the lines below move, and keep their colors.
        let typed = before.replacen("Title", "Titles here", 1);
        h.edited(7, 0, 6);
        let now = runs(&mut h, &typed);
        assert_eq!(key(&now, "Titles here").weight, 2);
        assert!(key(&now, "em").italic);
        assert_eq!(key(&now, "code").fill, Fill::Code);
        // A second edit, below the first, before any parse arrives.
        let cut = typed.replacen("some ", "", 1);
        h.edited(typed.find("some ").unwrap(), 5, 0);
        let now = runs(&mut h, &cut);
        assert_eq!(key(&now, "Titles here").weight, 2);
        assert_eq!(key(&now, "code").fill, Fill::Code);
        // The parse of the text as it is now takes over.
        h.set_parse(&Arc::new(review_document(&cut)));
        assert_eq!(runs(&mut h, &cut), kinds(&cut));
        assert!(key(&runs(&mut h, &cut), "em").italic);
    }

    #[test]
    fn a_highlight_keeps_the_ink_of_what_it_marks() {
        let runs = kinds("{==[label](https://example.com) and *em*==}\n");
        let ink = |s: &str| {
            let (_, key) = runs.iter().find(|(run, _)| run == s).unwrap();
            assert_eq!(key.fill, Fill::Highlight, "{s:?}");
            key.ink
        };
        assert_eq!(ink("label"), Ink::Accent);
        assert_eq!(ink("*"), Ink::Muted);
        assert_eq!(ink("em"), Ink::Text);
    }

    #[test]
    fn misspellings_are_marked_in_prose_only() {
        let text = "A wrod here, \u{60}wrod\u{60} and {>>wrod<<} and [wrod](http://wrod.example).\n\n\u{60}\u{60}\u{60}\nwrod\n\u{60}\u{60}\u{60}\n";
        let flagged: Vec<_> = kinds(text)
            .into_iter()
            .filter(|(_, k)| k.misspelled)
            .map(|(s, _)| s)
            .collect();
        assert_eq!(flagged, vec!["wrod", "wrod"]);
    }

    #[test]
    fn frontmatter_keys_stand_apart_and_markdown_follows_its_closing_rule() {
        let runs = kinds("---\ntitle: Notes\n---\n# Heading\n");
        assert_eq!(key(&runs, "title").ink, Ink::Secondary);
        assert_eq!(key(&runs, "---"), MARKER);
        assert_eq!(key(&runs, "Heading").weight, 2);
    }

    #[test]
    fn non_ascii_after_open_brace_does_not_panic() {
        for sample in ["{aé", "{—", "{🎉"] {
            assert!(!kinds(sample).is_empty());
        }
    }

    /// Markdown and review markup, with chars of several bytes and both line breaks.
    const MARKUP: &[&str] = &[
        "{++", "++}", "{--", "--}", "{>>", "<<}", "{==", "==}", "*", "`", "# ", "> ", "- ",
        "[a](b)", "word", " ", "é", "😀", "\n", "\r\n", "\n\n",
    ];

    proptest! {
        /// The edit the colors are shifted by: if it misses some of the text that changed,
        /// a line takes the colors of other bytes.
        #[test]
        fn edits_since_the_parse_count_as_one_that_spans_them(
            before in text(16),
            edits in edits(6),
        ) {
            let (mut now, mut since) = (before.clone(), None::<Edited>);
            for edit in &edits {
                let edit = change(&now, edit);
                now = edit.apply(&now).unwrap();
                let next = Edited {
                    at: edit.at,
                    removed: edit.removed.len(),
                    inserted: edit.inserted.len(),
                };
                let e = since.map_or(next, |last| last.then(next));
                since = Some(e);
                prop_assert_eq!(&before[..e.at], &now[..e.at]);
                prop_assert_eq!(&before[e.at + e.removed..], &now[e.at + e.inserted..]);
            }
        }
    }

    proptest! {
        // Each case parses.
        #![proptest_config(ProptestConfig::with_cases(64))]

        /// A run that ends inside a char, or short of the line, panics the layout.
        #[test]
        fn runs_cover_each_line_on_char_boundaries_after_edits(
            before in text_of(MARKUP, 16),
            edits in edits(4),
        ) {
            let mut h = parsed(&before);
            let mut now = before;
            for edit in &edits {
                let edit = change(&now, edit);
                now = edit.apply(&now).unwrap();
                h.edited(edit.at, edit.removed.len(), edit.inserted.len());
            }
            let lines = Lines::new(now.clone());
            for line in 0..lines.count() {
                let content = lines.line(line);
                let mut at = 0;
                for &(len, _) in h.scan(&now, lines.start(line)..lines.end(line)).iter() {
                    at += len as usize;
                    prop_assert!(content.is_char_boundary(at), "{:?} at {}", content, at);
                }
                prop_assert_eq!(at, content.len());
            }
        }
    }
}
