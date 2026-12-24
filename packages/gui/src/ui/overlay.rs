//! Overlays: popovers and lists anchored to the control that opens them, menus at a
//! point, modal dialogs and sheets, and tooltips.
use super::Text;
use crate::icons::Icon;
use crate::theme::{
    DIALOG_HEIGHT, DIALOG_WIDTH, HELP_WIDTH, ICON, MENU_WIDTH, POPOVER_WIDTH, Palette, SCRIM,
    SIDEBAR_WIDTH, Tone, inside, margin, radius, space, stroke, text, weight,
};
use egui::{
    Align2, Color32, Context, Frame, Id, InnerResponse, Key, Modifiers, Pos2, Response, Role,
    Stroke, Ui, Vec2, WidgetInfo, vec2,
};

/// What an overlay's content can ask of it: `close` closes it after this frame, and
/// `opened` says this is its first frame open, for placing focus.
#[derive(Default)]
pub(crate) struct Overlay {
    pub close: bool,
    pub opened: bool,
}

#[derive(Clone, Copy)]
struct OverlayState {
    /// What had focus before the overlay opened.
    focus: Option<Id>,
    opened: bool,
}

/// Whether the overlay with this id is open.
pub(crate) fn is_open(ctx: &Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<OverlayState>(id)).is_some()
}

/// Open an overlay, remembering what had focus for when it closes.
fn open(ctx: &Context, id: Id) {
    if is_open(ctx, id) {
        return;
    }
    ctx.data_mut(|d| d.remove::<(Id, u64)>(refocus_id()));
    let focus = ctx.memory(egui::Memory::focused);
    ctx.data_mut(|d| {
        d.insert_temp(
            id,
            OverlayState {
                focus,
                opened: true,
            },
        );
    });
}

/// Open a closed overlay, or close an open one and give focus back.
pub(crate) fn toggle(ctx: &Context, id: Id) {
    if is_open(ctx, id) {
        close(ctx, id, true);
    } else {
        open(ctx, id);
    }
}

fn refocus_id() -> Id {
    Id::NULL.with("ui-refocus")
}

/// Close an overlay; `restore` gives focus back to what had it before, or to nothing.
fn close(ctx: &Context, id: Id, restore: bool) {
    let Some(state) = ctx.data_mut(|d| {
        let state = d.get_temp::<OverlayState>(id);
        d.remove::<OverlayState>(id);
        state
    }) else {
        return;
    };
    if !restore {
        return;
    }
    match state.focus {
        Some(focus) => focus_after_overlay(ctx, focus),
        None => ctx.memory_mut(|m| {
            if let Some(focused) = m.focused() {
                m.surrender_focus(focused);
            }
        }),
    }
}

/// Restore the trigger or transfer focus to a link's destination. egui can keep
/// focus out of the underlying layer for a frame after an overlay closes.
pub(crate) fn focus_after_overlay(ctx: &Context, focus: Id) {
    ctx.memory_mut(|m| m.request_focus(focus));
    let until = ctx.cumulative_pass_nr() + 2;
    ctx.data_mut(|d| d.insert_temp(refocus_id(), (focus, until)));
}

/// Ask again for focus that a closed overlay gave back; once a frame, before the window.
pub(crate) fn hold_focus(ctx: &Context) {
    let held = ctx.data(|d| d.get_temp::<(Id, u64)>(refocus_id()));
    if let Some((id, until)) = held
        && ctx.cumulative_pass_nr() <= until
    {
        ctx.memory_mut(|m| m.request_focus(id));
    } else {
        ctx.data_mut(|d| d.remove::<(Id, u64)>(refocus_id()));
    }
}

/// Take the overlay's first-frame flag.
fn take_opened(ctx: &Context, id: Id) -> bool {
    ctx.data_mut(|d| match d.get_temp::<OverlayState>(id) {
        Some(mut s) if s.opened => {
            s.opened = false;
            d.insert_temp(id, s);
            true
        }
        _ => false,
    })
}

/// Floating menus and popovers share egui's tooltip surface.
pub(crate) fn overlay_frame(ui: &Ui, padding: f32) -> Frame {
    Frame::popup(ui.style()).inner_margin(margin(padding, padding))
}

/// The scrim separates a dialog from the page. A sheet also meets the window
/// edges, so it needs neither a border nor rounded corners.
fn modal_frame(kind: ModalKind, p: &Palette, padding: f32) -> Frame {
    let frame = Frame::new().inner_margin(margin(padding, padding));
    if kind == ModalKind::Sheet {
        frame.fill(p.surface_subtle)
    } else {
        frame
            .fill(p.surface)
            .stroke(Stroke::new(stroke::HAIRLINE, p.popover_edge))
            .corner_radius(radius::PANEL)
    }
}

/// A panel along an edge of the window: its fill, the line along its edge and padding.
pub(crate) fn bar(fill: Color32, edge: Color32, x: f32, y: f32) -> Frame {
    Frame::new()
        .fill(fill)
        .inner_margin(margin(x, y))
        .stroke(Stroke::new(stroke::HAIRLINE, edge))
}

/// A popover or list under the control that opens it. The trigger toggles it; Escape
/// closes it and gives focus back to the trigger, and so does a click outside it, without
/// moving focus. [`Self::peek`] shows it only while the pointer is over the trigger.
pub(crate) struct Anchored<'a> {
    id: Id,
    role: Role,
    name: &'a str,
    /// Lined up with the trigger's start rather than its end.
    start: bool,
    padding: f32,
    width: f32,
}

impl<'a> Anchored<'a> {
    /// A popover holding a small form, such as the feedback message.
    pub(crate) fn popover(id: Id, name: &'a str) -> Self {
        Self {
            id,
            role: Role::Dialog,
            name,
            start: false,
            padding: space::S5,
            width: POPOVER_WIDTH,
        }
    }
    /// A select's list of options, `width` across.
    pub(super) fn list(id: Id, name: &'a str, width: f32) -> Self {
        Self {
            role: Role::ListBox,
            start: true,
            padding: space::S2,
            width,
            ..Self::popover(id, name)
        }
    }
    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// Show the overlay while it is open; returns what `content` returned.
    pub(crate) fn show<R>(
        self,
        trigger: &Response,
        content: impl FnOnce(&mut Ui, &mut Overlay) -> R,
    ) -> Option<R> {
        let ctx = trigger.ctx.clone();
        if trigger.clicked() {
            if !is_open(&ctx, self.id) {
                trigger.request_focus();
            }
            toggle(&ctx, self.id);
        }
        if !is_open(&ctx, self.id) {
            return None;
        }
        let mut overlay = Overlay {
            close: false,
            opened: take_opened(&ctx, self.id),
        };
        let inner = self.area(trigger, |ui| content(ui, &mut overlay));
        let escape = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let outside = inner.response.clicked_elsewhere()
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_none_or(|pos| !trigger.rect.contains(pos));
        if escape || overlay.close || outside {
            close(&ctx, self.id, !outside);
        }
        Some(inner.inner)
    }

    /// Show the overlay, as a tooltip, while the pointer is over the trigger; it takes no
    /// focus and no keys.
    pub(crate) fn peek<R>(
        self,
        trigger: &Response,
        content: impl FnOnce(&mut Ui) -> R,
    ) -> Option<R> {
        let peek = Self {
            role: Role::Tooltip,
            start: true,
            ..self
        };
        trigger.hovered().then(|| peek.area(trigger, content).inner)
    }

    /// The overlay's surface under the trigger.
    fn area<R>(&self, trigger: &Response, content: impl FnOnce(&mut Ui) -> R) -> InnerResponse<R> {
        let ctx = &trigger.ctx;
        let gap = vec2(0.0, space::S2);
        let (pivot, pos) = if self.start {
            (Align2::LEFT_TOP, trigger.rect.left_bottom() + gap)
        } else {
            (Align2::RIGHT_TOP, trigger.rect.right_bottom() + gap)
        };
        let screen = ctx.content_rect();
        let width = self.width.min(screen.width() - 2.0 * space::S7);
        egui::Area::new(self.id)
            .kind(egui::UiKind::Popup)
            .order(egui::Order::Foreground)
            .role(self.role)
            .accessible_name(self.name)
            .accessibility_parent(trigger.id)
            .pivot(pivot)
            .fixed_pos(pos)
            .constrain(true)
            .fade_in(false)
            .show(ctx, |ui| {
                // Lay out against the room below the trigger, not last frame's size, so
                // content that grows (a loaded message) settles in one frame.
                ui.set_max_height(screen.bottom() - pos.y - space::S7);
                overlay_frame(ui, self.padding)
                    .show(ui, |ui| {
                        ui.set_width(inside(width, self.padding));
                        content(ui)
                    })
                    .inner
            })
    }
}

/// A menu of `menu_item` rows at a point on the screen, named `name`.
pub(crate) fn menu<R>(
    ctx: &Context,
    id: Id,
    at: Pos2,
    name: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let inner = egui::Area::new(id)
        .order(egui::Order::Foreground)
        .constrain(true)
        .fixed_pos(at)
        .show(ctx, |ui| {
            overlay_frame(ui, space::S1)
                .show(ui, |ui| {
                    ui.set_width(MENU_WIDTH);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    content(ui)
                })
                .inner
        });
    inner
        .response
        .widget_info(|| WidgetInfo::labeled(Role::Menu, true, name));
    inner
}

/// What a modal surface is: a centred dialog, a dialog that asks before something
/// destructive, or a sheet down the window's leading edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ModalKind {
    Dialog,
    ShortcutHelp,
    Alert,
    Sheet,
}

/// A modal shown: what its content returned, and whether it closed itself this frame.
pub(crate) struct Shown<R> {
    pub inner: R,
    pub closed: bool,
}

/// A modal over a scrim, named `name`, shown while `open`, which the caller's own state
/// says. Escape, a click on the scrim or `Overlay::close` closes it: `closed` asks the
/// caller to clear its state, and focus goes back to what had it when the modal opened.
/// A caller that closes it for its own reasons places focus itself.
pub(crate) fn dialog<R>(
    ctx: &Context,
    id: Id,
    open: bool,
    (kind, name): (ModalKind, &str),
    content: impl FnOnce(&mut Ui, &mut Overlay) -> R,
) -> Option<Shown<R>> {
    if !open {
        close(ctx, id, false);
        return None;
    }
    self::open(ctx, id);
    let mut overlay = Overlay {
        close: false,
        opened: take_opened(ctx, id),
    };
    let p = Palette::current(ctx);
    let screen = ctx.content_rect();
    let mut area = egui::Modal::default_area(id)
        .accessible_name(name)
        .fade_in(false);
    let (width, padding) = match kind {
        ModalKind::Sheet => {
            area = area.anchor(Align2::LEFT_TOP, Vec2::ZERO);
            (SIDEBAR_WIDTH, space::S4)
        }
        ModalKind::Alert => {
            area = area.role(Role::AlertDialog);
            (DIALOG_WIDTH, space::S6)
        }
        ModalKind::Dialog => (DIALOG_WIDTH, space::S6),
        ModalKind::ShortcutHelp => (HELP_WIDTH, space::S6),
    };
    let width = width.min(screen.width() - 2.0 * space::S8);
    let modal = egui::Modal::new(id)
        .area(area)
        .backdrop_color(SCRIM)
        .frame(modal_frame(kind, p, padding))
        .show(ctx, |ui| {
            ui.set_width(inside(width, padding));
            if kind == ModalKind::Sheet {
                ui.set_min_height(inside(screen.height(), padding));
            } else {
                ui.set_max_height(screen.height() * DIALOG_HEIGHT);
            }
            content(ui, &mut overlay)
        });
    let closed = modal.should_close() || overlay.close;
    if closed {
        close(ctx, id, true);
    }
    Some(Shown {
        inner: modal.inner,
        closed,
    })
}

#[derive(Clone, Copy, Default)]
enum TipSource {
    #[default]
    Pointer,
    Focus,
    Dismissed,
}

fn tip_source_id() -> Id {
    Id::NULL.with("tooltip-source")
}

/// A stationary pointer can still be over a different button after Tab. Give
/// the last input device the tooltip, and hide it on activation or Escape.
pub(crate) fn track_tooltip_input(ctx: &Context) {
    use egui::Event;
    let source = ctx.input(|i| {
        i.events.iter().rev().find_map(|event| match event {
            Event::Key {
                key: Key::Escape | Key::Enter | Key::Space,
                pressed: true,
                ..
            } => Some(TipSource::Dismissed),
            // Shortcuts can move focus directly to a menu item, just like Tab.
            Event::Key { pressed: true, .. } => Some(TipSource::Focus),
            Event::AccessKitActionRequest(request)
                if request.action == egui::accesskit::Action::Focus =>
            {
                Some(TipSource::Focus)
            }
            Event::AccessKitActionRequest(_) => Some(TipSource::Dismissed),
            Event::PointerMoved(_) | Event::PointerButton { .. } | Event::MouseWheel { .. } => {
                Some(TipSource::Pointer)
            }
            _ => None,
        })
    });
    if let Some(source) = source {
        ctx.data_mut(|d| d.insert_temp(tip_source_id(), source));
    }
}

/// A tooltip for pointer hover or keyboard focus.
pub(crate) fn tooltip(response: Response, text: &str) -> Response {
    control_tip(response, text, None)
}

/// Announce the same shortcut we display next to the action.
pub(crate) fn key_tooltip(response: Response, text: &str, key: &str) -> Response {
    response
        .ctx
        .accesskit_node_builder(response.id, |node| node.set_keyboard_shortcut(key));
    control_tip(response, text, Some(key))
}

fn control_tip(response: Response, text: &str, key: Option<&str>) -> Response {
    let source = response
        .ctx
        .data(|d| d.get_temp::<TipSource>(tip_source_id()).unwrap_or_default());
    let tip = match source {
        TipSource::Pointer => egui::Tooltip::for_enabled(&response),
        TipSource::Focus if response.has_focus() && response.enabled() => {
            egui::Tooltip::for_widget(&response)
        }
        _ => return response,
    };
    tip.gap(space::S3).show(|ui| {
        let p = Palette::current(ui.ctx());
        ui.spacing_mut().item_spacing = vec2(space::S3, 0.0);
        if let Some(key) = key {
            ui.horizontal(|ui| {
                Text::of(text, text::MD, weight::MEDIUM, p.text).show(ui);
                super::kbd(ui, key);
            });
        } else {
            Text::of(text, text::SM, weight::REGULAR, p.text_secondary)
                .wrap(ui.available_width())
                .show(ui);
        }
    });
    response
}

/// A status over the foot of the document. A reversible save can offer an
/// Undo button here without moving the page or taking keyboard focus.
pub(crate) fn confirmation(ui: &Ui, message: &str, undo: Option<&str>) -> bool {
    let mut clicked = false;
    let colors = Palette::current(ui.ctx()).tone(Tone::Success);
    let at = ui.max_rect().right_bottom() - Vec2::splat(space::S6);
    egui::Area::new(ui.scope_id().with("save-confirmation"))
        .order(egui::Order::Middle)
        .pivot(Align2::RIGHT_BOTTOM)
        .fixed_pos(at)
        .interactable(undo.is_some())
        .movable(false)
        .fade_in(false)
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(colors.tint)
                .corner_radius(radius::PANEL)
                .stroke(Stroke::new(stroke::HAIRLINE, colors.edge))
                .inner_margin(margin(space::S5, space::S3))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S3;
                        Icon::Check.show(ui, ICON, colors.ink);
                        Text::body(message, colors.ink).role(Role::Status).show(ui);
                        if let Some(key) = undo {
                            let button = super::Button::new("Undo")
                                .small()
                                .variant(super::Variant::Ghost);
                            clicked = key_tooltip(ui.add(button), "Undo", key).clicked();
                        }
                    });
                });
        });
    clicked
}
