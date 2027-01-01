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

/// `offset`, or the start of the character it falls inside: a position
/// is never shown in the middle of a character.
fn char_start(text: &str, offset: usize) -> usize {
    let mut at = offset.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Line and column (both from 1, the column in characters) of an offset.
pub fn line_col(text: &str, offset: usize) -> (usize, usize) {
    let offset = char_start(text, offset);
    let before = &text[..offset];
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    (line, text[line_start..offset].chars().count() + 1)
}

/// Where each line of a text starts, for finding many positions in it.
pub struct Lines {
    starts: Vec<usize>,
}

impl Lines {
    pub fn new(text: &str) -> Lines {
        let starts = std::iter::once(0).chain(text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        Lines { starts }
    }

    /// As [`line_col`], in logarithmic time plus the length of the line.
    pub fn line_col(&self, text: &str, offset: usize) -> (usize, usize) {
        let offset = char_start(text, offset);
        let line = self.starts.partition_point(|&s| s <= offset);
        let start = self.starts[line - 1];
        (line, text[start..offset].chars().count() + 1)
    }
}

/// The longest source line shown whole, in characters.
const WIDE: usize = 160;

/// A long line is shown around the marked span, with `…` for the parts
/// left out; the column and the marks are adjusted to it.
fn window(line: &str, col: usize, marks: usize) -> (String, usize, usize) {
    let count = line.chars().count();
    if count <= WIDE {
        return (line.to_string(), col, marks);
    }
    let marks = marks.min(WIDE / 2);
    let from = (col - 1).saturating_sub(WIDE / 4).min(count.saturating_sub(WIDE));
    let to = (from + WIDE).min(count);
    let mut shown: String = line.chars().skip(from).take(to - from).collect();
    let mut col = col - from;
    if from > 0 {
        shown.insert(0, '…');
        col += 1;
    }
    if to < count {
        shown.push('…');
    }
    (shown, col, marks)
}

pub fn render(d: &Diagnostic<'_>) -> String {
    render_as(d, false)
}

/// Whether reports are coloured: when standard error is a terminal, or
/// `CLICOLOR_FORCE` asks for colours anyway (as `dovy` asks of the members
/// of a workspace it builds at once, whose output it relays), and never
/// when `NO_COLOR` is set.
pub fn coloured() -> bool {
    if std::env::var_os("NO_COLOR").is_some() {
        return false;
    }
    std::io::stderr().is_terminal() || std::env::var_os("CLICOLOR_FORCE").is_some_and(|v| !v.is_empty() && v != "0")
}

/// A warning: shown like an error, in yellow, and the build goes on.
pub fn render_warning(d: &Diagnostic<'_>) -> String {
    render_as(d, true)
}

fn render_as(d: &Diagnostic<'_>, warning: bool) -> String {
    let style = Style { on: coloured() };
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
    // The place names the real column; the marks sit under the part shown.
    let (line_text, shown_col, marks) = window(line_text, col, marks);

    let blue = |s: &str| style.paint("1;34", s);
    let mut out = String::new();
    let (word, color) = if warning { ("warning", "1;33") } else { ("error", "1;31") };
    out.push_str(&format!("{}{}\n", style.paint(color, word), style.paint("1", &format!(": {}", d.message))));
    out.push_str(&format!("{}{} {}:{}:{}\n", " ".repeat(gutter), blue("-->"), d.source.path, line, col));
    out.push_str(&format!("{} {}\n", " ".repeat(gutter), blue("|")));
    out.push_str(&format!("{} {} {}\n", blue(&line.to_string()), blue("|"), line_text));
    out.push_str(&format!(
        "{} {} {}{}\n",
        " ".repeat(gutter),
        blue("|"),
        " ".repeat(shown_col - 1),
        style.paint(color, &"^".repeat(marks))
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
