//! Lossless review operations on the source.
use crate::anchors::{self, AnchorPlan};
use crate::grammar::*;
use crate::marker::Marker;
use crate::{
    EditError, Lines, Projection, Severity, SourceRange,
    review::{ReviewDocument, ReviewId, review_ids},
};
use std::collections::{BTreeMap, HashMap};

/// Replace the source bytes `from..to` with `text`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SourceSplice {
    from: usize,
    to: usize,
    text: String,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestionDecision {
    Accept,
    Reject,
}
/// A review operation's result: the new Markdown, and how offsets and review ids in the
/// source it was made from carry into it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewSourceEdit {
    markdown: String,
    /// The sorted splices that made `markdown` from the source.
    splices: Vec<SourceSplice>,
    /// Each surviving review id (`c<n>`/`s<n>`) before the edit, mapped to its id after it.
    ids: BTreeMap<ReviewId, ReviewId>,
}
impl ReviewSourceEdit {
    pub fn markdown(&self) -> &str {
        &self.markdown
    }
    pub fn into_markdown(self) -> String {
        self.markdown
    }
    /// Each surviving review id before the edit, mapped to its id after it.
    pub fn ids(&self) -> &BTreeMap<ReviewId, ReviewId> {
        &self.ids
    }
    /// Where an offset in the source before the edit lands in its Markdown. An offset
    /// any step replaced maps to where that replacement starts.
    pub fn map_offset(&self, offset: usize) -> usize {
        match map_source_offset(&self.splices, offset) {
            MappedOffset::Kept(offset) | MappedOffset::Replaced(offset) => offset,
        }
    }
}
fn nl(s: &str) -> &'static str {
    if s.contains("\r\n") { "\r\n" } else { "\n" }
}
/// A comment's text between its delimiters. Only an edited comment keeps a handle: new
/// comments have none.
fn comment_text(s: &str, content: &str, handle: Option<&str>) -> Result<String, EditError> {
    let content = content.trim();
    if content.is_empty() {
        return Err(EditError::EmptyComment);
    }
    check_comment_body_text(content)?;
    if handle.is_none() && split_authored_comment(content).1.is_some() {
        return Err(EditError::AuthorSyntax);
    }
    Ok(format!(
        "{}{}",
        handle.map_or(String::new(), |h| format!("{h}: ")),
        content.replace("\r\n", "\n").replace('\n', nl(s))
    ))
}
/// A new comment's markup.
fn markup(s: &str, content: &str) -> Result<String, EditError> {
    Ok(format!("{{>>{}<<}}", comment_text(s, content, None)?))
}
fn splice(from: usize, to: usize, text: impl Into<String>) -> SourceSplice {
    SourceSplice {
        from,
        to,
        text: text.into(),
    }
}
fn scanned(s: &str) -> Scanned {
    scan(&Lines::new(s))
}
/// Apply splices to `s`, refusing a result that adds a markup error or fails `check`.
fn edit_from(
    s: &str,
    before: &Scanned,
    mut splices: Vec<SourceSplice>,
    check: impl FnOnce(&Scanned) -> Result<(), EditError>,
) -> Result<ReviewSourceEdit, EditError> {
    splices.sort_by_key(|e| e.from);
    let mut end = 0;
    for e in &splices {
        if e.from < end || e.to < e.from || !s.is_char_boundary(e.from) || !s.is_char_boundary(e.to)
        {
            return Err(EditError::InvalidSplices);
        }
        end = e.to;
    }
    let mut markdown = s.to_owned();
    for e in splices.iter().rev() {
        markdown.replace_range(e.from..e.to, &e.text);
    }
    let after = scanned(&markdown);
    for d in after
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
    {
        if !before.diagnostics.iter().any(|old| {
            old.severity == Severity::Error
                && old.code == d.code
                && map_source_offset(&splices, old.offset) == MappedOffset::Kept(d.offset)
        }) {
            return Err(EditError::Diagnostic(d.clone()));
        }
    }
    check(&after)?;
    let ids = review_id_map(&before.markup, &after.markup, &splices);
    Ok(ReviewSourceEdit {
        markdown,
        splices,
        ids,
    })
}
/// A check that an edit left a thread comment at `p`.
fn comment_at(p: usize) -> impl Fn(&Scanned) -> Result<(), EditError> {
    move |after| {
        if after
            .markup
            .iter()
            .any(|i| i.thread().iter().any(|c| c.offset == p))
        {
            Ok(())
        } else {
            Err(EditError::Unplaceable)
        }
    }
}
/// Where a source offset lands after an edit's splices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MappedOffset {
    /// The offset survived and moved here.
    Kept(usize),
    /// A splice replaced the offset; its replacement starts here.
    Replaced(usize),
}
/// Map an offset through sorted, non-overlapping splices.
fn map_source_offset(splices: &[SourceSplice], offset: usize) -> MappedOffset {
    let mut mapped = offset;
    for e in splices {
        if e.from > offset {
            break;
        }
        if offset < e.to {
            return MappedOffset::Replaced(mapped - (offset - e.from));
        }
        mapped = mapped - (e.to - e.from) + e.text.len();
    }
    MappedOffset::Kept(mapped)
}
/// Review ids name positions, so follow each surviving target to its new id.
fn review_id_map(
    before: &[ReviewMarkupItem],
    after: &[ReviewMarkupItem],
    splices: &[SourceSplice],
) -> BTreeMap<ReviewId, ReviewId> {
    let next: HashMap<(usize, bool), ReviewId> = review_targets(after)
        .map(|(offset, is_comment, id)| ((offset, is_comment), id))
        .collect();
    review_targets(before)
        .filter_map(|(offset, is_comment, id)| {
            let MappedOffset::Kept(p) = map_source_offset(splices, offset) else {
                return None;
            };
            Some((id, *next.get(&(p, is_comment))?))
        })
        .collect()
}
/// What each review id targets: `(offset, is_comment, id)`.
fn review_targets(markup: &[ReviewMarkupItem]) -> impl Iterator<Item = (usize, bool, ReviewId)> {
    review_ids(markup).flat_map(|(i, ids)| {
        let suggestion = matches!(i.markup(), Some(Markup::Suggestion { .. })).then_some((
            i.offset,
            false,
            ids.id(),
        ));
        let comments = i
            .thread()
            .iter()
            .zip(ids.comments(i.thread().len()))
            .map(|(c, id)| (c.offset, true, id));
        suggestion.into_iter().chain(comments)
    })
}
fn find_item(scanned: &Scanned, item_offset: usize) -> Result<&ReviewMarkupItem, EditError> {
    scanned
        .markup
        .iter()
        .find(|i| i.offset == item_offset)
        .ok_or(EditError::TargetGone)
}
/// The review item with this id.
fn item_by_id(scanned: &Scanned, id: ReviewId) -> Result<&ReviewMarkupItem, EditError> {
    review_ids(&scanned.markup)
        .find(|(_, ids)| ids.id() == id)
        .map(|(item, _)| item)
        .ok_or(EditError::TargetGone)
}
/// The review item holding the comment with this id, and the comment's place in its thread.
fn comment_by_id(scanned: &Scanned, id: ReviewId) -> Result<(&ReviewMarkupItem, usize), EditError> {
    review_ids(&scanned.markup)
        .find_map(|(item, ids)| {
            let k = ids.comments(item.thread().len()).position(|c| c == id)?;
            Some((item, k))
        })
        .ok_or(EditError::CommentGone)
}
/// Append a reply to the thread of the review item with this id.
pub fn reply_to_thread(
    s: &str,
    item: ReviewId,
    content: &str,
) -> Result<ReviewSourceEdit, EditError> {
    let before = scanned(s);
    let end = item_by_id(&before, item)?.end_offset;
    reply_from(s, &before, end, content)
}
/// Append a reply to the thread that ends at `end`.
fn reply_from(
    s: &str,
    before: &Scanned,
    end: usize,
    content: &str,
) -> Result<ReviewSourceEdit, EditError> {
    let reply = splice(end, end, markup(s, content)?);
    edit_from(s, before, vec![reply], comment_at(end))
}
/// Replace the text of the thread comment with this id, keeping its author. Only the text
/// between the comment's delimiters changes, so the comment keeps its review id.
pub fn edit_comment(
    s: &str,
    comment: ReviewId,
    content: &str,
) -> Result<ReviewSourceEdit, EditError> {
    let before = scanned(s);
    let (item, k) = comment_by_id(&before, comment)?;
    let c = &item.thread()[k];
    let rewrite = splice(
        c.offset + "{>>".len(),
        c.end_offset - "<<}".len(),
        comment_text(s, content, c.handle.as_deref())?,
    );
    edit_from(s, &before, vec![rewrite], comment_at(c.offset))
}
fn removal(s: &str, body: usize, i: &ReviewMarkupItem) -> Vec<SourceSplice> {
    if i.anchor_text().is_some() {
        return vec![
            splice(i.offset, i.offset + Marker::OPEN_WIDTH, ""),
            splice(i.marker_end_offset - Marker::CLOSE_WIDTH, i.end_offset, ""),
        ];
    }
    if matches!(i.markup(), Some(Markup::Suggestion { .. })) {
        return i
            .thread()
            .first()
            .map_or(vec![], |c| vec![splice(c.offset, i.end_offset, "")]);
    }
    let (mut from, mut to) = (i.offset, i.end_offset);
    let start = s[..from].rfind('\n').map_or(0, |p| p + 1);
    let end = s[to..].find('\n').map_or(s.len(), |p| to + p);
    if s[start..from].trim().is_empty() && s[to..end].trim().is_empty() {
        // A thread spanning the entire body owns the blank line before it.
        let whole_body = from == body && to == s.len();
        if !whole_body && s[body..from].trim().is_empty() {
            if s[to..].starts_with("\r\n\r\n") {
                to += 4;
            } else if s[to..].starts_with("\n\n") {
                to += 2;
            }
        } else if s[..from].ends_with("\r\n\r\n") {
            from -= 4;
        } else if s[..from].ends_with("\n\n") {
            from -= 2;
        }
    }
    vec![splice(from, to, "")]
}
/// Delete the comment with this id. A thread's first comment is what the thread is
/// about, so deleting it resolves the thread: every comment goes, and the highlight
/// around its anchor; a suggestion stays, undecided. A reply goes alone.
pub fn delete_comment(s: &str, comment: ReviewId) -> Result<ReviewSourceEdit, EditError> {
    let before = scanned(s);
    let (item, k) = comment_by_id(&before, comment)?;
    let splices = if k == 0 {
        removal(s, crate::mdast::body_start(&before.mdast), item)
    } else {
        let c = &item.thread()[k];
        vec![splice(c.offset, c.end_offset, "")]
    };
    edit_from(s, &before, splices, |_| Ok(()))
}
fn suggestion_by_id(
    before: &Scanned,
    item: ReviewId,
) -> Result<(&ReviewMarkupItem, &SuggestionKind), EditError> {
    let i = item_by_id(before, item)?;
    match i.markup() {
        Some(Markup::Suggestion { change, .. }) => Ok((i, change)),
        _ => Err(EditError::NotASuggestion),
    }
}
/// Accept or reject the suggestion with this id.
pub fn decide_suggestion(
    s: &str,
    item: ReviewId,
    decision: SuggestionDecision,
) -> Result<ReviewSourceEdit, EditError> {
    let before = scanned(s);
    let (i, change) = suggestion_by_id(&before, item)?;
    let replacement = change.text_for(match decision {
        SuggestionDecision::Accept => Projection::Proposed,
        SuggestionDecision::Reject => Projection::Original,
    });
    edit_from(
        s,
        &before,
        vec![splice(i.offset, i.end_offset, replacement)],
        |_| Ok(()),
    )
}

/// Accept a suggestion using the reviewer's Markdown, in one undoable edit. A
/// replacement may contain literal markers in code, but it must not introduce live
/// markup, attach a comment to another thread or hide markup elsewhere in the file.
pub fn accept_with_edits(
    s: &str,
    item: ReviewId,
    text: &str,
) -> Result<ReviewSourceEdit, EditError> {
    let before = scanned(s);
    let (target, _) = suggestion_by_id(&before, item)?;
    let text = text.replace("\r\n", "\n").replace('\n', nl(s));
    let new_end = target.offset + text.len();
    let replacement = splice(target.offset, target.end_offset, text);
    edit_from(s, &before, vec![replacement], |after| {
        let remaining = before.markup.iter().filter_map(|i| {
            if i.offset == target.offset {
                return None;
            }
            let start = if i.offset < target.offset {
                i.offset
            } else {
                new_end + (i.offset - target.end_offset)
            };
            Some((start, i.end_offset - i.offset))
        });
        let actual = after
            .markup
            .iter()
            .map(|i| (i.offset, i.end_offset - i.offset));
        if !remaining.eq(actual) {
            return Err(EditError::ChangedReviewMarkup);
        }
        Ok(())
    })
}

pub fn add_document_comment(s: &str, content: &str) -> Result<ReviewSourceEdit, EditError> {
    let before = scanned(s);
    let p = crate::mdast::body_start(&before.mdast);
    // If the closing fence ends the file, keep it without a final newline.
    // Put the separator before the thread so removal can restore the original.
    if p == s.len() && s.ends_with("---") {
        return add_block_comment(s, &before, None, p, content);
    }
    let newline = nl(s);
    let text = format!("{}{newline}{newline}", markup(s, content)?);
    edit_from(s, &before, vec![splice(p, p, text)], comment_at(p))
}

/// What a reviewer comments on: a selected source range, or a whole block of
/// `ReviewDocument::blocks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentOn {
    Selection(SourceRange),
    Block(usize),
}

/// Where a new comment goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommentTarget {
    /// A new thread on this source range, for `add_comment`.
    Passage(SourceRange),
    /// A reply to the thread of the item with this id, for `reply_to_thread`.
    Reply(ReviewId),
}

impl ReviewDocument {
    /// The review item whose markup and thread hold a source range.
    pub fn item_holding(&self, r: SourceRange) -> Option<usize> {
        self.items.iter().position(|i| {
            SourceRange {
                from: i.offset,
                to: i.end_offset,
            }
            .contains(r)
        })
    }

    /// Where a comment on a selection or a block of this document's `source` goes. A block
    /// that holds markers is commented on by its prose. A comment on a review item, or on
    /// the item and whitespace around it, replies to the item's thread. Errs when no
    /// comment fits there; the comment's text is checked when it is written.
    pub fn comment_target(&self, s: &str, on: CommentOn) -> Result<CommentTarget, EditError> {
        let range = match on {
            CommentOn::Selection(r) => r,
            CommentOn::Block(b) => {
                let block = self.blocks.get(b).ok_or(EditError::InvalidRange)?;
                if block.holds_markers {
                    block.prose
                } else {
                    SourceRange {
                        from: block.from,
                        to: block.to,
                    }
                }
            }
        };
        if range.from >= range.to || range.to > s.len() {
            return Err(EditError::InvalidRange);
        }
        // Blanks at either end do not take a comment off the item they surround.
        let Some(text) = s.get(range.from..range.to) else {
            return Err(EditError::SplitBoundary);
        };
        let held = if text.trim().is_empty() {
            range
        } else {
            SourceRange {
                from: range.from + text.len() - text.trim_start().len(),
                to: range.from + text.trim_end().len(),
            }
        };
        let target = self
            .item_holding(held)
            .map_or(CommentTarget::Passage(range), |i| {
                CommentTarget::Reply(self.items[i].id())
            });
        if let CommentTarget::Passage(r) = target {
            plan_comment(s, self.source_tree(), &self.source_markup, r)?;
        }
        Ok(target)
    }

    /// The block to preview for a new comment that will have neither an
    /// inline highlight nor a quoted passage, e.g. a selection across cells.
    pub fn comment_block(&self, s: &str, range: SourceRange) -> Option<usize> {
        let tree = self.source_tree();
        let CommentPlan::Anchor(AnchorPlan::Block { after }) =
            plan_comment(s, tree, &self.source_markup, range).ok()?
        else {
            return None;
        };
        if anchors::block_quote(s, tree, range).is_some() {
            return None;
        }
        self.block_at(after)
    }
}

/// Start a thread on a source range: highlight it, or, in a block that takes no markers,
/// add a thread after the block. A range that is a highlight's text or whole marker joins
/// that highlight's thread instead. `ReviewDocument::comment_target` says where a comment
/// on a selection or block goes.
pub fn add_comment(s: &str, r: SourceRange, content: &str) -> Result<ReviewSourceEdit, EditError> {
    comment_from(s, &scanned(s), r, content)
}

fn comment_from(
    s: &str,
    before: &Scanned,
    r: SourceRange,
    content: &str,
) -> Result<ReviewSourceEdit, EditError> {
    let spans: Vec<MarkupSpan> = before.markup.iter().map(ReviewMarkupItem::span).collect();
    match plan_comment(s, &before.mdast, &spans, r)? {
        CommentPlan::Join { end } => reply_from(s, before, end, content),
        CommentPlan::Anchor(AnchorPlan::Passage(passage)) => {
            add_passage_comment(s, before, passage, content)
        }
        CommentPlan::Anchor(AnchorPlan::Block { after }) => {
            let quote = anchors::block_quote(s, &before.mdast, r);
            add_block_comment(s, before, quote, after, content)
        }
    }
}

/// Where a new comment on a source range goes.
enum CommentPlan {
    /// The thread of the highlight ending at `end`.
    Join { end: usize },
    /// A new thread.
    Anchor(AnchorPlan),
}

/// Where a comment on the source range goes, given where the source's review markup
/// lies. A range that is a highlight's text or whole marker joins that highlight's
/// thread (a bare highlight's starts there); one that meets other markup has no place.
fn plan_comment(
    s: &str,
    tree: &crate::mdast::Node,
    spans: &[MarkupSpan],
    r: SourceRange,
) -> Result<CommentPlan, EditError> {
    if let Some(i) = spans.iter().find(|i| i.is_exact_anchor(r)) {
        return Ok(CommentPlan::Join { end: i.end_offset });
    }
    let overlaps = |r: SourceRange| {
        spans.iter().any(|i| {
            r.intersects(SourceRange {
                from: i.offset,
                to: i.end_offset,
            })
        })
    };
    let plan = anchors::plan_review_anchor(s, tree, r)?;
    if overlaps(r) {
        return Err(EditError::PartialOverlap);
    }
    if let AnchorPlan::Passage(p) = plan
        && overlaps(p)
    {
        return Err(EditError::ExpandedOverlap);
    }
    Ok(CommentPlan::Anchor(plan))
}

/// Highlight the range and start its thread with the comment.
fn add_passage_comment(
    s: &str,
    before: &Scanned,
    SourceRange { from, to }: SourceRange,
    content: &str,
) -> Result<ReviewSourceEdit, EditError> {
    let splices = vec![
        splice(from, from, "{=="),
        splice(to, to, format!("==}}{}", markup(s, content)?)),
    ];
    edit_from(s, before, splices, |after| {
        let added = find_item(after, from)?;
        if added.anchor_text() != Some(&s[from..to]) || added.thread().len() != 1 {
            return Err(EditError::DelimiterBoundaries);
        }
        Ok(())
    })
}

/// Start a standalone thread after the block ending at `after`, opening with `quote`
/// when it reads back as written.
fn add_block_comment(
    s: &str,
    before: &Scanned,
    quote: Option<String>,
    after: usize,
    content: &str,
) -> Result<ReviewSourceEdit, EditError> {
    let plain = markup(s, content)?;
    let at = after + 2 * nl(s).len();
    let thread = |markup: String, check: &dyn Fn(&Scanned) -> Result<(), EditError>| {
        let text = format!("{}{}{markup}", nl(s), nl(s));
        edit_from(s, before, vec![splice(after, after, text)], |post| {
            comment_at(at)(post)?;
            check(post)
        })
    };
    if let Some(quote) = quote {
        let quoted = format!("{quote}: {}", content.trim());
        let reads_back = |post: &Scanned| {
            let first = post
                .markup
                .iter()
                .find_map(|i| i.thread().first().filter(|first| first.offset == at));
            if first
                .is_some_and(|f| crate::quote::quoted(&f.content) == crate::quote::quoted(&quoted))
            {
                Ok(())
            } else {
                Err(EditError::Unplaceable)
            }
        };
        match thread(markup(s, &quoted)?, &reads_back) {
            Ok(edit) => return Ok(edit),
            Err(EditError::Unplaceable | EditError::Diagnostic(_)) => {}
            Err(error) => return Err(error),
        }
    }
    thread(plain, &|_| Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan_review_anchor(s: &str, r: SourceRange) -> Result<AnchorPlan, EditError> {
        anchors::plan_review_anchor(s, &scanned(s).mdast, r)
    }

    fn c(n: u32) -> ReviewId {
        ReviewId::Comment(n)
    }
    /// Where a block thread on the range goes.
    fn block_after(s: &str, r: SourceRange) -> usize {
        match plan_review_anchor(s, r).unwrap() {
            AnchorPlan::Block { after, .. } => after,
            plan => panic!("{plan:?}"),
        }
    }
    fn range(s: &str, a: &str, b: &str) -> SourceRange {
        SourceRange {
            from: s.find(a).unwrap(),
            to: s.find(b).unwrap() + b.len(),
        }
    }
    #[test]
    fn document_comments_preserve_existing_separators() {
        for nl in ["\n", "\r\n"] {
            let frontmatter = format!("---{nl}title: T{nl}---");
            for source in [
                String::new(),
                format!("Title{nl}body"),
                format!("Body{nl}{nl}---"),
                frontmatter.clone(),
                format!("{frontmatter}{nl}"),
                format!("{frontmatter}{nl}{nl}"),
                format!("{frontmatter}{nl}{nl}Body{nl}"),
                format!("{nl}leading blank{nl}{nl}"),
            ] {
                let added = add_document_comment(&source, "note").unwrap();
                if source == frontmatter {
                    assert_eq!(
                        added.markdown(),
                        format!("{frontmatter}{nl}{nl}{{>>note<<}}")
                    );
                }
                let removed = delete_comment(added.markdown(), c(1)).unwrap();
                assert_eq!(removed.markdown(), source);
            }
            // A hand-written thread after leading blank lines leaves them intact.
            let s = format!("{nl}{nl}{{>>note<<}}");
            assert_eq!(delete_comment(&s, c(1)).unwrap().markdown(), nl.repeat(2));
        }
    }
    #[test]
    fn mapping_offsets_across_a_replaced_comment() {
        let s = "é {>>old<<} tail";
        let edit = edit_comment(s, c(1), "longer 😀").unwrap();
        let start = s.find("old").unwrap();
        assert_eq!(edit.map_offset(start - 1), start - 1);
        assert_eq!(edit.map_offset(start + 1), start);
        assert_eq!(edit.map_offset(start + 3), start + "longer 😀".len());
        assert_eq!(edit.map_offset(s.len()), edit.markdown().len());
    }
    #[test]
    fn preview_only_unquoted_block_selections() {
        let s = "Intro\n\n| A | B |\n| - | - |\n| cost | tax |";
        let d = crate::review_document(s);
        assert_eq!(d.comment_block(s, range(s, "cost", "tax")), Some(1));
        assert_eq!(d.comment_block(s, range(s, "cost", "cost")), None);
        assert_eq!(d.comment_block(s, range(s, "Intro", "Intro")), None);
        let empty = SourceRange { from: 1, to: 1 };
        assert_eq!(d.comment_block(s, empty), None);
        assert_eq!(
            d.comment_target(s, CommentOn::Selection(empty)),
            Err(EditError::InvalidRange)
        );
        assert_eq!(
            d.comment_target(s, CommentOn::Block(d.blocks.len())),
            Err(EditError::InvalidRange)
        );
    }

    #[test]
    fn unicode_crlf_roundtrip_and_thread_operations() {
        let s = "---\r\ntitle: 😀\r\n---\r\n\r\n😀 first **bold** last\r\n";
        let r = range(s, "first", "last");
        let next = add_comment(s, r, "root").unwrap();
        assert_eq!(next.splices[0].from, r.from);
        let replied = reply_to_thread(&next.markdown, c(1), "reply").unwrap();
        // Editing a comment keeps its author and its id.
        let agent = replied.markdown.replace("{>>reply<<}", "{>>@ai: reply<<}");
        let edited = edit_comment(&agent, c(2), "edited\nreply").unwrap();
        assert!(edited.markdown.contains("{>>@ai: edited\r\nreply<<}"));
        assert_eq!(edited.ids().get(&c(2)), Some(&c(2)));
        assert_eq!(
            delete_comment(&edited.markdown, c(2)).unwrap().markdown,
            next.markdown
        );
        // Deleting a thread's first comment resolves the thread.
        assert_eq!(delete_comment(&edited.markdown, c(1)).unwrap().markdown, s);
        let doc = add_document_comment(s, "doc").unwrap();
        assert_eq!(delete_comment(&doc.markdown, c(1)).unwrap().markdown, s);
    }
    #[test]
    fn anchor_shapes_and_atomic_boundaries() {
        for s in [
            "first\n\nlast",
            "- first\r\n  continued\r\n- last",
            "> first\r\n> last",
            "# first\n\nlast",
        ] {
            let r = range(s, "first", "last");
            assert_eq!(plan_review_anchor(s, r).unwrap(), AnchorPlan::Passage(r));
        }
        for (s, a, b) in [
            ("before `code` after", "od", "`code`"),
            ("before \\* after", "*", "\\*"),
            ("<em>word</em>", "em", "<em>"),
        ] {
            let r = range(s, b, b);
            assert_eq!(
                plan_review_anchor(s, range(s, a, a)).unwrap(),
                AnchorPlan::Passage(r)
            );
        }
        for (s, r) in [
            ("😀", SourceRange { from: 1, to: 2 }),
            ("a\r\nb", SourceRange { from: 0, to: 2 }),
        ] {
            assert_eq!(plan_review_anchor(s, r), Err(EditError::SplitBoundary));
        }
        assert_eq!(
            plan_review_anchor("\n\n", SourceRange { from: 0, to: 1 }),
            Err(EditError::NoContent)
        );
    }
    #[test]
    fn highlights_keep_emphasis_shells_whole() {
        for (s, a, b, expected) in [
            ("***both***", "both", "both", "{==***both***==}{>>note<<}"),
            // Inside the content stays inside. Crossing a delimiter keeps the
            // selected text and moves boundaries only over delimiters.
            (
                "A **bold text** z",
                "bold",
                "bold",
                "A **{==bold==}{>>note<<} text** z",
            ),
            (
                "A **bold** text",
                "bold",
                "text",
                "A {==**bold** text==}{>>note<<}",
            ),
            (
                "**Lead label:** body",
                "label",
                "body",
                "**Lead {==label:** body==}{>>note<<}",
            ),
            (
                "Start *slanted words*",
                "Start",
                "slanted",
                "{==Start *slanted==}{>>note<<} words*",
            ),
            (
                "A ~~gone text~~ z",
                "A",
                "text",
                "{==A ~~gone text~~==}{>>note<<} z",
            ),
            // Delimiter characters that are not emphasis stay put.
            (
                "snake_case_name",
                "case",
                "case",
                "snake_{==case==}{>>note<<}_name",
            ),
        ] {
            assert_eq!(
                add_comment(s, range(s, a, b), "note").unwrap().markdown,
                expected,
                "{s}"
            );
        }
    }
    #[test]
    fn block_quote_bytes_and_separator_ownership() {
        for eol in ["\n", "\r\n"] {
            for block in [
                "| a |\n| - |\n| b |",
                "```\n{++code++} <<}\n```",
                "<div>raw</div>",
                "![alt](x)",
                "---",
            ] {
                let block = block.replace('\n', eol);
                let s = format!("Before{eol}{eol}{block}{eol}{eol}After");
                let from = s.find(&block).unwrap();
                let next = add_comment(&s, SourceRange { from, to: from + 1 }, "note").unwrap();
                let i = scan_review_items(&next.markdown).0.pop().unwrap();
                assert!(i.anchor_text().is_none());
                assert_eq!(delete_comment(&next.markdown, c(1)).unwrap().markdown, s);
            }
        }
    }
    #[test]
    fn nested_code_and_table_plans_preserve_original_offsets() {
        let s = "- first\r\n  - nested\r\n\r\n    ```\r\n    code\r\n    ```\r\n\r\nnext";
        assert_eq!(
            block_after(s, range(s, "code", "code")),
            s.find("\r\n\r\nnext").unwrap()
        );
        let s = "| a |\r\n| - |\r\n| b |\r\n\r\nnext";
        let r = range(s, "a", "b");
        assert_eq!(block_after(s, r), s.find("\r\n\r\n").unwrap());
    }
    #[test]
    fn frontmatter_is_skipped_and_unrelated_tab_containers_stay_inline() {
        let s = "---\r\ntitle: sample\r\n---\r\n\r\nfirst paragraph";
        let r = range(s, "first", "paragraph");
        assert_eq!(plan_review_anchor(s, r).unwrap(), AnchorPlan::Passage(r));
        for r in [range(s, "title", "title"), range(s, "sample", "first")] {
            assert_eq!(plan_review_anchor(s, r), Err(EditError::InFrontmatter));
        }
        let s = "- item\n\tcontinued\n\nselected prose\n\n- another\n\tcontinued";
        let r = range(s, "selected", "selected");
        assert_eq!(plan_review_anchor(s, r).unwrap(), AnchorPlan::Passage(r));
    }
    #[test]
    fn quoted_fences_close_inside_containers() {
        for prefix in ["> ", "> > ", "> - ", "- > "] {
            let continuation = prefix.replace("- ", "  ");
            let s = format!("{prefix}```\r\n{continuation}code\r\n{continuation}```\r\n\r\nnext");
            assert_eq!(
                block_after(&s, range(&s, "code", "code")),
                s.find("\r\n\r\nnext").unwrap()
            );
        }
        // Indented code is never a fence, even when its text starts with one.
        let s = "    ```\n    code\n\nnext";
        assert_eq!(
            block_after(s, range(s, "code", "code")),
            s.find("\n\nnext").unwrap()
        );
        for s in [
            "> ```\n> code",
            "> ```\n> code\n> ``",
            "> ```\n> code\n> ~~~",
        ] {
            assert_eq!(
                plan_review_anchor(s, range(s, "code", "code")),
                Err(EditError::UnclosedFence)
            );
        }
    }
    #[test]
    fn comments_on_items_reply_and_blocks_take_their_prose() {
        use crate::review_document;
        let s = "---\ntitle: t\n---\n\n# Title\n\nSome {==claim==}{>>Why?<<} here.\n\n- {++added++}{>>Ok?<<}\n\n{==whole==}{>>Hm.<<}  \n\n```\ncode\n```\n\nA {==bare==} mark.\n";
        let d = review_document(s);
        let on = |a, b| d.comment_target(s, CommentOn::Selection(range(s, a, b)));
        let block = |kind: crate::BlockKind, n| {
            let b = d.blocks.iter().filter(|b| b.kind == kind).nth(n).unwrap();
            d.comment_target(
                s,
                CommentOn::Block(d.blocks.iter().position(|x| x == b).unwrap()),
            )
        };
        use crate::BlockKind::*;
        use CommentTarget::*;
        assert_eq!(on("Some", "Some"), Ok(Passage(range(s, "Some", "Some"))));
        // Inside an item, or on it and the blanks around it: a reply.
        assert_eq!(on("lai", "lai"), Ok(Reply(c(1))));
        assert_eq!(on(" {==claim", "claim"), Ok(Reply(c(1))));
        assert_eq!(on("Some", "claim"), Err(EditError::PartialOverlap));
        assert_eq!(on("title", "title"), Err(EditError::InFrontmatter));
        // A block that holds markers is commented on by its prose.
        assert_eq!(block(Heading, 0), Ok(Passage(range(s, "Title", "Title"))));
        assert_eq!(block(ListItem, 0), Ok(Reply(ReviewId::Suggestion(1))));
        assert_eq!(block(Paragraph, 1), Ok(Reply(c(3))));
        assert_eq!(block(Code, 0), Ok(Passage(range(s, "```\nc", "e\n```"))));
        // A bare highlight's text or whole marker starts its thread.
        for (a, b) in [("bare", "bare"), ("{==bare", "bare==}")] {
            let Ok(Passage(r)) = on(a, b) else {
                panic!("no passage on {a}")
            };
            assert_eq!(
                add_comment(s, r, "Note.").unwrap().markdown(),
                s.replace("{==bare==}", "{==bare==}{>>Note.<<}")
            );
        }
        assert_eq!(
            d.comment_target(
                s,
                CommentOn::Selection(SourceRange {
                    from: 3,
                    to: s.len() + 1
                })
            ),
            Err(EditError::InvalidRange)
        );
    }
    #[test]
    fn rejection_and_existing_errors() {
        for content in [" ", "bad <<}", "nested {++text++}", "@reviewer: hello"] {
            assert!(add_document_comment("text", content).is_err());
        }
        assert_eq!(
            reply_to_thread("{++new++}", ReviewId::Suggestion(1), "@ai"),
            Err(EditError::Unplaceable)
        );
        for s in [
            "```js\nunfinished",
            "```\nunfinished",
            "<script>\nunfinished",
            "<!-- unfinished",
        ] {
            assert!(add_comment(s, range(s, "unfinished", "unfinished"), "note").is_err());
        }
        let s = "Before {==middle==}{>>note<<} after";
        assert_eq!(
            add_comment(
                s,
                SourceRange {
                    from: 0,
                    to: s.len()
                },
                "note"
            ),
            Err(EditError::PartialOverlap)
        );
        assert!(add_comment("before ==} after", SourceRange { from: 0, to: 16 }, "note").is_err());
        assert!(edit_comment("{>>valid<<}\n\nUnclosed {++oops", c(1), "Updated").is_ok());
    }
    #[test]
    fn edits_preserve_bare_highlights_alongside_suggestions() {
        let s = "{==bare==} {++new++}{>>note<<}";
        let id = ReviewId::Suggestion(1);
        assert_eq!(
            decide_suggestion(s, id, SuggestionDecision::Accept)
                .unwrap()
                .markdown,
            "{==bare==} new"
        );
        assert_eq!(
            decide_suggestion(s, id, SuggestionDecision::Reject)
                .unwrap()
                .markdown,
            "{==bare==} "
        );
        assert_eq!(
            delete_comment(s, c(1)).unwrap().markdown,
            "{==bare==} {++new++}"
        );
        assert_eq!(
            reply_to_thread(s, id, "reply").unwrap().markdown,
            "{==bare==} {++new++}{>>note<<}{>>reply<<}"
        );
        let edited = add_comment(s, SourceRange { from: 3, to: 7 }, "anchor").unwrap();
        assert_eq!(
            edited.markdown,
            "{==bare==}{>>anchor<<} {++new++}{>>note<<}"
        );
    }
    #[test]
    fn suggestion_decisions_and_thread_removal() {
        for marker in [
            "{~~~>new~~}",
            "{~~old~>~~}",
            "{~~~>~~}",
            "{++`++}`++}",
            "{~~old~>`~~}`~~}",
        ] {
            let s = format!("😀 {marker}{{>>@ai<<}}{{>>Existing<<}}\r\n");
            let i = scan_review_items(&s).0.remove(0);
            let Some(Markup::Suggestion { change, .. }) = i.markup() else {
                panic!("a suggestion");
            };
            let (accepted, rejected) = match change {
                SuggestionKind::Addition { text } => (text.as_str(), ""),
                SuggestionKind::Deletion { text } => ("", text.as_str()),
                SuggestionKind::Substitution {
                    original_text,
                    replacement_text,
                } => (replacement_text.as_str(), original_text.as_str()),
            };
            for (decision, expected) in [
                (SuggestionDecision::Accept, accepted),
                (SuggestionDecision::Reject, rejected),
            ] {
                assert_eq!(
                    decide_suggestion(&s, ReviewId::Suggestion(1), decision)
                        .unwrap()
                        .markdown,
                    format!("😀 {expected}\r\n")
                );
            }
            assert_eq!(
                delete_comment(&s, c(1)).unwrap().markdown,
                format!("😀 {marker}{{>>@ai<<}}\r\n")
            );
        }
    }

    /// Replacing a suggestion must preserve spacing, literal code and the other
    /// threads, even when the replacement changes how Markdown parses further down.
    #[test]
    fn edited_suggestions_only_remove_their_own_markup() {
        let id = ReviewId::Suggestion(1);
        let marker = "{~~old~>new~~}{>>@ai:sample<<}{>>Why?<<}";
        let s = format!("{{==😀==}} {marker} here.\r\n\r\n{{++also++}}{{>>Note<<}}\r\n");
        let edit = accept_with_edits(&s, id, " **fresh**\n`{++literal++}` ").unwrap();
        assert_eq!(
            edit.markdown(),
            s.replace(marker, " **fresh**\r\n`{++literal++}` ")
        );
        assert_eq!(edit.ids().get(&ReviewId::Suggestion(2)), Some(&id));
        assert_eq!(edit.ids().get(&c(2)), Some(&c(1)));
        assert!(accept_with_edits(&s, id, "{++bad").is_err());
        for text in ["{>>Extra thread<<}", "\n\n```\n"] {
            assert_eq!(
                accept_with_edits(&s, id, text),
                Err(EditError::ChangedReviewMarkup)
            );
        }
        assert!(accept_with_edits(&s, c(1), "alt").is_err());
    }
}
