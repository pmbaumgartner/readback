//! The header's Review controls: the position group that steps through blocks, the
//! count of threads waiting on the reviewer with its own steps, and the document comment.
use crate::Direction;
use crate::{
    icons::Icon,
    review::{
        Review,
        navigation::{Command, paint_bracket},
    },
    theme::{BRACKET, BRACKET_STROKE, CONTROL, Palette, Tone, WAITING_BUBBLE, space, text, weight},
    ui::{self, Button},
};
use egui::{Response, Role, Sense, Ui, WidgetInfo, vec2};

/// The header's position readout: the current-block bracket and the block's place,
/// "12 / 80" (left out when short), then previous and next block, which step as k and j
/// do. The readout keeps the width of its widest value. Disabled while a suggestion view
/// is previewed.
pub(super) fn position_controls(ui: &mut Ui, review: &mut Review, enabled: bool, short: bool) {
    let p = Palette::current(ui.ctx());
    ui::well(ui, |ui| {
        ui.horizontal_centered(|ui| {
            ui.set_height(CONTROL);
            ui.add_space(space::S3);
            let (rect, _) = ui.allocate_exact_size(vec2(BRACKET, space::S6), Sense::hover());
            paint_bracket(
                ui.painter(),
                rect,
                BRACKET_STROKE,
                ui::faded(p.focus, enabled),
            );
            ui.add_space(space::S2);
            if let Some((at, total)) = review.block_position().filter(|_| !short) {
                let ink = ui::faded(p.text_secondary, enabled);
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
            for (icon, name, tip, keys, direction) in [
                (
                    Icon::ChevronUp,
                    "Previous block",
                    "Previous block (k)",
                    "k",
                    Direction::Back,
                ),
                (
                    Icon::ChevronDown,
                    "Next block",
                    "Next block (j)",
                    "j",
                    Direction::Forward,
                ),
            ] {
                let r = ui
                    .add(Button::icon_only(icon, name).small().enabled(enabled))
                    .on_hover_text(tip);
                ui.ctx().accesskit_node_builder(r.id, |node| {
                    node.set_keyboard_shortcut(keys);
                });
                if r.clicked() {
                    review.nav.request(Command::Block(direction));
                }
            }
        });
    });
}

/// The orange count of threads waiting on the reviewer, "4 waiting on you" or just "4" when
/// short, with previous and next, which wrap. Absent when nothing waits.
pub(super) fn waiting_controls(ui: &mut Ui, review: &mut Review, short: bool, count: usize) {
    if count == 0 {
        return;
    }
    let p = Palette::current(ui.ctx());
    let tone = p.tone(Tone::Comment);
    // A well like the header's other groups; the tone is in the bubble and the ink. The
    // header lays this group out right to left: its parts go in from the end.
    ui::well(ui, |ui| {
        ui.set_height(CONTROL);
        let mut clicked = None;
        for (icon, name, direction) in [
            (
                Icon::ChevronRight,
                "Next thread waiting on you",
                Direction::Forward,
            ),
            (
                Icon::ChevronLeft,
                "Previous thread waiting on you",
                Direction::Back,
            ),
        ] {
            let button = Button::icon_only(icon, name).small().tone(Tone::Comment);
            if ui.add(button).on_hover_text(name).clicked() {
                clicked = Some(direction);
            }
        }
        ui.add_space(space::S1);
        ui::rule(ui, space::S6, p.border_muted);
        ui.add_space(space::S1);
        let name = format!("{count} waiting on you");
        let shown = if short {
            count.to_string()
        } else {
            name.clone()
        };
        status(ui, &shown, &name, (tone.tone, tone.ink));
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
    if ui.add(button).on_hover_text(NAME).clicked() {
        review.start_document_comment();
    }
}
