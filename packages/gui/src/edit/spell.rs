//! Spellcheck with spellbook and the bundled SCOWL en_US Hunspell dictionary.
use std::{collections::HashMap, sync::LazyLock};

/// The bundled dictionary; `None`, and no word marked, should it not parse.
static DICTIONARY: LazyLock<Option<spellbook::Dictionary>> = LazyLock::new(|| {
    let aff = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/dictionary/en_US.aff"
    ));
    let dic = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/dictionary/en_US.dic"
    ));
    let mut dictionary = spellbook::Dictionary::new(aff, dic)
        .inspect_err(|e| log::error!("The spelling dictionary does not parse: {e}"))
        .ok()?;
    for word in [
        "Readback",
        "CriticMarkup",
        "Markdown",
        "dogfood",
        "namespace",
        "frontmatter",
    ] {
        let _ = dictionary.add(word);
    }
    Some(dictionary)
});

#[derive(Default)]
pub(super) struct Spell {
    cache: HashMap<String, bool>,
}

impl Spell {
    /// Whether a prose word is spelled correctly. Words with digits, inner capitals or
    /// underscores (identifiers, acronyms) are not checked.
    pub(super) fn correct(&mut self, word: &str) -> bool {
        let trimmed = word.trim_matches(|c| c == '\'' || c == '\u{2019}');
        if trimmed.chars().count() < 2
            || trimmed.chars().any(|c| c.is_ascii_digit() || c == '_')
            || trimmed.chars().skip(1).any(char::is_uppercase)
        {
            return true;
        }
        if let Some(&ok) = self.cache.get(trimmed) {
            return ok;
        }
        let normalized = trimmed.replace('\u{2019}', "'");
        let ok = DICTIONARY.as_ref().is_none_or(|d| d.check(&normalized));
        // Bound both entry count and retained word length for long-lived editors.
        if trimmed.len() <= 128 {
            if self.cache.len() >= 4096 {
                self.cache.clear();
            }
            self.cache.insert(trimmed.to_owned(), ok);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flags_misspellings_but_not_identifiers() {
        let mut spell = Spell::default();
        assert!(!spell.correct("reveiw"));
        assert!(spell.correct("doesn\u{2019}t"), "a curly apostrophe");
        assert!(spell.correct("CriticMarkup"));
        assert!(spell.correct("Readback"));
    }
}
