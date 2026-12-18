//! Closing a tab, the window or the app first saves every draft it would lose. A save that
//! fails or that the disk blocks asks the reviewer to save again (overwriting a changed
//! file), discard the changes, or cancel the close. A close that goes through ends any
//! review waiting on the documents it closes.
const TITLE: &str = "Unsaved changes";

use crate::{
    App,
    document::Write,
    open_documents::file_name,
    theme::{Palette, Tone, space},
    ui::{self, Button, ModalKind},
};
use egui::Ui;
use readback_backend::reviews::ReviewOutcome;
use std::{collections::VecDeque, path::PathBuf};

/// What is closing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Closing {
    Tab(PathBuf),
    /// The window and its documents. Where [`App::hides_on_close`], the app keeps running
    /// with the window hidden; elsewhere the app quits.
    Window,
    /// The app, as Quit asks.
    App,
}

/// The reviewer's answer to a save that could not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Save,
    Discard,
    Cancel,
}

/// A tab whose save needs the reviewer before the close goes on.
struct Confirm {
    path: PathBuf,
    error: String,
}

#[derive(Default)]
enum GuardState {
    #[default]
    Idle,
    /// Waiting for the reviewer on `confirm`, with `rest` still to settle after it.
    Confirming {
        closing: Closing,
        confirm: Confirm,
        rest: VecDeque<PathBuf>,
    },
    /// The window may close: every draft is saved or was discarded.
    Approved,
}

#[derive(Default)]
pub struct Guard(GuardState);

impl Guard {
    /// Whether quitting has been approved.
    pub fn approved(&self) -> bool {
        matches!(self.0, GuardState::Approved)
    }

    /// Whether a close waits for the reviewer's answer.
    pub(crate) fn asking(&self) -> bool {
        matches!(self.0, GuardState::Confirming { .. })
    }
}

impl App {
    /// Close a tab, the window or the app once their drafts are settled.
    pub fn request_close(&mut self, closing: Closing) {
        if !matches!(self.closing.0, GuardState::Idle) {
            return;
        }
        let queue: VecDeque<PathBuf> = match &closing {
            Closing::Tab(path) => VecDeque::from([path.clone()]),
            Closing::Window | Closing::App => self.open_documents.paths().into(),
        };
        self.advance_close(closing, queue);
    }

    /// Settle queued tabs until one needs the reviewer; then finish the close.
    fn advance_close(&mut self, closing: Closing, mut queue: VecDeque<PathBuf>) {
        while let Some(path) = queue.pop_front() {
            let Some(i) = self.open_documents.index_of(&path) else {
                continue;
            };
            let error = match self.open_documents.tab_mut(i).save(Write::IfUnchanged) {
                Ok(()) => continue,
                Err(error) => error,
            };
            self.closing.0 = GuardState::Confirming {
                closing,
                confirm: Confirm {
                    path,
                    error: format!("{error:#}"),
                },
                rest: queue,
            };
            return;
        }
        match closing {
            Closing::Tab(path) => {
                if let Some(i) = self.open_documents.index_of(&path) {
                    let target = self.open_documents.tabs()[i].doc.path().clone();
                    self.open_documents.remove(i);
                    self.registry
                        .reviews()
                        .resolve(&target, ReviewOutcome::Closed);
                }
                self.closing.0 = GuardState::Idle;
            }
            Closing::Window if self.hides_on_close => {
                self.close_reviews(false);
                self.open_documents.close_all();
                self.closing.0 = GuardState::Idle;
                self.hide_window();
            }
            Closing::Window | Closing::App => {
                self.persist(true);
                self.close_reviews(true);
                self.closing.0 = GuardState::Approved;
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// What the app does as it exits. Where the close guard has not settled the documents,
    /// as when the Dock's Quit, logging out or the quit Apple Event end the app without a
    /// close request, it saves what it can and ends every waiting review.
    pub fn exit(&mut self) {
        if self.closing.approved() {
            return;
        }
        let mut saved = true;
        for tab in self.open_documents.iter_mut() {
            saved &= tab.save(Write::IfUnchanged).is_ok();
        }
        if !saved {
            log::warn!("Some drafts could not be saved before exit.");
        }
        self.persist(true);
        self.close_reviews(true);
    }

    /// End every review waiting on an open document. With `finish`, as the app exits,
    /// wait for their replies, and any sent just before, to go out.
    fn close_reviews(&self, finish: bool) {
        let reviews = self.registry.reviews();
        for tab in self.open_documents.tabs() {
            reviews.resolve(tab.doc.path(), ReviewOutcome::Closed);
        }
        if finish {
            reviews.finish_replies();
        }
    }

    /// Answer the question about the tab whose save could not finish.
    pub fn decide_close(&mut self, decision: Decision) {
        let GuardState::Confirming {
            closing,
            mut confirm,
            rest,
        } = std::mem::take(&mut self.closing.0)
        else {
            return;
        };
        match decision {
            Decision::Cancel => return,
            Decision::Discard => {}
            Decision::Save => {
                let Some(i) = self.open_documents.index_of(&confirm.path) else {
                    self.advance_close(closing, rest);
                    return;
                };
                let tab = self.open_documents.tab_mut(i);
                let write = if tab.doc.state().disk_changed() {
                    Write::Overwrite
                } else {
                    Write::IfUnchanged
                };
                if let Err(error) = tab.save(write) {
                    confirm.error = format!("{error:#}");
                    self.closing.0 = GuardState::Confirming {
                        closing,
                        confirm,
                        rest,
                    };
                    return;
                }
            }
        }
        self.advance_close(closing, rest);
    }

    /// The "Unsaved changes" dialog, while a close waits for the reviewer.
    pub(crate) fn close_dialog(&mut self, ui: &mut Ui, p: &Palette) {
        let confirm = match &self.closing.0 {
            GuardState::Confirming { confirm, .. } => Some(confirm),
            _ => None,
        };
        let pending = confirm
            .and_then(|c| self.open_documents.index_of(&c.path))
            .map(|i| &self.open_documents.tabs()[i]);
        let editing = pending.is_some_and(|tab| tab.review.editing_suggestion());
        let description = confirm.map(|confirm| {
            if editing {
                return format!(
                    "{} has an unfinished suggestion edit. Cancel to keep editing or discard unsaved changes and close.",
                    file_name(&confirm.path)
                );
            }
            let overwrite = pending.is_some_and(|tab| tab.doc.state().disk_changed());
            let next = if overwrite {
                "Save will overwrite the version on disk."
            } else {
                "Save will retry saving your changes."
            };
            format!(
                "{} could not be saved. {next} Discard closes without saving; Cancel keeps your work open.",
                file_name(&confirm.path)
            )
        });
        let error = confirm.filter(|_| !editing).map(|c| c.error.clone());
        let mut decision = None;
        let shown = ui::dialog(
            ui.ctx(),
            egui::Id::NULL.with("close-confirmation"),
            confirm.is_some(),
            (ModalKind::Alert, TITLE),
            |ui, overlay| {
                ui.spacing_mut().item_spacing.y = space::S4;
                ui::title(ui, TITLE);
                ui::paragraph(
                    ui,
                    description.as_deref().unwrap_or_default(),
                    p.text_secondary,
                );
                if let Some(error) = &error {
                    ui::alert(ui, error);
                }
                let row = egui::vec2(ui.available_width(), crate::theme::CONTROL);
                ui.allocate_ui_with_layout(
                    row,
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        if !editing && ui.add(Button::new("Save")).clicked() {
                            decision = Some(Decision::Save);
                        }
                        if ui.add(Button::new("Discard").tone(Tone::Danger)).clicked() {
                            decision = Some(Decision::Discard);
                        }
                        overlay.close = ui.add(Button::new("Cancel")).clicked();
                    },
                );
            },
        );
        if shown.is_some_and(|s| s.closed) {
            decision.get_or_insert(Decision::Cancel);
        }
        if let Some(decision) = decision {
            self.decide_close(decision);
        }
    }
}
