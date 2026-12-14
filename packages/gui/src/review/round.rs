//! One open tab's last handoff. No document text is written to app state.
//! Match review markup by content and multiplicity: offsets and review IDs shift
//! when a writer inserts a paragraph, comment or suggestion above another one.
mod direct;

use super::navigation::Command;
use crate::document::Document;
use direct::DirectEdits;
use readback_core::{
    Markup, Projection, ReviewDocument, ReviewItem, SuggestionKind, WaitsOn, is_agent_handle,
    mark_question,
};
use std::collections::HashMap;

pub(crate) struct Round {
    sent: HashMap<String, usize>,
    revision: u64,
    direct: DirectEdits,
    entries: Vec<Entry>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Suggestion,
    Reply,
    Question,
    Direct,
}

impl Kind {
    fn comment(question: bool) -> Self {
        if question {
            Self::Question
        } else {
            Self::Reply
        }
    }
}

pub(crate) struct Entry {
    pub(crate) at: usize,
    pub(crate) kind: Kind,
    pub(crate) detail: String,
    pub(crate) target: Command,
}

impl Entry {
    fn discussion(i: usize, item: &ReviewItem, kind: Kind, text: &str) -> Self {
        let detail = if kind == Kind::Question {
            excerpt(&mark_question(text, false))
        } else {
            excerpt(text)
        };
        Self {
            at: item.offset,
            kind,
            detail,
            target: Command::FocusItem(i),
        }
    }

    /// With no handoff to compare against, show one entry per waiting thread.
    pub(crate) fn waiting(i: usize, item: &ReviewItem) -> Self {
        let (kind, detail) = match &item.markup {
            Markup::Suggestion { change, .. } => (Kind::Suggestion, suggestion_text(change)),
            Markup::Comment { .. } => (
                Kind::comment(item.is_question()),
                item.thread.last().map_or("", |c| c.content.as_str()),
            ),
        };
        Self::discussion(i, item, kind, detail)
    }
}

fn suggestion_text(change: &SuggestionKind) -> &str {
    let proposed = change.text_for(Projection::Proposed);
    if proposed.is_empty() {
        change.text_for(Projection::Original)
    } else {
        proposed
    }
}

struct Marker<'a> {
    item: usize,
    key: &'a str,
    kind: Kind,
    detail: &'a str,
}

/// One card may contain both a suggestion and replies. Compare each separately.
fn markers<'a>(doc: &'a ReviewDocument, text: &'a str) -> impl Iterator<Item = Marker<'a>> {
    doc.items.iter().enumerate().flat_map(move |(i, item)| {
        let suggestion = match &item.markup {
            Markup::Suggestion {
                change,
                suggestion_author: Some(author),
            } if is_agent_handle(author) => Some(Marker {
                item: i,
                key: &text[item.offset..item.marker_end_offset],
                kind: Kind::Suggestion,
                detail: suggestion_text(change),
            }),
            _ => None,
        };
        let comments = item
            .thread
            .iter()
            .filter(|c| c.handle.as_deref().is_some_and(is_agent_handle))
            .map(move |c| Marker {
                item: i,
                key: &text[c.offset..c.end_offset],
                kind: Kind::comment(c.question),
                detail: &c.content,
            });
        suggestion.into_iter().chain(comments)
    })
}

fn excerpt(text: &str) -> String {
    let mut chars = text.trim().chars();
    let mut short = chars
        .by_ref()
        .take(96)
        .collect::<String>()
        .replace(['\r', '\n'], " ");
    if chars.next().is_some() {
        short.push('…');
    }
    short
}

impl Round {
    pub(crate) fn new(doc: &Document, parsed: &ReviewDocument) -> Self {
        let mut sent = HashMap::new();
        for marker in markers(parsed, doc.text()) {
            *sent.entry(marker.key.to_owned()).or_default() += 1;
        }
        Self {
            sent,
            revision: doc.revision(),
            direct: DirectEdits::new(parsed.clean.project(Projection::Original).text),
            entries: Vec::new(),
        }
    }

    pub(crate) fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Update only on a new parse, even when the header is hidden.
    pub(crate) fn refresh(&mut self, doc: &Document, parsed: &ReviewDocument) {
        if self.revision == doc.revision() {
            return;
        }
        self.entries.clear();
        let external = doc.disk_revision > self.revision;
        self.revision = doc.revision();
        self.direct.update(
            parsed.clean.project(Projection::Original),
            external,
            &mut self.entries,
        );
        let mut counts = HashMap::new();
        for marker in markers(parsed, doc.text()) {
            let n = counts.entry(marker.key).or_insert(0);
            *n += 1;
            let item = &parsed.items[marker.item];
            if *n > self.sent.get(marker.key).copied().unwrap_or_default()
                && item.waits_on == WaitsOn::Reviewer
            {
                self.entries.push(Entry::discussion(
                    marker.item,
                    item,
                    marker.kind,
                    marker.detail,
                ));
            }
        }
        self.entries.sort_by_key(|e| e.at);
    }
}
