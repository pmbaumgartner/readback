//! Text in the chrome's faces, and the small shapes that carry it: key caps and tags.
use crate::theme::{
    FontKind, Palette, TAG_HEIGHT, Tone, face, leading, space, stroke, text, weight,
};
use egui::{
    Color32, CornerRadius, Galley, Response, Role, Sense, Stroke, StrokeKind, TextFormat, Ui,
    WidgetInfo,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use std::sync::Arc;

/// Text in one of the app's faces at one size: spans laid out on a line, or wrapped or cut
/// to a width; measured as a galley, or shown as a widget that assistive technology reads.
#[must_use]
pub(crate) struct Text {
    job: LayoutJob,
    font: FontKind,
    size: f32,
    leading: Option<f32>,
    role: Role,
}

impl Text {
    /// Empty text in the chrome's face at `size`, for `span` to fill.
    pub(crate) fn new(size: f32) -> Self {
        Self::in_face(FontKind::Sans, size)
    }

    /// Empty text in the monospaced face, as code and key caps take.
    pub(crate) fn mono(size: f32) -> Self {
        Self::in_face(FontKind::Mono, size)
    }

    fn in_face(font: FontKind, size: f32) -> Self {
        Self {
            job: LayoutJob::default(),
            font,
            size,
            leading: None,
            role: Role::Label,
        }
    }

    /// One span in the chrome's face.
    pub(crate) fn of(text: &str, size: f32, weight: u16, color: Color32) -> Self {
        Self::new(size).span(text, weight, color)
    }

    /// Body text: the chrome's face at its reading line height.
    pub(crate) fn body(text: &str, color: Color32) -> Self {
        Self::of(text, text::MD, weight::REGULAR, color).leading(leading::NORMAL)
    }

    pub(crate) fn span(self, text: &str, weight: u16, color: Color32) -> Self {
        self.push(text, weight, false, color)
    }

    pub(crate) fn italic(self, text: &str, weight: u16, color: Color32) -> Self {
        self.push(text, weight, true, color)
    }

    fn push(mut self, text: &str, weight: u16, italic: bool, color: Color32) -> Self {
        let (font_id, coords) = face(self.font, self.size, weight, italic);
        let format = TextFormat {
            font_id,
            coords,
            color,
            ..Default::default()
        };
        self.job.append(text, 0.0, format);
        self
    }

    /// Lines `leading` times the size apart.
    pub(crate) fn leading(mut self, leading: f32) -> Self {
        self.leading = Some(leading);
        self
    }

    /// Wrap at `width`.
    pub(crate) fn wrap(mut self, width: f32) -> Self {
        self.job.wrap.max_width = width;
        self
    }

    /// Keep to one line, cut with an ellipsis at `width`.
    pub(crate) fn truncate(mut self, width: f32) -> Self {
        self.job.wrap = TextWrapping::truncate_at_width(width);
        self
    }

    /// The role it is read in when shown: a label unless set, such as a status that
    /// assistive technology announces as it changes.
    pub(crate) fn role(mut self, role: Role) -> Self {
        self.role = role;
        self
    }

    pub(crate) fn galley(mut self, ui: &Ui) -> Arc<Galley> {
        if let Some(leading) = self.leading {
            for s in &mut self.job.sections {
                s.format.line_height = Some(self.size * leading);
            }
        }
        ui.fonts_mut(|f| f.layout_job(self.job))
    }

    /// Shown at its size, named by its text in its role.
    pub(crate) fn show(self, ui: &mut Ui) -> Response {
        let role = self.role;
        let g = self.galley(ui);
        let (rect, response) = ui.allocate_exact_size(g.size(), Sense::hover());
        let name = g.text().to_owned();
        ui.painter().galley(rect.min, g, Color32::PLACEHOLDER);
        response.widget_info(|| WidgetInfo::labeled(role, true, &name));
        response
    }
}

/// A dialog's or a popover's title.
pub(crate) fn title(ui: &mut Ui, title: &str) {
    let p = Palette::current(ui.ctx());
    Text::of(title, text::LG, weight::SEMIBOLD, p.text).show(ui);
}

/// Body text wrapped to the space it has, such as an overlay's description.
pub(crate) fn paragraph(ui: &mut Ui, body: &str, ink: Color32) {
    Text::body(body, ink).wrap(ui.available_width()).show(ui);
}

/// Wrapped text in the danger ink that assistive technology announces, such as why an
/// action failed.
pub(crate) fn alert(ui: &mut Ui, body: &str) {
    let ink = Palette::current(ui.ctx()).tone(Tone::Danger).ink;
    Text::body(body, ink)
        .role(Role::Alert)
        .wrap(ui.available_width())
        .show(ui);
}

/// A key cap, as in shortcut help and key hints.
pub(crate) fn kbd(ui: &mut Ui, keys: &str) -> Response {
    let p = Palette::current(ui.ctx());
    let g = Text::mono(text::XS)
        .span(keys, weight::REGULAR, p.text_secondary)
        .galley(ui);
    let width = (g.size().x + 2.0 * space::S2).max(TAG_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(vec2(width, TAG_HEIGHT), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::ZERO,
        p.surface_subtle,
        Stroke::new(stroke::HAIRLINE, p.border_muted),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - g.size() / 2.0, g, p.text_secondary);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, keys));
    response
}

/// A small label, tinted for a status or outlined for a neutral tag.
pub(crate) fn tag(ui: &mut Ui, label: &str, tone: Option<Tone>) -> Response {
    let p = Palette::current(ui.ctx());
    let (ink, fill, edge) = match tone.map(|t| p.tone(t)) {
        Some(t) => (t.ink, t.tint, t.edge),
        None => (p.text_secondary, Color32::TRANSPARENT, p.border_muted),
    };
    let g = Text::of(label, text::XS, weight::SEMIBOLD, ink).galley(ui);
    let (rect, response) = ui.allocate_exact_size(
        vec2(g.size().x + 2.0 * space::S2, TAG_HEIGHT),
        Sense::hover(),
    );
    ui.painter().rect(
        rect,
        CornerRadius::ZERO,
        fill,
        Stroke::new(stroke::HAIRLINE, edge),
        StrokeKind::Inside,
    );
    ui.painter().galley(rect.center() - g.size() / 2.0, g, ink);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, label));
    response
}
