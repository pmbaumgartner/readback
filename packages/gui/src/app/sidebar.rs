//! The documents sidebar: open documents above the active document's outline. Docked
//! in a wide window; below that a sheet opened from the header's Documents button.
use super::App;
use crate::{
    icons::Icon,
    tabs::{self, TabAction},
    theme::{self, CONTROL, Palette, space, text, weight},
    ui::{self, Button, ModalKind},
};
use egui::{Context, Id, Role, Ui};

#[derive(Default)]
pub(super) struct Sidebar {
    docked: bool,
    /// The sheet is open, in a window too narrow to dock the sidebar.
    sheet: bool,
}

/// The sheet's overlay id.
fn sheet_id() -> Id {
    Id::NULL.with("documents-overlay")
}

impl Sidebar {
    /// Dock or undock for the window's width; a change of width closes the sheet.
    fn fit(&mut self, ctx: &Context) {
        let docked = ctx.content_rect().width() >= theme::SIDEBAR_DOCK_WIDTH;
        if docked != self.docked {
            self.docked = docked;
            self.sheet = false;
        }
    }

    /// Whether the sidebar is docked beside the document, rather than overlaid.
    pub(super) fn docked(&self) -> bool {
        self.docked
    }

    /// The header's Documents button, while the sidebar is not docked; `icon_only` in a
    /// narrow window.
    pub(super) fn trigger(&mut self, ui: &mut Ui, icon_only: bool) {
        if self.docked {
            return;
        }
        let button = if icon_only {
            Button::icon_only(Icon::PanelLeft, "Documents")
        } else {
            Button::new("Documents")
                .icon(Icon::PanelLeft)
                .variant(ui::Variant::Ghost)
        };
        let mut response = ui.add(button.open(self.sheet));
        if icon_only {
            response = ui::tooltip(response, "Documents");
        }
        if response.clicked() {
            if !self.sheet {
                response.request_focus();
            }
            self.sheet = !self.sheet;
        }
    }
}

impl App {
    /// The docked sidebar, as a panel before the header and the document.
    pub(super) fn docked_sidebar(&mut self, ui: &mut Ui, p: &Palette) {
        self.sidebar.fit(ui.ctx());
        if !self.sidebar.docked {
            return;
        }
        egui::Panel::left("sidebar")
            .exact_size(theme::SIDEBAR_WIDTH)
            .resizable(false)
            .frame(ui::bar(
                p.surface_subtle,
                p.border_muted,
                space::S4,
                space::S4,
            ))
            .show(ui, |ui| self.sidebar_contents(ui, p, None));
    }

    /// The sheet, while it is open: after the header that opens it, and before the
    /// document, so it takes Escape first. Escape, a click on the scrim or its close
    /// button closes it, and so does choosing a document or a section, which places focus.
    pub(super) fn sidebar_sheet(&mut self, ctx: &Context, p: &Palette) {
        if self.open_documents.active().is_none() {
            self.sidebar.sheet = false;
        }
        let shown = ui::dialog(
            ctx,
            sheet_id(),
            self.sidebar.sheet,
            (ModalKind::Sheet, "Open documents"),
            |ui, overlay| self.sidebar_contents(ui, p, Some(overlay)),
        );
        if shown.is_some_and(|s| s.closed || s.inner) {
            self.sidebar.sheet = false;
        }
    }

    /// The "Documents" heading, the document list and the outline; true when a document
    /// or a section was chosen. The sheet's heading also offers to hide it.
    fn sidebar_contents(
        &mut self,
        ui: &mut Ui,
        p: &Palette,
        sheet: Option<&mut ui::Overlay>,
    ) -> bool {
        let mut chosen = false;
        ui.allocate_ui_with_layout(
            egui::vec2(ui.available_width(), CONTROL),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.add_space(space::S4);
                ui::Text::of("Documents", text::MD, weight::SEMIBOLD, p.text_secondary).show(ui);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(sheet) = sheet {
                        let dismiss =
                            Button::icon_only(Icon::PanelLeftClose, "Hide documents").small();
                        if ui::tooltip(ui.add(dismiss), "Hide documents").clicked() {
                            sheet.close = true;
                        }
                    }
                    if !self.open_documents.recent().is_empty() {
                        chosen = super::navigation::recent_button(ui);
                    }
                });
            },
        );
        let action = ui::part(ui, (Role::TabList, "Open documents"), |ui| {
            tabs::list(ui, &self.open_documents, p)
        });
        chosen |= matches!(action, Some(TabAction::Activate(_)));
        if let Some(action) = action {
            self.tab_action(action);
        }
        if let Some(tab) = self.open_documents.active_mut() {
            chosen |= crate::outline::show(ui, tab);
        }
        chosen
    }
}
