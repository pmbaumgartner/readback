//! Footnote lookups and list-marker formatters used by layout.
use readback_core::mdast::{Kind, Node};
use std::collections::HashMap;

/// A footnote's label as written.
pub(super) fn label(n: &Node) -> &str {
    match &n.kind {
        Kind::FootnoteReference { label } | Kind::FootnoteDefinition { label } => label,
        _ => "",
    }
}

/// Footnote labels match case-insensitively.
pub(crate) fn reference_key(n: &Node) -> String {
    label(n).to_uppercase()
}

/// Number footnotes by their first reference, in drawing order.
pub(super) fn number_footnotes(n: &Node, numbers: &mut HashMap<String, usize>) {
    if matches!(n.kind, Kind::FootnoteReference { .. }) {
        let next = numbers.len() + 1;
        numbers.entry(reference_key(n)).or_insert(next);
    }
    for c in &n.children {
        number_footnotes(c, numbers);
    }
}

pub(super) fn alpha(mut k: u64) -> String {
    let mut s = vec![];
    while k > 0 {
        k -= 1;
        s.push(char::from(b'a' + (k % 26) as u8));
        k /= 26;
    }
    s.iter().rev().collect()
}

pub(super) fn roman(mut k: u64) -> String {
    let table = [
        (1000, "m"),
        (900, "cm"),
        (500, "d"),
        (400, "cd"),
        (100, "c"),
        (90, "xc"),
        (50, "l"),
        (40, "xl"),
        (10, "x"),
        (9, "ix"),
        (5, "v"),
        (4, "iv"),
        (1, "i"),
    ];
    let mut s = String::new();
    for (v, r) in table {
        while k >= v {
            s.push_str(r);
            k -= v;
        }
    }
    s
}
