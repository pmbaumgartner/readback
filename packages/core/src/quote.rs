/// The longest run of consecutive backticks in `s`.
fn longest_backtick_run(s: &str) -> usize {
    s.split(|c| c != '`').map(str::len).max().unwrap_or(0)
}
/// Markdown strips one space from each side of a code span that begins and
/// ends with one, unless it is only spaces.
fn padded(s: &str) -> bool {
    s.starts_with(' ') && s.ends_with(' ') && !s.bytes().all(|b| b == b' ')
}
/// A code span holding `text` literally, or `None` when no comment can hold it.
pub(crate) fn quote(text: &str) -> Option<String> {
    if text.is_empty() || text.contains("<<}") {
        return None;
    }
    let fence = "`".repeat(longest_backtick_run(text) + 1);
    let pad = if text.starts_with('`') || text.ends_with('`') || padded(text) {
        " "
    } else {
        ""
    };
    Some(format!("{fence}{pad}{text}{pad}{fence}"))
}
/// The text of the code span that `content` starts with.
pub(crate) fn quoted(content: &str) -> Option<&str> {
    leading_span(content).map(|(text, _)| text)
}
/// The code span that `content` starts with: its text, and its length with delimiters.
fn leading_span(content: &str) -> Option<(&str, usize)> {
    let bytes = content.as_bytes();
    let open = crate::line::backtick_run(bytes, 0);
    if open == 0 {
        return None;
    }
    let end = crate::line::code_end(bytes, open, open)?;
    let text = &content[open..end - open];
    let text = if padded(text) {
        &text[1..text.len() - 1]
    } else {
        text
    };
    (!text.is_empty()).then_some((text, end))
}
/// The length of the code span `content` starts with, delimiters included.
pub(crate) fn quote_len(content: &str) -> Option<usize> {
    leading_span(content).map(|(_, len)| len)
}
/// A quoted selection and the comment following its colon.
pub(crate) fn split_quote(content: &str) -> Option<(&str, &str)> {
    let (quote, end) = leading_span(content)?;
    Some((quote, content[end..].strip_prefix(':')?.trim_start()))
}

/// A comment's text after its quoted selection, or all of it when it has no quote.
pub(crate) fn unquoted(content: &str) -> &str {
    split_quote(content).map_or(content, |(_, body)| body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A block comment opens with its selection quoted; it must read back as written.
        #[test]
        fn a_quote_reads_back(text in "[`a :<}é]{1,12}") {
            match quote(&text) {
                Some(q) => {
                    prop_assert_eq!(quoted(&q), Some(text.as_str()));
                    let comment = format!("{q}: rest");
                    prop_assert_eq!(unquoted(&comment), "rest");
                }
                None => prop_assert!(text.contains("<<}"), "{text:?} has no quote"),
            }
        }
    }
    #[test]
    fn a_hand_written_quote_reads_as_markdown_reads_a_code_span() {
        assert_eq!(quoted("`` `x` ``: y"), Some("`x`"));
        assert_eq!(quoted("`  `: y"), Some("  "));
        assert_eq!(quoted("``x`: y"), None);
        assert_eq!(quoted("plain `x`"), None);
    }
}
