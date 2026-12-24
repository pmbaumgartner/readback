//! Cell-native views for a conservative subset of Mermaid. Parse the whole
//! fence before displaying anything. Unknown statements stay visible as code.
use super::{
    block::{Block, Display, Format, Ink},
    text::clean,
};
use ratatui_core::style::Modifier;
use regex::Regex;
use std::{collections::HashMap, sync::LazyLock};
use unicode_width::UnicodeWidthStr;

pub(super) fn render(value: &str, width: usize) -> Option<Block> {
    if width < 16 || value.len() > 16_384 {
        return None;
    }
    let value = clean(value);
    let mut lines = value
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with("%%"));
    let header = lines.next()?.trim_end_matches(';');
    let body: Vec<_> = lines.collect();
    if body.is_empty() || body.len() > 128 {
        return None;
    }
    let mut b = Block {
        display: Display::Diagram,
        ..Block::default()
    };
    match header.split_whitespace().next()? {
        "pie" => bars(&mut b, header, &body, width)?,
        "flowchart" | "graph" => flow(&mut b, header, &body, width)?,
        "sequenceDiagram" if header == "sequenceDiagram" => sequence(&mut b, &body)?,
        _ => return None,
    }
    Some(b)
}

fn ink(color: Ink) -> Format {
    Format::default().ink(color)
}
fn strong(color: Ink) -> Format {
    ink(color).with(Modifier::BOLD)
}

fn number(value: f64) -> String {
    format!("{value:.6}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn bars(b: &mut Block, header: &str, lines: &[&str], width: usize) -> Option<()> {
    let mut rest = header.strip_prefix("pie")?.trim_start();
    if let Some(t) = rest.strip_prefix("showData") {
        rest = t.trim_start()
    }
    let mut title = if rest.is_empty() {
        None
    } else {
        Some(rest.strip_prefix("title ")?.trim())
    };
    let mut data = Vec::new();
    let mut total = 0.0;
    let mut peak = 0.0_f64;
    for &line in lines {
        if title.is_none()
            && let Some(t) = line.strip_prefix("title ")
        {
            title = Some(t.trim());
            continue;
        }
        let (label, tail) = line.strip_prefix('"')?.split_once('"')?;
        let raw = tail
            .trim_start()
            .strip_prefix(':')?
            .trim()
            .trim_end_matches(';')
            .trim();
        if label.is_empty()
            || !raw.chars().all(|c| c.is_ascii_digit() || c == '.')
            || raw
                .split_once('.')
                .is_some_and(|(_, fraction)| fraction.len() > 6)
        {
            return None;
        }
        let value: f64 = raw.parse().ok()?;
        total += value;
        peak = peak.max(value);
        data.push((label, raw, value));
    }
    if total <= 0. || !total.is_finite() {
        return None;
    }
    let names = data.iter().map(|(name, ..)| name.width()).max()?;
    let counts = data.iter().map(|(_, count, _)| count.len()).max()?;
    let single = width >= names + counts + 7 + 6 + 8;
    let cells = if single {
        width - names - counts - 7 - 6
    } else {
        width
    };
    if let Some(t) = title {
        b.push(t, strong(Ink::Heading));
        b.push("\n\n", ink(Ink::Text));
    }
    for (i, (name, raw, value)) in data.iter().enumerate() {
        let color = [Ink::Heading, Ink::Amber, Ink::Violet, Ink::Green][i % 4];
        let percent = format!("{}%", number((value / total * 10000.).round() / 100.));
        let values = format!("{raw:>counts$}  {percent:>7}");
        if i > 0 {
            b.push(
                if single && data.len() > 8 {
                    "\n"
                } else {
                    "\n\n"
                },
                ink(Ink::Text),
            )
        }
        b.push(name, strong(Ink::Text));
        if single {
            b.push(&" ".repeat(names - name.width() + 2), ink(Ink::Text));
        } else {
            let space = width.saturating_sub(name.width() + values.width());
            b.push(&" ".repeat(space.max(1)), ink(Ink::Text));
            b.push(&format!("{values}\n"), ink(Ink::Code));
        }
        let units = ((value / peak) * (cells * 8) as f64).round() as usize;
        let mut bar = "█".repeat(units / 8);
        if !units.is_multiple_of(8) {
            bar.push([' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'][units % 8])
        }
        b.push(&bar, ink(color));
        if single {
            b.push(&" ".repeat(cells - bar.width() + 2), ink(Ink::Text));
            b.push(&values, ink(Ink::Code));
        }
    }
    b.push(&format!("\n\nTotal  {}", number(total)), ink(Ink::Muted));
    Some(())
}

fn sequence(b: &mut Block, lines: &[&str]) -> Option<()> {
    let mut names = HashMap::new();
    let mut messages = 0;
    static MESSAGE: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"^([A-Za-z0-9_]+) *(--?>>?) *([A-Za-z0-9_]+) *: *(.+)$").ok());
    let message = MESSAGE.as_ref()?;
    for &line in lines {
        if let Some(person) = line
            .strip_prefix("participant ")
            .or_else(|| line.strip_prefix("actor "))
        {
            let (id, name) = person.split_once(" as ").unwrap_or((person, person));
            if id.contains(' ') || id.is_empty() || name.is_empty() {
                return None;
            }
            names.insert(id, name);
        } else if let Some(title) = line.strip_prefix("accTitle:") {
            b.push(title.trim(), strong(Ink::Heading));
            b.push("\n\n", ink(Ink::Text));
        } else if !line.starts_with("accDescr:") {
            let fields = message.captures(line)?;
            let from = fields.get(1)?.as_str();
            let to = fields.get(3)?.as_str();
            if messages > 0 {
                b.push("\n\n", ink(Ink::Text));
            }
            b.push(names.get(from).copied().unwrap_or(from), strong(Ink::Text));
            b.push(
                if fields[2].starts_with("--") {
                    " ┄┄▶ "
                } else {
                    " ──▶ "
                },
                ink(Ink::Accent),
            );
            b.push(names.get(to).copied().unwrap_or(to), strong(Ink::Text));
            b.push(&format!("\n  {}", &fields[4]), ink(Ink::Code));
            messages += 1;
        }
    }
    (messages > 0).then_some(())
}

struct Edge<'a> {
    from: &'a str,
    to: &'a str,
    label: &'a str,
}

fn flow(b: &mut Block, header: &str, lines: &[&str], width: usize) -> Option<()> {
    let (_, dir) = header.split_once(' ')?;
    if !matches!(dir.trim(), "TD" | "TB" | "LR") {
        return None;
    }
    let mut names = HashMap::new();
    let mut edges = Vec::new();
    static NODE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r#"^([a-zA-Z_][a-zA-Z0-9_]*)(?:\(\[[^\[\]]+\]\)|\[[^\[\]]+\]|\{[^{}]+\}|\([^()]+\))?$"#,
        )
        .ok()
    });
    let node = NODE.as_ref()?;
    for line in lines {
        let mut parts = line.trim_end_matches(';').split("-->");
        let mut previous = None;
        for part in &mut parts {
            let part = part.trim();
            let (label, part) = if let Some(s) = part.strip_prefix('|') {
                s.split_once('|')?
            } else {
                ("", part)
            };
            if previous.is_none() && !label.is_empty() {
                return None;
            }
            let part = part.trim();
            let id = node.captures(part)?.get(1)?.as_str();
            let shape = &part[id.len()..];
            if !shape.is_empty() {
                let text = shape
                    .strip_prefix("([")
                    .and_then(|s| s.strip_suffix("])"))
                    .unwrap_or(&shape[1..shape.len() - 1]);
                let text = text
                    .strip_prefix('"')
                    .and_then(|s| s.strip_suffix('"'))
                    .unwrap_or(text);
                if text.is_empty() || names.insert(id, text).is_some_and(|old| old != text) {
                    return None;
                }
            }
            if let Some(from) = previous {
                edges.push(Edge {
                    from,
                    to: id,
                    label,
                });
            }
            previous = Some(id);
        }
        if !line.contains("-->") || edges.len() > 64 {
            return None;
        }
    }
    let name = |id| names.get(id).copied().unwrap_or(id);
    let mut path = Vec::new();
    let mut id = edges.first()?.from;
    let mut used = vec![false; edges.len()];
    // A linear spine can have short out-and-back branches. Leave complex
    // topology as explicit labeled transitions instead of inventing a route.
    while !path.iter().any(|step: &Step| step.id == id) {
        let mut step = Step {
            id,
            text: name(id),
            branch: None,
            next: None,
        };
        for (idx, edge) in edges.iter().enumerate() {
            if used[idx] || edge.from != id {
                continue;
            }
            if edge.to != id
                && let Some(back) = edges.iter().enumerate().position(|(i, e)| {
                    !used[i] && e.from == edge.to && e.to == id && e.label.is_empty()
                })
                && step.branch.is_none()
            {
                step.branch = Some((edge.label, name(edge.to)));
                used[back] = true;
                used[idx] = true;
            } else if step.next.is_none() {
                step.next = Some((edge.label, edge.to));
                used[idx] = true;
            }
        }
        let next = step.next;
        path.push(step);
        let Some((_, to)) = next else { break };
        id = to;
    }
    if used.iter().all(|&v| v) && path.last()?.next.is_none() {
        if dir.trim() == "LR"
            && let Some(lines) = horizontal(&path, width)
        {
            return draw(b, lines, width, &path);
        }
        if let Some(lines) = vertical(&path, width) {
            return draw(b, lines, width, &path);
        }
    }
    for (i, e) in edges.iter().enumerate() {
        if i > 0 {
            b.push("\n\n", ink(Ink::Text))
        }
        b.push(name(e.from), strong(Ink::Text));
        if !e.label.is_empty() {
            b.push(&format!(" ─ {} ", e.label), ink(Ink::Amber))
        }
        b.push(" ─▶ ", ink(Ink::Accent));
        b.push(name(e.to), strong(Ink::Text));
    }
    Some(())
}

struct Step<'a> {
    id: &'a str,
    text: &'a str,
    branch: Option<(&'a str, &'a str)>,
    next: Option<(&'a str, &'a str)>,
}

fn node_box(name: &str, w: usize) -> [String; 3] {
    let gap = w - 2 - name.width();
    let rule = "─".repeat(w - 2);
    [
        format!("┌{rule}┐"),
        format!(
            "│{}{}{}│",
            " ".repeat(gap / 2),
            name,
            " ".repeat(gap - gap / 2)
        ),
        format!("└{rule}┘"),
    ]
}

fn horizontal(path: &[Step], width: usize) -> Option<Vec<String>> {
    let offset = if path.iter().any(|s| s.branch.is_some()) {
        5
    } else {
        0
    };
    let mut lines = vec![String::new(); offset + 3];
    for step in path {
        let mut w = step.text.width() + 4;
        if let Some((label, name)) = step.branch {
            w = w.max(name.width() + 4).max(label.width() + 8);
            for (line, row) in lines.iter_mut().zip(node_box(name, w)) {
                line.push_str(&row)
            }
            lines[3].push_str(&format!(
                "  │ {}{}▲  ",
                label,
                " ".repeat(w - 7 - label.width())
            ));
            lines[4].push_str(&format!("  ▼{}│  ", " ".repeat(w - 6)));
        } else {
            for row in &mut lines[..offset] {
                row.push_str(&" ".repeat(w))
            }
        }
        for (row, text) in lines[offset..].iter_mut().zip(node_box(step.text, w)) {
            row.push_str(&text)
        }
        if let Some((label, _)) = step.next {
            let gap = (label.width() + 2).max(3);
            for (i, row) in lines.iter_mut().enumerate() {
                if i == offset + 1 {
                    row.push_str(&format!("{}▶", "─".repeat(gap - 1)))
                } else if i == offset + 2 {
                    row.push_str(&format!(" {label}{}", " ".repeat(gap - 1 - label.width())))
                } else {
                    row.push_str(&" ".repeat(gap))
                }
            }
        }
        if lines[offset].width() > width {
            return None;
        }
    }
    Some(lines)
}

fn vertical(path: &[Step], width: usize) -> Option<Vec<String>> {
    let w = path.iter().map(|s| s.text.width() + 4).max()?.max(10);
    let mut lines = Vec::new();
    for step in path {
        if w > width {
            return None;
        }
        let mut node = node_box(step.text, w);
        if let Some((label, name)) = step.branch {
            let bw = (name.width() + 4).max(label.width() + 8).max(w - w / 2 + 5);
            let start = w / 2;
            let right = start + bw - 3;
            if start + bw > width {
                return None;
            }
            node[1].push_str(&format!("◀{}┐", "─".repeat(right - w - 1)));
            node[2].push_str(&format!("{}│", " ".repeat(right - w)));
            lines.extend(node);
            let left = if step.next.is_some() { "  │" } else { "   " };
            lines.push(format!(
                "{left}{}│ {label}{}│",
                " ".repeat(start - 1),
                " ".repeat(bw - 7 - label.width())
            ));
            lines.push(format!(
                "{left}{}▼{}│",
                " ".repeat(start - 1),
                " ".repeat(bw - 6)
            ));
            for row in node_box(name, bw) {
                lines.push(format!("{left}{}{row}", " ".repeat(start - 3)));
            }
        } else {
            lines.extend(node);
        }
        if let Some((label, _)) = step.next {
            let pad = " ".repeat(if step.branch.is_some() { 2 } else { w / 2 });
            if !label.is_empty() {
                lines.push(format!("{pad}│ {label}"))
            }
            lines.push(format!("{pad}▼"));
        }
    }
    lines.iter().all(|s| s.width() <= width).then_some(lines)
}

fn draw(b: &mut Block, lines: Vec<String>, width: usize, path: &[Step]) -> Option<()> {
    let pad = " ".repeat(width.checked_sub(lines.iter().map(|s| s.width()).max()?)? / 2);
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            b.push("\n", ink(Ink::Text))
        }
        b.push(&pad, ink(Ink::Text));
        for segment in line
            .trim_end()
            .split_inclusive(['│', '┌', '┐', '└', '┘', '─', '▶', '▲', '▼', '◀'])
        {
            let last = segment.chars().next_back()?;
            let (text, mark) = if "│┌┐└┘─▶▲▼◀".contains(last) {
                segment.split_at(segment.len() - last.len_utf8())
            } else {
                (segment, "")
            };
            let node_label = path.iter().any(|step| {
                step.text == text.trim() || step.branch.is_some_and(|(_, name)| name == text.trim())
            });
            b.push(
                text,
                if node_label {
                    strong(Ink::Text)
                } else {
                    ink(Ink::Amber)
                },
            );
            b.push(
                mark,
                ink(if "▶▲▼◀".contains(last) {
                    Ink::Accent
                } else {
                    Ink::Muted
                }),
            );
        }
    }
    Some(())
}
