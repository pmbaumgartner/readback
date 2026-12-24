//! The header: the documents trigger, the active document's name and mode;
//! in Review its view select, position and waiting count; then the document comment and
//! the trailing actions, Copy path, Appearance, the keyboard button and Send feedback.
//! It gives way a step at a time to a narrow window. The disk notice below it explains
//! failed saves and changes on disk.
mod changes;
mod review_controls;
mod send_feedback;
mod word_count;

use super::{App, sidebar::Sidebar};
use crate::{
    document::{SaveState, Write},
    icons::Icon,
    open_documents::{LocalCopy, Mode, OpenDocuments, Tab},
    prose::Prose,
    theme::{
        self, CONTROL, HEADER_NAME_NARROW, HEADER_NAME_WIDTH, PROSE_SIZE, PROSE_SIZE_MAX,
        PROSE_SIZE_MIN, Palette, Tone, space, text, weight,
    },
    ui::{self, Button},
};
use egui::{Context, Id, Layout, Role, Sense, Ui, WidgetInfo};
use readback_backend::{
    reviews::ReviewBroker,
    state::{Appearance, ReadingWidth, TextFace},
};
use readback_core::Projection;

/// How a save state shows in the disk notice.
impl SaveState {
    /// The notice's title doubles as the accessible save status.
    pub(super) fn title(self) -> Option<&'static str> {
        match self {
            SaveState::Saved | SaveState::Saving => None,
            SaveState::Failed => Some("Save failed"),
            SaveState::Changed => Some("File changed on disk"),
            SaveState::Conflict => Some("Save conflict"),
            SaveState::Paused => Some("Autosave paused"),
        }
    }

    /// A failed save is danger; a disk change is a warning.
    pub(super) fn tone(self) -> Tone {
        if self == SaveState::Failed {
            Tone::Danger
        } else {
            Tone::Warning
        }
    }

    /// The disk notice's explanation.
    fn explanation(self) -> &'static str {
        match self {
            SaveState::Conflict => {
                "This file changed on disk while you have unsaved edits. Autosave is paused so your draft will not overwrite those changes."
            }
            SaveState::Paused => {
                "Autosave is paused. Reload to use the file on disk or overwrite it with your local changes."
            }
            _ => {
                "Readback found a newer version of this file on disk. Reload to use that version, or overwrite it with your current draft."
            }
        }
    }
}

impl App {
    /// The header's groups: the document and its mode; in Review, the view and the current
    /// block; then what needs the reviewer, and actions.
    ///
    /// In a narrow window the header gives way a step at a time (see [`Fit`]), last of
    /// all onto two rows: it measures what it needed this frame and lays out at the next
    /// step on the next.
    pub(super) fn header(&mut self, ui: &mut Ui, p: &Palette) {
        let reviews = self.registry.reviews();
        let Self {
            open_documents,
            sidebar,
            notice,
            distraction_free,
            ..
        } = self;
        let fit = fit(ui.ctx());
        let two_rows = fit.has(Fit::TWO_ROWS);
        let available = ui.max_rect().width();
        let layout = if two_rows {
            Layout::top_down(egui::Align::Min)
        } else {
            Layout::left_to_right(egui::Align::Center)
        };
        let (need, content) = ui
            .with_layout(layout, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(space::S4, space::S3);
                let lead = ui
                    .horizontal(|ui| {
                        ui.set_height(CONTROL);
                        if let Some(n) = lead(ui, p, sidebar, open_documents, fit) {
                            *notice = Some(n);
                        }
                        ui.min_rect().width()
                    })
                    .inner;
                let Some(tab) = open_documents.active_mut() else {
                    return (lead, Id::NULL);
                };
                let size = egui::vec2(ui.available_width(), CONTROL);
                let end_layout = Layout::right_to_left(egui::Align::Center);
                let (end, content) = ui
                    .allocate_ui_with_layout(size, end_layout, |ui| {
                        ui.set_height(CONTROL);
                        let content = end(ui, tab, reviews, fit, distraction_free);
                        (ui.min_rect().width(), content)
                    })
                    .inner;
                let need = if two_rows {
                    lead.max(end)
                } else {
                    lead + space::S4 + end
                };
                (
                    need,
                    content.with((
                        tab.path(),
                        tab.mode(),
                        view_label(tab.view()),
                        show_views(tab),
                    )),
                )
            })
            .inner;
        measure(
            ui.ctx(),
            content.with(self.sidebar.docked()),
            need,
            available,
        );
    }

    /// The disk notice: what changed and the reviewer's choices.
    pub(super) fn disk_notice(&mut self, ui: &mut Ui, p: &Palette) {
        let Some(tab) = self.open_documents.active_mut() else {
            return;
        };
        let state = tab.doc.state();
        let Some(title) = state.title() else {
            return;
        };
        #[derive(Clone, Copy)]
        enum DiskAction {
            Reload,
            Pause,
            Overwrite,
        }
        let warning = p.tone(state.tone());
        let mut draft = tab.review.unsaved_draft();
        let kind = draft.as_ref().map(|d| d.kind);
        let mut action = None;
        ui.horizontal_top(|ui| {
            Icon::TriangleAlert.show(ui, theme::ICON, warning.tone);
            ui.vertical(|ui| {
                let status = ui::Text::of(title, text::MD, weight::SEMIBOLD, warning.ink)
                    .role(Role::Status)
                    .show(ui);
                if let Some(reason) = tab.doc.failure() {
                    ui.ctx()
                        .accesskit_node_builder(status.id, |node| node.set_description(reason));
                    let retry = crate::bindings::label(&crate::bindings::SAVE);
                    ui::alert(
                        ui,
                        &format!("Your edits are still open. Press {retry} to retry. {reason}"),
                    );
                    return;
                }
                if let Some(kind) = kind {
                    let message = format!(
                        "Reload keeps a copy of your unsaved {kind}. Overwrite replaces the file."
                    );
                    ui::paragraph(ui, &message, p.text_secondary);
                } else {
                    ui::paragraph(ui, state.explanation(), p.text_secondary);
                }
                ui.add_space(space::S2);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add(
                            Button::new("Reload from disk")
                                .icon(Icon::RefreshCcw)
                                .small(),
                        )
                        .clicked()
                    {
                        action = Some(DiskAction::Reload);
                    }
                    if state != SaveState::Paused
                        && ui
                            .add(
                                Button::new("Keep editing with autosave paused")
                                    .icon(Icon::PencilLine)
                                    .small(),
                            )
                            .clicked()
                    {
                        action = Some(DiskAction::Pause);
                    }
                    if let Some(draft) = &mut draft
                        && copy_button(ui, "Copy unsaved draft", *draft.copied)
                    {
                        *draft.copied = Some(ui::Copied::copy(ui.ctx(), draft.text.to_owned()));
                    }
                    if ui
                        .add(
                            Button::new("Overwrite disk file")
                                .icon(Icon::Upload)
                                .small()
                                .tone(Tone::Danger),
                        )
                        .clicked()
                    {
                        action = Some(DiskAction::Overwrite);
                    }
                });
            });
        });
        if tab.doc.dirty() || kind.is_some() {
            let id = Id::NULL.with(("confirm-reload", tab.doc.path()));
            if matches!(action, Some(DiskAction::Reload)) {
                // A pointer click can clear focus. Give the dialog a field to
                // restore on Cancel without moving the caret or resetting Undo.
                if let Some(field) = draft.and_then(|d| d.field)
                    && ui.memory(|m| m.focused().is_none())
                {
                    ui.memory_mut(|m| m.request_focus(field));
                }
                ui::toggle(ui.ctx(), id);
                action = None;
            }
            if confirm_reload(ui.ctx(), id, tab, kind, p) {
                action = Some(DiskAction::Reload);
            }
        }
        // A choice that fails while the disk still blocks the draft keeps the notice, and
        // says why at the window's foot.
        match action {
            Some(DiskAction::Reload) => {
                if let Err(e) = tab.reload()
                    && tab.doc.state().disk_changed()
                {
                    self.notice = Some(format!("{e:#}"));
                }
            }
            Some(DiskAction::Overwrite) => {
                if let Err(e) = tab.save(Write::Overwrite)
                    && let Some(message) = tab.save_problem(e)
                {
                    self.notice = Some(message);
                }
            }
            Some(DiskAction::Pause) => tab.doc.pause(),
            None => {}
        }
    }
}

fn confirm_reload(ctx: &Context, id: Id, tab: &Tab, draft: Option<&str>, p: &Palette) -> bool {
    let title = "Reload from disk?";
    ui::dialog(
        ctx,
        id,
        ui::is_open(ctx, id),
        (ui::ModalKind::Alert, title),
        |ui, overlay| {
            ui.spacing_mut().item_spacing.y = space::S4;
            ui::title(ui, title);
            let local = match draft {
                Some(kind) if tab.doc.dirty() => format!("Markdown edits and {kind}"),
                Some(kind) => kind.to_owned(),
                None => "Markdown edits".to_owned(),
            };
            let message = format!(
                "The file will reopen without your unsaved {local}. \
                 You can copy the text until you close this tab."
            );
            ui::paragraph(ui, &message, p.text_secondary);
            if tab.recovered.is_some() {
                ui::paragraph(
                    ui,
                    "This will replace the previous local copy.",
                    p.tone(Tone::Warning).ink,
                );
            }
            let row = egui::vec2(ui.available_width(), CONTROL);
            ui.allocate_ui_with_layout(row, Layout::right_to_left(egui::Align::Center), |ui| {
                let reload =
                    ui.add(Button::new("Reload and keep copy").variant(ui::Variant::Default));
                let cancel = ui.add(Button::new("Cancel"));
                if overlay.opened {
                    cancel.request_focus();
                }
                overlay.close = cancel.clicked() || reload.clicked();
                reload.clicked()
            })
            .inner
        },
    )
    .is_some_and(|shown| shown.inner)
}

/// Confirm on the button itself, keeping nearby destructive actions in place.
fn copy_button(ui: &mut Ui, label: &str, copied: Option<ui::Copied>) -> bool {
    let (icon, title) = if copied.is_some_and(|c| c.visible(ui.ctx())) {
        (Icon::Check, COPIED)
    } else {
        (Icon::Copy, label)
    };
    let response = ui.add(
        Button::new(title)
            .icon(icon)
            .small()
            .reserve(&[label, COPIED]),
    );
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_live(egui::accesskit::Live::Polite);
        if title == COPIED {
            node.set_description(label);
        }
    });
    response.clicked()
}

pub(super) fn recovered_text(ui: &mut Ui, copy: &mut LocalCopy, p: &Palette) -> bool {
    ui.horizontal_wrapped(|ui| {
        for (label, text) in [
            ("Copy previous draft", &copy.draft),
            ("Copy local Markdown", &copy.markdown),
        ] {
            let copied = copy
                .copied
                .filter(|(action, _)| *action == label)
                .map(|(_, c)| c);
            if let Some(text) = text
                && copy_button(ui, label, copied)
            {
                copy.copied = Some((label, ui::Copied::copy(ui.ctx(), text.clone())));
            }
        }
        let discard = ui
            .add(
                Button::new("Discard copy")
                    .variant(ui::Variant::Ghost)
                    .tone(Tone::Danger)
                    .small(),
            )
            .clicked();
        ui::Text::body("Kept until you close this tab.", p.text_secondary)
            .role(Role::Status)
            .show(ui);
        discard
    })
    .inner
}

/// The header's leading group: the documents trigger, then the active document's name,
/// the mode and, in Review, the view and the current block; a notice
/// when something could not be saved.
fn lead(
    ui: &mut Ui,
    p: &Palette,
    sidebar: &mut Sidebar,
    open_documents: &mut OpenDocuments,
    fit: Fit,
) -> Option<String> {
    sidebar.trigger(ui, fit.has(Fit::DOCUMENTS_ICON));
    let tab = open_documents.active_mut()?;
    file_name(ui, p, tab, fit.has(Fit::NAME_SHORT));
    let chosen = ui::segmented(
        ui,
        "Document mode",
        &[(Mode::Review, "Review"), (Mode::Edit, "Edit")],
        tab.mode(),
        !tab.previewing(),
    );
    let notice = match chosen {
        Some(mode) if mode != tab.mode() => tab
            .transition(mode.into())
            .err()
            .and_then(|e| tab.save_problem(e)),
        _ => None,
    };
    if tab.mode() == Mode::Review {
        let viewed = if show_views(tab) {
            view_select(ui, tab, fit.has(Fit::VIEW_SHORT))
        } else {
            None
        };
        if tab.previewing() {
            if ui.add(Button::new("Return to Review").small()).clicked() {
                let _ = tab.transition(Mode::Review.into());
            }
        } else {
            review_controls::position_controls(ui, &mut tab.review, fit.has(Fit::POSITION_SHORT));
        }
        return notice.or(viewed);
    }
    notice
}

fn show_views(tab: &Tab) -> bool {
    tab.previewing() || tab.review.drafting() || !tab.review.session.parsed.markup_parts.is_empty()
}

/// Draw right to left. Return a cache key for the controls we measured, including
/// their actual labels, so a change in review state can expand a compact header.
fn end(
    ui: &mut Ui,
    tab: &mut Tab,
    reviews: &ReviewBroker,
    fit: Fit,
    distraction_free: &mut bool,
) -> Id {
    let waiting = tab.review.waiting_on_reviewer().count();
    let short = fit.has(Fit::WAITING_SHORT);
    let actions = send_feedback::buttons(ui, tab, reviews, short, waiting);
    crate::shortcuts::button(ui);
    appearance_menu(ui, distraction_free);
    copy_path(ui, tab, fit.has(Fit::COPY_ICON));
    if let Some(view) = tab.view() {
        preview_status(ui, view);
    }

    let mut key = Id::NULL.with(actions);
    if tab.mode() == Mode::Review {
        let enabled = !tab.previewing();
        review_controls::document_comment_button(ui, &mut tab.review, enabled);
        let words = word_count::button(ui, tab, fit.has(Fit::WORDS_ICON));
        if enabled {
            let approved = matches!(actions.0, Some(send_feedback::Next::Approved));
            review_controls::waiting_controls(ui, &mut tab.review, short, waiting, approved);
        }
        // The position readout reserves enough width for its largest value.
        let digits = tab
            .review
            .block_position()
            .map(|(_, total)| total.to_string().len());
        key = key.with((waiting, digits, words));
    }
    key
}

/// The document's file name, shortened to fit, with its full path on hover.
fn file_name(ui: &mut Ui, p: &Palette, tab: &Tab, short: bool) {
    let name = tab.name();
    let width = if short {
        HEADER_NAME_NARROW
    } else {
        HEADER_NAME_WIDTH
    };
    ui::Text::of(&name, text::MD, weight::SEMIBOLD, p.text)
        .truncate(width)
        .show(ui)
        .on_hover_text(tab.path().display().to_string());
}

/// How far the header has given way to a narrow window. Each step keeps one more
/// control to its icon or shortens it, in this order, until everything fits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Fit(u8);

impl Fit {
    const COPY_ICON: Self = Self(1);
    const WORDS_ICON: Self = Self(2);
    const WAITING_SHORT: Self = Self(3);
    const VIEW_SHORT: Self = Self(4);
    const DOCUMENTS_ICON: Self = Self(5);
    const POSITION_SHORT: Self = Self(6);
    const NAME_SHORT: Self = Self(7);
    /// The actions move to a second row.
    const TWO_ROWS: Self = Self(8);
    const STEPS: usize = 9;

    /// Whether the header has taken this step.
    fn has(self, step: Self) -> bool {
        self >= step
    }
}

/// The header's step, and the width it needed at each step for what it showed.
#[derive(Clone, Default)]
struct FitState {
    fit: u8,
    /// What the header shows, apart from the window's width; a change forgets the widths.
    content: Option<Id>,
    /// The width needed at each step; zero until measured.
    need: [f32; Fit::STEPS],
}

fn fit_id() -> Id {
    Id::NULL.with("header-fit")
}

/// The step to lay the header out at this frame.
fn fit(ctx: &Context) -> Fit {
    Fit(ctx
        .data(|d| d.get_temp::<FitState>(fit_id()))
        .unwrap_or_default()
        .fit)
}

/// Record what the header needed at its step, and step further in or back out for the
/// next frame. A step back out is taken once the width it needed fits, or to measure it
/// again after the content changed.
fn measure(ctx: &Context, content: Id, need: f32, available: f32) {
    let mut state = ctx
        .data(|d| d.get_temp::<FitState>(fit_id()))
        .unwrap_or_default();
    if state.content != Some(content) {
        state.content = Some(content);
        state.need = [0.0; Fit::STEPS];
    }
    let step = usize::from(state.fit);
    state.need[step] = need;
    let before = state.fit;
    if need > available && step + 1 < Fit::STEPS {
        state.fit += 1;
    } else if need <= available && step > 0 && state.need[step - 1] <= available {
        state.fit -= 1;
    }
    if state.fit != before {
        ctx.request_repaint();
    }
    ctx.data_mut(|d| d.insert_temp(fit_id(), state));
}

/// What a preview tells the reviewer, in the view select and its announcement.
const PREVIEW_DESCRIPTION: &str = "Read-only preview. This view does not change the file.";

/// A suggestion view's name: the document with its review markup, or a preview.
fn view_label(view: Option<Projection>) -> &'static str {
    match view {
        None => "Changes",
        Some(Projection::Original) => "Original",
        Some(Projection::Proposed) => "Proposed result",
    }
}

/// "View: Changes", "Original" or "Proposed result", without "View:" when
/// short. Choosing a view saves the draft first; a preview opens only once the file
/// holds it, and otherwise the reason is returned.
fn view_select(ui: &mut Ui, tab: &mut Tab, short: bool) -> Option<String> {
    let previewing = tab.previewing();
    let view = tab.view();
    let name = format!("Suggestion view: {}", view_label(view));
    let enabled = previewing || tab.doc.can_save();
    let prefix = if short { "" } else { "View:" };
    let views =
        [None, Some(Projection::Original), Some(Projection::Proposed)].map(|v| (v, view_label(v)));
    let chosen = ui::Select::new(&name, prefix, &views, view)
        .tone(previewing.then_some(Tone::Warning))
        .enabled(enabled)
        .description_opt(previewing.then_some(PREVIEW_DESCRIPTION))
        .show(ui, Id::NULL.with("suggestion-view"));
    let target = chosen?.map_or(
        crate::open_documents::SurfaceKind::Review,
        crate::open_documents::SurfaceKind::Preview,
    );
    tab.transition(target)
        .err()
        .and_then(|e| tab.save_problem(e))
}

/// Announce the preview to assistive technology as a live status.
fn preview_status(ui: &mut Ui, view: Projection) {
    let text = format!("Preview: {}. {PREVIEW_DESCRIPTION}", view_label(Some(view)));
    let rect = egui::Rect::from_min_size(ui.max_rect().min, egui::Vec2::ZERO);
    let response = ui.interact(rect, Id::NULL.with("preview-status"), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Status, true, &text));
}

const COPY_PATH: &str = "Copy path";
const COPIED: &str = "Copied";

/// Copy a projection without saving the tab or making any suggestion decisions.
pub(super) fn copy_clean(ctx: &Context, tab: &mut Tab) {
    let view = tab.copy_projection();
    // In Edit, a large document's latest revision may still be on the parser thread.
    let markdown = match tab.parse.parsed(tab.doc.revision()) {
        Some(parsed) => parsed.clean.project(view).text,
        None => readback_core::project_markdown(tab.doc.text(), view),
    };
    tab.copied_clean = Some(ui::Copied::copy(ctx, markdown));
}

/// Copy path: puts the document's path on the clipboard and reads "Copied" for a few
/// seconds, at the width of the wider label so the header does not shift. In a narrow
/// window it keeps only its icon.
fn copy_path(ui: &mut Ui, tab: &mut Tab, icon_only: bool) {
    let (icon, label) = if tab.copied_path.is_some_and(|copy| copy.visible(ui.ctx())) {
        (Icon::Check, COPIED)
    } else {
        (Icon::Copy, COPY_PATH)
    };
    let button = if icon_only {
        Button::icon_only(icon, label)
    } else {
        Button::new(label)
            .icon(icon)
            .variant(ui::Variant::Ghost)
            .reserve(&[COPY_PATH, COPIED])
    };
    let response = ui::tooltip(ui.add(button), "Copy this document's full path");
    if response.clicked() {
        tab.copied_path = Some(ui::Copied::copy(ui.ctx(), tab.path().display().to_string()));
    }
}

const APPEARANCE_MENU: &str = "Appearance";

/// Appearance remembers the color scheme, typeface, size and reading width.
fn appearance_menu(ui: &mut Ui, distraction_free: &mut bool) {
    let id = Id::NULL.with("appearance");
    let open = ui::is_open(ui.ctx(), id);
    let trigger = ui.add(Button::icon_only(Icon::SunMoon, APPEARANCE_MENU).open(open));
    let trigger = ui::tooltip(trigger, APPEARANCE_MENU);
    ui::Anchored::popover(id, APPEARANCE_MENU).show(&trigger, |ui, overlay| {
        let p = Palette::current(ui.ctx());
        let prose = Prose::current(ui.ctx());
        ui::Text::of(APPEARANCE_MENU, text::MD, weight::SEMIBOLD, p.text).show(ui);
        ui.add_space(space::S4);
        egui::Grid::new(id.with("rows"))
            .num_columns(2)
            .spacing(egui::vec2(space::S5, space::S4))
            .show(ui, |ui| {
                ui::Text::of("Theme", text::MD, weight::REGULAR, p.text_secondary).show(ui);
                let themes = [
                    (Appearance::System, "System"),
                    (Appearance::Light, "Light"),
                    (Appearance::Dark, "Dark"),
                ];
                let current = crate::preferences::get(ui.ctx()).appearance;
                if let Some(chosen) = ui::segmented(ui, "Theme", &themes, current, true) {
                    crate::preferences::update(ui.ctx(), |p| p.appearance = chosen);
                }
                ui.end_row();
                ui::Text::of("Face", text::MD, weight::REGULAR, p.text_secondary).show(ui);
                let faces = [
                    (TextFace::Sans, "Sans"),
                    (TextFace::Serif, "Serif"),
                    (TextFace::Hyperlegible, "Hyperlegible"),
                ];
                if let Some(face) = ui::segmented(ui, "Face", &faces, prose.face, true) {
                    crate::preferences::update(ui.ctx(), |p| p.text_face = face);
                }
                ui.end_row();
                ui::Text::of("Size", text::MD, weight::REGULAR, p.text_secondary).show(ui);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S2;
                    let keys = |s| crate::bindings::label(s);
                    let smaller = Button::icon_only(Icon::Minus, "Smaller text")
                        .enabled(prose.size > PROSE_SIZE_MIN);
                    let smaller = ui.add(smaller);
                    if ui::key_tooltip(
                        smaller,
                        "Smaller text",
                        &keys(&crate::bindings::TEXT_SMALLER),
                    )
                    .clicked()
                    {
                        crate::prose::step_size(ui.ctx(), -1);
                    }
                    let size = format!("{}", prose.size.round());
                    ui::Text::of(&size, text::MD, weight::MEDIUM, p.text)
                        .show(ui)
                        .widget_info(|| {
                            WidgetInfo::labeled(Role::Label, true, format!("Text size {size}"))
                        });
                    let larger = Button::icon_only(Icon::Plus, "Larger text")
                        .enabled(prose.size < PROSE_SIZE_MAX);
                    let larger = ui.add(larger);
                    if ui::key_tooltip(
                        larger,
                        "Larger text",
                        &keys(&crate::bindings::TEXT_BIGGER[0]),
                    )
                    .clicked()
                    {
                        crate::prose::step_size(ui.ctx(), 1);
                    }
                    let default = prose.size == PROSE_SIZE;
                    let reset = Button::new("Default")
                        .variant(ui::Variant::Ghost)
                        .small()
                        .enabled(!default);
                    let reset = ui.add(reset);
                    if ui::key_tooltip(reset, "Default size", &keys(&crate::bindings::TEXT_DEFAULT))
                        .clicked()
                    {
                        crate::prose::step_size(ui.ctx(), 0);
                    }
                });
                ui.end_row();
                ui::Text::of("Width", text::MD, weight::REGULAR, p.text_secondary).show(ui);
                let widths = [
                    (ReadingWidth::Narrow, "Narrow"),
                    (ReadingWidth::Standard, "Standard"),
                    (ReadingWidth::Wide, "Wide"),
                ];
                if let Some(width) = ui::segmented(ui, "Width", &widths, prose.width, true) {
                    crate::preferences::update(ui.ctx(), |p| p.reading_width = width);
                }
                ui.end_row();
            });
        ui.add_space(space::S4);
        let key = crate::bindings::label(&crate::bindings::DISTRACTION_FREE);
        if ui::menu_item(ui, "Distraction-free view", Some(&key)).clicked() {
            *distraction_free = true;
            overlay.close = true;
            ui.ctx().request_repaint();
        }
        ui::paragraph(ui, "Press Escape to show the controls again.", p.text_muted);
    });
}
