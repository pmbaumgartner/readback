//! A block holds searchable text and its formatting before the page wraps it.
//! Markdown, diagrams and highlighted code all produce the same representation.
use super::{images::Picture, text::clean};
use ratatui_core::style::Modifier;
use readback_core::mdast::{self, Align, Kind, Node};
use std::ops::Range;
use unicode_width::UnicodeWidthStr;

// Keep meaning and emphasis independent. Switching palettes only repaints the
// visible rows, without re-parsing Markdown, reflowing text or moving a match.
#[derive(Clone, Copy, Default)]
pub(super) enum Ink {
    #[default]
    Text,
    Heading,
    Link,
    InlineCode,
    Code,
    Rule,
    Muted,
    Hairline,
    Accent,
    Violet,
    Green,
    Amber,
    Red,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Format {
    pub ink: Ink,
    pub modifiers: Modifier,
}

impl Format {
    pub(super) fn ink(self, ink: Ink) -> Self {
        Self { ink, ..self }
    }

    pub(super) fn with(self, modifiers: Modifier) -> Self {
        Self {
            modifiers: self.modifiers | modifiers,
            ..self
        }
    }
}

/// A rendered reference can wrap or repeat. Keep the byte position separate
/// from its label so the exact marker remains a target after reflow.
pub(super) struct Reference {
    pub at: usize,
    pub label: String,
}

/// A link's words and its destination. The page shows only the words.
#[derive(PartialEq)]
pub(super) struct Link {
    pub label: String,
    pub address: String,
}

impl Link {
    fn new(node: &Node, url: &str) -> Self {
        Self {
            label: clean(&mdast::text(node)).replace('\n', " "),
            address: address(url),
        }
    }

    /// A bare URL or email address already shows where it goes.
    pub(super) fn is_plain(&self) -> bool {
        self.address
            .strip_prefix("mailto:")
            .unwrap_or(&self.address)
            == self.label
            || self.address == self.label
    }
}

/// Percent-encode characters that are invisible or reorder the text around
/// them, so the address on screen is the address the link opens.
fn address(url: &str) -> String {
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        if c.is_control()
            || c.is_whitespace()
            || matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}'
                | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        {
            let mut bytes = [0; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Scale only the spare space between a label and an explicit count column.
pub(super) struct Counts {
    pub label_width: usize,
    pub value_width: usize,
    pub peak: u64,
    pub values: Vec<u64>,
}

#[derive(Default)]
pub(super) enum Display {
    #[default]
    Prose,
    Quote,
    Alert(Ink),
    Table {
        stacked: bool,
    },
    Code {
        digits: usize,
    },
    Diagram,
    Image(Picture),
}

/// A nearby block suffices for navigation. Only a whole block can be
/// the target of a passage edit or comment.
#[derive(Clone, Copy, Default)]
pub(super) enum Origin {
    #[default]
    Unmapped,
    Nearby(usize),
    Whole(usize),
}

impl Origin {
    pub(super) fn nearby(position: Option<usize>) -> Self {
        position.map_or(Self::Unmapped, Self::Nearby)
    }

    pub(super) fn position(self) -> Option<usize> {
        match self {
            Self::Unmapped => None,
            Self::Nearby(id) | Self::Whole(id) => Some(id),
        }
    }

    pub(super) fn target(self) -> Option<usize> {
        match self {
            Self::Whole(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Default)]
pub(super) struct Block {
    pub display: Display,
    pub origin: Origin,
    /// Cache only the eligibility check. Repaints need no character map.
    pub editable: std::cell::OnceCell<bool>,
    pub text: String,
    /// Rendered byte offset for each run in a projected Markdown paragraph.
    pub pieces: Option<Vec<(usize, mdast::Piece)>>,
    pub styles: Vec<(Range<usize>, Format)>,
    pub heading: u8,
    pub references: Vec<Reference>,
    pub links: Vec<Link>,
    pub definition: Option<String>,
    pub counts: Option<Counts>,
    pub first: String,
    pub rest: String,
    pub list: bool,
    pub task: Option<readback_core::TaskMarker>,
}

impl Block {
    pub(super) fn expandable(&self) -> bool {
        matches!(
            self.display,
            Display::Table { .. } | Display::Code { .. } | Display::Diagram | Display::Image(_)
        )
    }

    pub(super) fn push(&mut self, text: &str, style: Format) {
        let from = self.text.len();
        self.text.push_str(&clean(text));
        if self.text.len() > from {
            self.styles.push((from..self.text.len(), style));
        }
    }

    fn link(&mut self, link: Link) {
        if !self.links.contains(&link) {
            self.links.push(link);
        }
    }

    /// Table cells flatten to plain text, so find their links separately.
    fn links_in(&mut self, node: &Node) {
        if let Kind::Link { url } = &node.kind {
            self.link(Link::new(node, url));
        }
        for child in &node.children {
            self.links_in(child);
        }
    }

    pub(super) fn inline(&mut self, node: &Node, style: Format) {
        if let Some(pieces) = &mut self.pieces
            && matches!(node.kind, Kind::Text { .. } | Kind::InlineCode { .. })
            && let Some(value) = mdast::value(node)
            && !value.chars().any(|c| c.is_control() && c.len_utf8() > 1)
        {
            // Replacing a soft break with a space preserves its byte length.
            let mut at = self.text.len();
            for &piece in &node.pieces {
                pieces.push((at, piece));
                at += piece.len;
            }
        }
        let child_style = match &node.kind {
            Kind::Text { value } => return self.push(&value.replace('\n', " "), style),
            Kind::InlineCode { value } => return self.push(value, style.ink(Ink::InlineCode)),
            Kind::Code { value, .. } => {
                return self.push(&value.replace('\t', "    "), style.ink(Ink::Code));
            }
            Kind::Html { value, .. } => {
                return self.push(value.trim_end_matches('\n'), style.ink(Ink::Muted));
            }
            Kind::Break => return self.push("\n", style),
            Kind::Image { alt, .. } => {
                return self.push(&format!("▧  {alt}"), style.ink(Ink::Muted));
            }
            Kind::FootnoteReference { label } => {
                let label = clean(label);
                self.references.push(Reference {
                    at: self.text.len(),
                    label: label.clone(),
                });
                return self.push(&format!("[{label}]"), style.ink(Ink::Link));
            }
            Kind::Emphasis => style.with(Modifier::ITALIC),
            Kind::Strong => style.with(Modifier::BOLD),
            Kind::Delete => style.with(Modifier::CROSSED_OUT),
            Kind::Link { url } => {
                self.link(Link::new(node, url));
                style.ink(Ink::Link).with(Modifier::UNDERLINED)
            }
            _ => style,
        };
        for (i, child) in node.children.iter().enumerate() {
            if i > 0
                && matches!(
                    child.kind,
                    Kind::Paragraph | Kind::Code { .. } | Kind::List { .. }
                )
            {
                self.push("\n\n", style);
            }
            if matches!(child.kind, Kind::ListItem { .. }) {
                if i > 0 {
                    self.push("\n", style);
                }
                self.push("• ", style.ink(Ink::Rule));
            }
            self.inline(child, child_style);
        }
    }

    // When aligned columns would run off the page, label each value with its heading.
    pub(super) fn table(&mut self, node: &Node, width: usize, align: &[Align]) {
        self.links_in(node);
        let base = Format::default();
        let rows: Vec<Vec<String>> = node
            .children
            .iter()
            .map(|row| {
                row.children
                    .iter()
                    .map(|cell| clean(&mdast::text(cell)).replace('\n', " "))
                    .collect()
            })
            .collect();
        let Some(head) = rows.first() else { return };
        let widths: Vec<_> = (0..head.len())
            .map(|i| {
                rows.iter()
                    .filter_map(|row| row.get(i))
                    .map(|s| s.width())
                    .max()
                    .unwrap_or(0)
            })
            .collect();
        let gaps = head.len().saturating_sub(1);
        let cells = widths.iter().sum::<usize>();
        let gap = (width.saturating_sub(cells) / gaps.max(1)).clamp(2, 3);
        let wide = cells + gap * gaps > width && rows.len() > 1;
        self.display = Display::Table { stacked: wide };
        // Do not infer magnitudes from dates, years, IDs, or mixed units.
        if !wide
            && head.len() == 2
            && head[1].eq_ignore_ascii_case("count")
            && width >= cells + 10
            && rows.len() >= 3
            && let Some(values) = rows[1..]
                .iter()
                .map(|row| {
                    let s = row.get(1)?;
                    s.bytes()
                        .all(|b| b.is_ascii_digit())
                        .then(|| s.parse::<u64>().ok())
                        .flatten()
                })
                .collect::<Option<Vec<_>>>()
            && let Some(peak) = values.iter().max().copied().filter(|&v| v > 0)
        {
            self.counts = Some(Counts {
                label_width: widths[0],
                value_width: widths[1],
                peak,
                values,
            });
        }
        for (r, row) in rows.iter().enumerate().skip(usize::from(wide)) {
            if !self.text.is_empty() {
                self.push(if wide { "\n\n" } else { "\n" }, base);
            }
            for (i, value) in row.iter().enumerate() {
                if wide {
                    if i > 0 {
                        self.push("\n", base);
                    }
                    if let Some(label) = head.get(i).filter(|s| !s.is_empty()) {
                        self.push(&format!("{label}  "), base.ink(Ink::Muted));
                    }
                }
                let padding = widths[i].saturating_sub(value.width());
                let before = if wide {
                    0
                } else {
                    match align.get(i) {
                        Some(Align::Right) => padding,
                        Some(Align::Center) => padding / 2,
                        _ => 0,
                    }
                };
                self.push(&" ".repeat(before), base);
                self.push(
                    value,
                    if r == 0 {
                        base.ink(Ink::Muted)
                    } else if i == 0 {
                        base.with(Modifier::BOLD)
                    } else {
                        base.ink(Ink::Code)
                    },
                );
                if !wide && i + 1 < row.len() {
                    self.push(&" ".repeat(padding - before + gap), base);
                }
            }
            if r == 0 {
                self.push(&format!("\n{}", "─".repeat(width)), base.ink(Ink::Hairline));
            }
        }
    }
}
