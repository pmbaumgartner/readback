//! A single jump history for links and the outline, even when a link opens another
//! document. The history is local to this window. Recent documents survive a relaunch.
use super::App;
use crate::{
    Direction,
    open_documents::{Mode, OpenDocuments, SurfaceKind, Tab, file_name},
    review::navigation::Bookmark,
    shortcuts::{self, BACK, FORWARD, GO_TO_HEADING, REOPEN_TAB, consume_exact},
    theme::{CONTROL, Palette, space, text, weight},
    ui::{self, Button, Variant},
};
use egui::{Id, Role, Sense, Ui, pos2, vec2};
use std::path::{Path, PathBuf};

const HISTORY_LIMIT: usize = 100;

#[derive(PartialEq, Eq)]
pub(super) struct Place {
    path: PathBuf,
    surface: SurfaceKind,
    bookmark: Bookmark,
}

impl Place {
    pub(super) fn current(tab: &Tab) -> Option<Self> {
        Some(Self::new(tab, tab.shown_review().bookmark()?))
    }

    pub(super) fn new(tab: &Tab, bookmark: Bookmark) -> Self {
        Self {
            path: tab.path().to_owned(),
            surface: tab.kind(),
            bookmark,
        }
    }

    /// Skip a closed document, a different view, or a position invalidated by a reparse.
    fn visit(&self, docs: &mut OpenDocuments) -> bool {
        let Some(index) = docs.index_of(&self.path) else {
            return false;
        };
        let tab = docs.tab_mut(index);
        if tab.kind() != self.surface {
            return false;
        }
        tab.sync_review();
        if !tab.shown_review_mut().revisit(self.bookmark) {
            return false;
        }
        docs.activate(index);
        true
    }
}

#[derive(Default)]
pub(super) struct History {
    back: Vec<Place>,
    forward: Vec<Place>,
}

impl History {
    pub(super) fn record(&mut self, origin: Place) {
        self.forward.clear();
        if self.back.last() != Some(&origin) {
            self.back.push(origin);
            if self.back.len() > HISTORY_LIMIT {
                self.back.remove(0);
            }
        }
    }

    fn travel(&mut self, docs: &mut OpenDocuments, direction: Direction) {
        let (from, to) = match direction {
            Direction::Back => (&mut self.back, &mut self.forward),
            Direction::Forward => (&mut self.forward, &mut self.back),
        };
        let current = docs.active().and_then(Place::current);
        while let Some(target) = from.pop() {
            if current.as_ref() != Some(&target) && target.visit(docs) {
                to.extend(current);
                return;
            }
        }
    }
}

impl App {
    pub(super) fn navigation_shortcuts(&mut self) {
        if self.ctx.input_mut(|i| consume_exact(i, REOPEN_TAB)) {
            self.reopen_recent(0);
        }
        let Some(tab) = self.open_documents.active() else {
            return;
        };
        if !tab.previewing() && self.ctx.input_mut(|i| consume_exact(i, GO_TO_HEADING)) {
            crate::outline::open_picker(&self.ctx);
        }
        // In Edit the same keys indent and outdent.
        if tab.mode() == Mode::Review && !self.ctx.text_edit_focused() {
            for (key, direction) in [(BACK, Direction::Back), (FORWARD, Direction::Forward)] {
                if self.ctx.input_mut(|i| consume_exact(i, key)) {
                    self.history.travel(&mut self.open_documents, direction);
                }
            }
        }
    }

    pub(super) fn reopen_recent(&mut self, index: usize) {
        let Some(entry) = self.open_documents.recent().get(index) else {
            return;
        };
        let path = PathBuf::from(&entry.path);
        if let Err(e) = self.open(&path) {
            self.open_documents.forget_recent(&path);
            self.notice = Some(format!("{e:#}"));
        }
    }

    pub(super) fn recent_dialog(&mut self) {
        let recent = self.open_documents.recent();
        let shown = ui::dialog(
            &self.ctx,
            recent_id(),
            !recent.is_empty() && ui::is_open(&self.ctx, recent_id()),
            (ui::ModalKind::Dialog, "Recent documents"),
            |ui, overlay| {
                let mut action = None;
                ui.horizontal(|ui| {
                    ui::title(ui, "Recent documents");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .add(Button::new("Clear recent").variant(Variant::Ghost).small())
                            .clicked()
                        {
                            action = Some(Recent::Clear);
                        }
                    });
                });
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for (index, entry) in recent.iter().enumerate() {
                            let row = recent_row(ui, Path::new(&entry.path));
                            if overlay.opened && index == 0 {
                                row.request_focus();
                            }
                            if row.clicked() {
                                action = Some(Recent::Reopen(index));
                            }
                        }
                    });
                overlay.close = action.is_some();
                action
            },
        );
        match shown.and_then(|s| s.inner) {
            Some(Recent::Reopen(index)) => self.reopen_recent(index),
            Some(Recent::Clear) => {
                self.open_documents.clear_recent();
                self.persist(true);
            }
            None => {}
        }
    }
}

enum Recent {
    Clear,
    Reopen(usize),
}

fn recent_id() -> Id {
    Id::NULL.with("recent-documents")
}

pub(crate) fn recent_button(ui: &mut Ui) -> bool {
    let button = ui.add(Button::new("Recent").variant(Variant::Ghost).small());
    let key = shortcuts::label(&REOPEN_TAB);
    if ui::tooltip(
        button,
        &format!("Recent documents ({key} reopens the last tab)"),
    )
    .clicked()
    {
        ui::toggle(ui.ctx(), recent_id());
        return true;
    }
    false
}

fn recent_row(ui: &mut Ui, path: &Path) -> egui::Response {
    let name = file_name(path);
    let parent = path.parent().unwrap_or(Path::new("")).display();
    let label = format!("{name} — {parent}");
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), CONTROL), Sense::hover());
    let (response, ink) = ui::nav_row(
        ui,
        ui.scope_id().with(path),
        (rect, rect),
        (Role::Button, &label),
        false,
    );
    let p = Palette::current(ui.ctx());
    let galley = ui::Text::of(&name, text::MD, weight::REGULAR, ink)
        .span(&format!("    {parent}"), weight::REGULAR, p.text_muted)
        .truncate((rect.width() - 2.0 * space::S4).max(0.0))
        .galley(ui);
    let at = pos2(
        rect.min.x + space::S4,
        rect.center().y - galley.size().y / 2.0,
    );
    ui.painter().galley(at, galley, ink);
    response.on_hover_text(path.display().to_string())
}
