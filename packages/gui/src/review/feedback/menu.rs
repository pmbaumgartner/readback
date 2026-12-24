//! The floating menus: the selection menu beside a passage (Accept and Reject for a
//! suggestion, the quick labels and Comment, and a tab back to an off-screen passage),
//! and the context menu.
use super::{Feedback, Popup, QUICK_LABELS, place};
use crate::{
    icons::Icon,
    prose::Prose,
    review::{action::Action, decision_button, selection},
    theme::{CONTROL, LABEL_ICONS_WIDTH, RETURN_TAB_WIDTH, space, stroke},
    ui::{self, Button, Variant},
};
use egui::{
    Area, AreaState, Context, Id, Key, Order, Pos2, Rect, Response, Role, Sense, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use place::Offscreen;
use readback_core::{BlockKind, SuggestionDecision};

/// The selection menu's and the context menu's areas.
fn menu_id() -> Id {
    Id::NULL.with("selection-menu")
}

fn context_id() -> Id {
    Id::NULL.with("review-context-menu")
}

/// An area's size when it was last drawn.
fn last_size(ctx: &Context, id: Id) -> Vec2 {
    AreaState::load(ctx, id)
        .and_then(|s| s.size)
        .unwrap_or_default()
}

impl Feedback<'_> {
    /// The open popup, and the keys and clicks they own.
    pub(in crate::review) fn selection_menu(&mut self, ui: &mut Ui) -> Option<Action> {
        self.menu_pointer(ui);
        self.tab_into_menu(ui);
        self.feedback.drawn.clear();
        self.feedback.actions.clear();
        let action = match self.feedback.popup {
            Some(Popup::Context(at, task)) => Some(self.context_menu(ui, at, task)),
            Some(Popup::Labels(aim)) => {
                let suggestion = self
                    .session
                    .text_selection
                    .selection()
                    .and_then(|s| self.check(s).suggestion);
                Some(self.floating_menu(ui, aim.anchor, suggestion))
            }
            None | Some(Popup::Selection) => {
                let target = self.menu_target();
                self.feedback.popup = target.map(|_| Popup::Selection);
                target.map(|(anchor, suggestion)| self.floating_menu(ui, anchor, suggestion))
            }
        }
        .flatten();
        // A selection menu with no room beside its passage is not open.
        if self.feedback.drawn.is_empty() && matches!(self.feedback.popup, Some(Popup::Selection)) {
            self.feedback.popup = None;
        }
        let action = self.label_keys(ui).or(action);
        if action.is_some() {
            // A choice closes the context menu it was made in.
            if matches!(self.feedback.popup, Some(Popup::Context(..))) {
                self.feedback.popup = None;
            }
            ui.ctx().request_repaint();
        }
        action
    }

    /// Open the context menu from the keyboard, under the selection or the current block.
    pub(super) fn open_context_from_keyboard(&mut self) {
        let Some(layout) = self.session.layout() else {
            return;
        };
        let rect = match (
            self.session.text_selection.selection(),
            self.session.current,
        ) {
            (Some(sel), _) => selection::bounds(layout, sel),
            (None, Some(b)) => layout.blocks[b],
            (None, None) => Rect::NOTHING,
        };
        let at = if rect.is_positive() {
            self.origin.screen_rect(rect).left_bottom()
        } else {
            self.viewport.min
        };
        let task = self
            .session
            .current
            .and_then(|block| layout.task_for_block(block));
        self.feedback.popup = Some(Popup::Context(at, task));
        self.feedback.focus_first = true;
    }

    /// A press outside a menu closes it; a secondary press in the document opens the
    /// context menu there.
    fn menu_pointer(&mut self, ui: &Ui) {
        let (pressed, secondary, pos) = ui.input(|i| {
            (
                i.pointer.any_pressed(),
                i.pointer.secondary_pressed(),
                i.pointer.interact_pos(),
            )
        });
        let (true, Some(pos)) = (pressed, pos) else {
            return;
        };
        let f = &mut self.feedback;
        if f.drawn.iter().any(|r| r.contains(pos)) {
            return;
        }
        f.popup = None;
        let x = self.origin.document_pos(pos).x;
        let in_column = self
            .session
            .layout()
            .is_some_and(|l| (0.0..=l.size.x).contains(&x))
            && self.viewport.y_range().contains(pos.y);
        if secondary && in_column {
            let at = self.origin.document_pos(pos);
            let task = self.session.layout().and_then(|l| {
                l.task_at(at).or_else(|| {
                    let run = l.runs.iter().find(|run| run.rect().contains(at))?;
                    l.task_for_block(run.block?)
                })
            });
            f.popup = Some(Popup::Context(pos, task));
            f.focus_first = true;
        }
    }

    /// Whether the selection menu or the quick labels were drawn this frame.
    fn menu_shown(&self) -> bool {
        matches!(
            self.feedback.popup,
            Some(Popup::Selection | Popup::Labels(_))
        ) && !self.feedback.drawn.is_empty()
    }

    /// Tab from the document moves into the menu shown on the last frame.
    fn tab_into_menu(&mut self, ui: &Ui) {
        // A widget drawn before Review may have taken this frame's Tab already.
        let from_document = self.focus_last_frame.is_none();
        if self.menu_shown()
            && from_document
            && ui.input(|i| i.modifiers.is_none() && i.key_pressed(Key::Tab))
        {
            self.feedback.focus_first = true;
        }
    }

    /// Number keys choose a label while the menu shows, from the document or the menu,
    /// from the frame it is first drawn. Quick labels with no room to show take no keys.
    fn label_keys(&mut self, ui: &Ui) -> Option<Action> {
        if !self.menu_shown() {
            return None;
        }
        let focus = ui.memory(|m| m.focused());
        if focus.is_some_and(|f| !self.feedback.actions.contains(&f)) {
            return None;
        }
        let number = ui.input_mut(|i| {
            i.modifiers.is_none().then(|| {
                crate::bindings::LABEL_NUMBERS
                    .iter()
                    .position(|s| i.consume_shortcut(s))
            })?
        });
        if let Some(n) = number {
            return Some(Action::Label(n));
        }
        None
    }

    /// Where the selection menu shows for the selection (document space) and the
    /// suggestion it can decide.
    fn menu_target(&mut self) -> Option<(Rect, Option<usize>)> {
        let Some(sel) = self.session.text_selection.selection() else {
            self.feedback.dismissed = None;
            return None;
        };
        if self.session.text_selection.dragging() || self.feedback.dismissed == Some(sel) {
            return None;
        }
        let checked = self.check(sel);
        if !checked.text {
            return None;
        }
        Some((
            selection::bounds(self.session.layout()?, sel),
            checked.suggestion,
        ))
    }

    fn floating_menu(
        &mut self,
        ui: &Ui,
        anchor: Rect,
        suggestion: Option<usize>,
    ) -> Option<Action> {
        let suggestion = suggestion.map(|i| {
            (
                self.session.parsed.items[i].id(),
                self.session.long_suggestion(i),
            )
        });
        let size = last_size(ui.ctx(), menu_id());
        let view = self.viewport;
        let top = self.origin.0.y;
        let title_bottom = self
            .session
            .parsed
            .blocks
            .first()
            .filter(|b| b.kind == BlockKind::Heading)
            .and_then(|_| self.session.layout()?.blocks.first())
            .map_or(top, |r| self.origin.screen_rect(*r).bottom());
        let (mut pos, offscreen) = place::place(
            self.origin.screen_rect(anchor),
            size,
            view,
            top..title_bottom,
            Prose::current(ui.ctx()).line_height(),
        )?;
        // The return tab stays inside the reading viewport too.
        match offscreen {
            Some(Offscreen::Above) => pos.y = pos.y.max(view.min.y + CONTROL + space::S2),
            Some(Offscreen::Below) => {
                pos.y = pos.y.min(view.max.y - size.y - CONTROL - space::S2);
            }
            None => {}
        }
        let mut action = None;
        let mut ids = vec![];
        let row_width = self.feedback.row_width;
        let area = Area::new(menu_id())
            .order(Order::Foreground)
            .constrain(false)
            .fixed_pos(pos)
            .show(ui.ctx(), |ui| {
                ui::overlay_frame(ui, space::S2)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(space::S2, space::S2);
                        if let Some((item, true)) = suggestion {
                            let r = ui.add(Button::new("Review full change").min_width(row_width));
                            ids.push(r.id);
                            if r.clicked() {
                                action = Some(Action::ShowChange { item, full: true });
                            }
                        } else if let Some((item, false)) = suggestion {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = space::S3;
                                // Unmeasured until the row's first frame.
                                let w = ((row_width - space::S3) / 2.0).max(0.0);
                                for decision in
                                    [SuggestionDecision::Accept, SuggestionDecision::Reject]
                                {
                                    let r = ui.add(decision_button(decision).min_width(w));
                                    ids.push(r.id);
                                    if r.clicked() {
                                        action = Some(Action::Decide { item, decision });
                                    }
                                }
                            });
                        }
                        let icons = view.width() >= LABEL_ICONS_WIDTH;
                        let row = ui.horizontal(|ui| {
                            let group = ui.horizontal(|ui| {
                                for (n, label) in QUICK_LABELS.iter().enumerate() {
                                    let key = (n + 1).to_string();
                                    let button = Button::new(label.text)
                                        .variant(Variant::Ghost)
                                        .small()
                                        .key(&key);
                                    let r = ui.add(if icons {
                                        button.icon(label.icon)
                                    } else {
                                        button
                                    });
                                    let tip = format!(
                                        "{}\nSaves a comment in the file.",
                                        label.instruction
                                    );
                                    ui.ctx().accesskit_node_builder(r.id, |node| {
                                        node.set_description(&tip)
                                    });
                                    let r = ui::tooltip(r, &tip);
                                    ids.push(r.id);
                                    if r.clicked() {
                                        action = Some(Action::Label(n));
                                    }
                                }
                            });
                            group.response.widget_info(|| {
                                WidgetInfo::labeled(Role::Group, true, "Quick labels")
                            });
                            let comment = Button::new("Comment").variant(Variant::Default).small();
                            let r = ui.add(if icons {
                                comment.icon(Icon::MessageSquarePlus).key("c")
                            } else {
                                comment
                            });
                            let r = ui::key_tooltip(r, "Write a comment", "c");
                            ids.push(r.id);
                            if r.clicked() {
                                action = Some(Action::Comment);
                            }
                        });
                        row.response.rect.width()
                    })
                    .inner
            });
        self.feedback.row_width = area.inner;
        let rect = area.response.rect;
        area.response
            .widget_info(|| WidgetInfo::labeled(Role::Toolbar, true, "Selection menu"));
        self.feedback.drawn.push(rect);
        if let Some(o) = offscreen {
            let at = match o {
                Offscreen::Above => pos2(
                    rect.center().x - RETURN_TAB_WIDTH / 2.0,
                    rect.min.y - CONTROL + stroke::HAIRLINE,
                ),
                Offscreen::Below => pos2(
                    rect.center().x - RETURN_TAB_WIDTH / 2.0,
                    rect.max.y - stroke::HAIRLINE,
                ),
            };
            let tab = Area::new(Id::NULL.with("selection-menu-return"))
                .order(Order::Foreground)
                .constrain(false)
                .fixed_pos(at)
                .show(ui.ctx(), |ui| return_tab(ui, o));
            ids.push(tab.inner.id);
            if tab.inner.clicked() {
                action = Some(Action::Return(anchor));
            }
            self.feedback.drawn.push(tab.response.rect);
        }
        self.drawn_actions(ui, ids);
        action
    }

    /// The context menu at a screen position.
    fn context_menu(
        &mut self,
        ui: &Ui,
        at: Pos2,
        task: Option<crate::review::task::Target>,
    ) -> Option<Action> {
        let pos = place::clamp(
            at,
            last_size(ui.ctx(), context_id()),
            ui.ctx().content_rect(),
        );
        let mut action = None;
        let mut ids = vec![];
        let menu = ui::menu(ui.ctx(), context_id(), pos, "Review context menu", |ui| {
            if let Some(target) = task
                && let Some(task) = self.session.task(target)
            {
                let key = crate::bindings::label(&crate::bindings::TOGGLE_TASK);
                let choice = ui::menu_item(ui, task.action(), Some(&key));
                ids.push(choice.id);
                if choice.clicked() {
                    action = Some(Action::Task(target));
                }
            }
            let add = ui::menu_item(ui, "Add comment", Some("c"));
            let document = ui::menu_item(ui, "Add document comment", None);
            ids.extend([add.id, document.id]);
            if add.clicked() {
                action = Some(Action::Comment);
            } else if document.clicked() {
                action = Some(Action::DocumentComment);
            }
        });
        self.feedback.drawn.push(menu.response.rect);
        self.drawn_actions(ui, ids);
        action
    }

    /// Note the popup's actions, in focus order, and focus the first when asked to.
    fn drawn_actions(&mut self, ui: &Ui, ids: Vec<Id>) {
        if std::mem::take(&mut self.feedback.focus_first)
            && let Some(&first) = ids.first()
        {
            ui.memory_mut(|m| m.request_focus(first));
        }
        self.feedback.actions = ids;
    }
}

/// The accent tab on the menu's edge that faces an off-screen passage, with the status
/// that announces where the passage went.
fn return_tab(ui: &mut Ui, offscreen: Offscreen) -> Response {
    let status = format!("Selection is {} the visible area", offscreen.word());
    let (_, r) = ui.allocate_exact_size(Vec2::ZERO, Sense::hover());
    r.widget_info(|| WidgetInfo::labeled(Role::Status, true, &status));
    let name = format!("Return to selection {}", offscreen.word());
    let icon = match offscreen {
        Offscreen::Above => Icon::ChevronUp,
        Offscreen::Below => Icon::ChevronDown,
    };
    let button = ui.add(
        Button::icon_only(icon, &name)
            .variant(Variant::Default)
            .min_width(RETURN_TAB_WIDTH),
    );
    ui::tooltip(button, &name)
}
