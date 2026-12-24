//! What a word is, wherever the app picks words out of text: spellcheck, double-click in
//! Edit and Review, Edit's word motion, and Find's whole word. Unicode's word boundaries (UAX #29), so a
//! contraction (`don't`) and an identifier (`snake_case`) are each one word.
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The byte ranges of the words in `text`.
pub(crate) fn words(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    text.split_word_bound_indices()
        .filter(|(_, w)| w.chars().any(char::is_alphanumeric))
        .map(|(i, w)| i..i + w.len())
}

/// The lines of `text` that hold `range`; no word crosses a line break.
fn lines(text: &str, range: Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |i| range.end + i);
    start..end
}

/// The word around a byte offset, or touching it; None between words.
pub(crate) fn word_at(text: &str, at: usize) -> Option<Range<usize>> {
    let line = lines(text, at..at);
    words(&text[line.clone()])
        .map(|w| line.start + w.start..line.start + w.end)
        .find(|w| w.start <= at && at <= w.end)
}

/// Whether `range` starts and ends at word boundaries, so it cuts no word.
pub(crate) fn is_whole(text: &str, range: Range<usize>) -> bool {
    let line = lines(text, range.clone());
    let mut bounds = text[line.clone()]
        .split_word_bound_indices()
        .map(|(i, _)| line.start + i)
        .chain([line.end]);
    bounds.any(|b| b == range.start) && bounds.any(|b| b == range.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contractions_and_identifiers_are_one_word() {
        let text = "it's a ta-da, don\u{2019}t snake_case";
        let found: Vec<&str> = words(text).map(|w| &text[w]).collect();
        assert_eq!(
            found,
            ["it's", "a", "ta", "da", "don\u{2019}t", "snake_case"]
        );
        let at = |s: &str| text.find(s).unwrap();
        assert_eq!(word_at(text, at("ake")), Some(at("snake")..text.len()));
        assert_eq!(word_at(text, at("t's")), Some(0..4));
        assert_eq!(word_at(text, at(",") + 1), None, "between words");
        assert!(is_whole(text, at("ta")..at("da") + 2));
        assert!(!is_whole(text, at("snake")..at("_")), "half an identifier");
    }
}
