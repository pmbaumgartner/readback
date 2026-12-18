//! Text in the chrome's faces, and the small shapes that carry it: key caps and tags.
use crate::theme::{
    CONTROL, FontKind, KEYCAP_EDGE_OPACITY, Palette, TAG_HEIGHT, Tone, face, leading, radius,
    space, stroke, text, weight,
};
use egui::{
    Color32, Galley, Pos2, Rect, Response, Role, Sense, Stroke, StrokeKind, TextFormat, Ui, Vec2,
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

    /// The same straight underline or strike and fill used for inline changes.
    pub(crate) fn change(mut self, text: &str, deleted: bool, p: &Palette) -> Self {
        let (color, background) = if deleted {
            (p.tone(Tone::Danger).ink, p.deletion_fill)
        } else {
            (p.tone(Tone::Success).ink, p.addition_fill)
        };
        let (font_id, coords) = face(self.font, self.size, weight::MEDIUM, false);
        let rule = Stroke::new(stroke::HAIRLINE, color);
        self.job.append(
            text,
            0.0,
            TextFormat {
                font_id,
                coords,
                color,
                background,
                strikethrough: if deleted { rule } else { Stroke::NONE },
                underline: if deleted { Stroke::NONE } else { rule },
                ..Default::default()
            },
        );
        self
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

/// A single-line field. Invalid input keeps its error color while focused.
pub(crate) fn text_field(
    ui: &mut Ui,
    edit: egui::TextEdit<'_>,
    width: f32,
    invalid: bool,
) -> Response {
    let response = ui.add(
        edit.font(face(FontKind::Sans, text::MD, weight::REGULAR, false).0)
            .desired_width(width)
            .min_size(vec2(width, CONTROL)),
    );
    field_edge(ui, &response, invalid);
    response
}

/// Focus and validation for both single-line fields and multiline drafts.
pub(crate) fn field_edge(ui: &Ui, response: &Response, invalid: bool) {
    if invalid || response.has_focus() {
        let p = Palette::current(ui.ctx());
        let edge = if invalid {
            p.tone(Tone::Danger).tone
        } else {
            p.focus
        };
        let thickness = if response.has_focus() {
            stroke::MARK
        } else {
            stroke::HAIRLINE
        };
        ui.painter().rect_stroke(
            response.rect,
            radius::CONTROL,
            Stroke::new(thickness, edge),
            StrokeKind::Inside,
        );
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

/// A measured shortcut, drawn by itself or inside a button's hit target.
pub(super) struct KeyHint {
    text: Arc<Galley>,
    pub(super) size: Vec2,
    frame: Option<(Color32, Color32)>,
}

pub(super) enum KeyStyle {
    Cap,
    OnAccent,
    Inline,
}

impl KeyHint {
    pub(super) fn new(ui: &Ui, keys: &str, style: KeyStyle, enabled: bool) -> Self {
        let p = Palette::current(ui.ctx());
        let (ink, frame) = match style {
            KeyStyle::Cap => (p.text_secondary, Some((p.surface_subtle, p.border_muted))),
            KeyStyle::OnAccent => (
                p.accent_foreground,
                Some((
                    Color32::TRANSPARENT,
                    p.accent_foreground.gamma_multiply(KEYCAP_EDGE_OPACITY),
                )),
            ),
            KeyStyle::Inline => (p.control_hint, None),
        };
        let text = Text::mono(text::XS)
            .span(keys, weight::REGULAR, super::faded(ink, enabled))
            .galley(ui);
        let size = if frame.is_some() {
            vec2(
                (text.size().x + 2.0 * space::S2).max(TAG_HEIGHT),
                TAG_HEIGHT,
            )
        } else {
            text.size()
        };
        let frame =
            frame.map(|(fill, edge)| (super::faded(fill, enabled), super::faded(edge, enabled)));
        Self { text, size, frame }
    }

    pub(super) fn paint(self, ui: &Ui, center: Pos2) {
        if let Some((fill, edge)) = self.frame {
            ui.painter().rect(
                Rect::from_center_size(center, self.size),
                radius::SMALL,
                fill,
                Stroke::new(stroke::HAIRLINE, edge),
                StrokeKind::Inside,
            );
        }
        ui.painter().galley(
            center - self.text.size() / 2.0,
            self.text,
            Color32::PLACEHOLDER,
        );
    }
}

/// A standalone key cap, as in shortcut help and key hints.
pub(crate) fn kbd(ui: &mut Ui, keys: &str) -> Response {
    let hint = KeyHint::new(ui, keys, KeyStyle::Cap, true);
    let (rect, response) = ui.allocate_exact_size(hint.size, Sense::hover());
    hint.paint(ui, rect.center());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, keys));
    response
}

/// Keep a status dot and its label together when a heading wraps.
pub(crate) fn tag(ui: &mut Ui, label: &str, tone: Option<Tone>) -> Response {
    let p = Palette::current(ui.ctx());
    let tone = tone.map(|t| p.tone(t));
    let (prefix, ink, size, weight) = match tone {
        Some(t) => (space::S3, t.ink, text::SM, weight::MEDIUM),
        None => (0.0, p.text_secondary, text::XS, weight::SEMIBOLD),
    };
    let g = Text::of(label, size, weight, ink).galley(ui);
    let padding = if tone.is_some() {
        prefix + space::S2
    } else {
        2.0 * space::S2
    };
    let (rect, response) =
        ui.allocate_exact_size(vec2(g.size().x + padding, TAG_HEIGHT), Sense::hover());
    let at = if let Some(t) = tone {
        let radius = prefix / 2.0;
        ui.painter()
            .circle_filled(rect.left_center() + vec2(radius, 0.0), radius, t.tone);
        rect.right_center() - vec2(g.size().x, g.size().y / 2.0)
    } else {
        ui.painter().rect_stroke(
            rect,
            radius::SMALL,
            Stroke::new(stroke::HAIRLINE, p.border_muted),
            StrokeKind::Inside,
        );
        rect.center() - g.size() / 2.0
    };
    ui.painter().galley(at, g, ink);
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, label));
    response
}
