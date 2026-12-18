//! Read-only previews of a document's suggestions: the Original (every suggestion
//! rejected) and the Proposed result (every one accepted).
use crate::{
    prose::Prose,
    review::{Effect, Review},
    theme::{PREVIEW_RULE, Palette, Tone},
};
use egui::{Rect, Ui, pos2, vec2};
use readback_core::Projection;

/// A suggestion preview's Review, over the [`Projection`] of one revision of the document.
pub(crate) struct Preview {
    projection: Projection,
    revision: u64,
    review: Review,
}

impl Preview {
    /// Use the tab's current parse and resolve relative links from the same folder.
    pub(crate) fn new(source: &Review, revision: u64, projection: Projection) -> Self {
        let markdown = source.session.parsed.clean.project(projection).text;
        let review = Review::new(markdown, source.base().map(ToOwned::to_owned), true);
        Self {
            projection,
            revision,
            review,
        }
    }

    pub(crate) fn projection(&self) -> Projection {
        self.projection
    }

    pub(crate) fn review(&self) -> &Review {
        &self.review
    }

    pub(crate) fn review_mut(&mut self) -> &mut Review {
        &mut self.review
    }

    /// Refresh before navigation can inspect a background tab's old blocks.
    pub(crate) fn sync(&mut self, source: &Review, revision: u64) {
        if self.revision != revision {
            self.review
                .replace_source(source.session.parsed.clean.project(self.projection).text);
            self.revision = revision;
        }
    }

    /// A preview never writes. It can only ask the app to open another document.
    pub(crate) fn show(&mut self, ui: &mut Ui, p: &Palette) -> Vec<Effect> {
        let panel = ui.max_rect();
        let page = crate::prose::column(ui, Prose::current(ui.ctx()), false);
        let column = Rect::from_min_size(
            pos2(panel.min.x + page.x, panel.min.y),
            vec2(page.width, PREVIEW_RULE),
        );
        // Previews never write: whatever else the surface asks for is dropped.
        let effects = self.review.ui(ui);
        // A warning line across the top of the column: what shows is not the file's text.
        ui.painter()
            .rect_filled(column, 0.0, p.tone(Tone::Warning).tone);
        effects
            .into_iter()
            .filter(|e| matches!(e, Effect::Open(..)))
            .collect()
    }
}
