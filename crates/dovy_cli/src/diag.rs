// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Diagnostics in the format of chapter 18.2: a message, the location, the
//! source line with the span underlined, and a suggestion when there is one.

use dovy_syntax::TextRange;
use std::io::IsTerminal;

pub struct Source<'a> {
    pub path: &'a str,
    pub text: &'a str,
}

pub struct Diagnostic<'a> {
    pub source: &'a Source<'a>,
    pub range: TextRange,
    pub message: &'a str,
    pub help: Option<&'a str>,
}

struct Style {
    on: bool,
}

impl Style {
    fn paint(&self, code: &str, text: &str) -> String {
        if self.on { format!("\x1b[{code}m{text}\x1b[0m") } else { text.to_string() }
    }
}

/// Line and column (both from 1, the column in characters) of an offset.
pub fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(text.len());
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, text[line_start..offset].chars().count() + 1)
}

pub fn render(d: &Diagnostic<'_>) -> String {
    let style = Style { on: std::io::stderr().is_terminal() && std::env::var_os("NO_COLOR").is_none() };
    let text = d.source.text;
    let start: usize = d.range.start().into();
    let end: usize = d.range.end().into();
    let (line, col) = line_col(text, start);
    let line_text = text.lines().nth(line - 1).unwrap_or("");
    let gutter = line.to_string().len();
    // Underline to the end of the range or of the line, at least one mark.
    let line_start = text[..start.min(text.len())].rfind('\n').map_or(0, |i| i + 1);
    let line_end = line_start + line_text.len();
    let marks = text[start.min(line_end)..end.min(line_end).max(start.min(line_end))].chars().count().max(1);

    let blue = |s: &str| style.paint("1;34", s);
    let mut out = String::new();
    out.push_str(&format!("{}{}\n", style.paint("1;31", "error"), style.paint("1", &format!(": {}", d.message))));
    out.push_str(&format!("{}{} {}:{}:{}\n", " ".repeat(gutter), blue("-->"), d.source.path, line, col));
    out.push_str(&format!("{} {}\n", " ".repeat(gutter), blue("|")));
    out.push_str(&format!("{} {} {}\n", blue(&line.to_string()), blue("|"), line_text));
    out.push_str(&format!(
        "{} {} {}{}\n",
        " ".repeat(gutter),
        blue("|"),
        " ".repeat(col - 1),
        style.paint("1;31", &"^".repeat(marks))
    ));
    if let Some(help) = d.help {
        out.push_str(&format!("{} {}\n{}: {}\n", " ".repeat(gutter), blue("|"), style.paint("1;36", "help"), help));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_like_the_spec() {
        let source = Source { path: "src/main.dovy", text: "fun main() {\n    pritn(\"x\")\n}\n" };
        let d = Diagnostic {
            source: &source,
            range: TextRange::new(17.into(), 22.into()),
            message: "cannot find `pritn`",
            help: Some("did you mean `print`?"),
        };
        assert_eq!(
            render(&d),
            "error: cannot find `pritn`\n --> src/main.dovy:2:5\n  |\n2 |     pritn(\"x\")\n  |     ^^^^^\n  |\nhelp: did you mean `print`?\n"
        );
    }
}
