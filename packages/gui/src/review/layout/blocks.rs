//! Block-level Markdown layout (paragraphs, headings, code/HTML boxes, lists, tables,
//! blockquotes, alerts, thematic breaks, and footnote definitions).
use super::{
    Builder, Column, Deco, Note, SourceAction, SourceControl, images,
    inline::{Inline, Style},
    mdast::{alpha, reference_key, roman},
};
use crate::{
    icons::Icon,
    theme::{
        CONTROL_SM, Tone,
        reading::{
            BLOCK_GAP, BREAK_MARGIN, BREAK_RULE, BULLET_OFFSET, BULLET_RADIUS, CALLOUT_ICON_GAP,
            CALLOUT_INSET, CALLOUT_PAD, CELL_INSET, CELL_PAD, CHECKBOX, CHECKBOX_INDENT,
            CODE_BOX_PAD, CODE_INSET, CODE_LINE_HEIGHT, CODE_SIZE, HEADER_RULE, HEADINGS, ITEM_GAP,
            LIST_INDENT, QUOTE_INDENT, QUOTE_PAD, QUOTE_RULE, ROW_RULE, TASK_GAP, TITLE_TRACKING,
        },
        space, stroke, weight,
    },
};
use egui::{Color32, Rect, Stroke, Vec2, pos2, vec2};
use readback_core::mdast::{AlertKind, Align, Kind, Node, is_diagram, text};

#[derive(Clone, Copy)]
pub(super) struct BlockStyle {
    pub(super) color: Color32,
    /// The nearest navigation block holding what is laid out, which its runs belong to.
    pub(super) block: Option<usize>,
    pub(super) in_item: bool,
    pub(super) last_in_item: bool,
    /// Inside a checked task item: struck through.
    pub(super) done: bool,
    pub(super) ordered_depth: usize,
}

/// How a code or raw HTML block is set off: its ink, fill and border, and the room kept
/// clear right of its text for a control.
struct BoxStyle {
    ink: Color32,
    fill: Option<Color32>,
    border: Color32,
    room: f32,
}

/// The index into `HEADINGS` for a heading's depth.
fn heading_level(depth: u8) -> usize {
    usize::from(depth.max(1) - 1).min(HEADINGS.len() - 1)
}

impl Builder<'_> {
    pub(super) fn space(&mut self, top: f32) {
        self.at.y += self.at.pending.max(top);
        self.at.pending = 0.0;
    }

    pub(super) fn flush(&mut self) {
        self.at.y += self.at.pending;
        self.at.pending = 0.0;
    }

    /// A length set for the default text size, at the reviewer's.
    pub(super) fn px(&self, length: f32) -> f32 {
        self.prose.scale(length)
    }

    /// The margin a block keeps above it, where it starts a navigation rect; None for
    /// what lays out no block of its own.
    fn margin_above(&self, kind: &Kind, st: &BlockStyle) -> Option<f32> {
        Some(match kind {
            Kind::Paragraph
            | Kind::Code { .. }
            | Kind::Html { .. }
            | Kind::Table { .. }
            | Kind::FootnoteDefinition { .. } => 0.0,
            &Kind::Heading { depth } => self.px(HEADINGS[heading_level(depth)].above),
            Kind::Blockquote | Kind::Alert { .. } => self.px(BLOCK_GAP),
            Kind::List { .. } if st.in_item => self.px(ITEM_GAP),
            Kind::List { .. } => 0.0,
            Kind::ThematicBreak => self.px(BREAK_MARGIN),
            _ => return None,
        })
    }

    pub(super) fn block(&mut self, n: &Node, path: &mut Vec<usize>, col: Column, st: BlockStyle) {
        let Column { x, w } = col;
        let own = self.index.block_of_path.get(path.as_slice()).copied();
        let st = BlockStyle {
            block: own.or(st.block),
            ..st
        };
        let p = self.p;
        let top = self.margin_above(&n.kind, &st).map(|margin| {
            self.space(margin);
            self.at.y
        });
        match &n.kind {
            Kind::Paragraph => self.paragraph(n, path, col, st),
            Kind::Heading { .. } => self.heading(n, col, st.block),
            Kind::Code { .. } if is_diagram(n) => self.diagram(n, col, st.block),
            Kind::Code { .. } => self.code(n, col, st.block, 0.0),
            // Raw HTML is shown as its source, set off like code but quieter.
            Kind::Html { .. } => self.boxed_block(
                n,
                BoxStyle {
                    ink: p.text_muted,
                    fill: None,
                    border: p.border_muted,
                    room: 0.0,
                },
                col,
                st.block,
            ),
            Kind::Blockquote => {
                let y0 = self.at.y;
                self.at.y += self.px(QUOTE_PAD);
                let inner = BlockStyle {
                    color: p.text_secondary,
                    ..st
                };
                let quoted = Column {
                    x: x + self.px(QUOTE_INDENT),
                    w: w - self.px(QUOTE_INDENT),
                };
                self.children(n, path, quoted, inner);
                // The last child's own margin would leave more room below than above.
                self.at.pending = 0.0;
                self.at.y += self.px(QUOTE_PAD);
                self.decos.push(Deco::Fill(
                    Rect::from_min_max(pos2(x, y0), pos2(x + QUOTE_RULE, self.at.y)),
                    p.border,
                ));
                self.at.pending = self.px(BLOCK_GAP);
            }
            Kind::Alert { .. } => self.alert(n, path, col, st),
            Kind::List { .. } => self.list(n, path, col, st),
            Kind::ThematicBreak => {
                self.decos.push(Deco::Fill(
                    Rect::from_min_size(pos2(x, self.at.y), vec2(w, BREAK_RULE)),
                    p.border_strong,
                ));
                self.at.y += BREAK_RULE;
                self.at.pending = self.px(BREAK_MARGIN);
            }
            Kind::Table { .. } => self.table(n, col, st),
            Kind::FootnoteDefinition { .. } => self.footnote_definition(n, path, col, st),
            Kind::Frontmatter => {}
            _ => self.children(n, path, col, st),
        }
        if let Some(top) = top {
            self.close_block(own, col, top);
        }
    }

    /// Give a navigation block its rect, across the column from `top` down to here, the
    /// first time it is laid out.
    fn close_block(&mut self, block: Option<usize>, col: Column, top: f32) {
        if let Some(i) = block
            && self.blocks[i] == Rect::NOTHING
        {
            self.blocks[i] = Rect::from_min_max(pos2(col.x, top), pos2(col.x + col.w, self.at.y));
        }
    }

    /// A paragraph's text, or the images it holds alone, each on its own line and with
    /// its own block's rect.
    fn paragraph(&mut self, n: &Node, path: &mut Vec<usize>, col: Column, st: BlockStyle) {
        let nav = st.block;
        let only_images = n.children.iter().all(|c| {
            images::is_image(c)
                || matches!(&c.kind, Kind::Text { value } if value.trim().is_empty())
        });
        if only_images && !n.children.is_empty() {
            for (i, image) in n.children.iter().enumerate() {
                if !images::is_image(image) {
                    continue;
                }
                path.push(i);
                let own = self.index.block_of_path.get(path.as_slice()).copied();
                path.pop();
                let top = self.image(image, col, nav);
                self.close_block(own, col, top);
            }
            return;
        }
        let s = Style {
            strike: st.done,
            ..self.prose(st.color)
        };
        self.text_block(&n.children, s, col, nav);
        self.at.pending = if st.last_in_item {
            0.0
        } else if st.in_item {
            self.px(ITEM_GAP)
        } else {
            self.px(BLOCK_GAP)
        };
    }

    fn heading(&mut self, n: &Node, col: Column, nav: Option<usize>) {
        let Kind::Heading { depth } = n.kind else {
            return;
        };
        let h = &HEADINGS[heading_level(depth)];
        let p = self.p;
        let size = self.px(h.size);
        let minor = depth >= 5;
        let s = Style {
            size,
            line_height: size * h.leading,
            weight: if minor {
                weight::SEMIBOLD
            } else {
                weight::BOLD
            },
            color: if minor { p.text_secondary } else { p.text },
            letter_spacing: if depth == 1 {
                TITLE_TRACKING * size
            } else {
                0.0
            },
            ..self.prose(p.text)
        };
        self.text_block(&n.children, s, col, nav);
        self.at.pending = self.px(h.below);
    }

    /// An alert as a callout: its tone's tint and edge, its icon and title, then its
    /// content.
    fn alert(&mut self, n: &Node, path: &mut Vec<usize>, col: Column, st: BlockStyle) {
        let Kind::Alert { kind } = n.kind else {
            return;
        };
        let Column { x, w } = col;
        let (tone, icon) = match kind {
            AlertKind::Note => (Tone::Info, Icon::Info),
            AlertKind::Tip => (Tone::Success, Icon::Lightbulb),
            AlertKind::Important => (Tone::Important, Icon::MessageSquareWarning),
            AlertKind::Warning => (Tone::Warning, Icon::TriangleAlert),
            AlertKind::Caution => (Tone::Danger, Icon::OctagonAlert),
        };
        let tone = self.p.tone(tone);
        let y0 = self.at.y;
        let under = self.decos.len();
        self.at.y += self.px(CALLOUT_PAD);
        let inset = self.px(CALLOUT_INSET);
        let inner = Column {
            x: x + inset,
            w: w - 2.0 * inset,
        };
        let s = Style {
            weight: weight::SEMIBOLD,
            ..self.prose(tone.ink)
        };
        let side = s.size;
        self.decos.push(Deco::Icon(
            Rect::from_center_size(
                pos2(inner.x + side / 2.0, self.at.y + s.line_height / 2.0),
                Vec2::splat(side),
            ),
            icon,
            tone.ink,
        ));
        let indent = side + self.px(CALLOUT_ICON_GAP);
        let mut title = Inline::default();
        self.generated(&mut title, kind.title(), &s);
        let at = pos2(inner.x + indent, self.at.y);
        let (h, _) = self.place(title, at, inner.w - indent, st.block);
        self.at.y += h;
        self.at.pending = self.px(ITEM_GAP);
        self.children(n, path, inner, st);
        // The last child's own margin would leave more room below than above.
        self.at.pending = 0.0;
        self.at.y += self.px(CALLOUT_PAD);
        let r = Rect::from_min_max(pos2(x, y0), pos2(x + w, self.at.y));
        self.decos.insert(under, Deco::Fill(r, tone.tint));
        self.decos.push(Deco::Fill(
            Rect::from_min_max(r.min, pos2(x + QUOTE_RULE, r.max.y)),
            tone.tone,
        ));
        self.at.pending = self.px(BLOCK_GAP);
    }

    /// A footnote's number, with its content beside it and, when something references
    /// it, room at the end of its first line for the control back to the reference.
    fn footnote_definition(
        &mut self,
        n: &Node,
        path: &mut Vec<usize>,
        col: Column,
        st: BlockStyle,
    ) {
        let Column { x, w } = col;
        let key = reference_key(n);
        let number = self.footnote_number(n);
        let s = self.prose(self.p.text_secondary);
        let g = self.label(&format!("{number}. "), &s);
        let gx = g.size().x;
        self.decos.push(Deco::Text(g, pos2(x, self.at.y)));
        let mut room = 0.0;
        if self.index.footnotes.contains_key(&key) {
            let at = pos2(
                x + w - CONTROL_SM,
                self.at.y + (s.line_height - CONTROL_SM) / 2.0,
            );
            let back = Rect::from_min_size(at, Vec2::splat(CONTROL_SM));
            self.notes.push(Note { key, number, back });
            room = CONTROL_SM + space::S3;
        }
        self.children(
            n,
            path,
            Column {
                x: x + gx,
                w: w - gx - room,
            },
            st,
        );
    }

    /// A code block, with space for Copy code and any diagram toggle to its right.
    pub(super) fn code(&mut self, n: &Node, col: Column, nav: Option<usize>, room: f32) {
        let p = self.p;
        let run = self.runs.len();
        let top = self.at.y;
        let style = BoxStyle {
            ink: p.text,
            fill: Some(p.surface_subtle),
            border: p.border,
            room: room + SourceControl::ROOM,
        };
        self.boxed_block(n, style, col, nav);
        if !self.runs[run].galley.job.text.is_empty() {
            let rect = Rect::from_min_max(pos2(col.x, top), pos2(col.x + col.w, self.at.y));
            self.source_controls.push(SourceControl::new(
                SourceAction::Copy { run },
                nav,
                rect,
                room,
            ));
        }
    }

    fn boxed_block(&mut self, n: &Node, style: BoxStyle, col: Column, nav: Option<usize>) {
        let BoxStyle {
            ink,
            fill,
            border,
            room,
        } = style;
        let Column { x, w } = col;
        let y0 = self.at.y;
        let s = Style {
            size: self.px(CODE_SIZE),
            line_height: self.px(CODE_LINE_HEIGHT),
            mono: true,
            ..self.prose(ink)
        };
        let mut out = Inline::default();
        self.mapped(&mut out, n, &s);
        let (inset, pad) = (self.px(CODE_INSET), self.px(CODE_BOX_PAD));
        let (h, _) = self.place(out, pos2(x + inset, y0 + pad), w - 2.0 * inset - room, nav);
        let r = Rect::from_min_max(pos2(x, y0), pos2(x + w, y0 + h + 2.0 * pad));
        if let Some(fill) = fill {
            self.decos.push(Deco::Fill(r, fill));
        }
        self.decos
            .push(Deco::Outline(r, Stroke::new(stroke::HAIRLINE, border)));
        self.at.y = r.max.y;
        self.at.pending = self.px(BLOCK_GAP);
    }

    fn list(&mut self, list: &Node, path: &mut Vec<usize>, col: Column, st: BlockStyle) {
        let Kind::List { ordered, start } = list.kind else {
            return;
        };
        let Column { x, w } = col;
        let p = self.p;
        let indent = LIST_INDENT * self.prose.size;
        for (i, item) in list.children.iter().enumerate() {
            path.push(i);
            let item_nav = self.index.block_of_path.get(path.as_slice()).copied();
            let (checked, marker) = match item.kind {
                Kind::ListItem { checked, marker } => (checked, marker),
                _ => (None, None),
            };
            if checked.is_some() {
                self.space(self.px(TASK_GAP));
            } else {
                self.flush();
            }
            let y0 = self.at.y;
            let s = self.prose(p.text_secondary);
            let cx = x + indent;
            let content_x = if checked.is_some() {
                cx + self.px(CHECKBOX_INDENT)
            } else {
                cx
            };
            if let Some(checked) = checked {
                let side = self.px(CHECKBOX);
                let name: String = item
                    .children
                    .iter()
                    .filter(|c| !matches!(c.kind, Kind::List { .. }))
                    .map(text)
                    .collect();
                self.tasks.push(crate::review::task::Task {
                    rect: Rect::from_min_size(
                        pos2(cx, y0 + (s.line_height - side) / 2.0),
                        vec2(side, side),
                    ),
                    // The hit area stops in the gap before the task's wording.
                    hit: Rect::from_min_max(
                        pos2(cx - space::S2, y0),
                        pos2(
                            (cx + side + space::S2).min(content_x - space::S1),
                            y0 + s.line_height,
                        ),
                    ),
                    checked,
                    name: name.trim().to_owned(),
                    marker: marker.map_or(readback_core::TaskMarker::Unavailable, |at| {
                        self.doc.task_marker(at)
                    }),
                    block: item_nav,
                });
            } else if ordered {
                let k = (start + i) as u64;
                let marker = match st.ordered_depth {
                    1 => format!("{}. ", alpha(k)),
                    2 => format!("{}. ", roman(k)),
                    _ => format!("{k}. "),
                };
                let g = self.label(&marker, &s);
                let mx = cx - g.size().x;
                self.decos.push(Deco::Text(g, pos2(mx, y0)));
            } else {
                let size = self.prose.size;
                let r = BULLET_RADIUS * size;
                let center = pos2(cx - BULLET_OFFSET * size + r, y0 + s.line_height / 2.0);
                self.decos.push(Deco::Disc(center, r));
            }
            let inner = BlockStyle {
                block: item_nav.or(st.block),
                in_item: true,
                last_in_item: true,
                done: checked == Some(true),
                ordered_depth: st.ordered_depth + usize::from(ordered),
                color: if checked == Some(true) {
                    p.text_muted
                } else if st.done {
                    p.text
                } else {
                    st.color
                },
            };
            let content = Column {
                x: content_x,
                w: w - (content_x - x),
            };
            self.children(item, path, content, inner);
            if self.at.y == y0 {
                self.at.y += s.line_height;
            }
            self.close_block(item_nav, col, y0);
            if checked.is_some() {
                self.at.pending = self.at.pending.max(self.px(TASK_GAP));
            }
            path.pop();
        }
        self.at.pending = self.at.pending.max(self.px(BLOCK_GAP));
    }

    fn table(&mut self, table: &Node, col: Column, st: BlockStyle) {
        let Kind::Table { align } = &table.kind else {
            return;
        };
        let Column { x, w } = col;
        let p = self.p;
        let rows = &table.children;
        let cols = rows
            .iter()
            .map(|r| r.children.len())
            .max()
            .unwrap_or(1)
            .max(1);
        // Cell text lines up with the column's edges; the cell padding goes between columns.
        let (inset, pad) = (self.px(CELL_INSET), self.px(CELL_PAD));
        let cell_w = (w - 2.0 * inset * (cols - 1) as f32) / cols as f32;

        for (ri, row) in rows.iter().enumerate() {
            let y0 = self.at.y;
            let header = ri == 0;
            let s = Style {
                weight: if header {
                    weight::BOLD
                } else {
                    weight::REGULAR
                },
                color: if header { p.text } else { st.color },
                ..self.prose(st.color)
            };
            let mut bottom = y0;
            for (ci, cell) in row.children.iter().enumerate() {
                let cx = x + ci as f32 * (cell_w + 2.0 * inset);
                let out = self.inline_run(&cell.children, s);
                let first = self.runs.len();
                let (h, gw) = self.place(out, pos2(cx, y0 + pad), cell_w, st.block);
                let shift = match align.get(ci) {
                    Some(Align::Right) => cell_w - gw,
                    Some(Align::Center) => (cell_w - gw) / 2.0,
                    _ => 0.0,
                };
                self.runs[first].pos.x += shift.max(0.0);
                bottom = bottom.max(y0 + pad + h + pad);
            }
            let last = ri + 1 == rows.len();
            if header {
                self.decos.push(Deco::Fill(
                    Rect::from_min_size(pos2(x, bottom - HEADER_RULE), vec2(w, HEADER_RULE)),
                    p.border_strong,
                ));
            } else if !last {
                self.decos.push(Deco::Fill(
                    Rect::from_min_size(pos2(x, bottom - ROW_RULE), vec2(w, ROW_RULE)),
                    p.border_muted,
                ));
            }
            self.at.y = bottom;
        }
        self.at.pending = self.px(BLOCK_GAP);
    }

    /// Lay out a block's children; its last child ends wherever the block ends.
    fn children(&mut self, n: &Node, path: &mut Vec<usize>, col: Column, st: BlockStyle) {
        let kids = &n.children;
        for (i, c) in kids.iter().enumerate() {
            path.push(i);
            let last = st.last_in_item && i + 1 == kids.len();
            self.block(
                c,
                path,
                col,
                BlockStyle {
                    last_in_item: last,
                    ..st
                },
            );
            path.pop();
        }
    }
}
