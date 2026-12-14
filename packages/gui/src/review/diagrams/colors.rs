//! Pele colors a diagram with CSS variables, which resvg does not resolve. Each is
//! replaced with its value before rasterizing, so a scheme change rasterizes again
//! without running JavaScript.
use crate::theme::Palette;
use resvg::usvg::roxmltree;

/// How deep `var()` references may chain before one counts as undefined.
const DEPTH: usize = 16;

/// `svg` with every `var()` in its attribute values replaced: by the palette's value
/// for a public `--pele-*` variable, else by the root element's declaration, else by
/// the fallback. Then `color-mix(in srgb, ...)` and `calc()` of lengths, which resvg
/// does not evaluate either, are replaced by their results, and custom property
/// declarations are dropped from `style`: resvg ignores the text in an element whose
/// style declares one. Text content is copied as it is.
pub(super) fn inline_vars(svg: &str, palette: &Palette) -> String {
    let Ok(doc) = roxmltree::Document::parse(svg) else {
        return svg.to_owned();
    };
    let declared = doc
        .root_element()
        .attribute_node("style")
        .map(|style| declarations(&svg[style.range_value()]))
        .unwrap_or_default();
    let vars = Vars { palette, declared };
    let mut out = String::with_capacity(svg.len());
    let mut copied = 0;
    for node in doc.descendants().filter(roxmltree::Node::is_element) {
        for attribute in node.attributes() {
            let range = attribute.range_value();
            let value = &svg[range.clone()];
            let style = attribute.name() == "style" && value.contains("--");
            if style
                || ["var(", "color-mix(", "calc("]
                    .iter()
                    .any(|f| value.contains(f))
            {
                let value = if style {
                    without_declarations(value)
                } else {
                    value.to_owned()
                };
                out.push_str(&svg[copied..range.start]);
                out.push_str(&evaluate(&vars.substitute(&value, 0)));
                copied = range.end;
            }
        }
    }
    out.push_str(&svg[copied..]);
    out
}

struct Vars<'a> {
    palette: &'a Palette,
    /// The root's custom property declarations, in order.
    declared: Vec<(&'a str, &'a str)>,
}

impl Vars<'_> {
    fn substitute(&self, text: &str, depth: usize) -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("var(") {
            let open = at + "var(".len();
            let Some(len) = closing(&rest[open..]) else {
                break;
            };
            out.push_str(&rest[..at]);
            let inner = &rest[open..open + len];
            let (name, fallback) = match top_level(inner, ',').first() {
                Some(&comma) => (&inner[..comma], Some(inner[comma + 1..].trim())),
                None => (inner, None),
            };
            out.push_str(&self.resolve(name.trim(), fallback, depth));
            rest = &rest[open + len + 1..];
        }
        out.push_str(rest);
        out
    }

    /// A variable's value, or nothing when it is undefined or chains too deep.
    fn resolve(&self, name: &str, fallback: Option<&str>, depth: usize) -> String {
        if depth >= DEPTH {
            return String::new();
        }
        if let Some(value) = self.palette.diagram_var(name) {
            return value;
        }
        // The last declaration wins, as in CSS.
        if let Some((_, value)) = self.declared.iter().rev().find(|(n, _)| *n == name) {
            return self.substitute(value, depth + 1);
        }
        fallback.map_or_else(String::new, |f| self.substitute(f, depth + 1))
    }
}

/// A style attribute's declarations, split at the semicolons between them.
fn split_declarations(style: &str) -> Vec<&str> {
    let separators = top_level(style, ';');
    let starts = std::iter::once(0).chain(separators.iter().map(|at| at + 1));
    let ends = separators
        .iter()
        .copied()
        .chain(std::iter::once(style.len()));
    starts
        .zip(ends)
        .map(|(start, end)| &style[start..end])
        .collect()
}

fn is_custom(declaration: &str) -> bool {
    declaration.trim_start().starts_with("--")
}

/// A style attribute's custom property declarations (`--name: value`).
fn declarations(style: &str) -> Vec<(&str, &str)> {
    split_declarations(style)
        .into_iter()
        .filter(|d| is_custom(d))
        .filter_map(|d| {
            let (name, value) = d.split_once(':')?;
            Some((name.trim(), value.trim()))
        })
        .collect()
}

/// A style attribute with its custom property declarations dropped.
fn without_declarations(style: &str) -> String {
    split_declarations(style)
        .into_iter()
        .filter(|d| !is_custom(d))
        .collect::<Vec<_>>()
        .join(";")
}

/// The length of the text up to the parenthesis that closes one already open.
fn closing(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(i),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

/// Where `separator` occurs outside parentheses.
fn top_level(text: &str, separator: char) -> Vec<usize> {
    let mut depth = 0usize;
    let mut found = Vec::new();
    for (i, c) in text.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            c if c == separator && depth == 0 => found.push(i),
            _ => {}
        }
    }
    found
}

/// `text` with each `color-mix()` and `calc()` it can evaluate replaced by the result,
/// innermost first. One it cannot evaluate stays as written.
fn evaluate(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    loop {
        let next = ["color-mix(", "calc("]
            .into_iter()
            .filter_map(|f| rest.find(f).map(|at| (at, f)))
            .min();
        let Some((at, function)) = next else {
            break;
        };
        let open = at + function.len();
        let Some(len) = closing(&rest[open..]) else {
            break;
        };
        let inner = evaluate(&rest[open..open + len]);
        let result = if function == "calc(" {
            calc(&inner)
        } else {
            color_mix(&inner)
        };
        out.push_str(&rest[..at]);
        out.push_str(&result.unwrap_or_else(|| format!("{function}{inner})")));
        rest = &rest[open + len + 1..];
    }
    out.push_str(rest);
    out
}

/// `color-mix(in srgb, a [p%], b [q%])` of hex colors, as CSS Color 5 mixes them.
fn color_mix(args: &str) -> Option<String> {
    let commas = top_level(args, ',');
    let [first, second] = commas[..] else {
        return None;
    };
    let space = args[..first].split_whitespace().collect::<Vec<_>>();
    if !matches!(space[..], [a, b] if a.eq_ignore_ascii_case("in") && b.eq_ignore_ascii_case("srgb"))
    {
        return None;
    }
    let (a, p) = mix_stop(&args[first + 1..second])?;
    let (b, q) = mix_stop(&args[second + 1..])?;
    let (p, q) = match (p, q) {
        (None, None) => (0.5, 0.5),
        (Some(p), None) => (p, 1.0 - p),
        (None, Some(q)) => (1.0 - q, q),
        (Some(p), Some(q)) => (p, q),
    };
    let sum = p + q;
    if !(0.0..=1.0).contains(&p) || !(0.0..=1.0).contains(&q) || sum <= 0.0 {
        return None;
    }
    let (p, q) = (p / sum, q / sum);
    // Premultiplied, then the alpha scaled down when the weights sum under 100%.
    let alpha = a[3] * p + b[3] * q;
    let channel = |i: usize| {
        if alpha == 0.0 {
            0.0
        } else {
            (a[i] * a[3] * p + b[i] * b[3] * q) / alpha
        }
    };
    let alpha = alpha * sum.min(1.0);
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    let hex = format!(
        "#{:02x}{:02x}{:02x}",
        byte(channel(0)),
        byte(channel(1)),
        byte(channel(2))
    );
    Some(if alpha >= 1.0 {
        hex
    } else {
        format!("{hex}{:02x}", byte(alpha))
    })
}

/// One color in a mix and its share, if it gives one.
fn mix_stop(text: &str) -> Option<([f32; 4], Option<f32>)> {
    let mut color = None;
    let mut share = None;
    for word in text.split_whitespace() {
        if let Some(percent) = word.strip_suffix('%') {
            share = Some(percent.parse::<f32>().ok()? / 100.0);
        } else if color.is_none() {
            color = Some(parse_hex(word)?);
        } else {
            return None;
        }
    }
    Some((color?, share))
}

/// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` as unit RGBA.
fn parse_hex(text: &str) -> Option<[f32; 4]> {
    let digits = text.strip_prefix('#')?;
    let value = |s: &str| u8::from_str_radix(s, 16).ok().map(|v| f32::from(v) / 255.0);
    let doubled = |i: usize| value(&digits[i..=i].repeat(2));
    match digits.len() {
        3 => Some([doubled(0)?, doubled(1)?, doubled(2)?, 1.0]),
        4 => Some([doubled(0)?, doubled(1)?, doubled(2)?, doubled(3)?]),
        6 | 8 => Some([
            value(&digits[0..2])?,
            value(&digits[2..4])?,
            value(&digits[4..6])?,
            if digits.len() == 8 {
                value(&digits[6..8])?
            } else {
                1.0
            },
        ]),
        _ => None,
    }
}

/// `calc()` of numbers and `px` lengths with `+ - * /` and parentheses.
fn calc(expression: &str) -> Option<String> {
    let mut parser = Calc {
        text: expression.as_bytes(),
        at: 0,
        px: false,
    };
    let value = parser.sum()?;
    parser.space();
    if parser.at != parser.text.len() || !value.is_finite() {
        return None;
    }
    let value = (value * 1000.0).round() / 1000.0;
    Some(format!("{value}{}", if parser.px { "px" } else { "" }))
}

struct Calc<'a> {
    text: &'a [u8],
    at: usize,
    /// Whether a length took part, so the result is one.
    px: bool,
}

impl Calc<'_> {
    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn operator(&mut self, ops: &[u8]) -> Option<u8> {
        self.space();
        let op = *self.text.get(self.at)?;
        ops.contains(&op).then(|| {
            self.at += 1;
            op
        })
    }

    fn sum(&mut self) -> Option<f64> {
        let mut value = self.product()?;
        while let Some(op) = self.operator(b"+-") {
            let rhs = self.product()?;
            value = if op == b'+' { value + rhs } else { value - rhs };
        }
        Some(value)
    }

    fn product(&mut self) -> Option<f64> {
        let mut value = self.factor()?;
        while let Some(op) = self.operator(b"*/") {
            let rhs = self.factor()?;
            value = if op == b'*' { value * rhs } else { value / rhs };
        }
        Some(value)
    }

    fn factor(&mut self) -> Option<f64> {
        self.space();
        match *self.text.get(self.at)? {
            b'(' => {
                self.at += 1;
                let value = self.sum()?;
                self.operator(b")")?;
                Some(value)
            }
            b'-' => {
                self.at += 1;
                Some(-self.factor()?)
            }
            _ => {
                let start = self.at;
                while self
                    .text
                    .get(self.at)
                    .is_some_and(|c| c.is_ascii_digit() || *c == b'.')
                {
                    self.at += 1;
                }
                let value = std::str::from_utf8(&self.text[start..self.at])
                    .ok()?
                    .parse()
                    .ok()?;
                if self.text[self.at..].starts_with(b"px") {
                    self.at += 2;
                    self.px = true;
                }
                Some(value)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_vars_resolves_attribute_values_only() {
        let p = Palette::of(egui::Theme::Light);
        let hex = |name: &str| p.diagram_var(name).unwrap();
        let root = "--_fg:var(--pele-fg,#1f1f1f);--_x:var(--nope,#123456);\
                    --_tw:var(--pele-title-weight,bold);--_r:var(--pele-radius,4px);\
                    --_loop:var(--_loop2);--_loop2:var(--_loop);--pele-series-1:#ff0000;\
                    font-family:var(--pele-font,sans-serif)";
        let cases = [
            // A public variable takes the palette's value, over its fallback and over a
            // declaration in the diagram.
            ("var(--pele-bg)", hex("--pele-bg")),
            ("var(--pele-accent,#5b7bd5)", hex("--pele-accent")),
            ("var(--pele-series-1,#4c78a8)", hex("--pele-series-1")),
            // A private one takes the root's declaration, which chains on.
            ("var(--_fg)", hex("--pele-fg")),
            ("var(--_x)", "#123456".to_owned()),
            ("var(--_tw)", "600".to_owned()),
            (
                "rx:var(--_r);fill:var(--_fg)",
                format!("rx:0;fill:{}", hex("--pele-fg")),
            ),
            // Nested fallbacks, and a variable with no definition and no fallback.
            ("var(--a, var(--b, #abcdef))", "#abcdef".to_owned()),
            ("var(--a)", String::new()),
            // A cycle ends at the depth limit.
            ("var(--_loop, #000)", String::new()),
            // A variable declared below the root is not seen.
            ("var(--_inner,#0f0)", "#0f0".to_owned()),
            // Functions resvg cannot evaluate, after substitution.
            (
                "color-mix(in srgb,#ffffff 25%,#000000)",
                "#404040".to_owned(),
            ),
            ("color-mix(in srgb, #ff0000, #0000ff)", "#800080".to_owned()),
            (
                "color-mix(in srgb,#ffffff 25%,transparent)",
                "color-mix(in srgb,#ffffff 25%,transparent)".to_owned(),
            ),
            (
                "color-mix(in srgb,#ffffff 20%,#000000 30%)",
                "#66666680".to_owned(),
            ),
            (
                "color-mix(in srgb,var(--pele-surface-alt) 100%,var(--_fg))",
                hex("--pele-surface-alt"),
            ),
            ("calc(var(--pele-radius,4px) - 1px)", "-1px".to_owned()),
            ("calc(var(--nope,4px) - 1px)", "3px".to_owned()),
            ("calc((2 + 1) * 1.5)", "4.5".to_owned()),
            ("calc(1px + bogus)", "calc(1px + bogus)".to_owned()),
        ];
        for (value, expected) in cases {
            let svg = format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" style="{root}"><g style="--_inner:#f00"><rect fill="{value}"/></g></svg>"#
            );
            let out = inline_vars(&svg, p);
            let doc = roxmltree::Document::parse(&out).unwrap();
            let rect = doc.descendants().find(|n| n.has_tag_name("rect")).unwrap();
            assert_eq!(rect.attribute("fill"), Some(expected.as_str()), "{value}");
        }
        // The root's own style resolves too, a var() inside font-family included, and
        // loses its declarations.
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" style="{root}"/>"#);
        let out = inline_vars(&svg, p);
        let doc = roxmltree::Document::parse(&out).unwrap();
        assert_eq!(
            doc.root_element().attribute("style"),
            Some("font-family:sans-serif")
        );
        // Text, a label included, is copied as written.
        let label = "var(--pele-fg) and --_fg:#f00";
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" style="{root}"><text fill="var(--_fg)">{label}</text><title>var(--_x)</title></svg>"#
        );
        let out = inline_vars(&svg, p);
        assert!(out.contains(&format!(">{label}</text>")), "{out}");
        assert!(out.contains("<title>var(--_x)</title>"), "{out}");
        assert!(
            out.contains(&format!(r#"fill="{}""#, hex("--pele-fg"))),
            "{out}"
        );
    }
}
