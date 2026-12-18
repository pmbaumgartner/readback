//! Question comments. A comment asks rather than requests a change when its text, after
//! any author handle and quoted selection, opens with `Question:`, `Q:` or `Ask:`, in
//! any case, followed by whitespace or the end.
use std::ops::Range;

/// The question markers; the app writes the first.
const QUESTION_MARKERS: [&str; 3] = ["Question:", "Q:", "Ask:"];

/// The byte range in `content` of the question marker it opens with, and the whitespace
/// after it.
fn question_marker(content: &str) -> Option<Range<usize>> {
    let body = crate::quote::unquoted(content);
    let at = content.len() - body.len();
    QUESTION_MARKERS.iter().find_map(|marker| {
        let rest = body
            .get(..marker.len())
            .filter(|head| head.eq_ignore_ascii_case(marker))
            .map(|_| &body[marker.len()..])?;
        let after = rest.trim_start();
        (after.len() < rest.len() || rest.is_empty()).then(|| at..at + body.len() - after.len())
    })
}

/// Whether a comment's text marks it as a question.
pub fn is_question(content: &str) -> bool {
    question_marker(content).is_some()
}

/// The comment's text marked as a question or not: marking puts `Question: ` after any
/// quoted selection, and unmarking removes whichever marker it has.
pub fn mark_question(content: &str, question: bool) -> String {
    match (question_marker(content), question) {
        (Some(marker), false) => format!("{}{}", &content[..marker.start], &content[marker.end..]),
        (None, true) => {
            let at = content.len() - crate::quote::unquoted(content).len();
            let (quote, separator, body) = match crate::quote::quote_len(content) {
                // A quote without its `:` yet.
                Some(end) if at == 0 => (&content[..end], ": ", content[end..].trim_start()),
                _ if !content[..at].ends_with(char::is_whitespace) && at > 0 => {
                    (&content[..at], " ", &content[at..])
                }
                _ => (&content[..at], "", &content[at..]),
            };
            format!("{quote}{separator}{} {body}", QUESTION_MARKERS[0])
        }
        _ => content.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_open_the_text_after_any_quote() {
        for content in [
            "Question: why this name?",
            "Q: why?",
            "ask: the vendor or not?",
            "QUESTION:\nwhy?",
            "Q:",
            "`total_cost`: Q: why this name?",
            "``a `b``: question: why?",
        ] {
            assert!(is_question(content), "{content}");
        }
        for content in [
            "Why? Question: later on",
            "Asking: for a change",
            "Q:why",
            "Question",
            "`Q: x`: rename this",
            "`x` Q: no colon after the quote",
            "",
        ] {
            assert!(!is_question(content), "{content}");
        }
    }

    #[test]
    fn marking_inserts_after_the_quote_and_unmarking_removes_any_marker() {
        for (content, marked) in [
            ("Why this name?", "Question: Why this name?"),
            ("`total_cost`: why?", "`total_cost`: Question: why?"),
            ("", "Question: "),
        ] {
            assert_eq!(mark_question(content, true), marked);
            assert_eq!(mark_question(marked, false), content);
            assert_eq!(mark_question(marked, true), marked);
        }
        assert_eq!(mark_question("`x`   why?", true), "`x`: Question: why?");
        // A bare quote gains its `: `.
        for quote in ["`x`", "`x`:"] {
            assert_eq!(mark_question(quote, true), "`x`: Question: ");
        }
        assert_eq!(mark_question("q:  why?", false), "why?");
        assert_eq!(mark_question("`x`: Ask: why?", false), "`x`: why?");
    }
}
