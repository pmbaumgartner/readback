//! Rows: a menu's, a list's options, a switch, a navigation list's, and the select whose
//! list holds options.
use super::{Anchored, Text, faded, focus_ring, is_open};
use crate::{
    icons::Icon,
    theme::{
        CONTROL, ICON, Palette, SELECT_MIN_WIDTH, SWITCH_THUMB, SWITCH_TRACK, Tone, radius, space,
        text, weight,
    },
};
use egui::{
    Color32, CornerRadius, Id, Rect, Response, Role, Sense, Ui, Vec2, WidgetInfo, pos2, vec2,
};

/// A clickable row the width of its list: its label, the hover fill, what `trailing`
/// paints at its end, and the focus ring.
fn list_row(
    ui: &mut Ui,
    role: Role,
    label: &str,
    selected: Option<bool>,
    trailing: impl FnOnce(&mut Ui, Rect, &Palette),
) -> Response {
    let p = Palette::current(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), CONTROL), Sense::click());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(role, true, label);
        info.selected = selected;
        info
    });
    if response.hovered() || response.has_focus() {
        ui.painter()
            .rect_filled(rect, radius::CONTROL, p.control_hover);
    }
    let g = Text::of(label, text::MD, weight::REGULAR, p.text).galley(ui);
    ui.painter().galley(
        pos2(rect.min.x + space::S4, rect.center().y - g.size().y / 2.0),
        g,
        p.text,
    );
    trailing(ui, rect, p);
    focus_ring(ui, &response);
    response
}

/// A row in a menu: its label and an optional shortcut.
pub(crate) fn menu_item(ui: &mut Ui, label: &str, shortcut: Option<&str>) -> Response {
    list_row(ui, Role::MenuItem, label, None, |ui, rect, p| {
        if let Some(keys) = shortcut {
            let g = Text::of(keys, text::SM, weight::REGULAR, p.control_hint).galley(ui);
            ui.painter().galley(
                pos2(
                    rect.max.x - space::S4 - g.size().x,
                    rect.center().y - g.size().y / 2.0,
                ),
                g,
                p.control_hint,
            );
        }
    })
}

/// A list option: its label and, when chosen, a check in the accent.
fn option_row(ui: &mut Ui, label: &str, selected: bool) -> Response {
    list_row(
        ui,
        Role::ListBoxOption,
        label,
        Some(selected),
        |ui, rect, p| {
            if selected {
                let at = pos2(rect.max.x - space::S4 - ICON / 2.0, rect.center().y);
                Icon::Check.paint(ui, at, ICON, p.accent);
            }
        },
    )
}

/// A menu row that switches a setting on or off, with its track at the end.
pub(crate) fn switch_row(ui: &mut Ui, label: &str, on: bool) -> Response {
    list_row(ui, Role::Switch, label, Some(on), |ui, rect, p| {
        let painter = ui.painter();
        let track = Rect::from_min_size(
            pos2(
                rect.max.x - space::S4 - SWITCH_TRACK.x,
                rect.center().y - SWITCH_TRACK.y / 2.0,
            ),
            SWITCH_TRACK,
        );
        painter.rect_filled(
            track,
            radius::CONTROL,
            if on { p.accent } else { p.control_hint },
        );
        let inset = (SWITCH_TRACK.y - SWITCH_THUMB) / 2.0;
        let x = if on {
            track.max.x - inset - SWITCH_THUMB
        } else {
            track.min.x + inset
        };
        painter.rect_filled(
            Rect::from_min_size(pos2(x, track.min.y + inset), Vec2::splat(SWITCH_THUMB)),
            radius::SMALL,
            p.surface,
        );
    })
}

/// A row of a navigation list, such as an open document or an outline heading: clickable
/// over `hit` as `id`, named `name` in `role`. The current row takes the selected fill
/// across `row`, another the hover fill over `hit`. Returns its response and the ink its
/// label takes: the accent on the current row.
pub(crate) fn nav_row(
    ui: &Ui,
    id: Id,
    (row, hit): (Rect, Rect),
    (role, name): (Role, &str),
    current: bool,
) -> (Response, Color32) {
    let p = Palette::current(ui.ctx());
    let response = ui.interact(hit, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(role, true, name));
    if current {
        ui.painter()
            .rect_filled(row, CornerRadius::ZERO, p.selected);
    } else if response.hovered() {
        ui.painter()
            .rect_filled(hit, CornerRadius::ZERO, p.surface_hover);
    }
    focus_ring(ui, &response);
    (response, if current { p.accent } else { p.text })
}

/// A select: a recessed trigger reading "<prefix> <value>" that opens a list of options.
/// Returns the option chosen this frame.
pub(crate) struct Select<'a, T> {
    name: &'a str,
    prefix: &'a str,
    options: &'a [(T, &'a str)],
    value: T,
    tone: Option<Tone>,
    enabled: bool,
    description: Option<&'a str>,
}

impl<'a, T: Copy + PartialEq> Select<'a, T> {
    /// `name` is the trigger's accessible name.
    pub(crate) fn new(
        name: &'a str,
        prefix: &'a str,
        options: &'a [(T, &'a str)],
        value: T,
    ) -> Self {
        Self {
            name,
            prefix,
            options,
            value,
            tone: None,
            enabled: true,
            description: None,
        }
    }
    pub(crate) fn tone(mut self, tone: impl Into<Option<Tone>>) -> Self {
        self.tone = tone.into();
        self
    }
    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
    pub(crate) fn description_opt(mut self, description: Option<&'a str>) -> Self {
        self.description = description;
        self
    }

    pub(crate) fn show(self, ui: &mut Ui, id: Id) -> Option<T> {
        let p = Palette::current(ui.ctx());
        let list = id.with("list");
        let open = is_open(ui.ctx(), list);
        let tone = self.tone.map(|t| p.tone(t));
        let current = self
            .options
            .iter()
            .find(|(o, _)| *o == self.value)
            .map_or("", |(_, l)| *l);
        let ink = faded(tone.map_or(p.text, |t| t.ink), self.enabled);
        let quiet = faded(tone.map_or(p.text_secondary, |t| t.ink), self.enabled);
        let prefix = Text::of(self.prefix, text::MD, weight::REGULAR, quiet).galley(ui);
        let value = Text::of(current, text::MD, weight::MEDIUM, ink).galley(ui);
        let prefix_gap = if self.prefix.is_empty() {
            0.0
        } else {
            space::S2
        };
        let width =
            2.0 * space::S4 + prefix.size().x + prefix_gap + value.size().x + ICON + space::S2;
        let (rect, _) = ui.allocate_exact_size(vec2(width, CONTROL), Sense::hover());
        let sense = if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, id, sense);
        let list_width = self
            .options
            .iter()
            .filter(|_| open || response.clicked())
            .map(|(_, l)| {
                Text::of(l, text::MD, weight::REGULAR, p.text)
                    .galley(ui)
                    .size()
                    .x
            })
            .fold(SELECT_MIN_WIDTH, |w, l| {
                w.max(l + ICON + 3.0 * space::S4 + 2.0 * space::S2)
            });
        let (enabled, name) = (self.enabled, self.name);
        response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, name));
        let description = self.description.map(str::to_owned);
        ui.ctx().accesskit_node_builder(id, |node| {
            node.set_expanded(open);
            if let Some(d) = description {
                node.set_description(d);
            }
        });
        let fill = match (tone, self.enabled && (response.hovered() || open)) {
            (Some(t), true) => t.hover,
            (Some(t), false) => t.tint,
            (None, true) => p.well_hover,
            (None, false) => p.well,
        };
        let painter = ui.painter();
        painter.rect_filled(rect, radius::CONTROL, fill);
        let cy = rect.center().y;
        let mut x = rect.min.x + space::S4;
        let w = prefix.size().x;
        painter.galley(pos2(x, cy - prefix.size().y / 2.0), prefix, quiet);
        x += w + prefix_gap;
        let w = value.size().x;
        painter.galley(pos2(x, cy - value.size().y / 2.0), value, ink);
        x += w + space::S2;
        let chevron = if open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        chevron.paint(ui, pos2(x + ICON / 2.0, cy), ICON, ink);
        focus_ring(ui, &response);
        Anchored::list(list, self.name, list_width)
            .show(&response, |ui, overlay| {
                let mut chosen = None;
                for &(option, label) in self.options {
                    let row = option_row(ui, label, option == self.value);
                    if overlay.opened && option == self.value {
                        row.request_focus();
                    }
                    if row.clicked() {
                        chosen = Some(option);
                        overlay.close = true;
                    }
                }
                chosen
            })
            .flatten()
    }
}
