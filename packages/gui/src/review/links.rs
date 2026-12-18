//! Following links in Review and the previews: web and mail links open in the system's
//! apps, `#heading` links and footnote references make their target the current block,
//! which one step back undoes, and relative links to Markdown files open in a tab, as
//! `readback open` would. A footnote reference shows its definition while the pointer is
//! over it, and each definition has a control back to its reference.
use super::{
    Effect, Review,
    layout::{Href, Link, reference_key},
    navigation::Command,
    url::{decode, is_scheme},
};
use crate::{
    icons::Icon,
    shortcuts::{self, BACK},
    theme::Palette,
    ui::{self, Button},
};
use egui::{Context, Pos2, Response, Ui};
use readback_backend::paths::{DocumentPath, is_markdown};
use readback_core::mdast::{Kind, Node, text};
use std::path::PathBuf;

/// The schemes the system's browser or mail app opens.
const WEB: [&str; 3] = ["http", "https", "mailto"];

/// Where a link goes.
#[derive(Clone)]
pub(super) enum Target {
    /// A web or mail address, for the system to open.
    Web(String),
    /// A block in this document, and what the link's tooltip calls it.
    Block(usize, String),
    /// A Markdown file, and the heading slug to land on there.
    Document(DocumentPath, Option<String>),
    /// Nowhere, and why.
    Closed(String),
}

impl Target {
    /// What the link's tooltip says.
    fn tip(&self) -> String {
        match self {
            Self::Web(url) => url.clone(),
            Self::Block(_, what) => {
                format!("Go to {what}; {} comes back", shortcuts::label(&BACK))
            }
            Self::Document(path, heading) => {
                let name = crate::open_documents::file_name(path);
                match heading {
                    Some(slug) => format!("Open {name} at #{slug}"),
                    None => format!("Open {name}"),
                }
            }
            Self::Closed(why) => why.clone(),
        }
    }
}

/// The link under the pointer and where it goes, resolved once while the pointer stays
/// on it: a relative link asks the file system.
pub(super) struct Hovered {
    layout: u64,
    href: Href,
    target: Target,
}

impl Review {
    /// Where a link goes from this document.
    pub(super) fn target(&self, href: &Href) -> Target {
        match href {
            Href::Footnote(key) => self.footnote_block(key).map_or_else(
                || Target::Closed("This footnote has no text".into()),
                |block| Target::Block(block, "the footnote".into()),
            ),
            Href::Url(url) => self.url_target(url),
        }
    }

    /// Where the link under the pointer goes, as `target` resolves it, kept while the
    /// pointer stays on the same link of the same layout; None off links.
    pub(super) fn hover_link(&mut self, link: Option<(u64, Href)>) -> Option<&Target> {
        let Some((layout, href)) = link else {
            self.hovered_link = None;
            return None;
        };
        if !self
            .hovered_link
            .as_ref()
            .is_some_and(|h| h.layout == layout && h.href == href)
        {
            let target = self.target(&href);
            self.hovered_link = Some(Hovered {
                layout,
                href,
                target,
            });
        }
        self.hovered_link.as_ref().map(|h| &h.target)
    }

    /// A URL's target: a web address, a heading here, or a Markdown file relative to this
    /// document that exists and resolves as `readback open` resolves it.
    fn url_target(&self, url: &str) -> Target {
        if let Some((scheme, _)) = url.split_once(':')
            && is_scheme(scheme)
        {
            return if WEB.iter().any(|w| w.eq_ignore_ascii_case(scheme)) {
                Target::Web(url.to_owned())
            } else {
                Target::Closed(format!("Readback does not open {scheme}: links"))
            };
        }
        let (path, fragment) = match url.split_once('#') {
            Some((path, fragment)) => (path, Some(decode(fragment))),
            None => (url, None),
        };
        let path = path.split('?').next().unwrap_or_default();
        if path.is_empty() {
            let slug = fragment.unwrap_or_default();
            return match self.heading(&slug) {
                Some((block, title)) => Target::Block(block, format!("\u{201c}{title}\u{201d}")),
                None => Target::Closed(format!("No heading #{slug} in this document")),
            };
        }
        let path = PathBuf::from(decode(path));
        if path.is_absolute() {
            return Target::Closed("Only links relative to this document open".into());
        }
        if !is_markdown(&path) {
            return Target::Closed("Only Markdown (.md) files open in Readback".into());
        }
        let Some(base) = self.session.base.as_deref() else {
            return Target::Closed("This document has no folder to resolve the link in".into());
        };
        match DocumentPath::resolve(&base.join(path)) {
            Ok(doc) => Target::Document(doc, fragment.filter(|f| !f.is_empty())),
            Err(e) => Target::Closed(e.to_string()),
        }
    }

    /// The heading block a slug names, and the heading's title.
    fn heading(&self, slug: &str) -> Option<(usize, &str)> {
        let section = self
            .session
            .parsed
            .sections
            .iter()
            .find(|s| s.level > 0 && s.slug == slug)?;
        Some((self.session.parsed.block_at(section.from)?, &section.title))
    }

    /// Move to the heading a slug names, as a link from another document lands there.
    pub fn go_to_heading(&mut self, slug: &str) {
        if let Some((block, _)) = self.heading(slug) {
            self.go_to(self.session.parsed.blocks[block].from);
        }
    }

    /// A footnote's definition: its place among the top-level nodes, and the node.
    fn footnote(&self, key: &str) -> Option<(usize, &Node)> {
        self.session
            .parsed
            .mdast
            .children
            .iter()
            .enumerate()
            .find(|(_, n)| {
                matches!(n.kind, Kind::FootnoteDefinition { .. }) && reference_key(n) == key
            })
    }

    /// The first block of a footnote's definition.
    fn footnote_block(&self, key: &str) -> Option<usize> {
        let (top, _) = self.footnote(key)?;
        self.session
            .parsed
            .blocks
            .iter()
            .position(|b| b.path.first() == Some(&top))
    }

    /// Follow a link clicked in the text; a link to a Markdown file is the app's to open.
    pub(super) fn follow(&mut self, ctx: &Context, target: Target) -> Option<Effect> {
        match target {
            Target::Web(url) => ctx.open_url(egui::OpenUrl::new_tab(url)),
            Target::Block(block, _) => self.nav.request(Command::Follow(block)),
            Target::Document(path, heading) => return Some(Effect::Open(path, heading)),
            Target::Closed(_) => {}
        }
        None
    }

    /// While the pointer is over a link: a footnote's text in a popover named `name`, or
    /// else where the link goes, or why it goes nowhere, in a tooltip.
    pub(super) fn link_hover(&self, ui: &Ui, response: Response, link: &Link, name: &str) {
        if !response.hovered() {
            return;
        }
        match &link.href {
            Href::Footnote(key) => {
                let Some((_, note)) = self.footnote(key) else {
                    return;
                };
                let body: Vec<String> = note.children.iter().map(text).collect();
                let body = body.join("\n");
                let ink = Palette::current(ui.ctx()).text;
                let id = response.id.with("footnote");
                ui::Anchored::popover(id, name).peek(&response, |ui| {
                    ui::paragraph(ui, body.trim(), ink);
                });
            }
            // Only where the pointer handling found this link: the response covers
            // the bounds of a wrapped link's lines, and the text beside them too.
            Href::Url(_) => {
                if let Some(h) = &self.hovered_link
                    && Some(h.layout) == self.session.layout().map(|l| l.id)
                    && h.href == link.href
                {
                    ui::tooltip(response, &h.target.tip());
                }
            }
        }
    }

    /// Each footnote definition's control back to its reference, where it is in view.
    pub(super) fn note_controls(&mut self, ui: &mut Ui) {
        let Some(layout) = self.session.layout() else {
            return;
        };
        let clip = ui.clip_rect();
        let tip = format!("Back to the reference ({})", shortcuts::label(&BACK));
        let mut chosen = None;
        for note in &layout.notes {
            let rect = self.origin.screen_rect(note.back);
            if !rect.intersects(clip) {
                continue;
            }
            let name = format!("Back to reference {}", note.number);
            let control = ui.put(rect, Button::icon_only(Icon::Undo2, &name).small());
            if ui::tooltip(control, &tip).clicked() {
                chosen = Some(note.key.clone());
            }
        }
        if let Some(key) = chosen {
            self.back_to_reference(&key);
            super::return_to_document(ui.ctx());
        }
    }

    /// Return to the reference a footnote was followed from, or else to its first one.
    fn back_to_reference(&mut self, key: &str) {
        let Some(layout) = self.session.layout() else {
            return;
        };
        let href = Href::Footnote(key.to_owned());
        let refers = |block: &usize| {
            layout
                .runs
                .iter()
                .any(|r| r.block == Some(*block) && r.links.iter().any(|l| l.href == href))
        };
        let block = self.nav.link_origin.filter(refers).or_else(|| {
            layout
                .runs
                .iter()
                .find(|r| r.links.iter().any(|l| l.href == href))
                .and_then(|r| r.block)
        });
        if let Some(block) = block {
            self.nav.request(Command::Follow(block));
        }
    }

    /// Whether a point in the document is on a footnote's control back to its reference.
    pub(super) fn over_note_control(&self, doc_pos: Pos2) -> bool {
        self.session
            .layout()
            .is_some_and(|l| l.notes.iter().any(|n| n.back.contains(doc_pos)))
    }
}
