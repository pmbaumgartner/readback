//! Send feedback: the Message to agent popover, its message preview of the pending feedback, Copy
//! message, and Send to waiting session and Approve while a `readback review` waits on the
//! document.
use crate::{
    icons::Icon,
    open_documents::{
        Surface, SurfaceKind, Tab,
        feedback::{Action, Phase, SendFeedback},
    },
    review::navigation::Command,
    theme::{
        CONTROL, FontKind, Palette, SEND_FEEDBACK_PREVIEW_HEIGHT, SEND_FEEDBACK_WIDTH, Tone, face,
        inside, margin, panel_scroll, radius, space, stroke, text, weight,
    },
    ui::{self, Button, Variant},
};
use egui::{Id, Role, Ui};
use readback_backend::reviews::ReviewBroker;
use readback_core::{ApprovalBlocker, Markup, ReviewDocument, WaitsOn, mark_question};
use std::time::{Duration, SystemTime};

const TITLE: &str = "Message to agent";
const NOTE: &str =
    "Saved in the file. To share, copy this message and paste it into your agent’s chat.";
const STALE: &str = "The document changed. Refresh to review the latest version.";
const SEND: &str = "Send to waiting session";
const APPROVE: &str = "Approve";
const COPIED: &str = "Message copied. Paste it into your agent’s chat.";
const COPY_FAILED: &str = "Could not copy feedback. Refresh the message and try again.";
const SENT: &str = "Feedback sent to the waiting session.";
const SEND_FAILED: &str = "Could not send feedback. Refresh the message and try again.";
const APPROVED: &str = "Approval sent to the waiting session.";

/// The warning above Approve while the agent's questions wait on the reviewer.
fn unanswered_label(questions: usize) -> String {
    let (count, verb) = match questions {
        1 => ("1 agent question".to_owned(), "is"),
        n => (format!("{n} agent questions"), "are"),
    };
    format!("{count} {verb} unanswered. Approval accepts the agent’s recommendations.")
}
const NO_SESSION: &str = "The session stopped waiting. Copy the message and paste it into chat.";
/// How often an open popover looks again for a waiting session and its age.
const WAITING_POLL: Duration = Duration::from_secs(1);

impl SendFeedback {
    /// The session, what approval would mean, and the last action's outcome.
    fn status(&self, ui: &mut Ui, waited: Option<Duration>) {
        let p = Palette::current(ui.ctx());
        if let Some(waited) = waited {
            ui::Text::body(&waiting_label(waited), p.tone(Tone::Agent).ink)
                .role(Role::Status)
                .wrap(ui.available_width())
                .show(ui);
        }
        if let Some(feedback) = self.preview() {
            match feedback.approval_blocker {
                Some(ApprovalBlocker::MarkupError { line }) => ui::alert(
                    ui,
                    &format!(
                        "Fix the review markup on line {line} in Edit. Some feedback may be missing."
                    ),
                ),
                _ if waited.is_none() => {
                    if self.phase() == Phase::Idle {
                        ui::paragraph(ui, NOTE, p.text_secondary);
                    }
                }
                Some(ApprovalBlocker::UndecidedSuggestions) => ui::paragraph(
                    ui,
                    "Accept or reject the remaining suggestions before approving.",
                    p.text_secondary,
                ),
                Some(ApprovalBlocker::WaitingOnAgent) => ui::paragraph(
                    ui,
                    "Wait for the agent to address your feedback before approving.",
                    p.text_secondary,
                ),
                None if feedback.unanswered_questions > 0 => {
                    ui::Text::body(
                        &unanswered_label(feedback.unanswered_questions),
                        p.tone(Tone::Warning).ink,
                    )
                    .role(Role::Status)
                    .wrap(ui.available_width())
                    .show(ui);
                }
                None => ui::paragraph(
                    ui,
                    "Approval tells the waiting agent the document is ready to use.",
                    p.text_secondary,
                ),
            }
        }
        let status = |ui: &mut Ui, line: &str| {
            ui::Text::body(line, p.tone(Tone::Success).ink)
                .role(Role::Status)
                .wrap(ui.available_width())
                .show(ui);
        };
        match self.phase() {
            Phase::Copied => status(ui, COPIED),
            Phase::Sent => status(ui, SENT),
            Phase::Approved => {
                status(ui, APPROVED);
                if let Some(feedback) = self.preview() {
                    let detail = match feedback.unanswered_questions {
                        0 => return,
                        1 => "You accepted the agent’s recommendation for one question.".to_owned(),
                        n => format!("You accepted the agent’s recommendations for {n} questions."),
                    };
                    ui::paragraph(ui, &detail, p.text_secondary);
                }
            }
            Phase::CopyFailed => ui::alert(ui, COPY_FAILED),
            Phase::SendFailed => ui::alert(ui, SEND_FAILED),
            Phase::NoSession => ui::alert(ui, NO_SESSION),
            Phase::Idle => {
                if let Some(error) = self.error() {
                    ui::alert(ui, &format!("{error:#}"));
                } else if self.preview().is_none() {
                    ui::paragraph(ui, STALE, p.text_secondary);
                }
            }
        }
    }

    fn actions(&self, ui: &mut Ui, opened: bool, waiting: bool) -> Option<Action> {
        // A session can arrive while Copy has focus. Give each action a stable
        // identity independent of the changing status lines and other buttons.
        let mut action = |name: &str, button: Button<'_>| {
            let scope = egui::UiBuilder::new().scope_id(ui.scope_id().with(name));
            ui.scope_builder(scope, |ui| ui.add(button)).inner
        };
        let fresh = self.preview().is_some();
        let send = waiting.then(|| {
            action(
                SEND,
                Button::new(SEND).variant(Variant::Default).enabled(fresh),
            )
        });
        // Approval is available only from the separate confirmation below.
        if waiting {
            action(
                APPROVE,
                Button::new(APPROVE).tone(Tone::Success).enabled(false),
            );
        }
        let variant = if waiting {
            Variant::Secondary
        } else {
            Variant::Default
        };
        let copy = action(
            "copy",
            Button::new("Copy message").variant(variant).enabled(fresh),
        );
        if opened && fresh {
            send.as_ref().unwrap_or(&copy).request_focus();
        }
        if send.is_some_and(|s| s.clicked()) {
            Some(Action::Send)
        } else if copy.clicked() {
            Some(Action::Copy)
        } else {
            None
        }
    }

    /// A freshly saved message decides which actions are available. Opening or
    /// refreshing can save a draft, changing the count since the header drew.
    fn popover(
        &mut self,
        ui: &mut Ui,
        overlay: &mut ui::Overlay,
        tab: &mut Tab,
        offer: &Offer,
    ) -> Option<Action> {
        let waited = offer
            .since
            .map(|t| SystemTime::now().duration_since(t).unwrap_or_default());
        if self.phase() != Phase::Approved {
            ui.ctx().request_repaint_after(WAITING_POLL);
        }
        ui.spacing_mut().item_spacing.y = space::S3;
        ui.horizontal(|ui| {
            ui.set_min_height(crate::theme::CONTROL_SM);
            ui::title(ui, offer.title());
            if self.preview().is_none() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let refresh = Button::new("Refresh")
                        .variant(Variant::Ghost)
                        .small()
                        .enabled(tab.doc.can_save());
                    if ui.add(refresh).clicked() {
                        *self = Self::prepare(tab);
                    }
                });
            }
        });
        self.status(ui, waited);
        if self.phase() == Phase::Approved {
            let done = ui.add(Button::new("Done"));
            if overlay.opened || ui.memory(|m| m.focused().is_none()) {
                done.request_focus();
            }
            overlay.close = done.clicked();
            return None;
        }
        if self.preview().is_none() && matches!(offer.next, Next::Approve | Next::Finish) {
            overlay.close = ui
                .add(Button::new("Close").variant(Variant::Ghost))
                .clicked();
            return None;
        }
        if let Some(feedback) = self.preview() {
            if waited.is_some() && feedback.pending == 0 {
                if feedback.approval_blocker.is_none()
                    && feedback.unanswered_questions > 0
                    && let Some(item) =
                        questions(ui, &tab.review.session.parsed, tab.doc.revision())
                    && tab.transition(SurfaceKind::Review).is_ok()
                {
                    tab.review.focus_question(item);
                    overlay.close = true;
                }
                return ui
                    .horizontal(|ui| Self::finish(ui, overlay, tab, feedback.approval_blocker))
                    .inner;
            }
            let preview = egui::UiBuilder::new().scope_id(ui.scope_id().with("message"));
            ui.scope_builder(preview, |ui| {
                message(ui, &feedback.message, Palette::current(ui.ctx()))
            });
        }
        ui.horizontal(|ui| self.actions(ui, overlay.opened, waited.is_some()))
            .inner
    }

    /// Close takes focus so Enter alone can never send an empty message or approve.
    fn finish(
        ui: &mut Ui,
        overlay: &mut ui::Overlay,
        tab: &mut Tab,
        blocker: Option<ApprovalBlocker>,
    ) -> Option<Action> {
        let approve = ui.add(
            Button::new(APPROVE)
                .variant(Variant::Default)
                .enabled(blocker.is_none()),
        );
        if blocker == Some(ApprovalBlocker::UndecidedSuggestions)
            && matches!(tab.surface, Surface::Review)
            && let Some(i) = tab
                .review
                .session
                .parsed
                .items
                .iter()
                .position(|item| matches!(item.markup, Markup::Suggestion { .. }))
            && ui.add(Button::new("Review suggestion")).clicked()
        {
            tab.review.nav.request(Command::FocusItem(i));
            overlay.close = true;
        }
        let close = ui.add(Button::new("Close").variant(Variant::Ghost));
        if overlay.opened {
            close.request_focus();
        }
        overlay.close |= close.clicked();
        approve.clicked().then_some(Action::Approve)
    }
}

/// Recommendations are part of the agent's own words. Keep the whole comment
/// together and let the list scroll independently of Approve and Close.
fn questions(ui: &mut Ui, doc: &ReviewDocument, revision: u64) -> Option<usize> {
    let p = Palette::current(ui.ctx());
    let room = ui.available_height() - CONTROL - ui.spacing().item_spacing.y;
    ui.spacing_mut().scroll = panel_scroll();
    egui::ScrollArea::vertical()
        .id_salt(("approval-questions", revision))
        .min_scrolled_height(CONTROL)
        .max_height(room.clamp(CONTROL, SEND_FEEDBACK_PREVIEW_HEIGHT))
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let mut selected = None;
            for (index, (item, comment)) in doc.unanswered_question_comments().enumerate() {
                if index > 0 {
                    ui::rule(ui, ui.available_width(), p.border_muted);
                }
                let section = doc
                    .section_at(comment.offset)
                    .filter(|s| s.level > 0)
                    .map_or("Document", |s| &s.title);
                let question = mark_question(&comment.content, false);
                let body = if question.trim().is_empty() {
                    "The agent left this question blank."
                } else {
                    &question
                };
                ui.horizontal_top(|ui| {
                    let name = format!("View thread {}", index + 1);
                    let jump = ui.add(Button::icon_only(Icon::Locate, &name).small());
                    ui.ctx().accesskit_node_builder(jump.id, |node| {
                        node.set_description(format!("{section}. {body}"));
                    });
                    if jump.gained_focus() {
                        jump.scroll_to_me(None);
                    }
                    if ui::tooltip(jump, "View question in the document").clicked() {
                        selected = Some(item);
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = space::S1;
                        ui::Text::of(section, text::SM, weight::SEMIBOLD, p.text_secondary)
                            .truncate(ui.available_width())
                            .show(ui);
                        ui::paragraph(ui, body, p.text);
                    });
                });
            }
            selected
        })
        .inner
}

/// The header and its width cache use exactly the same action and count.
#[derive(Clone, Copy, Debug, Hash)]
pub(super) enum Next {
    Send(usize),
    Finish,
    Approve,
    Approved,
}

/// Snapshot the waiting session once for both the button and its dialog.
/// Only the action affects layout, so elapsed time stays out of the cache key.
struct Offer {
    next: Next,
    since: Option<SystemTime>,
}

impl Offer {
    fn for_tab(tab: &Tab, since: Option<SystemTime>, open: bool) -> Option<Self> {
        let parsed = tab.parse.parsed(tab.doc.revision());
        let pending = parsed.map_or(0, |doc| doc.waiting_on(WaitsOn::Agent).count());
        let next = if pending > 0 || tab.review.drafting_feedback() {
            Next::Send(pending)
        } else if tab.send_feedback.phase() == Phase::Approved {
            Next::Approved
        } else if since.is_some() {
            let ready = !tab.review.drafting() && parsed.is_some_and(|doc| doc.approvable());
            if ready { Next::Approve } else { Next::Finish }
        } else if open || parsed.is_some_and(|doc| doc.has_errors()) {
            Next::Send(0)
        } else {
            return None;
        };
        Some(Self { next, since })
    }

    fn title(&self) -> &'static str {
        match self.next {
            Next::Send(_) => TITLE,
            Next::Finish | Next::Approve => "Finish review",
            Next::Approved => "Review approved",
        }
    }

    fn trigger(&self, ui: &mut Ui, tab: &Tab, incoming: bool, compact: bool) -> egui::Response {
        let (name, icon) = match self.next {
            Next::Approved => {
                let receipt = Button::new("Approved")
                    .icon(Icon::CircleCheck)
                    .tone(Tone::Success);
                return ui::tooltip(ui.add(receipt), "View approval details");
            }
            Next::Approve => ("Approve…", Icon::CircleCheck),
            Next::Finish => ("Finish review", Icon::BookOpenCheck),
            Next::Send(_) => ("Send feedback", Icon::Upload),
        };
        let label = match self.next {
            Next::Send(n) if n > 0 && !compact => format!("{name} · {n}"),
            _ => name.to_owned(),
        };
        let button = if incoming && compact {
            Button::icon_only(icon, name)
        } else {
            Button::new(&label).name(name).variant(if incoming {
                Variant::Secondary
            } else {
                Variant::Default
            })
        };
        let enabled = tab.doc.can_save();
        let tip = if !enabled {
            "Save the file before sharing feedback"
        } else if self.since.is_some() {
            "Review feedback and approval options"
        } else {
            "Preview feedback before copying or sending it"
        };
        ui::tooltip(ui.add(button.enabled(enabled)), tip)
    }
}

/// Offer incoming changes alongside the next outgoing action. A live session
/// can come or go while the popover stays open, so sample it once per frame.
pub(super) fn buttons(
    ui: &mut Ui,
    tab: &mut Tab,
    reviews: &ReviewBroker,
    compact: bool,
    waiting_on_reviewer: usize,
) -> (Option<Next>, usize) {
    let id = Id::NULL.with("review-send-feedback").with(tab.path());
    let since = reviews.waiting_since(tab.doc.path());
    // A receipt belongs to one saved revision and the session that received it.
    // A new review needs its own deliberate confirmation, even on the same file.
    if tab.send_feedback.phase() == Phase::Approved
        && (since.is_some() || tab.send_feedback.is_stale(tab))
    {
        if ui::is_open(ui.ctx(), id) {
            ui::toggle(ui.ctx(), id);
        }
        tab.send_feedback = SendFeedback::default();
    }
    let open = ui::is_open(ui.ctx(), id);
    let offer = Offer::for_tab(tab, since, open);
    let fallback = if offer.is_none() {
        waiting_on_reviewer
    } else {
        0
    };
    let changes = super::changes::button(ui, tab, fallback, compact);
    let Some(offer) = offer else {
        tab.send_feedback = SendFeedback::default();
        return (None, changes);
    };
    let trigger = offer.trigger(ui, tab, changes > 0, compact);
    let mut state = std::mem::take(&mut tab.send_feedback);
    if trigger.clicked() && !open && !matches!(offer.next, Next::Approved) {
        state = SendFeedback::prepare(tab);
    } else if state.is_stale(tab) {
        state = SendFeedback::default();
    }
    ui::Anchored::popover(id, offer.title())
        .width(SEND_FEEDBACK_WIDTH)
        .show(&trigger, |ui, overlay| {
            if let Some(action) = state.popover(ui, overlay, tab, &offer) {
                state.deliver(ui.ctx(), tab, reviews, action);
            }
        });
    tab.send_feedback = state;
    (Some(offer.next), changes)
}

/// How long the session has waited, as its status line.
fn waiting_label(waited: Duration) -> String {
    let minutes = waited.as_secs() / 60;
    let plural = |n: u64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    let span = match (minutes / 60, minutes % 60) {
        (0, 0) => "less than a minute".into(),
        (0, m) => plural(m, "minute"),
        (h, 0) => plural(h, "hour"),
        (h, m) => format!("{} {}", plural(h, "hour"), plural(m, "minute")),
    };
    format!("Agent waiting for this review · {span}")
}

/// The message, read-only and selectable, in a scrolling well.
fn message(ui: &mut Ui, body: &str, p: &Palette) {
    // Status lines can wrap or arrive while this is open. Only the message
    // scrolls, leaving the decisions and their explanation in view.
    let room = ui.available_height() - CONTROL - ui.spacing().item_spacing.y;
    let height = inside(room, space::S3).clamp(CONTROL, SEND_FEEDBACK_PREVIEW_HEIGHT);
    egui::Frame::new()
        .fill(p.surface)
        .corner_radius(radius::CONTROL)
        .stroke(egui::Stroke::new(stroke::HAIRLINE, p.border_muted))
        .inner_margin(margin(space::S4, space::S3))
        .show(ui, |ui| {
            ui.spacing_mut().scroll = panel_scroll();
            egui::ScrollArea::vertical()
                .min_scrolled_height(CONTROL)
                .max_height(height)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut text = body;
                    let response = ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .font(face(FontKind::Mono, text::SM, weight::REGULAR, false).0)
                            .frame(egui::Frame::NONE)
                            .desired_width(f32::INFINITY),
                    );
                    ui.ctx()
                        .accesskit_node_builder(response.id, |node| node.set_label(TITLE));
                });
        });
}
