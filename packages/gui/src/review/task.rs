//! Task controls live in the list's gutter. Only the box owns a click. Its
//! wording remains selectable, including any links and review marks in it.
use super::{DocumentSession, Effect, Review, action::Action, layout::Layout};
use crate::{
    bindings::{self, TOGGLE_TASK},
    theme::{
        Palette,
        reading::{TICK_BEND, TICK_INSET, TICK_LIFT},
        stroke,
    },
    ui,
};
use egui::{
    Context, Event, Id, Key, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, vec2,
};
use readback_core::TaskMarker;

pub(super) struct Task {
    pub rect: Rect,
    pub hit: Rect,
    pub checked: bool,
    pub name: String,
    pub marker: TaskMarker,
    pub block: Option<usize>,
}

impl Task {
    pub(super) fn action(&self) -> &'static str {
        match self.marker {
            TaskMarker::Suggestion(_) => "Review suggestion",
            _ if self.checked => "Uncheck task",
            _ => "Check task",
        }
    }

    fn paint(&self, ui: &Ui, p: &Palette, r: Rect) {
        let painter = ui.painter();
        if self.checked {
            painter.rect_filled(r, 0.0, p.accent);
            let tick = Stroke::new(stroke::MARK, p.accent_foreground);
            let bend = r.center_bottom() + vec2(-TICK_BEND, -TICK_LIFT);
            painter.line_segment([r.left_center() + vec2(TICK_INSET, 0.0), bend], tick);
            painter.line_segment([bend, r.right_top() + vec2(-TICK_INSET, TICK_LIFT)], tick);
        } else {
            let edge = Stroke::new(stroke::HAIRLINE, p.border);
            painter.rect_stroke(r, 0.0, edge, StrokeKind::Inside);
        }
    }
}

/// Neither equal labels nor a similar task after a reflow can inherit a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Target {
    layout: u64,
    index: usize,
}

impl Target {
    fn id(self) -> Id {
        Id::NULL.with(("review-task", self))
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Press {
    target: Target,
    hit: Rect,
    view: Rect,
}

impl Layout {
    pub(super) fn task_at(&self, point: Pos2) -> Option<Target> {
        let index = self.tasks.iter().position(|t| t.hit.contains(point))?;
        Some(Target {
            layout: self.id,
            index,
        })
    }

    pub(super) fn task_for_block(&self, block: usize) -> Option<Target> {
        let index = self.tasks.iter().position(|t| t.block == Some(block))?;
        Some(Target {
            layout: self.id,
            index,
        })
    }
}

impl DocumentSession {
    pub(super) fn task(&self, target: Target) -> Option<&Task> {
        let layout = self.layout()?;
        if !self.tasks_enabled || self.draft.is_some() || layout.id != target.layout {
            return None;
        }
        layout
            .tasks
            .get(target.index)
            .filter(|t| t.marker != TaskMarker::Unavailable)
    }
}

impl Review {
    pub(crate) fn enable_tasks(&mut self, saved: bool) {
        self.session.tasks_enabled = saved && !self.read_only;
    }

    pub(super) fn task_key(&self, ui: &Ui) -> Option<Action> {
        if self.feedback.is_open()
            || self.session.active.is_some()
            || self.session.text_selection.dragging()
            || ui.memory(|m| m.top_modal_layer().is_some())
        {
            return None;
        }
        let pressed = ui.input(|i| {
            i.events.iter().any(|e| {
                bindings::is(e, TOGGLE_TASK) && matches!(e, Event::Key { repeat: false, .. })
            })
        });
        if !pressed {
            return None;
        }
        let target = self.marked_task?;
        (self.session.task(target)?.block == self.session.current).then_some(Action::Task(target))
    }

    /// egui cancels drags. Additionally require the same box, viewport and
    /// screen position throughout the press, even if scrolling hit an edge.
    fn task_release(&mut self, ui: &Ui) -> Option<Target> {
        let (pressed, released, scrolling, pos) = ui.input(|i| {
            (
                i.events.iter().find_map(|e| match e {
                    Event::PointerButton {
                        pos,
                        button: PointerButton::Primary,
                        pressed: true,
                        ..
                    } => Some(*pos),
                    _ => None,
                }),
                i.pointer.primary_released(),
                i.events
                    .iter()
                    .any(|e| matches!(e, Event::MouseWheel { .. }))
                    || i.smooth_scroll_delta != egui::Vec2::ZERO,
                i.pointer.interact_pos(),
            )
        });
        let mut press = self.task_press.take();
        if pressed.is_some() {
            press = pressed
                .filter(|p| self.viewport.contains(*p))
                .and_then(|p| {
                    let target = self
                        .session
                        .layout()?
                        .task_at(self.origin.document_pos(p))?;
                    let task = self.session.task(target)?;
                    Some(Press {
                        target,
                        hit: self.origin.screen_rect(task.hit),
                        view: self.viewport,
                    })
                });
        }
        let press = press.filter(|start| {
            !scrolling
                && !self.confirming()
                && start.view == self.viewport
                && pos.is_some_and(|p| start.hit.contains(p))
                && self
                    .session
                    .task(start.target)
                    .is_some_and(|t| self.origin.screen_rect(t.hit) == start.hit)
        });
        if released {
            press.map(|s| s.target)
        } else {
            self.task_press = press;
            None
        }
    }

    pub(super) fn task_controls(&mut self, ui: &Ui, p: &Palette) -> Option<Action> {
        if self.session.layout()?.tasks.is_empty() {
            self.task_press = None;
            return None;
        }
        let release = self.task_release(ui);
        let layout = self.session.layout()?;
        let mut chosen = None;
        let shortcut = bindings::label(&TOGGLE_TASK);
        for (index, task) in layout.tasks.iter().enumerate() {
            let r = self.origin.screen_rect(task.rect);
            if !r.intersects(self.viewport) {
                continue;
            }
            let target = Target {
                layout: layout.id,
                index,
            };
            let enabled = self.session.task(target).is_some() && !self.confirming();
            let sense = if enabled {
                Sense::click()
            } else {
                Sense::hover()
            };
            let hit = self.origin.screen_rect(task.hit);
            let response = ui.interact(hit, target.id(), sense);
            let editable = enabled && matches!(task.marker, TaskMarker::Editable { .. });
            response.widget_info(|| {
                let name = if task.name.is_empty() {
                    "Task"
                } else {
                    &task.name
                };
                let mut info = egui::WidgetInfo::labeled(egui::Role::CheckBox, editable, name);
                info.selected = Some(task.checked);
                info
            });
            task.paint(ui, p, r);
            if !enabled {
                let message = if self.read_only {
                    "Return to Review to change tasks."
                } else if self.drafting() {
                    "Finish the open draft before changing tasks."
                } else {
                    "Task unavailable until the document can be saved."
                };
                ui.ctx()
                    .accesskit_node_builder(response.id, |n| n.set_description(message));
                ui::tooltip(response, message);
                continue;
            }
            if response.hovered() {
                ui.painter().rect_stroke(
                    r.expand(stroke::HAIRLINE),
                    0.0,
                    Stroke::new(stroke::HAIRLINE, p.accent),
                    StrokeKind::Outside,
                );
            }
            ui::focus_ring(ui, &response);
            if !editable {
                ui.ctx().accesskit_node_builder(response.id, |node| {
                    node.set_description("Review the suggestion that changes this checkbox.");
                });
            }
            let response = ui::key_tooltip(response, task.action(), &shortcut);
            let activate = if response.clicked_by(PointerButton::Primary) {
                release == Some(target)
            } else {
                // egui also delivers Space, Enter and accessibility actions as clicks.
                response.clicked()
                    && !ui.input(|i| {
                        i.events.iter().any(|e| {
                            matches!(
                                e,
                                Event::Key {
                                    key: Key::Space | Key::Enter,
                                    pressed: true,
                                    repeat: true,
                                    ..
                                }
                            )
                        })
                    })
            };
            if activate {
                chosen = Some(Action::Task(target));
            }
        }
        chosen
    }

    pub(super) fn activate_task(
        &mut self,
        ctx: &Context,
        target: Target,
        effects: &mut Vec<Effect>,
    ) {
        let Some(task) = self.session.task(target) else {
            return;
        };
        match task.marker {
            TaskMarker::Suggestion(index) => self.locate(ctx, index),
            marker @ TaskMarker::Editable { at, .. } => {
                // A blockquote has a single navigation stop, even if it
                // contains several boxes. Only a direct tap targets one.
                if let Some(block) = task.block.or_else(|| self.session.parsed.block_at(at)) {
                    self.mark_task_here(ctx, block);
                }
                effects.push(Effect::ToggleTask(marker));
                super::return_to_document(ctx);
            }
            TaskMarker::Unavailable => {}
        }
    }
}
