use crate::{
    Severity,
    grammar::{Markup, SuggestionKind},
    review::{ReviewDocument, ReviewItem, WaitsOn},
};
use std::path::Path;
fn quote(value: &str) -> String {
    serde_json::Value::from(value).to_string()
}
fn describe(item: &ReviewItem) -> String {
    if let Markup::Suggestion {
        change,
        suggestion_author,
    } = &item.markup
    {
        let author = suggestion_author.as_deref().unwrap_or("reviewer");
        return match change {
            SuggestionKind::Substitution {
                original_text,
                replacement_text,
            } => format!(
                "Suggested replacement ({author}): {} → {}",
                quote(original_text),
                quote(replacement_text)
            ),
            SuggestionKind::Deletion { text } => {
                format!("Suggested deletion ({author}): {}", quote(text))
            }
            SuggestionKind::Addition { text } => {
                format!("Suggested addition ({author}): {}", quote(text))
            }
        };
    }
    if let Some(a) = &item.block_anchor {
        return format!(
            "Comment on {} (lines {}–{}) {}:",
            a.kind,
            a.start_line,
            a.end_line,
            quote(&a.excerpt),
        );
    }
    match item.markup.anchor_text() {
        None => "Comment:".into(),
        Some(text) => {
            let context = if text.chars().count() > 80 {
                format!("{}…", text.chars().take(79).collect::<String>())
            } else {
                text.to_owned()
            };
            format!("Comment on {}:", quote(&context))
        }
    }
}
/// The feedback message asking the agent to address the items waiting on it. Markup errors
/// come first: they mean Readback could not read all feedback, so the list may be partial.
pub fn feedback_message(document: &ReviewDocument, document_path: &Path) -> String {
    feedback_preview(document, document_path).lines.join("\n")
}

/// The same message as `feedback_message`, with the first pending response
/// identified before a viewer wraps the text to its own width.
pub struct FeedbackPreview {
    pub lines: Vec<String>,
    /// Index in `lines` of the latest comment on the first pending item, or
    /// the suggestion itself when it has no discussion.
    pub first_response: Option<usize>,
}

/// Build the agent message in document order, retaining its logical lines.
pub fn feedback_preview(document: &ReviewDocument, document_path: &Path) -> FeedbackPreview {
    let mut items: Vec<_> = document
        .waiting_on(WaitsOn::Agent)
        .map(|(_, item)| item)
        .collect();
    items.sort_by_key(|i| i.offset);
    let diagnostics = |severity: Severity, heading: &str| -> Vec<String> {
        let group: Vec<_> = document
            .diagnostics
            .iter()
            .filter(|d| d.severity == severity)
            .map(|d| format!("  {}:{}  {}", d.line, d.column, d.message))
            .collect();
        if group.is_empty() {
            return group;
        }
        [heading.into()]
            .into_iter()
            .chain(group)
            .chain([String::new()])
            .collect()
    };
    let errors = diagnostics(
        Severity::Error,
        "Readback could not read all feedback in this file. These markup errors may hide pending items:",
    );
    let headline = match items.len() {
        0 if errors.is_empty() => "No items are waiting on the agent.".into(),
        0 => "No readable items are waiting on the agent.".into(),
        1 => "1 item for the agent".into(),
        n => format!("{n} items for the agent"),
    };
    // Keep the feedback at the top of the same message the reviewer can copy.
    // A small preview should show the first comment before the agent instructions.
    let mut lines = vec![format!(
        "Pending feedback for {}.",
        quote(&document_path.to_string_lossy())
    )];
    lines.extend(errors);
    lines.push(headline);
    let mut first_response = None;
    for (number, item) in items.iter().enumerate() {
        if number > 0 {
            lines.push(String::new());
        }
        lines.push(format!(
            "{}. Line {}. {}",
            number + 1,
            item.line,
            describe(item)
        ));
        for comment in &item.thread {
            lines.push(format!(
                "   {}: {}",
                comment.handle.as_deref().unwrap_or("reviewer"),
                quote(&comment.content)
            ));
        }
        if number == 0 {
            first_response = Some(lines.len() - 1);
        }
        if item.is_question() {
            lines.push("   This is a question: answer it in a reply and change no text.".into());
        }
    }
    lines.push(String::new());
    lines.extend(diagnostics(Severity::Warning, "Markup warnings:"));
    lines.push(concat!(
        "Address the pending Readback feedback in this file, within the scope already authorized by the user. ",
        "Answer questions in a reply without changing the text. ",
        "If a request is unclear, ask in a reply before editing. ",
        "Propose text changes as attributed suggestions and end each thread with an attributed reply. ",
        "Leave threads open for the reviewer. See `readback help criticmarkup` for the markup.",
    ).into());
    lines.push("Read the current file from disk before you act. Receiving this feedback does not approve every suggestion or the implementation of a plan.".into());
    FeedbackPreview {
        lines,
        first_response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::review_document;
    #[test]
    fn report_errors_before_readable_feedback_and_warnings_after() {
        let s = "| A | B |\n| - | - |\n| {==a==}{>>x | y<<} | b |\n\n😀 {++incomplete";
        let doc = review_document(s);
        let msg = feedback_message(&doc, Path::new("doc.md"));
        let (errors, remaining) = msg.split_once("1 item for the agent").unwrap();
        let (items, warnings) = remaining.split_once("Markup warnings:").unwrap();
        assert!(errors.contains("could not read all feedback"));
        assert!(errors.contains("5:3  "));
        assert!(items.contains("x | y"));
        assert!(warnings.contains("3:3  "));
        assert_eq!(msg.matches("5:3  ").count(), 1);
        assert_eq!(msg.matches("3:3  ").count(), 1);
        let broken = review_document("{>>unfinished");
        assert!(
            feedback_message(&broken, Path::new("doc.md"))
                .contains("No readable items are waiting on the agent.")
        );
    }

    #[test]
    fn empty_review_reports_no_pending_items() {
        let index = review_document("");
        let message = feedback_message(&index, Path::new("draft"));
        assert!(message.contains("No items are waiting on the agent."));
        assert!(!message.contains("could not read"));
        assert!(
            feedback_preview(&index, Path::new("draft"))
                .first_response
                .is_none()
        );
    }

    #[test]
    fn preview_finds_the_first_pending_response_before_any_question_instructions() {
        for (first, expected) in [
            ("{++Example++}{>>@dave<<}", "Suggested addition (@dave)"),
            (
                "{>>@ai:test: Earlier<<}{>>@dave: Q: Why?<<}",
                "@dave: \"Q: Why?\"",
            ),
        ] {
            let mut doc = review_document(&format!("{first}\n\n{{>>Later<<}}"));
            doc.items.reverse();
            let preview = feedback_preview(&doc, Path::new("draft.md"));
            assert!(preview.lines[preview.first_response.unwrap()].contains(expected));
        }
    }

    #[test]
    fn ordered_feedback_preserves_discussion_and_authorship() {
        let mut index = review_document(
            "{==a \"claim\"==}{>>@dave: Explain \"why\".\nPlease.<<}{>>@ai:codex: A source.<<}{>>More detail.<<}\n\n{++Waiting++}{>>@ai:claude<<}\n\n{~~rough~>specific~~}{>>@ai:codex<<}{>>Use a concrete example.<<}\n\n{--extra--}{>>@dave<<}\n\n{++one \"example\"++}{>>@ai:codex<<}{>>Choose this.<<}",
        );
        index.items.reverse();
        let message = feedback_message(&index, Path::new("/docs/draft.md"));
        let items = [
            "1. Line 1. Comment on \"a \\\"claim\\\"\":",
            "   @dave: \"Explain \\\"why\\\".\\nPlease.\"",
            "   @ai:codex: \"A source.\"",
            "   reviewer: \"More detail.\"",
            "",
            "2. Line 6. Suggested replacement (@ai:codex): \"rough\" → \"specific\"",
            "   reviewer: \"Use a concrete example.\"",
            "",
            "3. Line 8. Suggested deletion (@dave): \"extra\"",
            "",
            "4. Line 10. Suggested addition (@ai:codex): \"one \\\"example\\\"\"",
            "   reviewer: \"Choose this.\"",
        ]
        .join("\n");
        let (_, instructions) = message
            .split_once(&items)
            .expect("feedback in document order");
        assert!(
            instructions.contains("readback help criticmarkup"),
            "{message}"
        );
    }
    #[test]
    fn question_items_say_to_answer_without_changing_the_text() {
        let index = review_document(
            "{==a==}{>>`a`: Q: why?<<}\n\n{==b==}{>>Q: why?<<}{>>Then switch it.<<}",
        );
        let message = feedback_message(&index, Path::new("draft.md"));
        let note = "This is a question";
        let (first, second) = message.split_once("2. Line").unwrap();
        assert!(first.contains(note), "{message}");
        assert!(!second.contains(note), "{message}");
    }
    #[test]
    fn unicode_context_is_bounded_without_truncating_the_thread() {
        for length in [80, 81] {
            let anchor = "😀".repeat(length);
            let instruction = "Please preserve this complete reviewer instruction. ".repeat(4);
            let reply = "The full discussion must also remain available. ".repeat(4);
            let index = review_document(&format!(
                "{{=={anchor}==}}{{>>@dave: {instruction}<<}}{{>>@ai:codex: {reply}<<}}{{>>@dave: Please proceed.<<}}"
            ));
            let message = feedback_message(&index, Path::new("draft.md"));
            let context = if length > 80 {
                format!("{}…", "😀".repeat(79))
            } else {
                anchor.clone()
            };
            assert!(message.contains(&format!("Comment on {}:", quote(&context))));
            assert!(message.contains(&format!("   @dave: {}", quote(&instruction))));
            assert!(message.contains(&format!("   @ai:codex: {}", quote(&reply))));
        }
    }
}
