//! Buttons in three variants, and the segmented choice that sits in a well.
use super::{
    Text, faded, focus_ring,
    text::{KeyHint, KeyStyle},
};
use crate::{
    icons::Icon,
    theme::{
        CONTROL, CONTROL_SM, ICON, PRESS, Palette, Tone, margin, radius, space, stroke, text,
        weight,
    },
};
use egui::{
    Color32, Frame, InnerResponse, Response, Role, Sense, Stroke, StrokeKind, Ui, Widget,
    WidgetInfo, pos2, vec2,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Variant {
    /// The one solid primary action on a surface.
    Default,
    /// A raised action with an edge.
    Secondary,
    /// A bare action; raised when it is a pressed toggle.
    Ghost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Size {
    Md,
    Sm,
}

/// A button. Icon-only buttons need an accessible name, given with `icon_only`.
pub(crate) struct Button<'a> {
    label: Option<&'a str>,
    name: Option<&'a str>,
    icon: Option<Icon>,
    variant: Variant,
    size: Size,
    tone: Option<Tone>,
    pressed: Option<bool>,
    open: bool,
    enabled: bool,
    min_width: f32,
    reserve: &'a [&'a str],
    key: Option<&'a str>,
}

impl<'a> Button<'a> {
    pub(crate) fn new(label: &'a str) -> Self {
        Self {
            label: Some(label),
            ..Self::bare()
        }
    }
    /// A lone icon, named for assistive technology and its tooltip.
    pub(crate) fn icon_only(icon: Icon, name: &'a str) -> Self {
        Self {
            name: Some(name),
            icon: Some(icon),
            variant: Variant::Ghost,
            ..Self::bare()
        }
    }
    fn bare() -> Self {
        Self {
            label: None,
            name: None,
            icon: None,
            variant: Variant::Secondary,
            size: Size::Md,
            tone: None,
            pressed: None,
            open: false,
            enabled: true,
            min_width: 0.0,
            reserve: &[],
            key: None,
        }
    }
    pub(crate) fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }
    pub(crate) fn variant(mut self, variant: Variant) -> Self {
        self.variant = variant;
        self
    }
    pub(crate) fn small(mut self) -> Self {
        self.size = Size::Sm;
        self
    }
    pub(crate) fn tone(mut self, tone: impl Into<Option<Tone>>) -> Self {
        self.tone = tone.into();
        self
    }
    /// A toggle: pressed reads as raised.
    pub(crate) fn pressed(mut self, pressed: bool) -> Self {
        self.pressed = Some(pressed);
        self
    }
    /// Its menu or popup is open.
    pub(crate) fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    /// An accessible name different from the visible label.
    pub(crate) fn name(mut self, name: &'a str) -> Self {
        self.name = Some(name);
        self
    }
    pub(crate) fn min_width(mut self, width: f32) -> Self {
        self.min_width = width;
        self
    }
    /// Keep room for the widest of these labels, so a label that changes keeps the width.
    pub(crate) fn reserve(mut self, labels: &'a [&'a str]) -> Self {
        self.reserve = labels;
        self
    }
    /// The key that does the same, written after the icon or label.
    pub(crate) fn key(mut self, key: &'a str) -> Self {
        self.key = Some(key);
        self
    }

    /// The fill and edge. Open menus keep their trigger highlighted.
    fn surface(&self, p: &Palette, hovered: bool) -> (Color32, Color32) {
        let active = self.enabled && (hovered || self.open);
        match self.variant {
            Variant::Default => {
                let fill = if active { p.accent_hover } else { p.accent };
                (fill, fill)
            }
            Variant::Secondary => match (self.tone.map(|t| p.tone(t)), active) {
                (Some(t), true) => (t.hover, t.tone),
                (Some(t), false) => (t.tint, t.edge),
                (None, true) => (p.control_hover, p.border),
                (None, false) => (p.raised, p.raised_edge),
            },
            // A chosen option keeps its higher-contrast edge even under the pointer.
            Variant::Ghost if self.pressed == Some(true) => (p.raised, p.border),
            Variant::Ghost if active => (p.control_hover, Color32::TRANSPARENT),
            Variant::Ghost => (Color32::TRANSPARENT, Color32::TRANSPARENT),
        }
    }
}

impl Widget for Button<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let p = Palette::current(ui.ctx());
        let height = match self.size {
            Size::Md => CONTROL,
            Size::Sm => CONTROL_SM,
        };
        let tone = self.tone.map(|t| p.tone(t));
        let ink = match (self.variant, tone) {
            (Variant::Default, _) => p.accent_foreground,
            (_, Some(t)) => t.ink,
            _ => p.text,
        };
        let ink = faded(ink, self.enabled);
        let weight = if self.variant == Variant::Default {
            weight::SEMIBOLD
        } else {
            weight::MEDIUM
        };
        let label = self
            .label
            .map(|l| Text::of(l, text::MD, weight, ink).galley(ui));
        let key = self.key.map(|keys| {
            let style = match self.variant {
                Variant::Default => KeyStyle::OnAccent,
                _ if self.size == Size::Sm && self.icon.is_none() => KeyStyle::Inline,
                _ => KeyStyle::Cap,
            };
            KeyHint::new(ui, keys, style, self.enabled)
        });
        let label_width = label.as_ref().map_or(0.0, |g| g.size().x);
        let reserved_width = self
            .reserve
            .iter()
            .map(|l| Text::of(l, text::MD, weight, ink).galley(ui).size().x)
            .fold(label_width, f32::max);
        let pad = match (label.is_some(), key.is_some(), self.size) {
            (false, false, _) => 0.0,
            (false, true, _) => space::S3,
            (true, _, Size::Md) => space::S5,
            (true, true, Size::Sm) if self.icon.is_none() => space::S2,
            (true, _, Size::Sm) => space::S4,
        };
        let parts = [
            self.icon.map(|_| ICON),
            label.as_ref().map(|_| label_width),
            key.as_ref().map(|hint| hint.size.x),
        ];
        let parts = parts.iter().flatten();
        let content = parts.clone().sum::<f32>() + space::S2 * (parts.count().max(1) - 1) as f32;
        let square = label.is_none() && key.is_none();
        // Keep the hit target fixed while centering the visible icon and label together.
        let width = if square {
            height
        } else {
            content + 2.0 * pad + (reserved_width - label_width)
        }
        .max(self.min_width);
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
        let name = self.name.or(self.label).unwrap_or_default().to_owned();
        let (enabled, pressed) = (self.enabled, self.pressed);
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(Role::Button, enabled, &name);
            info.selected = pressed;
            info
        });
        if let Some(key) = self.key {
            ui.ctx()
                .accesskit_node_builder(response.id, |node| node.set_keyboard_shortcut(key));
        }
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let held = self.enabled && response.is_pointer_button_down_on();
        let (fill, edge) = self.surface(p, response.hovered());
        let rect = if held { rect.translate(PRESS) } else { rect };
        let painter = ui.painter();
        painter.rect(
            rect,
            radius::CONTROL,
            faded(fill, self.enabled),
            Stroke::new(stroke::HAIRLINE, faded(edge, self.enabled)),
            StrokeKind::Inside,
        );
        let cy = rect.center().y;
        let mut x = rect.center().x - content / 2.0;
        if let Some(icon) = self.icon {
            icon.paint(ui, pos2(x + ICON / 2.0, cy), ICON, ink);
            x += ICON + space::S2;
        }
        if let Some(g) = label {
            painter.galley(pos2(x, cy - g.size().y / 2.0), g, ink);
            x += label_width + space::S2;
        }
        if let Some(hint) = key {
            let center = pos2(x + hint.size.x / 2.0, cy);
            hint.paint(ui, center);
        }
        focus_ring(ui, &response);
        response
    }
}

/// A choice of a few: a recessed track with the chosen option raised. Returns the
/// option clicked this frame, if any.
pub(crate) fn segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    name: &str,
    options: &[(T, &str)],
    value: T,
    enabled: bool,
) -> Option<T> {
    let mut clicked = None;
    segments(ui, name, enabled, |ui| {
        for &(option, label) in options {
            let chosen = option == value;
            // One weight in every state, so a choice never changes the width.
            let r = ui.add(
                Button::new(label)
                    .variant(Variant::Ghost)
                    .small()
                    .pressed(chosen)
                    .enabled(enabled),
            );
            if r.clicked() {
                clicked = Some(option);
            }
        }
    });
    clicked
}

/// The common track, height and accessible group for a row of choices.
pub(crate) fn segments(ui: &mut Ui, name: &str, enabled: bool, add: impl FnOnce(&mut Ui)) {
    let inner = well(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.set_height(CONTROL);
            add(ui);
        });
    });
    inner
        .response
        .widget_info(|| WidgetInfo::labeled(Role::Group, enabled, name));
}

/// A recessed well holding a group of small controls, such as a segmented choice.
pub(crate) fn well<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
    let p = Palette::current(ui.ctx());
    Frame::new()
        .fill(p.well)
        .corner_radius(radius::PANEL)
        .inner_margin(margin(space::S1, 0.0))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = space::S1;
            content(ui)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secondary_buttons_change_fill_on_hover_in_both_schemes() {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            let p = Palette::of(theme);
            for tone in [None, Some(Tone::Success), Some(Tone::Danger)] {
                let button = Button::new("Action").tone(tone);
                let resting = button.surface(p, false);
                assert_ne!(resting.0, button.surface(p, true).0, "{theme:?} {tone:?}");
                assert_eq!(resting, button.enabled(false).surface(p, true));
            }
        }
    }
}
