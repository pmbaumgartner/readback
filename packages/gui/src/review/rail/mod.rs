//! The review rail: the document discussion at the top, then a card per thread or
//! suggestion beside its anchor, with the review draft in its card.
mod card;
mod composer;
mod confirm;

use super::{
    Active, DocumentSession, Review,
    action::Action,
    coordinates::Coordinates,
    draft::Target,
    layout::{Layout, NoteAnchor, QUOTE_LIMIT, quote_label},
};
use crate::{
    theme::{
        CONTROL_SM, MOTION_MOVE, Palette, RAIL_GAP, RAIL_OVERDRAW, RAIL_WIDTH, space, text, weight,
    },
    ui,
};
use card::CardView;
use egui::{Id, Order, Pos2, Rect, Role, Ui, UiBuilder, WidgetInfo, pos2, vec2};
use readback_core::{BlockKind, Markup, Projection, SourceRange};
use std::collections::{HashMap, HashSet};

/// Space between cards.
const CARD_GAP: f32 = space::S5;
/// A card's height before it has been drawn.
const CARD_HEIGHT: f32 = 120.0;
/// How far a card may sit from its anchor before it says where the anchor is.
const HINT_DISTANCE: f32 = space::S7;

/// The rail's own state: the pending confirmation, the cards as drawn last frame and
/// what the pointer previews.
#[derive(Default)]
pub(super) struct RailState {
    /// The thread the pointer or keyboard focus previews; its anchor is drawn strongly.
    pub(super) hovered: Option<usize>,
    confirm: Option<confirm::Confirm>,
    /// The card row each widget drawn last frame belongs to.
    widgets: HashMap<Id, Active>,
    /// The open draft's field and controls, as drawn last frame.
    pub(super) composer: Vec<Id>,
    /// Where cards were drawn last frame, in screen space.
    card_rects: Vec<(Card, Rect)>,
    /// Measured card heights from the last frame.
    card_heights: HashMap<Card, f32>,
    /// Open disclosures belong to this document revision.
    expanded: HashSet<usize>,
    /// A jump from approval targets the agent's last reply, even in a long thread.
    focus_question: Option<usize>,
    /// The bottom of the lowest card, in document coordinates.
    pub(super) bottom: f32,
    /// The source changed: cards are keyed by position, so the next frame places them
    /// rather than glide one from where another card was.
    snap: bool,
}

impl DocumentSession {
    /// The card and selection menu must agree on whether either side is abbreviated.
    pub(super) fn long_suggestion(&self, item: usize) -> bool {
        let Markup::Suggestion { change, .. } = &self.parsed.items[item].markup else {
            return false;
        };
        [Projection::Original, Projection::Proposed]
            .into_iter()
            .any(|side| change.text_for(side).chars().nth(QUOTE_LIMIT).is_some())
    }
}

impl Review {
    pub(crate) fn focus_question(&mut self, item: usize) {
        self.rail_state.focus_question = Some(item);
        self.nav
            .request(super::navigation::Command::FocusItem(item));
    }

    pub(super) fn show_change(&mut self, ctx: &egui::Context, item: usize, full: bool) {
        if full {
            self.rail_state.expanded.insert(item);
        } else {
            self.rail_state.expanded.remove(&item);
        }
        self.session.text_selection.select(None);
        self.feedback.reset();
        self.session.active = Some(Active::thread(item));
        self.nav.reveal = Some(super::navigation::Reveal::Rail);
        ctx.request_repaint();
    }

    /// Whether the rail's confirmation dialog is open, which takes Review's keys.
    pub(super) fn confirming(&self) -> bool {
        self.rail_state.confirm.is_some()
    }

    /// Whether a screen position is over a card, where presses belong to the rail.
    pub(super) fn over_card(&self, pos: Pos2) -> bool {
        self.rail_state
            .card_rects
            .iter()
            .any(|(_, r)| r.contains(pos))
    }
}

/// A card in the rail.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Card {
    /// A saved thread or suggestion: its item.
    Item(usize),
    /// The new thread's draft.
    Composer,
}

impl Card {
    fn item(self) -> Option<usize> {
        match self {
            Card::Item(i) => Some(i),
            Card::Composer => None,
        }
    }
}

/// A card on the track: where its anchor is, which card it is and how tall it was.
struct TrackEntry {
    anchor: NoteAnchor,
    card: Card,
    height: f32,
}

/// The new note's first line in the document and a short, rendered quotation.
struct ComposerAnchor {
    line: NoteAnchor,
    label: String,
}

/// What cards report while they are drawn.
#[derive(Default)]
struct Sink {
    actions: Vec<Action>,
    widgets: HashMap<Id, Active>,
    composer: Vec<Id>,
    /// Where each card was drawn.
    rects: Vec<(Card, Rect)>,
}

/// Card tops for anchors sorted by y: the active card at its anchor, the others pushed
/// away from it so none overlap. Stop pushing once there is room again.
fn place(anchors: &[f32], heights: &[f32], active: Option<usize>, min: f32) -> Vec<f32> {
    let n = anchors.len();
    let mut tops = anchors.to_vec();
    if n == 0 {
        return tops;
    }
    let a = active.unwrap_or(0).min(n - 1);
    for i in (0..a).rev() {
        tops[i] = anchors[i].min(tops[i + 1] - CARD_GAP - heights[i]);
    }
    tops[0] = tops[0].max(min);
    for i in 1..n {
        tops[i] = tops[i].max(tops[i - 1] + heights[i - 1] + CARD_GAP);
    }
    tops
}

/// The rail as a frame draws it, with what it reads and changes.
pub(super) struct Rail<'a> {
    pub session: &'a mut DocumentSession,
    pub approved: bool,
    pub rail_state: &'a mut RailState,
    pub origin: Coordinates,
    pub snap: bool,
    /// Bring the start of the chosen suggestion into view once.
    pub reveal_change: Option<usize>,
}

impl Rail<'_> {
    fn drafting_thread(&self) -> bool {
        self.session
            .draft
            .as_ref()
            .is_some_and(|d| d.target.new_thread())
    }

    /// Preview the same passage or whole block the saved thread will point at.
    fn composer_anchor(&self, layout: &Layout) -> Option<ComposerAnchor> {
        let draft = self.session.draft.as_ref()?;
        let range = match draft.target {
            Target::Passage(range) => range,
            Target::Document => {
                return Some(ComposerAnchor {
                    line: NoteAnchor::block(Rect::ZERO),
                    label: "Whole document".into(),
                });
            }
            Target::Reply(_) | Target::Edit(_) | Target::Wording(_) => return None,
        };
        let block = if let Some(block) = draft.whole_block {
            block
        } else if let Some(passage) = passage_preview(layout, range) {
            return Some(passage);
        } else {
            self.session.parsed.block_at(range.from)?
        };
        let label = match self.session.parsed.blocks[block].kind {
            BlockKind::Table => "Whole table",
            BlockKind::Code => "Code block",
            BlockKind::Blockquote => "Block quote",
            BlockKind::Alert => "Alert",
            BlockKind::Image => "Image",
            BlockKind::Hr => "Section break",
            _ => "Selected block",
        };
        Some(ComposerAnchor {
            line: layout.block_anchor(block)?,
            label: label.into(),
        })
    }

    /// The rail beside the document: the discussion, then cards pushed down so they do
    /// not overlap (heights from the last frame), then the reviewer's actions.
    pub(super) fn rail(&mut self, ui: &mut Ui, p: &Palette) -> Vec<Action> {
        let Some(layout) = self.session.layout() else {
            return Vec::new();
        };
        self.snap |= std::mem::take(&mut self.rail_state.snap);
        let composer = self.composer_anchor(layout);
        // The rail's left edge, in document coordinates.
        let x = layout.size.x + RAIL_GAP;
        let mut sink = Sink::default();
        let track_top = self.draw_discussion(ui, p, x, &mut sink);
        self.rail_state.bottom = track_top;
        self.draw_track(ui, pos2(x, track_top), composer, &mut sink);
        if super::navigation::reading_focus::is_on(ui.ctx()) && self.session.draft.is_none() {
            let active = self.linked_card();
            let veil = p
                .surface
                .gamma_multiply(1.0 - crate::theme::READING_FOCUS_INK[1]);
            for &(card, rect) in &sink.rects {
                if Some(card) != active && !ui.rect_contains_pointer(rect) {
                    ui.painter().rect_filled(rect, 0.0, veil);
                }
            }
        }
        let Sink {
            mut actions,
            widgets,
            composer,
            rects,
        } = sink;
        self.rail_state.widgets = widgets;
        self.rail_state.composer = composer;
        self.rail_state.card_rects = rects;
        self.preview(ui, layout_hover(ui));
        self.rail_keys(ui, &mut actions);
        actions
    }

    /// The document discussion at the top of the rail, at `x` in document coordinates,
    /// when there is one; where the track below it starts.
    fn draw_discussion(&mut self, ui: &mut Ui, p: &Palette, x: f32, sink: &mut Sink) -> f32 {
        let discussion: Vec<usize> = (0..self.session.parsed.items.len())
            .filter(|&i| self.session.document_level(i))
            .collect();
        if discussion.is_empty() {
            return 0.0;
        }
        let rect = Rect::from_min_size(
            self.origin.screen_pos(pos2(x, 0.0)),
            vec2(RAIL_WIDTH, f32::INFINITY),
        );
        let section = ui
            .scope_builder(
                UiBuilder::new()
                    .max_rect(rect)
                    .id_salt("document-discussion"),
                |ui| {
                    ui.spacing_mut().item_spacing.y = space::S5;
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.add_space(space::S5);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = space::S1;
                                ui::Text::of(
                                    "Document discussion",
                                    text::MD,
                                    weight::SEMIBOLD,
                                    p.text,
                                )
                                .show(ui);
                                ui::Text::of(
                                    "About the whole document",
                                    text::SM,
                                    weight::REGULAR,
                                    p.text_muted,
                                )
                                .show(ui);
                            });
                        });
                        for &i in &discussion {
                            let r = self.draw_card(ui, i, None, sink);
                            sink.rects.push((Card::Item(i), r));
                        }
                    });
                },
            )
            .response;
        section.widget_info(|| WidgetInfo::labeled(Role::Region, true, "Document discussion"));
        section.rect.height() + space::S6
    }

    /// Keep the active note in place while previewing a different passage.
    /// An open draft owns the connector until it is settled.
    fn linked_card(&self) -> Option<Card> {
        if let Some(draft) = &self.session.draft {
            return match draft.target {
                Target::Passage(_) => Some(Card::Composer),
                target => target.thread(self.session).map(Card::Item),
            };
        }
        self.rail_state
            .hovered
            .or_else(|| self.session.active_item())
            .map(Card::Item)
    }

    /// Place notes beside their anchors, drawing only those near the view.
    fn draw_track(
        &mut self,
        ui: &mut Ui,
        start: Pos2,
        composer: Option<ComposerAnchor>,
        sink: &mut Sink,
    ) {
        let entry = |anchor: NoteAnchor, card: Card| TrackEntry {
            anchor,
            card,
            height: self
                .rail_state
                .card_heights
                .get(&card)
                .copied()
                .unwrap_or(CARD_HEIGHT),
        };
        let anchors = self.session.layout().map_or(&[][..], |l| &l.anchors);
        let mut track: Vec<TrackEntry> = (0..self.session.parsed.items.len())
            .filter(|&i| !self.session.document_level(i))
            .filter_map(|i| Some(entry(anchors[i]?, Card::Item(i))))
            .collect();
        if let Some(anchor) = &composer {
            track.push(entry(anchor.line, Card::Composer));
        }
        track.sort_by(|a, b| a.anchor.rect.top().total_cmp(&b.anchor.rect.top()));
        let linked = self.linked_card();
        let active = if self.drafting_thread() {
            Some(Card::Composer)
        } else {
            self.session.active_item().map(Card::Item)
        };
        let editor = self.session.draft.as_ref().and_then(|d| {
            if d.target.new_thread() {
                Some(Card::Composer)
            } else {
                linked
            }
        });
        let active = active.and_then(|a| track.iter().position(|e| e.card == a));
        let anchors: Vec<f32> = track.iter().map(|e| e.anchor.card_top).collect();
        let heights: Vec<f32> = track.iter().map(|e| e.height).collect();
        let tops = place(&anchors, &heights, active, start.y);
        let motion = if ui.style().animation_time > 0.0 && !self.snap {
            MOTION_MOVE
        } else {
            0.0
        };
        let clip = ui.clip_rect().expand(RAIL_OVERDRAW);
        for (entry, top) in track.into_iter().zip(tops) {
            let y = ui.ctx().animate_value_with_time(
                ui.scope_id().with(("rail-card", entry.card)),
                top,
                motion,
            );
            let rect = Rect::from_min_size(
                self.origin.screen_pos(pos2(start.x, y)),
                vec2(RAIL_WIDTH, entry.height),
            );
            // Keep the live editor registered even if a resize or manual scroll
            // moves it beyond the usual overdraw. It still owns keyboard focus.
            let revealing = entry.card.item().is_some_and(|i| {
                self.reveal_change == Some(i) || self.rail_state.focus_question == Some(i)
            });
            if !rect.intersects(clip) && editor != Some(entry.card) && !revealing {
                self.rail_state.bottom = self.rail_state.bottom.max(y + entry.height);
                continue;
            }
            let anchor = entry.anchor.card_top;
            let line = self.origin.screen_rect(entry.anchor.rect);
            let connect = Some(entry.card) == linked && line.is_positive();
            let hint = (entry.card != Card::Composer && (top - anchor).abs() > HINT_DISTANCE)
                .then_some(if top > anchor {
                    "\u{2191} Anchored above"
                } else {
                    "\u{2193} Anchored below"
                });
            let drawn = ui
                .scope_builder(
                    UiBuilder::new()
                        .max_rect(Rect::from_min_size(
                            rect.min,
                            vec2(RAIL_WIDTH, f32::INFINITY),
                        ))
                        .id_salt(("rail-card", entry.card)),
                    |ui| match entry.card {
                        Card::Item(i) => self.draw_card(ui, i, hint, sink),
                        Card::Composer => {
                            self.draw_composer(ui, composer.as_ref().map_or("", |a| &a.label), sink)
                        }
                    },
                )
                .inner;
            if connect {
                ui::note_connector(ui.painter(), line, drawn, Palette::current(ui.ctx()));
            }
            // The next scroll must reach the final reply, even when a jump
            // just brought an unmeasured thread into the rail.
            self.rail_state.bottom = self.rail_state.bottom.max(y + drawn.height());
            if (drawn.height() - entry.height).abs() > 0.5 {
                ui.ctx().request_repaint();
            }
            self.rail_state
                .card_heights
                .insert(entry.card, drawn.height());
            sink.rects.push((entry.card, drawn));
        }
    }

    /// A saved thread's card.
    fn draw_card(
        &mut self,
        ui: &mut Ui,
        item: usize,
        hint: Option<&'static str>,
        sink: &mut Sink,
    ) -> Rect {
        let focus_question = self.rail_state.focus_question == Some(item)
            && self.session.active_item() == Some(item);
        if focus_question {
            self.rail_state.focus_question = None;
            // Approval is blocked while a suggestion is undecided, so there
            // is one row per comment in this thread.
            let row = self.session.parsed.items[item].thread.len() - 1;
            self.session.active = Some(Active { item, row });
        }
        let pressed_row = self
            .session
            .active
            .filter(|a| a.item == item && !self.drafting_thread())
            .map(|a| a.row);
        let view = CardView {
            approved: self.approved,
            focus_question,
            change: if self.rail_state.expanded.contains(&item) {
                card::ChangeView::Full
            } else if self.session.long_suggestion(item) {
                card::ChangeView::Preview
            } else {
                card::ChangeView::Short
            },
            comparison: self
                .session
                .layout
                .as_ref()
                .and_then(|l| l.comparison(&self.session.parsed, item)),
            parsed: &self.session.parsed,
            quote: self
                .session
                .layout
                .as_ref()
                .and_then(|l| l.quotes.get(&item)),
            item,
            hovered: self.rail_state.hovered == Some(item) && pressed_row.is_none(),
            pressed_row,
            hint,
        };
        let rect = card::card(
            ui,
            &view,
            &mut self.session.draft,
            &mut card::Out {
                actions: &mut sink.actions,
                widgets: &mut sink.widgets,
                composer: &mut sink.composer,
                last: &self.rail_state.widgets,
            },
        );
        if self.reveal_change == Some(item) {
            // For a change taller than the window, start at the first line.
            // Leave room below a preview for the decision row when it opens.
            let reserve = if view.change == card::ChangeView::Preview {
                CONTROL_SM + space::S3
            } else {
                0.0
            };
            let height = (rect.height() + reserve).min(ui.clip_rect().height() - space::S7);
            let start = rect.with_max_y(rect.top() + height);
            ui.scroll_to_rect_animation(start, None, egui::style::ScrollAnimation::none());
        }
        rect
    }

    /// The new thread's card.
    fn draw_composer(&mut self, ui: &mut Ui, label: &str, sink: &mut Sink) -> Rect {
        let Some(draft) = self
            .session
            .draft
            .as_mut()
            .filter(|d| d.target.new_thread())
        else {
            return Rect::NOTHING;
        };
        card::new_comment(
            ui,
            label,
            draft,
            &mut card::Out {
                actions: &mut sink.actions,
                widgets: &mut sink.widgets,
                composer: &mut sink.composer,
                last: &self.rail_state.widgets,
            },
        )
    }

    /// The pointer over a card or an anchor previews its thread; otherwise the card with
    /// keyboard focus does.
    fn preview(&mut self, ui: &Ui, pointer: Option<Pos2>) {
        let over_card = pointer.and_then(|pos| {
            self.rail_state
                .card_rects
                .iter()
                .find(|(_, r)| r.contains(pos))
                .map(|(card, _)| card.item())
        });
        let over_anchor = match (over_card, pointer, self.session.layout()) {
            (None, Some(pos), Some(layout)) if ui.clip_rect().contains(pos) => {
                layout.mark_at(self.origin.document_pos(pos))
            }
            _ => None,
        };
        let hovered = over_card
            .flatten()
            .or(over_anchor)
            .or_else(|| self.focused_thread(ui.ctx()));
        if hovered != self.rail_state.hovered {
            self.rail_state.hovered = hovered;
            ui.ctx().request_repaint();
        }
    }

    /// The thread whose card holds keyboard focus, by the widgets drawn last frame.
    fn focused_thread(&self, ctx: &egui::Context) -> Option<usize> {
        ctx.memory(|m| m.focused())
            .and_then(|id| self.rail_state.widgets.get(&id))
            .map(|a| a.item)
    }

    /// r replies to the thread whose card has focus, or else to the active thread.
    fn rail_keys(&mut self, ui: &Ui, actions: &mut Vec<Action>) {
        if self.rail_state.confirm.is_some() {
            return;
        }
        let item = if ui.ctx().memory(|m| m.focused().is_some()) {
            self.focused_thread(ui.ctx())
        } else {
            self.session.active_item()
        };
        let Some(item) = item else { return };
        if ui.input_mut(|i| i.consume_shortcut(&crate::bindings::REPLY)) {
            actions.push(Action::Reply {
                item: self.session.parsed.items[item].id(),
            });
        }
    }
}

impl Review {
    /// A press in the document's view, outside the rail and any popup, settles the
    /// draft. Controls outside the view, such as the header's, settle it themselves
    /// when what they do needs it.
    pub(super) fn click_away(&self, ui: &Ui) -> Option<Action> {
        if self.rail_state.confirm.is_some() || self.session.draft.is_none() {
            return None;
        }
        let pos = ui
            .input(|i| {
                i.pointer
                    .primary_pressed()
                    .then(|| i.pointer.press_origin())
            })
            .flatten()
            .filter(|pos| self.viewport.contains(*pos))?;
        let in_popup = ui
            .ctx()
            .layer_id_at(pos)
            .is_some_and(|l| l.order != Order::Background);
        let on_task = self
            .session
            .layout()
            .is_some_and(|layout| layout.task_at(self.origin.document_pos(pos)).is_some());
        (!self.over_card(pos) && !in_popup && !on_task).then_some(Action::Settle)
    }

    /// After the source changed: the previews, the confirmation and the cards' widgets
    /// point into the old one; heights stay for the cards still there.
    pub(super) fn rail_source_changed(&mut self) {
        let items = self.session.parsed.items.len();
        let rail = &mut self.rail_state;
        rail.hovered = None;
        rail.confirm = None;
        rail.expanded.clear();
        rail.focus_question = None;
        rail.snap = true;
        rail.widgets.clear();
        rail.composer.clear();
        rail.card_heights
            .retain(|card, _| card.item().is_none_or(|i| i < items));
    }
}

/// A selection can span several paragraphs, including inside quotes and alerts.
fn passage_preview(layout: &Layout, range: SourceRange) -> Option<ComposerAnchor> {
    let mut line = None;
    let mut excerpt = String::new();
    let mut remaining = QUOTE_LIMIT;
    for run in &layout.runs {
        let Some(start) = run
            .spans
            .iter()
            .position(|s| s.range().is_some_and(|r| r.intersects(range)))
        else {
            continue;
        };
        line.get_or_insert_with(|| run.anchor_line(start, layout.size.x));
        let count = run.spans[start..]
            .iter()
            .take(remaining)
            .take_while(|s| s.range().is_none_or(|r| r.from < range.to))
            .count();
        excerpt.push_str(&run.chars(start..start + count));
        remaining -= count;
        if remaining == 0
            || run.spans[start + count - 1]
                .range()
                .is_some_and(|r| r.to >= range.to)
        {
            break;
        }
        excerpt.push(' ');
    }
    Some(ComposerAnchor {
        line: line?,
        label: quote_label(&excerpt),
    })
}

/// The pointer, when it is over this surface rather than a popup or another panel.
fn layout_hover(ui: &Ui) -> Option<Pos2> {
    let pos = ui.input(|i| i.pointer.hover_pos())?;
    (ui.ctx().layer_id_at(pos) == Some(ui.layer_id())).then_some(pos)
}

#[cfg(test)]
mod tests {
    use super::{CARD_GAP, place};

    #[test]
    fn cards_keep_clear_of_each_other_and_the_active_one_stays_at_its_anchor() {
        let clear = |tops: &[f32]| tops.windows(2).all(|w| w[1] - w[0] >= 50.0 + CARD_GAP);
        // The active card is at its anchor; the one above makes way and the one with
        // room stays at its own.
        let tops = place(&[100.0, 110.0, 400.0], &[50.0, 50.0, 50.0], Some(1), 0.0);
        assert!(clear(&tops), "{tops:?}");
        assert_eq!((tops[1], tops[2]), (110.0, 400.0));
        assert!(tops[0] < 100.0);
        // A crowded start must not move a later note away from its row.
        let tops = place(&[10.0, 20.0, 400.0], &[50.0; 3], Some(2), 30.0);
        assert!(clear(&tops), "{tops:?}");
        assert_eq!(tops[0], 30.0);
        assert_eq!(tops[2], 400.0);
    }
}
