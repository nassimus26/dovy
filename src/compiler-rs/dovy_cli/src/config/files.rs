// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The settings a configuration file writes, with where each key and
//! value is in the text (chapter 24.3): TOML, YAML, JSON and Java
//! properties, read well enough for an editor to check and complete a
//! file while it is being typed. Syntax errors of TOML and JSON come from
//! their full parsers; the readers here keep going past a broken line.

use dovy_syntax::{TextRange, TextSize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Toml,
    Yaml,
    Json,
    Properties,
}

impl Format {
    pub fn of(path: &std::path::Path) -> Option<Format> {
        match path.extension()?.to_str()? {
            "toml" => Some(Format::Toml),
            "yaml" | "yml" => Some(Format::Yaml),
            "json" => Some(Format::Json),
            "properties" => Some(Format::Properties),
            _ => None,
        }
    }
}

/// What a value is, as the file writes it.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Str,
    Int,
    Float,
    Bool,
    /// A YAML or properties scalar, which has no type of its own: read as
    /// the setting's type.
    Plain,
    Null,
    Array(Vec<Value>),
    /// A table, mapping or object: its members are entries of their own.
    Table,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Value {
    pub kind: Kind,
    /// The text, with quotes and escapes taken away for strings.
    pub text: String,
    pub range: TextRange,
}

/// A key and what it holds.
#[derive(Debug, Clone)]
pub struct Entry {
    /// The keys from the top of the file, as written.
    pub path: Vec<String>,
    /// The range of the last key.
    pub key_range: TextRange,
    pub value: Value,
}

#[derive(Debug, Clone)]
pub struct SyntaxError {
    pub range: TextRange,
    pub message: String,
}

pub struct Read {
    pub entries: Vec<Entry>,
    pub errors: Vec<SyntaxError>,
}

fn range(a: usize, b: usize) -> TextRange {
    TextRange::new(TextSize::from(a as u32), TextSize::from(b.max(a) as u32))
}

pub fn read(text: &str, format: Format) -> Read {
    match format {
        Format::Toml => toml_read(text),
        Format::Yaml => yaml_read(text),
        Format::Json => json_read(text),
        Format::Properties => properties_read(text),
    }
}

// ----------------------------------------------------------------- shared

/// A scalar as YAML and properties files write it, unquoted.
fn plain(text: &str, start: usize) -> Value {
    let t = text.trim_end();
    let kind = match t {
        "" | "~" | "null" => Kind::Null,
        _ => Kind::Plain,
    };
    Value { kind, text: t.to_string(), range: range(start, start + t.len()) }
}

/// The text of a quoted string at `s[0]`, its length in bytes, and
/// whether it was closed.
fn quoted(s: &str) -> (String, usize, bool) {
    let mut chars = s.char_indices();
    let Some((_, q)) = chars.next() else { return (String::new(), 0, false) };
    let mut out = String::new();
    let mut escaped = false;
    for (i, c) in chars {
        if escaped {
            out.push(match c {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                other => other,
            });
            escaped = false;
        } else if c == '\\' && q == '"' {
            escaped = true;
        } else if c == q {
            return (out, i + 1, true);
        } else {
            out.push(c);
        }
    }
    (out, s.len(), false)
}

/// Where a `#` comment starts in `line`, outside quotes.
fn comment_start(line: &str) -> usize {
    let mut q: Option<char> = None;
    let mut prev = ' ';
    for (i, c) in line.char_indices() {
        match q {
            Some(open) if c == open && prev != '\\' => q = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => q = Some(c),
            None if c == '#' => return i,
            None => {}
        }
        prev = c;
    }
    line.len()
}

/// The lines of `text` with their start offsets.
fn lines(text: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        out.push((at, l.trim_end_matches(['\n', '\r'])));
        at += l.len();
    }
    out
}

// ------------------------------------------------------------------- TOML

/// Split a dotted key at the start of `s` (`a."b.c".d`), stopping at `=`
/// or `]`: its parts with their ranges, and where it ends.
fn toml_key(s: &str, base: usize) -> (Vec<(String, TextRange)>, usize) {
    let mut parts = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    loop {
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        if i >= b.len() {
            break;
        }
        if b[i] == b'"' || b[i] == b'\'' {
            let (t, n, _) = quoted(&s[i..]);
            parts.push((t, range(base + i, base + i + n)));
            i += n;
        } else {
            let st = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'-') {
                i += 1;
            }
            if i == st {
                break;
            }
            parts.push((s[st..i].to_string(), range(base + st, base + i)));
        }
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        if i < b.len() && b[i] == b'.' {
            i += 1;
            continue;
        }
        break;
    }
    (parts, i)
}

/// A TOML value starting at `text[at..]`: the value and where it ends.
/// Arrays and inline tables may run over several lines.
fn toml_value(text: &str, at: usize, path: &[String], out: &mut Vec<Entry>) -> (Value, usize) {
    let s = &text[at..];
    let lead = s.len() - s.trim_start_matches([' ', '\t']).len();
    let at = at + lead;
    let s = &text[at..];
    let first = s.chars().next().unwrap_or('\n');
    match first {
        '"' | '\'' => {
            let triple = s.starts_with("\"\"\"") || s.starts_with("'''");
            if triple {
                let q = &s[..3];
                let end = s[3..].find(q).map_or(s.len(), |e| e + 6);
                let inner = s[3..end.saturating_sub(3).max(3)].trim_start_matches('\n').to_string();
                return (Value { kind: Kind::Str, text: inner, range: range(at, at + end) }, at + end);
            }
            let line_end = s.find('\n').unwrap_or(s.len());
            let (t, n, _) = quoted(&s[..line_end]);
            (Value { kind: Kind::Str, text: t, range: range(at, at + n) }, at + n)
        }
        '[' => {
            let mut items = Vec::new();
            let mut i = at + 1;
            loop {
                let rest = &text[i..];
                let skip = rest.len() - rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',').len();
                i += skip;
                let rest = &text[i..];
                if rest.starts_with('#') {
                    i += rest.find('\n').unwrap_or(rest.len());
                    continue;
                }
                if rest.is_empty() {
                    break;
                }
                if rest.starts_with(']') {
                    i += 1;
                    break;
                }
                let (v, end) = toml_value(text, i, path, out);
                if end <= i {
                    i += 1;
                    continue;
                }
                items.push(v);
                i = end;
            }
            (Value { kind: Kind::Array(items), text: text[at..i].to_string(), range: range(at, i) }, i)
        }
        '{' => {
            let mut i = at + 1;
            loop {
                let rest = &text[i..];
                let skip = rest.len() - rest.trim_start_matches([' ', '\t', ',']).len();
                i += skip;
                let rest = &text[i..];
                if rest.is_empty() || rest.starts_with('\n') {
                    break;
                }
                if rest.starts_with('}') {
                    i += 1;
                    break;
                }
                let (parts, n) = toml_key(rest, i);
                if parts.is_empty() || !text[i + n..].starts_with('=') {
                    break;
                }
                let mut p = path.to_vec();
                p.extend(parts.iter().map(|(k, _)| k.clone()));
                let key_range = parts.last().unwrap().1;
                let (v, end) = toml_value(text, i + n + 1, &p, out);
                push_tables(out, path, &parts);
                out.push(Entry { path: p, key_range, value: v });
                i = end;
            }
            (Value { kind: Kind::Table, text: String::new(), range: range(at, i) }, i)
        }
        _ => {
            let line_end = s.find(['\n', '#', ',', ']', '}']).unwrap_or(s.len());
            let raw = s[..line_end].trim_end();
            let kind = match raw {
                "true" | "false" => Kind::Bool,
                _ if raw.replace('_', "").parse::<i64>().is_ok()
                    || raw.starts_with("0x")
                    || raw.starts_with("0o")
                    || raw.starts_with("0b") =>
                {
                    Kind::Int
                }
                _ if raw.replace('_', "").parse::<f64>().is_ok() || matches!(raw, "inf" | "+inf" | "-inf" | "nan") => {
                    Kind::Float
                }
                // A date or time, or a mistake that the parser reports.
                _ => Kind::Plain,
            };
            (Value { kind, text: raw.to_string(), range: range(at, at + raw.len()) }, at + raw.len())
        }
    }
}

/// The tables a dotted key makes on its way (`a.b.c = 1` makes `a.b`).
/// The parts of a dotted key written at `start`, each with its range.
fn dotted(key: &str, start: usize) -> Vec<(String, TextRange)> {
    let mut out = Vec::new();
    let mut at = start;
    let parts: Vec<&str> = key.split('.').collect();
    for (i, part) in parts.iter().enumerate() {
        let name = part.find('[').map_or(*part, |b| &part[..b]);
        // The last part keeps its index, as the key's range always has.
        let end = if i + 1 == parts.len() { part.len() } else { name.len() };
        out.push((name.to_string(), range(at, at + end)));
        at += part.len() + 1;
    }
    out
}

fn push_tables(out: &mut Vec<Entry>, path: &[String], parts: &[(String, TextRange)]) {
    let mut p = path.to_vec();
    for (k, r) in &parts[..parts.len().saturating_sub(1)] {
        p.push(k.clone());
        out.push(Entry {
            path: p.clone(),
            key_range: *r,
            value: Value { kind: Kind::Table, text: String::new(), range: *r },
        });
    }
}

fn toml_read(text: &str) -> Read {
    let mut errors = Vec::new();
    if let Err(e) = text.parse::<toml::Table>() {
        let r = e.span().map_or(range(0, 0), |s| range(s.start, s.end));
        errors.push(SyntaxError { range: r, message: e.message().to_string() });
    }
    let mut entries = Vec::new();
    let mut table: Vec<String> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let line_end = text[at..].find('\n').map_or(text.len(), |e| at + e);
        let line = &text[at..line_end];
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        let start = at + indent;
        if trimmed.is_empty() || trimmed.starts_with('#') {
            at = line_end + 1;
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('[') {
            let array = rest.starts_with('[');
            let inner = if array { &rest[1..] } else { rest };
            let base = start + 1 + usize::from(array);
            let (parts, _) = toml_key(inner, base);
            table = parts.iter().map(|(k, _)| k.clone()).collect();
            if let Some((_, r)) = parts.last() {
                push_tables(&mut entries, &[], &parts);
                entries.push(Entry {
                    path: table.clone(),
                    key_range: *r,
                    value: Value { kind: Kind::Table, text: String::new(), range: *r },
                });
            }
            at = line_end + 1;
            continue;
        }
        let (parts, n) = toml_key(trimmed, start);
        if parts.is_empty() || !trimmed[n..].starts_with('=') {
            at = line_end + 1;
            continue;
        }
        let mut path = table.clone();
        path.extend(parts.iter().map(|(k, _)| k.clone()));
        let key_range = parts.last().unwrap().1;
        let (value, end) = toml_value(text, start + n + 1, &path, &mut entries);
        push_tables(&mut entries, &table, &parts);
        entries.push(Entry { path, key_range, value });
        // A value over several lines: go on after it.
        let next = text[end.min(text.len())..].find('\n').map_or(text.len(), |e| end + e);
        at = next.max(line_end) + 1;
    }
    Read { entries, errors }
}

// ------------------------------------------------------------------- YAML

fn yaml_scalar(s: &str, start: usize) -> Value {
    let body = &s[..comment_start(s)];
    let t = body.trim_end();
    if t.starts_with('"') || t.starts_with('\'') {
        let (text, n, _) = quoted(t);
        return Value { kind: Kind::Str, text, range: range(start, start + n) };
    }
    if t.starts_with('[') && t.ends_with(']') {
        let mut items = Vec::new();
        let mut off = 1;
        for part in t[1..t.len() - 1].split(',') {
            let lead = part.len() - part.trim_start().len();
            if !part.trim().is_empty() {
                items.push(yaml_scalar(part.trim_start(), start + off + lead));
            }
            off += part.len() + 1;
        }
        return Value { kind: Kind::Array(items), text: t.to_string(), range: range(start, start + t.len()) };
    }
    if t == "|" || t == ">" || t.starts_with("|-") || t.starts_with(">-") {
        return Value { kind: Kind::Str, text: String::new(), range: range(start, start + t.len()) };
    }
    plain(t, start)
}

/// The key of a mapping line (`key: value`): the key, its range and where
/// the value starts, or none.
fn yaml_key(line: &str, start: usize) -> Option<(String, TextRange, usize)> {
    let (key, n) = if line.starts_with('"') || line.starts_with('\'') {
        let (k, n, _) = quoted(line);
        (k, n)
    } else {
        let end = line.find(": ").or_else(|| line.strip_suffix(':').map(|s| s.len()))?;
        (line[..end].trim_end().to_string(), line[..end].trim_end().len())
    };
    let rest = &line[n..];
    let rest = rest.trim_start();
    let colon = rest.strip_prefix(':')?;
    if key.is_empty() || key.starts_with('#') {
        return None;
    }
    let value_at = start + line.len() - colon.len();
    Some((key, range(start, start + n), value_at))
}

/// The first key of the mapping that a list's item is, without the blanks
/// before it, or none.
fn yaml_item_key(item: &str) -> Option<&str> {
    let t = item.trim_start();
    (!t.starts_with(['[', '{']) && yaml_key(t, 0).is_some()).then_some(t)
}

fn yaml_read(text: &str) -> Read {
    let mut entries: Vec<Entry> = Vec::new();
    let errors = Vec::new();
    // The open mappings: their indentation and key.
    let mut stack: Vec<(usize, String)> = Vec::new();
    // The list being written under a key, by indentation of its key.
    let mut list: Option<(usize, usize)> = None; // (indentation of the key, entry index)
    let mut block: Option<usize> = None; // the indentation of a `|` value's key
    for (at, line) in lines(text) {
        let mut trimmed = line.trim_start();
        let mut indent = line.len() - trimmed.len();
        if let Some(bi) = block {
            if trimmed.is_empty() || indent > bi {
                continue;
            }
            block = None;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with("---") || trimmed.starts_with("...") {
            stack.clear();
            list = None;
            continue;
        }
        let mut start = at + indent;
        if let Some(item) = trimmed.strip_prefix("- ").or_else(|| (trimmed == "-").then_some("")) {
            if let Some((li, idx)) = list
                && indent >= li
            {
                let off = start + (trimmed.len() - item.len());
                let mut v = yaml_scalar(item, off);
                if yaml_item_key(item).is_some() {
                    v = Value { kind: Kind::Table, text: String::new(), range: v.range };
                }
                if entries[idx].value.kind == Kind::Table {
                    entries[idx].value.kind = Kind::Array(Vec::new());
                }
                if let Kind::Array(items) = &mut entries[idx].value.kind {
                    items.push(v);
                }
            }
            // `- key: value` opens a mapping, the item: its keys are
            // indented as this first one.
            let Some(key) = yaml_item_key(item) else { continue };
            indent += trimmed.len() - key.len();
            start = at + indent;
            trimmed = key;
        }
        while stack.last().is_some_and(|(i, _)| *i >= indent) {
            stack.pop();
        }
        if list.is_some_and(|(li, _)| indent <= li) {
            list = None;
        }
        let Some((key, key_range, value_at)) = yaml_key(trimmed, start) else { continue };
        let mut path: Vec<String> = stack.iter().map(|(_, k)| k.clone()).collect();
        // `a.b: 1` in YAML is the key `a.b`; Spring Boot reads it as a
        // path, and so does Dovy.
        let quote = usize::from(usize::from(key_range.len()) > key.len());
        let parts = dotted(&key, usize::from(key_range.start()) + quote);
        let base = path.clone();
        path.extend(parts.iter().map(|(k, _)| k.clone()));
        push_tables(&mut entries, &base, &parts);
        let key_range = parts.last().map_or(key_range, |(_, r)| *r);
        let rest = &text[value_at..at + line.len()];
        let lead = rest.len() - rest.trim_start().len();
        let rest_t = rest.trim_start();
        if rest_t.is_empty() || rest_t.starts_with('#') {
            // A mapping or a list follows on the next lines.
            entries.push(Entry {
                path: path.clone(),
                key_range,
                value: Value { kind: Kind::Table, text: String::new(), range: key_range },
            });
            list = Some((indent, entries.len() - 1));
            stack.push((indent, key.clone()));
            continue;
        }
        let v = yaml_scalar(rest_t, value_at + lead);
        if v.kind == Kind::Str && (rest_t.starts_with('|') || rest_t.starts_with('>')) {
            block = Some(indent);
        }
        entries.push(Entry { path, key_range, value: v });
    }
    Read { entries, errors }
}

// ------------------------------------------------------------- properties

fn properties_read(text: &str) -> Read {
    let mut entries = Vec::new();
    let mut continued = false;
    for (at, line) in lines(text) {
        if continued {
            continued = line.ends_with('\\');
            continue;
        }
        let trimmed = line.trim_start();
        let start = at + (line.len() - trimmed.len());
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        continued = line.ends_with('\\');
        let sep = trimmed.find(['=', ':']).or_else(|| trimmed.find([' ', '\t'])).unwrap_or(trimmed.len());
        let key = trimmed[..sep].trim_end();
        let mut path = Vec::new();
        let mut list_index = false;
        for part in key.split('.') {
            // `hosts[0]`: an element of the list `hosts`.
            match part.find('[') {
                Some(b) => {
                    path.push(part[..b].to_string());
                    list_index = true;
                }
                None => path.push(part.to_string()),
            }
        }
        let after = (sep + 1).min(trimmed.len());
        let rest = &trimmed[after..];
        let lead = rest.len() - rest.trim_start().len();
        let vstart = start + after + lead;
        let mut v = plain(rest.trim_start().trim_end_matches('\\'), vstart);
        if v.kind == Kind::Null {
            v.kind = Kind::Plain;
        }
        if list_index {
            v = Value { kind: Kind::Array(vec![v.clone()]), text: v.text.clone(), range: v.range };
        }
        let parts = dotted(key, start);
        push_tables(&mut entries, &[], &parts);
        let key_range = parts.last().map_or(range(start, start + key.len()), |(_, r)| *r);
        entries.push(Entry { path, key_range, value: v });
    }
    Read { entries, errors: Vec::new() }
}

// ------------------------------------------------------------------- JSON

struct Json<'a> {
    s: &'a str,
    i: usize,
    out: Vec<Entry>,
}

impl Json<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s.as_bytes()[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn value(&mut self, path: &[String], key_range: TextRange) -> Value {
        self.ws();
        let st = self.i;
        let b = self.s.as_bytes();
        if st >= b.len() {
            return Value { kind: Kind::Null, text: String::new(), range: range(st, st) };
        }
        match b[st] {
            b'{' => {
                self.i += 1;
                loop {
                    self.ws();
                    if self.i >= b.len() {
                        break;
                    }
                    if b[self.i] == b'}' {
                        self.i += 1;
                        break;
                    }
                    if b[self.i] == b',' {
                        self.i += 1;
                        continue;
                    }
                    if b[self.i] != b'"' {
                        self.i += 1;
                        continue;
                    }
                    let (k, n, _) = quoted(&self.s[self.i..]);
                    let kr = range(self.i, self.i + n);
                    self.i += n;
                    self.ws();
                    if self.i < b.len() && b[self.i] == b':' {
                        self.i += 1;
                    }
                    let mut p = path.to_vec();
                    p.push(k);
                    let v = self.value(&p, kr);
                    self.out.push(Entry { path: p, key_range: kr, value: v });
                }
                let _ = key_range;
                Value { kind: Kind::Table, text: String::new(), range: range(st, self.i) }
            }
            b'[' => {
                self.i += 1;
                let mut items = Vec::new();
                loop {
                    self.ws();
                    if self.i >= b.len() {
                        break;
                    }
                    if b[self.i] == b']' {
                        self.i += 1;
                        break;
                    }
                    if b[self.i] == b',' {
                        self.i += 1;
                        continue;
                    }
                    let before = self.i;
                    items.push(self.value(path, key_range));
                    if self.i == before {
                        self.i += 1;
                    }
                }
                Value { kind: Kind::Array(items), text: self.s[st..self.i].to_string(), range: range(st, self.i) }
            }
            b'"' => {
                let (t, n, _) = quoted(&self.s[st..]);
                self.i += n;
                Value { kind: Kind::Str, text: t, range: range(st, self.i) }
            }
            _ => {
                while self.i < b.len() && !matches!(b[self.i], b',' | b'}' | b']') && !b[self.i].is_ascii_whitespace() {
                    self.i += 1;
                }
                let t = &self.s[st..self.i];
                let kind = match t {
                    "true" | "false" => Kind::Bool,
                    "null" => Kind::Null,
                    _ if t.parse::<i64>().is_ok() => Kind::Int,
                    _ => Kind::Float,
                };
                Value { kind, text: t.to_string(), range: range(st, self.i) }
            }
        }
    }
}

fn json_read(text: &str) -> Read {
    let mut errors = Vec::new();
    if let Err(e) = serde_json::from_str::<serde_json::Value>(text) {
        // serde_json gives a line and column, counted from 1.
        let mut at = 0;
        for (k, (start, _)) in lines(text).into_iter().enumerate() {
            if k + 1 == e.line() {
                at = start + e.column().saturating_sub(1);
            }
        }
        let at = at.min(text.len());
        errors.push(SyntaxError { range: range(at, at), message: e.to_string() });
    }
    let mut j = Json { s: text, i: 0, out: Vec::new() };
    let _ = j.value(&[], range(0, 0));
    Read { entries: j.out, errors }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(r: &Read) -> Vec<String> {
        r.entries.iter().map(|e| format!("{}={:?}", e.path.join("."), e.value.kind)).collect()
    }

    #[test]
    fn toml_tables_and_dotted_keys() {
        let r = read(
            "port = 1\n[pool]\nmax-size = 50 # c\nidle.timeout = \"5s\"\nhosts = [\"a\",\n \"b\"]\n",
            Format::Toml,
        );
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let p = paths(&r);
        assert!(p.contains(&"port=Int".to_string()), "{p:?}");
        assert!(p.contains(&"pool=Table".to_string()));
        assert!(p.contains(&"pool.max-size=Int".to_string()));
        assert!(p.contains(&"pool.idle=Table".to_string()));
        assert!(p.contains(&"pool.idle.timeout=Str".to_string()));
        assert!(p.iter().any(|x| x.starts_with("pool.hosts=Array")));
    }

    #[test]
    fn yaml_nesting_and_lists() {
        let r =
            read("server:\n  port: 80\n  hosts:\n    - a\n    - b\npool.max-size: 3\nname: \"x\" # c\n", Format::Yaml);
        let p = paths(&r);
        assert!(p.contains(&"server.port=Plain".to_string()), "{p:?}");
        assert!(p.iter().any(|x| x.starts_with("server.hosts=Array")), "{p:?}");
        assert!(p.contains(&"pool.max-size=Plain".to_string()));
        assert!(p.contains(&"name=Str".to_string()));
    }

    #[test]
    fn properties_and_json() {
        let r = read("# c\nserver.port=80\nhosts[0]=a\n", Format::Properties);
        let p = paths(&r);
        assert!(p.contains(&"server.port=Plain".to_string()), "{p:?}");
        let r = read("{\"pool\": {\"maxSize\": 3}, \"on\": true}", Format::Json);
        let p = paths(&r);
        assert!(p.contains(&"pool.maxSize=Int".to_string()), "{p:?}");
        assert!(p.contains(&"on=Bool".to_string()));
    }
}
