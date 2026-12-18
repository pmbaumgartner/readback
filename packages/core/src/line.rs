//! Shared byte-oriented Markdown lexical primitives.
/// The length of the line break that starts `s`, if any.
pub(crate) fn line_break(s: &str) -> usize {
    if s.starts_with("\r\n") {
        2
    } else {
        usize::from(s.starts_with(['\r', '\n']))
    }
}

/// Length of a backtick run starting at `at`.
pub(crate) fn backtick_run(bytes: &[u8], at: usize) -> usize {
    bytes[at..].iter().take_while(|b| **b == b'`').count()
}

/// End of the next matching closing backtick run, ignoring runs of other lengths.
pub(crate) fn code_end(bytes: &[u8], mut at: usize, width: usize) -> Option<usize> {
    while at < bytes.len() {
        if bytes[at] == b'`' {
            let run = backtick_run(bytes, at);
            at += run;
            if run == width {
                return Some(at);
            }
        } else {
            at += 1;
        }
    }
    None
}

/// Length of one block quote prefix, with up to three leading spaces.
pub fn quote_marker(s: &str) -> usize {
    let spaces = s.bytes().take_while(|b| *b == b' ').count().min(3);
    if s.as_bytes().get(spaces) == Some(&b'>') {
        spaces + 1 + usize::from(matches!(s.as_bytes().get(spaces + 1), Some(b' ' | b'\t')))
    } else {
        0
    }
}

/// Width of a tab at a zero-based display column (four-column stops).
pub fn tab_width(column: usize) -> usize {
    4 - column % 4
}

/// Byte length of an unordered or ordered list marker, excluding trailing blanks.
pub fn list_marker(s: &str) -> Option<usize> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let len = if s.starts_with(['-', '+', '*']) {
        1
    } else if (1..10).contains(&digits) && s[digits..].starts_with(['.', ')']) {
        digits + 1
    } else {
        return None;
    };
    matches!(
        s.as_bytes().get(len),
        None | Some(b' ' | b'\t' | b'\r' | b'\n')
    )
    .then_some(len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_prefix_bytes_and_tab_columns() {
        assert_eq!(quote_marker("   >\ttext"), 5);
        assert_eq!(quote_marker("    > text"), 0);
        assert_eq!(list_marker("123456789. text"), Some(10));
        assert_eq!(list_marker("1234567890. text"), None);
        assert_eq!(list_marker("-λ"), None);
        assert_eq!(list_marker("-\tλ"), Some(1));
        assert_eq!((0..5).map(tab_width).collect::<Vec<_>>(), [4, 3, 2, 1, 4]);
    }
}

/// A line's list or quote prefix.
pub struct Prefix {
    /// Where the innermost marker starts.
    pub marker: usize,
    /// The whole prefix's length.
    pub len: usize,
    /// The prefix a new item starts with.
    pub next: String,
}

/// The list marker at the start of a line's content when a space follows it, as the
/// editing keys continue and nest it. Its length, without the space.
pub fn spaced_list_marker(s: &str) -> Option<usize> {
    list_marker(s).filter(|&len| s[len..].starts_with(' '))
}

pub fn prefix(line: &str) -> Option<Prefix> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    let mut at = indent;
    let mut marker = indent;
    let mut next = line[..indent].to_owned();
    // Quote markers, each with up to three spaces before it and an optional space after.
    loop {
        let width = quote_marker(&line[at..]);
        if width == 0 {
            break;
        }
        marker = at + line[at..].len() - line[at..].trim_start_matches(' ').len();
        next.push_str(&line[at..at + width]);
        at += width;
    }
    let rest = &line[at..];
    if let Some(marker_len) = spaced_list_marker(rest) {
        let space = rest[marker_len..].len() - rest[marker_len..].trim_start_matches(' ').len();
        marker = at;
        if marker_len > 1 {
            let digits = marker_len - 1;
            let n: u64 = rest[..digits].parse().unwrap_or(0);
            next.push_str(&format!("{}{}", n + 1, &rest[digits..marker_len]));
        } else {
            next.push_str(&rest[..marker_len]);
        }
        next.push_str(&rest[marker_len..marker_len + space]);
        at += marker_len + space;
        let task = &line[at..];
        if ["[ ] ", "[x] ", "[X] "].iter().any(|p| task.starts_with(p)) {
            next.push_str("[ ] ");
            at += 4;
        }
    } else if at == indent {
        return None;
    }
    Some(Prefix {
        marker,
        len: at,
        next,
    })
}

#[cfg(test)]
mod prefix_tests {
    use super::*;

    #[test]
    fn editing_prefix_continues_nested_quotes_ordered_items_and_tasks() {
        let p = prefix("  > > 9. [x] λ").unwrap();
        assert_eq!(&"  > > 9. [x] λ"[p.len..], "λ");
        assert_eq!(p.next, "  > > 10. [ ] ");
        assert_eq!(p.marker, 6);
        assert!(prefix("-not a list").is_none());
        assert_eq!(prefix(">\tλ").unwrap().next, ">\t");
        // A nested marker may follow spaces.
        let p = prefix(">  > λ").unwrap();
        assert_eq!((p.marker, p.len, p.next.as_str()), (3, 5, ">  > "));
    }
}
