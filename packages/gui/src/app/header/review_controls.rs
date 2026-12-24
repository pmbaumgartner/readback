//! The header's Review controls: the position group that steps through blocks, the
//! count of threads waiting on the reviewer with its own steps, and the document comment.
use crate::Direction;
use crate::{
    icons::Icon,
    review::{Review, navigation::Command},
    theme::{BRACKET, BRACKET_STROKE, CONTROL, Palette, Tone, WAITING_BUBBLE, space, text, weight},
    ui::{self, Button},
};
use egui::{Response, Role, Sense, Ui, WidgetInfo, vec2};

/// The header's position readout: the current-block bracket and the block's place,
/// "12 / 80" (left out when short), then previous and next block, which step as k and j
/// do. The readout keeps the width of its widest value.
pub(super) fn position_controls(ui: &mut Ui, review: &mut Review, short: bool) {
    let p = Palette::current(ui.ctx());
    ui::well(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.set_height(CONTROL);
            ui.add_space(space::S3);
            let (rect, _) = ui.allocate_exact_size(vec2(BRACKET, space::S6), Sense::hover());
            ui::Bracket::Open.paint(ui.painter(), rect, BRACKET_STROKE, p.focus);
            ui.add_space(space::S2);
            if let Some((at, total)) = review.block_position().filter(|_| !short) {
                let ink = p.text_secondary;
                let widest = format!("{0} / {0}", "8".repeat(total.to_string().len()));
                let width = ui::Text::of(&widest, text::SM, weight::MEDIUM, ink)
                    .galley(ui)
                    .size()
                    .x;
                let g = ui::Text::of(&format!("{at} / {total}"), text::SM, weight::MEDIUM, ink)
                    .galley(ui);
                let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL), Sense::hover());
                let pos = egui::pos2(rect.max.x - g.size().x, rect.center().y - g.size().y / 2.0);
                ui.painter().galley(pos, g, ink);
                let label = format!("Block {at} of {total}");
                response
                    .on_hover_text("Current block. k and j step through blocks.")
                    .widget_info(|| WidgetInfo::labeled(Role::Label, true, &label));
                ui.add_space(space::S1);
            }
            for (icon, name, key, direction) in [
                (
                    Icon::ChevronUp,
                    "Previous block",
                    crate::bindings::PREVIOUS_BLOCK,
                    Direction::Back,
                ),
                (
                    Icon::ChevronDown,
                    "Next block",
                    crate::bindings::NEXT_BLOCK,
                    Direction::Forward,
                ),
            ] {
                let button = Button::icon_only(icon, name).small();
                if ui::key_tooltip(ui.add(button), name, &crate::bindings::label(&key)).clicked() {
                    review.nav.request(Command::Block(direction));
                }
            }
        });
    });
}

/// Approval ends the wait without removing the threads or their navigation.
pub(super) fn waiting_controls(
    ui: &mut Ui,
    review: &mut Review,
    short: bool,
    count: usize,
    approved: bool,
) {
    if count == 0 {
        return;
    }
    let p = Palette::current(ui.ctx());
    let (name, next, previous, tone, colors) = if approved {
        let noun = if count == 1 { "thread" } else { "threads" };
        (
            format!("{count} open {noun}"),
            "Next open thread",
            "Previous open thread",
            None,
            (p.text_secondary, p.text_secondary),
        )
    } else {
        let tone = p.tone(Tone::Comment);
        (
            format!("{count} waiting on you"),
            "Next thread waiting on you",
            "Previous thread waiting on you",
            Some(Tone::Comment),
            (tone.tone, tone.ink),
        )
    };
    // A well like the header's other groups; the tone is in the bubble and the ink. The
    // header lays this group out right to left: its parts go in from the end.
    ui::well(ui, |ui| {
        ui.set_height(CONTROL);
        let mut clicked = None;
        for (icon, name, direction) in [
            (Icon::ChevronRight, next, Direction::Forward),
            (Icon::ChevronLeft, previous, Direction::Back),
        ] {
            let button = Button::icon_only(icon, name).small().tone(tone);
            if ui::tooltip(ui.add(button), name).clicked() {
                clicked = Some(direction);
            }
        }
        ui.add_space(space::S1);
        ui::rule(ui, space::S6, p.border_muted);
        ui.add_space(space::S1);
        let shown = if short {
            count.to_string()
        } else {
            name.clone()
        };
        status(ui, &shown, &name, colors);
        if let Some(direction) = clicked {
            review.nav.request(Command::WaitingOnReviewer(direction));
        }
    });
}

/// The waiting count and its bubble, announced as a status by its name.
fn status(
    ui: &mut Ui,
    label: &str,
    name: &str,
    (bubble, ink): (egui::Color32, egui::Color32),
) -> Response {
    let g = ui::Text::of(label, text::MD, weight::SEMIBOLD, ink).galley(ui);
    let width = space::S2 + WAITING_BUBBLE.x + space::S3 + g.size().x + space::S2;
    let (rect, response) = ui.allocate_exact_size(vec2(width, CONTROL), Sense::hover());
    let center = egui::pos2(
        rect.min.x + space::S2 + WAITING_BUBBLE.x / 2.0,
        rect.center().y,
    );
    ui::waiting_mark(ui, center, bubble);
    ui.painter().galley(
        egui::pos2(
            center.x + WAITING_BUBBLE.x / 2.0 + space::S3,
            rect.center().y - g.size().y / 2.0,
        ),
        g,
        ink,
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Status, true, name));
    response
}

/// The button that starts a document comment: a draft at the top of the rail.
pub(super) fn document_comment_button(ui: &mut Ui, review: &mut Review, enabled: bool) {
    const NAME: &str = "Add document comment";
    let button = Button::icon_only(Icon::MessageSquarePlus, NAME).enabled(enabled);
    if ui::tooltip(ui.add(button), NAME).clicked() {
        review.start_document_comment();
    }
}
