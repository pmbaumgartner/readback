//! The sidebar outline: headings with each section's item count; choosing one moves there. In Review
//! the current section holds the current block; in Edit it holds the caret, and
//! choosing a heading puts the caret on it.
use crate::{
    open_documents::Tab,
    review::navigation::{paint_bracket, set_aria_current},
    theme::{BRACKET, BRACKET_STROKE, CONTROL, Palette, space, text, weight},
    ui,
};
use egui::{
    Color32, Context, Id, Key, Rect, Response, Role, ScrollArea, Sense, Ui, WidgetInfo, pos2, vec2,
};
use readback_core::{ReviewSection, SectionKey};

/// A draft up to this size is parsed in the frame, so its outline and Edit's colors
/// never lag behind an edit: a fraction of a frame's work. A longer one is parsed on
/// the parser's thread.
pub(crate) const INLINE_INDEX: usize = 128 * 1024;

/// Where the outline last put the current row, and when a chosen heading gives Edit the
/// keys.
#[derive(Default)]
pub(crate) struct State {
    picker: Picker,
    /// The current key shown last frame, to keep a newly current row in view.
    shown: Option<SectionKey>,
    /// The pass in which a chosen heading asked for the editor to take the keys.
    focus_editor: Option<u64>,
}

impl State {
    /// Whether the editor takes the keys a chosen heading asked for, now: after the pass
    /// whose click chose it, which would move focus again, and once no modal holds focus,
    /// such as the sheet the outline was in. Answers yes once.
    pub(crate) fn take_focus_editor(&mut self, ctx: &Context) -> bool {
        let Some(chosen) = self.focus_editor else {
            return false;
        };
        let ready =
            ctx.cumulative_pass_nr() > chosen && ctx.memory(|m| m.top_modal_layer()).is_none();
        if ready {
            self.focus_editor = None;
        } else {
            ctx.request_repaint();
        }
        ready
    }
}

/// The outline; true when a heading was chosen.
pub(crate) fn show(ui: &mut Ui, tab: &mut Tab) -> bool {
    let p = Palette::current(ui.ctx());
    let chosen = match tab.kind() {
        // A suggestion preview is read whole; its outline would steer the hidden Review.
        crate::open_documents::SurfaceKind::Preview(_) => return false,
        crate::open_documents::SurfaceKind::Review => {
            let review = &tab.review;
            let current = review.current_section();
            let sections = &review.session.parsed.sections;
            list(ui, p, &mut tab.outline.shown, current, sections)
        }
        crate::open_documents::SurfaceKind::Edit => {
            let Some(editor) = tab.editor_mut() else {
                return false;
            };
            let caret = editor.caret();
            let last = tab.parse.last();
            let sections = last.map_or(&[][..], |(_, parse)| parse.sections.as_slice());
            let current = last
                .and_then(|(_, parse)| parse.section_at(caret))
                .map(|s| &s.key);
            if sections.is_empty() && tab.parse.is_pending() {
                ui::Text::of("Indexing outline…", text::SM, weight::REGULAR, p.text_muted).show(ui);
            }
            ui.add_enabled_ui(last.is_some_and(|(r, _)| r == tab.doc.revision()), |ui| {
                list(ui, p, &mut tab.outline.shown, current, sections)
            })
            .inner
        }
    };
    let Some(from) = chosen else {
        return ui::is_open(ui.ctx(), picker_id());
    };
    go_to(ui.ctx(), tab, from);
    true
}

fn go_to(ctx: &Context, tab: &mut Tab, from: usize) {
    match tab.kind() {
        crate::open_documents::SurfaceKind::Preview(_) => {}
        crate::open_documents::SurfaceKind::Review => {
            if let Some(block) = tab.review.session.parsed.block_at(from) {
                tab.review
                    .nav
                    .request(crate::review::navigation::Command::Follow(block));
            }
            // The document takes the keys again.
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }
        crate::open_documents::SurfaceKind::Edit => {
            if let Some(editor) = tab.editor_mut() {
                editor.set_caret(from);
                tab.outline.focus_editor = Some(ctx.cumulative_pass_nr());
                ctx.request_repaint();
            }
        }
    }
}

/// The outline's heading and rows. Returns the source offset of a chosen heading.
fn list(
    ui: &mut Ui,
    p: &Palette,
    shown: &mut Option<SectionKey>,
    current: Option<&SectionKey>,
    sections: &[ReviewSection],
) -> Option<usize> {
    let mut chosen = None;
    let reveal = shown.as_ref() != current;
    if reveal {
        *shown = current.cloned();
    }
    let inner = ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), CONTROL),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add_space(space::S4);
                ui::Text::of("Outline", text::SM, weight::SEMIBOLD, p.text_secondary).show(ui);
                if sections.iter().any(|s| s.level > 0) {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let key = crate::shortcuts::label(&crate::shortcuts::GO_TO_HEADING);
                        let button = ui::Button::new("Go to…")
                            .name("Go to heading")
                            .variant(ui::Variant::Ghost)
                            .small();
                        if ui::tooltip(ui.add(button), &format!("Go to heading ({key})")).clicked()
                        {
                            open_picker(ui.ctx());
                        }
                    });
                }
            },
        );
        ScrollArea::vertical()
            .id_salt("outline")
            .auto_shrink(false)
            .show(ui, |ui| {
                for section in sections {
                    let is_current = current == Some(&section.key);
                    let r = row(ui, p, section, is_current);
                    if is_current && reveal {
                        r.scroll_to_me(None);
                    }
                    if r.clicked() {
                        chosen = Some(section.from);
                    }
                    // Escape returns from the outline to the document.
                    if r.has_focus()
                        && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape))
                    {
                        r.surrender_focus();
                    }
                }
            });
    });
    inner
        .response
        .widget_info(|| WidgetInfo::labeled(Role::Navigation, true, "Review outline"));
    chosen
}

/// One heading: indented by level, its title cut to one line (in full on hover when
/// cut), its item count at the end. The current one takes the selected fill, accent ink
/// and the bracket.
fn row(ui: &mut Ui, p: &Palette, section: &ReviewSection, current: bool) -> Response {
    let (key, level, open) = (&section.key, section.level, section.items);
    let title = if section.title.is_empty() {
        "Untitled heading"
    } else {
        &section.title
    };
    let width = ui.available_width();
    let indent = level.saturating_sub(1) as f32 * space::S5;
    let count = (open > 0).then(|| {
        ui::Text::of(
            &format!("{open} open"),
            text::SM,
            weight::REGULAR,
            p.text_secondary,
        )
        .galley(ui)
    });
    let count_w = count.as_ref().map_or(0.0, |g| g.size().x + 2.0 * space::S2);
    let weight = if level == 1 {
        weight::SEMIBOLD
    } else {
        weight::REGULAR
    };
    let max_width = (width - indent - count_w - space::S5 - space::S3 - space::S1).max(0.0);
    // Laid out before the row says its ink, which it is painted in.
    let g = ui::Text::of(title, text::MD, weight, Color32::PLACEHOLDER)
        .truncate(max_width)
        .galley(ui);
    let cut = g.elided;
    let height = g.size().y + 2.0 * space::S2;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let button = Rect::from_min_max(
        pos2(rect.min.x + indent, rect.min.y),
        pos2(rect.max.x - count_w - space::S1, rect.max.y),
    );
    let id = ui.scope_id().with(("outline", key));
    let (response, ink) = ui::nav_row(ui, id, (rect, button), (Role::Button, title), current);
    if current {
        set_aria_current(ui.ctx(), response.id);
    }
    let painter = ui.painter();
    if current {
        let bracket = Rect::from_min_max(
            pos2(button.min.x, button.min.y + space::S2),
            pos2(button.min.x + BRACKET, button.max.y - space::S2),
        );
        paint_bracket(painter, bracket, BRACKET_STROKE, p.focus);
    }
    painter.galley(
        pos2(
            button.min.x + space::S5,
            button.center().y - g.size().y / 2.0,
        ),
        g,
        ink,
    );
    if let Some(g) = count {
        let pos = pos2(
            rect.max.x - space::S2 - g.size().x,
            rect.center().y - g.size().y / 2.0,
        );
        let label = format!("{open} review {}", if open == 1 { "item" } else { "items" });
        let r = Rect::from_min_size(pos, g.size());
        painter.galley(pos, g, p.text_secondary);
        ui.interact(
            r,
            ui.scope_id().with(("outline-count", key)),
            Sense::hover(),
        )
        .on_hover_text(&label)
        .widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
    }
    if cut {
        response.on_hover_text(title)
    } else {
        response
    }
}

#[derive(Default)]
struct Picker {
    query: String,
    selected: usize,
}

fn picker_id() -> Id {
    Id::NULL.with("go-to-heading")
}

pub(crate) fn open_picker(ctx: &Context) {
    ui::toggle(ctx, picker_id());
}

/// Filter the same headings as the sidebar, with arrows and Enter in the search field.
pub(crate) fn picker(ctx: &Context, mut tab: Option<&mut Tab>) {
    let id = picker_id();
    let open = ui::is_open(ctx, id) && tab.as_ref().is_some_and(|t| !t.previewing());
    let shown = ui::dialog(
        ctx,
        id,
        open,
        (ui::ModalKind::Dialog, "Go to heading"),
        |ui, overlay| {
            let tab = tab.as_mut()?;
            let state = &mut tab.outline.picker;
            if overlay.opened {
                *state = Picker::default();
            }
            let sections = tab
                .parse
                .parsed(tab.doc.revision())
                .map(|p| p.sections.as_slice());
            let chosen = state.show(ui, sections, overlay.opened);
            overlay.close = chosen.is_some();
            chosen
        },
    );
    if let (Some(tab), Some(position)) = (tab, shown.and_then(|s| s.inner)) {
        go_to(ctx, tab, position);
    }
}

impl Picker {
    fn show(
        &mut self,
        ui: &mut Ui,
        sections: Option<&[ReviewSection]>,
        opened: bool,
    ) -> Option<usize> {
        use crate::theme::{FontKind, face};
        use egui::{Modifiers, TextEdit};
        let p = Palette::current(ui.ctx());
        let id = picker_id().with("query");
        let focused = opened || ui.memory(|m| m.has_focus(id));
        let [up, down, enter] = ui.input_mut(|i| {
            [Key::ArrowUp, Key::ArrowDown, Key::Enter]
                .map(|key| focused && i.consume_key(Modifiers::NONE, key))
        });
        // Keep the search field still as the result list shrinks.
        ui.set_height(ui.available_height().min(CONTROL * 12.0));
        let title = ui::Text::of("Go to heading", text::MD, weight::SEMIBOLD, p.text).show(ui);
        let width = ui.available_width();
        let field = ui
            .add(
                TextEdit::singleline(&mut self.query)
                    .id(id)
                    .font(face(FontKind::Sans, text::MD, weight::REGULAR, false).0)
                    .desired_width(width)
                    .min_size(vec2(width, CONTROL))
                    .hint_text("Search headings"),
            )
            .labelled_by(title.id);
        if opened {
            field.request_focus();
        }
        if field.changed() {
            self.selected = 0;
        }
        let Some(sections) = sections else {
            ui::Text::body("Indexing outline…", p.text_muted).show(ui);
            return None;
        };
        let query = self.query.trim().to_lowercase();
        let matches: Vec<_> = sections
            .iter()
            .filter(|s| {
                s.level > 0 && (query.is_empty() || s.title.to_lowercase().contains(&query))
            })
            .collect();
        if matches.is_empty() {
            ui::Text::body("No matching headings", p.text_muted).show(ui);
            return None;
        }
        if up {
            self.selected = self.selected.saturating_sub(1);
        }
        if down {
            self.selected = self.selected.saturating_add(1);
        }
        self.selected = self.selected.min(matches.len() - 1);
        let mut chosen = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for (i, heading) in matches.iter().enumerate() {
                let selected = i == self.selected;
                let r = row(ui, p, heading, selected);
                if selected && (opened || field.changed() || up || down) {
                    r.scroll_to_me(None);
                }
                if r.clicked() || (selected && enter) {
                    chosen = Some(heading.from);
                }
            }
        });
        chosen
    }
}
