//! A small lexical highlighter for common fence languages. No grammar downloads
//! or subprocesses. The gutter is painted separately so numbers stay out of find.
use super::{
    block::{Block, Display, Format, Ink},
    text::clean,
};
use regex::Regex;
use std::sync::LazyLock;

static TOKEN: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
    r#"(?m)//[^\n]*|#[^\n]*|/\*(?s:.*?)\*/|"(?:\\.|[^"\\\n])*"|'(?:\\.|[^'\\\n])*'|`[^`\n]*`|[a-zA-Z_$][a-zA-Z_0-9$]*|[0-9][a-zA-Z0-9_.]*|[{}()\[\]+*/=!<>:&|-]+"#
).ok()
});

pub(super) fn code(b: &mut Block, language: &str, value: &str) {
    let lang = language.to_ascii_lowercase();
    let name = match lang.as_str() {
        "js" | "javascript" | "jsx" => "JavaScript",
        "ts" | "typescript" | "tsx" => "TypeScript",
        "rs" | "rust" => "Rust",
        "py" | "python" => "Python",
        "sh" | "bash" | "zsh" => "Shell",
        "go" => "Go",
        "json" => "JSON",
        "c" => "C",
        "cpp" => "C++",
        "java" => "Java",
        "md" | "markdown" => "Markdown",
        "" => "Code",
        _ => language,
    };
    let base = Format::default();
    let digits = (value.lines().count() + 1).to_string().len();
    b.display = Display::Code { digits };
    b.first = " ".repeat(digits + 3);
    b.push(&format!("{name}\n"), base.ink(Ink::Muted));
    let value = clean(&value.replace('\t', "    "));
    let Some(token) = TOKEN.as_ref().filter(|_| {
        matches!(
            name,
            "JavaScript"
                | "TypeScript"
                | "Rust"
                | "Python"
                | "Shell"
                | "Go"
                | "JSON"
                | "C"
                | "C++"
                | "Java"
        )
    }) else {
        b.push(&value, base);
        return;
    };
    let mut end = 0;
    for part in token.find_iter(&value) {
        let s = part.as_str();
        let after = &value[part.end()..];
        let ink = match s {
            "as" | "async" | "await" | "break" | "case" | "class" | "const" | "continue"
            | "def" | "default" | "do" | "else" | "enum" | "except" | "export" | "fn" | "for"
            | "from" | "func" | "function" | "if" | "impl" | "import" | "in" | "let" | "loop"
            | "match" | "mod" | "mut" | "new" | "of" | "pub" | "public" | "return" | "static"
            | "struct" | "switch" | "throw" | "trait" | "try" | "type" | "use" | "var"
            | "while" | "with" | "yield" => Ink::Violet,
            "true" | "false" | "null" | "True" | "False" | "None" => Ink::Amber,
            _ if s.starts_with("//") || s.starts_with("/*") || s.starts_with('#') => Ink::Muted,
            _ if s.starts_with(['"', '\'', '`']) => Ink::Green,
            _ if s.as_bytes()[0].is_ascii_digit() => Ink::Amber,
            _ if !s.starts_with(['_', '$']) && !s.as_bytes()[0].is_ascii_alphabetic() => {
                Ink::Heading
            }
            _ if after.starts_with('(') => Ink::Accent,
            _ => continue,
        };
        b.push(&value[end..part.start()], base);
        b.push(s, base.ink(ink));
        end = part.end();
    }
    b.push(&value[end..], base);
}
