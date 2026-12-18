//! Mermaid diagrams in Review's layout: a closed `mermaid` fence is drawn as its diagram,
//! scaled down to the column like an image, unless the reviewer chose to show its source
//! or Pele cannot draw it. Then it is the code block it is, and one Pele cannot draw says
//! why under it.
use super::{Builder, Column, Deco, SourceAction, SourceControl, inline::Style};
use crate::{
    review::diagrams,
    theme::{
        Tone,
        reading::{BLOCK_GAP, CODE_LINE_HEIGHT, CODE_SIZE, DIAGRAM_SIZE, ITEM_GAP},
    },
};
use egui::{Rect, pos2, text::LayoutJob};
use readback_core::mdast::{Kind, Node};

impl Builder<'_> {
    /// A diagram, or its source, sharing one top edge; the margin above is taken.
    pub(super) fn diagram(&mut self, n: &Node, col: Column, nav: Option<usize>) {
        let Kind::Code { value, .. } = &n.kind else {
            return;
        };
        // Its place among its section's diagrams, counted in the order they are drawn.
        let key = nav.map(|block| {
            let section = self.doc.blocks[block].section_key.clone();
            let seen = self.at.diagrams.entry(section.clone()).or_default();
            *seen += 1;
            (section, *seen - 1)
        });
        let source = key.as_ref().is_some_and(|k| self.index.sources.contains(k));
        let top = self.at.y;
        // The Show source control sits in the block's top-right corner, in room either
        // form keeps clear of what it draws.
        let room = SourceControl::ROOM;
        if source {
            self.code(n, col, nav, room);
        } else {
            // Pele lays out for the column, as narrower can turn a flowchart on its
            // side; one that reaches the control's room is scaled clear of it.
            match diagrams::render(self.ctx, value, col.w, self.px(DIAGRAM_SIZE)) {
                Ok(rendered) => {
                    let size = rendered.size();
                    let scale = ((col.w - room) / size.x.max(1.0)).min(1.0);
                    let rect = Rect::from_min_size(pos2(col.x, top), size * scale);
                    self.decos.push(Deco::Diagram(rect, rendered));
                    self.at.y = rect.max.y;
                    self.at.pending = self.px(BLOCK_GAP);
                }
                // A diagram Pele cannot draw has no diagram to go back to: no control.
                Err(e) => {
                    self.code(n, col, nav, 0.0);
                    self.error(format!("{e:#}").trim_end(), col);
                    return;
                }
            }
        }
        if let Some(key) = key {
            let rect = Rect::from_min_max(pos2(col.x, top), pos2(col.x + col.w, self.at.y));
            self.source_controls.push(SourceControl::new(
                SourceAction::Toggle { key, source },
                nav,
                rect,
                0.0,
            ));
        }
    }

    /// Why a diagram could not be drawn, under its source in the danger tone's ink. Code
    /// type keeps the caret Pele points with under the character it means.
    fn error(&mut self, message: &str, col: Column) {
        let ink = self.p.tone(Tone::Danger).ink;
        let s = Style {
            size: self.px(CODE_SIZE),
            line_height: self.px(CODE_LINE_HEIGHT),
            mono: true,
            ..self.prose(ink)
        };
        self.at.pending = 0.0;
        self.at.y += self.px(ITEM_GAP);
        let mut job = LayoutJob::single_section(message.to_owned(), self.format(&s, None));
        job.wrap.max_width = col.w.max(1.0);
        let galley = self.ctx.fonts_mut(|f| f.layout_job(job));
        let height = galley.size().y;
        self.decos.push(Deco::Error(galley, pos2(col.x, self.at.y)));
        self.at.y += height;
        self.at.pending = self.px(BLOCK_GAP);
    }
}
