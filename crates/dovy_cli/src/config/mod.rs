// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Configuration files checked against the program (chapter 24.3): the
//! problems `dovy check` and the language server report in `config/`
//! files, completion and hover there, and `dovy config metadata` and
//! `dovy config schema`.

pub mod files;
pub mod meta;

use std::path::{Path, PathBuf};

use dovy_syntax::{TextRange, TextSize};

pub use files::Format;
use files::{Entry, Kind as VKind, Value};
pub use meta::Meta;
use meta::{Kind, Prop, norm, norm_path};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Clone)]
pub struct Problem {
    pub range: TextRange,
    pub message: String,
    pub help: Option<String>,
    pub severity: Severity,
}

/// The configuration files of a project: `config/*.toml`, `.yaml`,
/// `.yml`, `.json` and `.properties`, sorted.
pub fn project_files(root: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(root.join("config"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && Format::of(p).is_some())
        .collect();
    out.sort();
    out
}

/// Whether `path` is a configuration file of the project at `root`.
pub fn is_config_file(path: &Path) -> bool {
    Format::of(path).is_some() && path.parent().and_then(|d| d.file_name()).is_some_and(|n| n == "config")
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = cur;
    }
    prev[b.len()]
}

/// The known key nearest to `key` under the same table.
fn suggest(meta: &Meta, path: &[String]) -> Option<String> {
    let (table, last) = path.split_at(path.len() - 1);
    let last = norm(&last[0]);
    meta.children(table)
        .into_iter()
        .map(|(name, _, _)| (edit_distance(&norm(&name), &last), name))
        .filter(|(d, name)| *d <= 2.max(name.len() / 3))
        .min_by_key(|(d, _)| *d)
        .map(|(_, name)| meta::rename(&name, "Kebab"))
}

/// The placeholders of a string: each one's text inside `${ }` and its
/// range in the file.
fn placeholders(v: &Value) -> Vec<(String, TextRange)> {
    let mut out = Vec::new();
    let s = &v.text;
    let mut i = 0;
    while let Some(st) = s[i..].find("${") {
        let st = i + st;
        if st > 0 && s.as_bytes()[st - 1] == b'$' {
            i = st + 2;
            continue;
        }
        let Some(len) = s[st..].find('}') else { break };
        let inner = s[st + 2..st + len].to_string();
        // Strings without escapes keep their offsets; others point at the
        // whole value.
        let vlen = u32::from(v.range.len()) as usize;
        let start = u32::from(v.range.start()) as usize;
        let base = if vlen == s.len() + 2 {
            Some(start + 1)
        } else if vlen == s.len() {
            Some(start)
        } else {
            None
        };
        let r = base.map_or(v.range, |b| {
            TextRange::new(TextSize::from((b + st) as u32), TextSize::from((b + st + len + 1) as u32))
        });
        out.push((inner, r));
        i = st + len + 1;
    }
    out
}

fn parse_duration(t: &str) -> bool {
    let t = t.trim();
    if t.parse::<i64>().is_ok() {
        return true;
    }
    let mut rest = t;
    let mut any = false;
    while !rest.is_empty() {
        let digits = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
        if digits == 0 {
            return false;
        }
        rest = rest[digits..].trim_start();
        let unit = ["ns", "us", "µs", "ms", "min", "s", "h", "d"].into_iter().find(|u| rest.starts_with(u));
        let Some(u) = unit else { return false };
        rest = rest[u.len()..].trim_start();
        any = true;
    }
    any
}

/// Whether value `v` can be read as `kind`, or why not.
fn check_value(kind: &Kind, v: &Value, p: Option<&Prop>, out: &mut Vec<Problem>) {
    if v.kind == VKind::Null {
        if p.is_some_and(|p| p.required) {
            out.push(problem(v.range, format!("`{}` cannot be null", p.unwrap().kebab()), None, Severity::Error));
        }
        return;
    }
    if matches!(v.kind, VKind::Str | VKind::Plain) && v.text.contains("${") {
        // Read once the placeholders are resolved.
        return;
    }
    let found = match &v.kind {
        VKind::Str => "a string",
        VKind::Int => "a whole number",
        VKind::Float => "a number",
        VKind::Bool => "a Bool",
        VKind::Array(_) => "a list",
        VKind::Table => "a table",
        VKind::Plain | VKind::Null => "",
    };
    let plain = v.kind == VKind::Plain;
    let wrong = |out: &mut Vec<Problem>| {
        let what = if plain { format!("`{}`", v.text) } else { found.to_string() };
        out.push(problem(v.range, format!("expected {}, found {what}", kind.describe()), None, Severity::Error));
    };
    match kind {
        Kind::Bool => {
            let ok = v.kind == VKind::Bool || plain && matches!(v.text.as_str(), "true" | "false");
            if !ok {
                wrong(out);
            }
        }
        Kind::Int => {
            let n = match v.kind {
                VKind::Int | VKind::Plain => v.text.replace('_', "").parse::<i128>().ok(),
                _ => None,
            };
            let hex = v.kind == VKind::Int && n.is_none();
            match n {
                None if !hex => wrong(out),
                None => {}
                Some(n) => {
                    if let Some(p) = p {
                        if p.min.is_some_and(|m| n < m) {
                            out.push(problem(
                                v.range,
                                format!("must be at least {}", p.min.unwrap()),
                                None,
                                Severity::Error,
                            ));
                        }
                        if p.max.is_some_and(|m| n > m) {
                            out.push(problem(
                                v.range,
                                format!("must be at most {}", p.max.unwrap()),
                                None,
                                Severity::Error,
                            ));
                        }
                    }
                }
            }
        }
        Kind::Float => {
            let ok = matches!(v.kind, VKind::Int | VKind::Float) || plain && v.text.parse::<f64>().is_ok();
            if !ok {
                wrong(out);
            }
        }
        Kind::Str => {
            if matches!(v.kind, VKind::Array(_) | VKind::Table) {
                wrong(out);
            }
        }
        Kind::Duration => {
            let ok = matches!(v.kind, VKind::Str | VKind::Plain | VKind::Int) && parse_duration(&v.text);
            if !ok {
                out.push(problem(
                    v.range,
                    format!(
                        "expected {}, found {}",
                        kind.describe(),
                        if found.is_empty() { format!("`{}`", v.text) } else { found.into() }
                    ),
                    None,
                    Severity::Error,
                ));
            }
        }
        Kind::Enum(names) => {
            let ok = matches!(v.kind, VKind::Str | VKind::Plain) && names.iter().any(|n| norm(n) == norm(&v.text));
            if !ok {
                let what =
                    if matches!(v.kind, VKind::Str | VKind::Plain) { format!("`{}`", v.text) } else { found.into() };
                out.push(problem(
                    v.range,
                    format!("expected {}, found {what}", kind.describe()),
                    None,
                    Severity::Error,
                ));
            }
        }
        Kind::List(elem) => match &v.kind {
            VKind::Array(items) => {
                for it in items {
                    check_value(elem, it, None, out);
                }
            }
            // A comma-separated list, as in a variable.
            VKind::Plain | VKind::Str => {}
            _ => wrong(out),
        },
        Kind::Map(_) => {
            if v.kind != VKind::Table {
                wrong(out);
            }
        }
        Kind::Other => {}
    }
}

fn problem(range: TextRange, message: String, help: Option<String>, severity: Severity) -> Problem {
    Problem { range, message, help, severity }
}

/// The keys every file of a project sets, to resolve placeholders that
/// name a key no type reads.
pub type Known = Vec<Vec<String>>;

/// The problems of one configuration file.
pub fn check(meta: &Meta, text: &str, format: Format, other_keys: &Known) -> Vec<Problem> {
    let read = files::read(text, format);
    let mut out: Vec<Problem> =
        read.errors.iter().map(|e| problem(e.range, e.message.clone(), None, Severity::Error)).collect();
    let ignore: Vec<String> = read
        .entries
        .iter()
        .filter(|e| norm_path(&e.path) == ["dovy", "ignore"])
        .flat_map(|e| match &e.value.kind {
            VKind::Array(items) => items.iter().map(|i| i.text.clone()).collect(),
            _ => vec![e.value.text.clone()],
        })
        .collect();
    let ignored = |path: &[String]| {
        let key = path.join(".");
        ignore.iter().any(|pat| match pat.strip_suffix(".*").or_else(|| pat.strip_suffix('*')) {
            Some(prefix) => norm(&key).starts_with(&norm(prefix)),
            None => norm(&key) == norm(pat),
        })
    };
    let mut seen: Vec<(Vec<String>, TextRange)> = Vec::new();
    for e in &read.entries {
        if e.path.first().is_some_and(|k| norm(k) == "dovy") {
            check_reserved(e, &mut out);
            continue;
        }
        if e.value.kind != VKind::Table {
            let n = norm_path(&e.path);
            if let Some((_, first)) = seen.iter().find(|(p, _)| *p == n)
                && format != Format::Toml
            {
                let _ = first;
                out.push(problem(
                    e.key_range,
                    format!("`{}` is set twice in this file", e.path.join(".")),
                    None,
                    Severity::Warning,
                ));
            }
            seen.push((n, e.key_range));
        }
        check_entry(meta, e, &ignored, &mut out);
        // Placeholders that name a key.
        if matches!(e.value.kind, VKind::Str | VKind::Plain) {
            check_placeholders(meta, &e.value, &read.entries, other_keys, &mut out);
        }
        if let VKind::Array(items) = &e.value.kind {
            for it in items {
                check_placeholders(meta, it, &read.entries, other_keys, &mut out);
            }
        }
    }
    out.sort_by_key(|p| p.range.start());
    out
}

fn check_reserved(e: &Entry, out: &mut Vec<Problem>) {
    let n = norm_path(&e.path);
    let known = [
        vec!["dovy"],
        vec!["dovy", "import"],
        vec!["dovy", "ignore"],
        vec!["dovy", "profiles"],
        vec!["dovy", "profiles", "include"],
        vec!["dovy", "profiles", "groups"],
    ];
    let ok = known.iter().any(|k| *k == n) || n.len() == 4 && n[..3] == ["dovy", "profiles", "groups"];
    if !ok {
        out.push(problem(
            e.key_range,
            format!("`{}` is not a key of the reserved table `dovy`", e.path.join(".")),
            Some("it holds `import`, `ignore`, `profiles.include` and `profiles.groups`".into()),
            Severity::Error,
        ));
    }
}

fn check_entry(meta: &Meta, e: &Entry, ignored: &dyn Fn(&[String]) -> bool, out: &mut Vec<Problem>) {
    if ignored(&e.path) {
        return;
    }
    if let Some(p) = meta.prop(&e.path) {
        if e.value.kind == VKind::Table && !matches!(p.kind, Kind::Map(_) | Kind::Other) {
            let is_list_header = matches!(p.kind, Kind::List(_));
            if !is_list_header {
                out.push(problem(
                    e.key_range,
                    format!("`{}` is {}, not a table", p.kebab(), p.kind.describe()),
                    None,
                    Severity::Error,
                ));
            }
            return;
        }
        check_value(&p.kind, &e.value, Some(p), out);
        if let Some(reason) = &p.deprecated {
            let msg = if reason.is_empty() {
                format!("`{}` is deprecated", p.kebab())
            } else {
                format!("`{}` is deprecated: {reason}", p.kebab())
            };
            out.push(problem(e.key_range, msg, None, Severity::Warning));
        }
        if p.hidden
            && matches!(e.value.kind, VKind::Str | VKind::Plain)
            && !e.value.text.is_empty()
            && !e.value.text.contains("${")
        {
            out.push(problem(
                e.value.range,
                format!("`{}` is a secret (`@Hidden`), written here in plain text", p.kebab()),
                Some(format!(
                    "read it from the environment or a file: \"${{env:{}}}\" or \"${{file:/run/secrets/{}}}\"",
                    p.env,
                    p.kebab()
                )),
                Severity::Warning,
            ));
        }
        return;
    }
    if let Some(p) = meta.renamed(&e.path) {
        out.push(problem(
            e.key_range,
            format!("`{}` was renamed `{}`", e.path.join("."), p.kebab()),
            Some(format!("write `{}`; the old key is still read", p.kebab())),
            Severity::Warning,
        ));
        check_value(&p.kind, &e.value, Some(p), out);
        return;
    }
    if meta.group(&e.path).is_some() {
        if !matches!(e.value.kind, VKind::Table) {
            out.push(problem(
                e.key_range,
                format!("`{}` is a table of settings, not a value", e.path.join(".")),
                None,
                Severity::Error,
            ));
        }
        return;
    }
    if let Some(m) = meta.map_holding(&e.path) {
        if e.path.len() == m.path.len() + 1
            && let Kind::Map(elem) = &m.kind
            && e.value.kind != VKind::Table
        {
            check_value(elem, &e.value, None, out);
        }
        return;
    }
    if let Some(p) = meta.scalar_above(&e.path) {
        out.push(problem(
            e.key_range,
            format!(
                "`{}` is {}, so it has no key `{}`",
                p.kebab(),
                p.kind.describe(),
                e.path[p.path.len()..].join(".")
            ),
            None,
            Severity::Error,
        ));
        return;
    }
    // A table on the way to known keys (`a` of `a.b.c`).
    let n = norm_path(&e.path);
    if e.value.kind == VKind::Table
        && meta.props.iter().any(|p| p.path.len() > n.len() && norm_path(&p.path[..n.len()]) == n)
    {
        return;
    }
    // Only the first unknown key of a path is reported.
    if e.path.len() > 1 && meta.prop(&e.path[..e.path.len() - 1]).is_none() {
        let parent = &e.path[..e.path.len() - 1];
        let parent_known = meta.group(parent).is_some()
            || meta
                .props
                .iter()
                .any(|p| p.path.len() > parent.len() && norm_path(&p.path[..parent.len()]) == norm_path(parent));
        if !parent_known {
            return;
        }
    }
    let help = suggest(meta, &e.path).map(|s| format!("did you mean `{s}`?"));
    out.push(problem(
        e.key_range,
        format!("no setting `{}` in the program's configuration types", e.path.join(".")),
        help,
        Severity::Error,
    ));
}

fn check_placeholders(meta: &Meta, v: &Value, entries: &[Entry], other_keys: &Known, out: &mut Vec<Problem>) {
    for (inner, r) in placeholders(v) {
        let (name, default) = match inner.split_once(':') {
            Some((n, d)) => (n.trim(), Some(d)),
            None => (inner.trim(), None),
        };
        if matches!(name, "env" | "file") {
            if default.is_none_or(|d| d.trim().is_empty()) {
                out.push(problem(
                    r,
                    format!("`${{{name}:...}}` names a {}", if name == "env" { "variable" } else { "file" }),
                    None,
                    Severity::Error,
                ));
            }
            continue;
        }
        if name.starts_with("random.") {
            if !matches!(name, "random.uuid" | "random.int" | "random.long" | "random.value")
                && !name.starts_with("random.int(")
            {
                out.push(problem(
                    r,
                    format!("`{name}` is not a random value: `random.uuid`, `random.int`, `random.int(a,b)`"),
                    None,
                    Severity::Error,
                ));
            }
            continue;
        }
        if default.is_some() {
            continue;
        }
        let path: Vec<String> = name.split('.').map(str::to_string).collect();
        let n = norm_path(&path);
        let known = meta.prop(&path).is_some()
            || entries.iter().any(|e| norm_path(&e.path) == n)
            || other_keys.iter().any(|k| norm_path(k) == n);
        if !known {
            out.push(problem(
                r,
                format!("`${{{name}}}` names no setting"),
                Some(format!("give a default: `${{{name}:value}}`")),
                Severity::Error,
            ));
        }
    }
}

// ------------------------------------------------------------ the editor

/// A completion of a key or a value.
#[derive(Debug, Clone)]
pub struct Item {
    pub label: String,
    pub insert: String,
    pub detail: String,
    pub doc: Option<String>,
    /// A key (property), a table (module) or a value (enum member).
    pub kind: u32,
}

fn key_name(k: &str, format: Format) -> String {
    match format {
        Format::Json => k.to_string(),
        _ => meta::rename(k, "Kebab"),
    }
}

fn prop_doc(p: &Prop) -> String {
    let mut s = String::new();
    if let Some(d) = &p.doc {
        s.push_str(d);
        s.push_str("\n\n");
    }
    s.push_str(&format!("`{}`: {}", p.ty, p.kind.describe()));
    if let Some(d) = &p.default {
        s.push_str(&format!("\n\nDefault: `{d}`"));
    } else if p.required {
        s.push_str("\n\nRequired");
    }
    if p.min.is_some() || p.max.is_some() {
        let lo = p.min.map_or(String::new(), |m| m.to_string());
        let hi = p.max.map_or(String::new(), |m| m.to_string());
        s.push_str(&format!("\n\nRange: `{lo}..{hi}`"));
    }
    if p.hidden {
        s.push_str("\n\nSecret: masked in `explain` and logs");
    }
    if p.fixed {
        s.push_str("\n\nFixed: a change needs a restart");
    }
    if let Some(d) = &p.deprecated {
        s.push_str(&format!("\n\nDeprecated{}", if d.is_empty() { String::new() } else { format!(": {d}") }));
    }
    s.push_str(&format!("\n\nEnvironment: `{}`  \nOption: `--{}`  \nDeclared in `{}`", p.env, p.kebab(), p.owner));
    s
}

/// Where the cursor is, in a configuration file: the table it is in, and
/// the key whose value it is on, if any.
struct Place {
    table: Vec<String>,
    value_of: Option<Vec<String>>,
    /// The key typed so far on the line, for formats that write whole
    /// paths (properties) or dotted keys.
    typed: Vec<String>,
}

fn place(text: &str, offset: usize, format: Format) -> Place {
    let offset = offset.min(text.len());
    let line_start = text[..offset].rfind('\n').map_or(0, |i| i + 1);
    let before = &text[line_start..offset];
    let split_path =
        |s: &str| -> Vec<String> { s.split('.').map(|k| k.trim().trim_matches('"').to_string()).collect() };
    match format {
        Format::Toml => {
            let mut table = Vec::new();
            for l in text[..line_start].lines() {
                let t = l.trim();
                if let Some(h) = t
                    .strip_prefix("[[")
                    .and_then(|h| h.split("]]").next())
                    .or_else(|| t.strip_prefix('[').and_then(|h| h.split(']').next()))
                {
                    table = split_path(h);
                }
            }
            let bt = before.trim_start();
            if let Some(h) = bt.strip_prefix('[') {
                let h = h.trim_start_matches('[');
                let mut typed = split_path(h);
                typed.pop();
                return Place { table: Vec::new(), value_of: None, typed };
            }
            if let Some(eq) = bt.find('=') {
                let mut p = table.clone();
                p.extend(split_path(bt[..eq].trim()));
                return Place { table, value_of: Some(p), typed: Vec::new() };
            }
            let mut typed = split_path(bt);
            typed.pop();
            Place { table, value_of: None, typed }
        }
        Format::Yaml => {
            let indent = before.len() - before.trim_start().len();
            let mut stack: Vec<(usize, String)> = Vec::new();
            for l in text[..line_start].lines() {
                let t = l.trim_start();
                if t.is_empty() || t.starts_with('#') || t.starts_with('-') {
                    continue;
                }
                let li = l.len() - t.len();
                while stack.last().is_some_and(|(i, _)| *i >= li) {
                    stack.pop();
                }
                if let Some(k) = t.strip_suffix(':').or_else(|| {
                    t.split_once(": ")
                        .filter(|(_, v)| v.trim().is_empty() || v.trim_start().starts_with('#'))
                        .map(|(k, _)| k)
                }) {
                    stack.push((li, k.trim().to_string()));
                }
            }
            while stack.last().is_some_and(|(i, _)| *i >= indent) {
                stack.pop();
            }
            let table: Vec<String> = stack.into_iter().flat_map(|(_, k)| split_path(&k)).collect();
            let bt = before.trim_start().trim_start_matches("- ");
            if let Some((k, _)) = bt.split_once(':') {
                let mut p = table.clone();
                p.extend(split_path(k));
                return Place { table, value_of: Some(p), typed: Vec::new() };
            }
            let mut typed = split_path(bt);
            typed.pop();
            Place { table, value_of: None, typed }
        }
        Format::Properties => {
            let bt = before.trim_start();
            if let Some(i) = bt.find(['=', ':']) {
                return Place { table: Vec::new(), value_of: Some(split_path(bt[..i].trim())), typed: Vec::new() };
            }
            let mut typed = split_path(bt);
            typed.pop();
            Place { table: Vec::new(), value_of: None, typed }
        }
        Format::Json => {
            // The keys of the objects the cursor is inside.
            let mut stack: Vec<Option<String>> = Vec::new();
            let mut last_key: Option<String> = None;
            let b = &text[..offset];
            let mut i = 0;
            let bytes = b.as_bytes();
            while i < bytes.len() {
                match bytes[i] {
                    b'"' => {
                        let (s, n, _) = files_quoted(&b[i..]);
                        let after = b[i + n..].trim_start();
                        if after.starts_with(':') {
                            last_key = Some(s);
                        }
                        i += n.max(1);
                        continue;
                    }
                    b'{' => stack.push(last_key.take()),
                    b'[' => stack.push(None),
                    b'}' | b']' => {
                        stack.pop();
                    }
                    b',' => last_key = None,
                    _ => {}
                }
                i += 1;
            }
            let table: Vec<String> = stack.into_iter().flatten().collect();
            let value_of = last_key.map(|k| {
                let mut p = table.clone();
                p.push(k);
                p
            });
            Place { table, value_of, typed: Vec::new() }
        }
    }
}

fn files_quoted(s: &str) -> (String, usize, bool) {
    let mut out = String::new();
    let mut esc = false;
    for (i, c) in s.char_indices().skip(1) {
        if esc {
            out.push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == '"' {
            return (out, i + 1, true);
        } else {
            out.push(c);
        }
    }
    (out, s.len(), false)
}

/// What to complete at `offset`.
pub fn complete(meta: &Meta, text: &str, offset: usize, format: Format) -> Vec<Item> {
    let at = place(text, offset, format);
    if let Some(path) = &at.value_of {
        let mut out = Vec::new();
        if norm_path(path).first().is_some_and(|k| k == "dovy") {
            return out;
        }
        let Some(p) = meta.prop(path).or_else(|| meta.renamed(path)) else { return out };
        let quote = |s: &str| match format {
            Format::Toml | Format::Json => format!("\"{s}\""),
            _ => s.to_string(),
        };
        match &p.kind {
            Kind::Enum(vs) => {
                for v in vs {
                    out.push(Item { label: v.clone(), insert: quote(v), detail: p.ty.clone(), doc: None, kind: 20 });
                }
            }
            Kind::Bool => {
                for v in ["true", "false"] {
                    out.push(Item { label: v.into(), insert: v.into(), detail: "Bool".into(), doc: None, kind: 12 });
                }
            }
            Kind::Duration => {
                for v in ["30s", "5min", "1h", "250ms"] {
                    out.push(Item {
                        label: v.into(),
                        insert: quote(v),
                        detail: "Duration".into(),
                        doc: None,
                        kind: 12,
                    });
                }
            }
            _ => {}
        }
        if let Some(d) = &p.default
            && !matches!(p.kind, Kind::Enum(_) | Kind::Bool)
        {
            out.push(Item {
                label: d.to_string(),
                insert: d.to_string(),
                detail: "the default".into(),
                doc: None,
                kind: 12,
            });
        }
        if p.hidden {
            out.push(Item {
                label: format!("${{env:{}}}", p.env),
                insert: quote(&format!("${{env:{}}}", p.env)),
                detail: "read the secret from the environment".into(),
                doc: None,
                kind: 15,
            });
        }
        return out;
    }
    let mut table = at.table.clone();
    table.extend(at.typed.iter().filter(|k| !k.is_empty()).cloned());
    let in_header = format == Format::Toml
        && text[..offset.min(text.len())].rsplit('\n').next().is_some_and(|l| l.trim_start().starts_with('['));
    let mut out = Vec::new();
    for (name, prop, group) in meta.children(&table) {
        let key = key_name(&name, format);
        match (prop, group) {
            (Some(p), _) if !in_header => {
                let insert = match format {
                    Format::Toml => format!("{key} = "),
                    Format::Yaml => format!("{key}: "),
                    Format::Properties => format!("{key}="),
                    Format::Json => format!("\"{key}\": "),
                };
                out.push(Item { label: key, insert, detail: p.ty.clone(), doc: Some(prop_doc(p)), kind: 10 });
            }
            (None, _) => {
                let g = group;
                let insert = match format {
                    Format::Yaml => format!("{key}:\n"),
                    Format::Json => format!("\"{key}\": {{"),
                    _ => key.clone(),
                };
                out.push(Item {
                    label: key,
                    insert,
                    detail: g.map_or("table".into(), |g| g.ty.clone()),
                    doc: g.and_then(|g| g.doc.clone()),
                    kind: 9,
                });
            }
            _ => {}
        }
    }
    if table.is_empty() && !in_header {
        let insert = match format {
            Format::Toml => "dovy.import = [".to_string(),
            Format::Yaml => "dovy:\n  import:\n".to_string(),
            Format::Properties => "dovy.import=".to_string(),
            Format::Json => "\"dovy\": {".to_string(),
        };
        out.push(Item {
            label: "dovy.import".into(),
            insert,
            detail: "files read after this one".into(),
            doc: Some(
                "Other configuration files, relative to this one; a name starting with `?` may be missing.".into(),
            ),
            kind: 9,
        });
    }
    out
}

/// The entry whose key is at `offset`.
pub fn entry_at(text: &str, offset: usize, format: Format) -> Option<Entry> {
    let read = files::read(text, format);
    let o = TextSize::from(offset as u32);
    read.entries.into_iter().find(|e| {
        e.key_range.contains_inclusive(o) || e.value.range.contains_inclusive(o) && e.value.kind != VKind::Table
    })
}

/// The hover text of the key at `offset`.
pub fn hover(meta: &Meta, text: &str, offset: usize, format: Format) -> Option<(String, TextRange)> {
    let e = entry_at(text, offset, format)?;
    if let Some(p) = meta.prop(&e.path).or_else(|| meta.renamed(&e.path)) {
        return Some((format!("**{}**\n\n{}", p.kebab(), prop_doc(p)), e.key_range));
    }
    let g = meta.group(&e.path)?;
    let mut s = format!("**{}**: `{}`", e.path.join("."), g.ty);
    if let Some(d) = &g.doc {
        s.push_str(&format!("\n\n{d}"));
    }
    Some((s, e.key_range))
}

/// Where the field of the key at `offset` is declared.
pub fn definition(meta: &Meta, text: &str, offset: usize, format: Format) -> Option<(usize, TextRange)> {
    let e = entry_at(text, offset, format)?;
    meta.prop(&e.path)
        .or_else(|| meta.renamed(&e.path))
        .and_then(|p| p.def)
        .or_else(|| meta.group(&e.path).and_then(|g| g.def))
}

/// The keys every configuration file of a project sets.
pub fn keys_of(files: &[(PathBuf, String)]) -> Known {
    let mut out = Vec::new();
    for (path, text) in files {
        if let Some(f) = Format::of(path) {
            out.extend(files::read(text, f).entries.into_iter().map(|e| e.path));
        }
    }
    out
}

/// The problems of every configuration file of the project at `root`,
/// for `dovy check` and builds: each file with its text and problems.
pub fn check_project(meta: &Meta, root: &Path) -> Vec<(PathBuf, String, Vec<Problem>)> {
    let texts: Vec<(PathBuf, String)> =
        project_files(root).into_iter().filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t))).collect();
    let known = keys_of(&texts);
    let mut out = Vec::new();
    // One name in two formats.
    for (i, (p, _)) in texts.iter().enumerate() {
        let stem = p.file_stem();
        if let Some((q, _)) = texts[..i].iter().find(|(q, _)| q.file_stem() == stem) {
            let msg = format!(
                "{} and {} are the same configuration in two formats",
                q.file_name().unwrap_or_default().to_string_lossy(),
                p.file_name().unwrap_or_default().to_string_lossy()
            );
            out.push((
                p.clone(),
                texts[i].1.clone(),
                vec![problem(TextRange::empty(0.into()), msg, Some("keep one of them".into()), Severity::Error)],
            ));
        }
    }
    if meta.is_empty() {
        return out;
    }
    for (p, t) in &texts {
        let Some(f) = Format::of(p) else { continue };
        let probs = check(meta, t, f, &known);
        if !probs.is_empty() {
            out.push((p.clone(), t.clone(), probs));
        }
    }
    out
}

// ---------------------------------------------------------- dovy config

#[derive(clap::Subcommand, Debug)]
pub enum ConfigAction {
    /// Print every setting of the program's configuration types as JSON:
    /// its key, type, default, documentation, environment variable and
    /// option.
    Metadata {
        /// A directory inside the project.
        path: Option<PathBuf>,
    },
    /// Write a JSON Schema of the configuration files to
    /// `target/config/app.schema.json`, for editors without the plugin.
    Schema {
        path: Option<PathBuf>,
        /// Print it instead of writing it.
        #[arg(long)]
        print: bool,
    },
}

/// The metadata of the project at or above `path`, and its root.
pub fn project_meta(path: Option<&Path>) -> Result<(Meta, PathBuf, Vec<String>), String> {
    let unit =
        crate::project::load(path, crate::targets::host_triple(), &std::env::temp_dir(), &crate::deps_options())?;
    let root = unit.root.clone().ok_or("`dovy config` works on a project: no `dovy.toml` was found")?;
    let parses: Vec<_> = unit.files.iter().map(|f| f.parse()).collect();
    let packages: Vec<&str> = unit.files.iter().map(|f| f.package.as_str()).collect();
    let (hir, diags) = dovy_hir::check_view(
        &parses,
        &packages,
        &unit.file_scope,
        &unit.scopes,
        None,
        unit.library || unit.package_only,
    );
    if !diags.is_empty() {
        return Err(format!("the program has {} error(s): `dovy check` shows them", diags.len()));
    }
    let srcs: Vec<meta::Source> = parses.iter().map(|p| meta::Source { root: p.syntax() }).collect();
    let names = unit.files.iter().map(|f| f.display.clone()).collect();
    Ok((meta::collect(&hir, &srcs), root, names))
}

pub fn run(action: &ConfigAction) -> Result<(), String> {
    match action {
        ConfigAction::Metadata { path } => {
            let (meta, _, names) = project_meta(path.as_deref())?;
            println!("{}", serde_json::to_string_pretty(&meta.to_json(&names)).unwrap());
            Ok(())
        }
        ConfigAction::Schema { path, print } => {
            let (meta, root, _) = project_meta(path.as_deref())?;
            let text = serde_json::to_string_pretty(&meta.schema()).unwrap();
            if *print {
                println!("{text}");
                return Ok(());
            }
            let dir = root.join("target").join("config");
            std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
            let file = dir.join("app.schema.json");
            std::fs::write(&file, text + "\n").map_err(|e| format!("cannot write {}: {e}", file.display()))?;
            println!("wrote {}", file.strip_prefix(&root).unwrap_or(&file).display());
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use meta::{Group, Prop};

    fn prop(path: &str, kind: Kind) -> Prop {
        Prop {
            path: path.split('.').map(str::to_string).collect(),
            kind,
            ty: "T".into(),
            default: None,
            doc: None,
            hidden: false,
            required: false,
            min: Some(1),
            max: Some(500),
            renamed: vec![vec!["pool".into(), "max-idle".into()]],
            deprecated: None,
            fixed: false,
            env: "APP_X".into(),
            owner: "AppConfig".into(),
            def: None,
        }
    }

    fn meta() -> Meta {
        let mut m = Meta::default();
        m.props.push(prop("port", Kind::Int));
        m.props.push(prop("pool.maxSize", Kind::Int));
        m.props.push(prop("pool.minIdle", Kind::Int));
        m.props.push(prop("mode", Kind::Enum(vec!["Normal".into(), "ReadOnly".into()])));
        m.props.push(prop("labels", Kind::Map(Box::new(Kind::Str))));
        m.groups.push(Group { path: vec!["pool".into()], ty: "PoolConfig".into(), doc: None, def: None });
        m
    }

    fn messages(text: &str, f: Format) -> Vec<String> {
        check(&meta(), text, f, &Vec::new()).into_iter().map(|p| p.message).collect()
    }

    #[test]
    fn toml_problems() {
        let m = messages(
            "port = \"x\"\nmode = \"Fast\"\nlabels.a = \"b\"\n[pool]\nmax-sise = 3\nmax_size = 900\nmax-idle = 2\nport = \"${nope}\"\n",
            Format::Toml,
        );
        assert!(m.iter().any(|x| x == "expected a whole number, found a string"), "{m:?}");
        assert!(m.iter().any(|x| x.starts_with("expected one of `Normal`")), "{m:?}");
        assert!(m.iter().any(|x| x == "no setting `pool.max-sise` in the program's configuration types"), "{m:?}");
        assert!(m.iter().any(|x| x == "must be at most 500"), "{m:?}");
        assert!(m.iter().any(|x| x.starts_with("`pool.max-idle` was renamed")), "{m:?}");
        assert!(m.iter().any(|x| x == "`${nope}` names no setting"), "{m:?}");
        assert!(!m.iter().any(|x| x.contains("labels")), "{m:?}");
    }

    #[test]
    fn yaml_and_completion() {
        let m = messages("pool:\n  max-size: big\n  nope: 1\nmode: read-only\n", Format::Yaml);
        assert_eq!(
            m,
            vec!["expected a whole number, found `big`", "no setting `pool.nope` in the program's configuration types"]
        );
        let items = complete(&meta(), "pool:\n  ", 8, Format::Yaml);
        let labels: Vec<_> = items.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels, ["max-size", "min-idle"]);
        let items = complete(&meta(), "[pool]\nmode = ", 14, Format::Toml);
        assert!(items.is_empty());
        let items = complete(&meta(), "mode = ", 7, Format::Toml);
        let labels: Vec<_> = items.iter().map(|i| i.insert.as_str()).collect();
        assert_eq!(labels, ["\"Normal\"", "\"ReadOnly\""]);
        let items = complete(&meta(), "pool.m", 6, Format::Properties);
        assert_eq!(items.len(), 2);
    }
}
