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
    /// A quick fix: its title, and the text that replaces a range.
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone)]
pub struct Fix {
    pub title: String,
    pub range: TextRange,
    pub text: String,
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

/// A size in bytes as `memory.ByteSize.parse` reads it: `4096`, `512KB`,
/// `10 MiB`, `1.5GB`.
fn parse_byte_size(t: &str) -> bool {
    let t = t.trim();
    let digits = t.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '_')).unwrap_or(t.len());
    if digits == 0 {
        return false;
    }
    let number = t[..digits].replace('_', "");
    let unit = t[digits..].trim().to_ascii_lowercase();
    let scale: f64 = match unit.as_str() {
        "" | "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        "pb" => 1e15,
        "kib" => 1024.0,
        "mib" => 1024.0 * 1024.0,
        "gib" => 1024.0 * 1024.0 * 1024.0,
        "tib" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        "pib" => 1024.0 * 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return false,
    };
    if number.parse::<i64>().is_ok() {
        return true;
    }
    // A fraction is a size when it is a whole number of bytes.
    number.parse::<f64>().is_ok_and(|x| (x * scale).fract() == 0.0)
}

/// `2026-12-09`, a day that exists.
fn parse_date(t: &str) -> bool {
    let b = t.as_bytes();
    if b.len() != 10 || !t.is_ascii() || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    let num = |s: &str| s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse::<u32>().ok()).flatten();
    let (Some(y), Some(m), Some(d)) = (num(&t[..4]), num(&t[5..7]), num(&t[8..])) else { return false };
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    d >= 1 && d <= days
}

/// `2026-12-09T10:15:30Z`, `2026-12-09T11:15:30.5+01:00`.
fn parse_instant(t: &str) -> bool {
    let t = t.trim();
    if !t.is_ascii() || t.len() < 20 {
        return false;
    }
    let local = if t.ends_with(['Z', 'z']) {
        &t[..t.len() - 1]
    } else {
        let (head, off) = t.split_at(t.len() - 6);
        let o = off.as_bytes();
        let two = |s: &str| s.parse::<u32>().ok().filter(|_| s.bytes().all(|c| c.is_ascii_digit()));
        let ok = (o[0] == b'+' || o[0] == b'-')
            && o[3] == b':'
            && two(&off[1..3]).is_some_and(|h| h <= 23)
            && two(&off[4..]).is_some_and(|m| m <= 59);
        if !ok {
            return false;
        }
        head
    };
    if local.len() < 16 || !parse_date(&local[..10]) || !matches!(local.as_bytes()[10], b'T' | b't' | b' ') {
        return false;
    }
    let time = &local[11..];
    let (clock, fraction) = time.split_once('.').map_or((time, None), |(c, f)| (c, Some(f)));
    if fraction.is_some_and(|f| f.is_empty() || !f.bytes().all(|c| c.is_ascii_digit())) {
        return false;
    }
    let parts: Vec<&str> = clock.split(':').collect();
    if !(2..=3).contains(&parts.len()) || parts.iter().any(|p| p.len() != 2 || !p.bytes().all(|c| c.is_ascii_digit())) {
        return false;
    }
    let n: Vec<u32> = parts.iter().map(|p| p.parse().unwrap_or(99)).collect();
    n[0] <= 23 && n[1] <= 59 && n.get(2).is_none_or(|s| *s <= 59)
}

/// An `http` or `https` URL with a host, as `http.Url.parse` reads it.
fn parse_url(t: &str) -> bool {
    let Some((scheme, rest)) = t.split_once("://") else { return false };
    let scheme = scheme.to_ascii_lowercase();
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    (scheme == "http" || scheme == "https") && !host.is_empty()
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
        Kind::Duration | Kind::ByteSize | Kind::Date | Kind::Instant | Kind::Url => {
            let text = matches!(v.kind, VKind::Str | VKind::Plain);
            let ok = match kind {
                Kind::Duration => (text || v.kind == VKind::Int) && parse_duration(&v.text),
                Kind::ByteSize => (text || v.kind == VKind::Int) && parse_byte_size(&v.text),
                Kind::Date => text && parse_date(&v.text),
                Kind::Instant => text && parse_instant(&v.text),
                _ => text && parse_url(&v.text),
            };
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
        Kind::Enum(_, holding) if v.kind == VKind::Table && !holding.is_empty() => {}
        Kind::Enum(_, holding)
            if matches!(v.kind, VKind::Str | VKind::Plain) && holding.iter().any(|n| norm(n) == norm(&v.text)) =>
        {
            out.push(problem(
                v.range,
                format!("`{}` holds values: it is written as a table of one key, `{}`", v.text, v.text),
                None,
                Severity::Error,
            ));
        }
        Kind::Enum(names, _) => {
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
    Problem { range, message, help, severity, fix: None }
}

fn with_fix(mut p: Problem, title: String, range: TextRange, text: String) -> Problem {
    p.fix = Some(Fix { title, range, text });
    p
}

/// `name` written in the style of `written`: kebab, snake, screaming snake
/// or as it is.
fn styled(name: &str, written: &str) -> String {
    if written.contains('-') {
        meta::rename(name, "Kebab")
    } else if written.contains('_') && written.chars().any(|c| c.is_ascii_lowercase()) {
        meta::rename(name, "Snake")
    } else if written.contains('_') || written.len() > 1 && written.chars().all(|c| !c.is_ascii_lowercase()) {
        meta::rename(name, "ScreamingSnake")
    } else if written.chars().any(|c| c.is_ascii_uppercase()) {
        name.to_string()
    } else {
        // One lowercase word: the recommended kebab case.
        meta::rename(name, "Kebab")
    }
}

/// A string value in a file: quoted unless it was written bare.
fn quoted_like(v: &Value, text: &str) -> String {
    if v.kind == VKind::Plain && u32::from(v.range.len()) as usize == v.text.len() {
        text.to_string()
    } else {
        format!("\"{text}\"")
    }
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
                && !meta.above(&e.path).is_some_and(|p| holds_items(&p.kind))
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

/// The switches of the program's annotations (13.6) in `config/` of the
/// project at `root`: `[annotations]` of the base files, then of the files
/// of each profile of the build, the last one winning.
pub fn switches(root: &Path) -> Result<Vec<dovy_hir::switches::Switch>, String> {
    let all = all_switches(root)?;
    let profile = dovy_hir::inject::profile().unwrap_or_default();
    let layers = std::iter::once("").chain(profile.split(',').map(str::trim).filter(|p| !p.is_empty()));
    Ok(layers.flat_map(|layer| all.iter().filter(move |s| s.profile == layer)).cloned().collect())
}

/// The same for every profile, the base files first.
pub fn all_switches(root: &Path) -> Result<Vec<dovy_hir::switches::Switch>, String> {
    let mut out = Vec::new();
    for path in &project_files(root) {
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        // `app.dev.toml` is of the profile `dev`.
        let profile = stem.split_once('.').map_or("", |(_, p)| p);
        let Some(format) = Format::of(path) else { continue };
        // A file that cannot be read is reported when it is used.
        let Ok(text) = std::fs::read_to_string(path) else { continue };
        let file = format!("config/{}", path.file_name().unwrap_or_default().to_string_lossy());
        for e in files::read(&text, format).entries {
            if e.path.len() < 2 || e.path[0] != "annotations" || e.value.kind == VKind::Table {
                continue;
            }
            let name = e.path[1..].join(".");
            let on = match e.value.text.as_str() {
                "true" => true,
                "false" => false,
                _ => return Err(format!("{file}: `[annotations]` sets `{name}` to `true` or `false`")),
            };
            out.push(dovy_hir::switches::Switch { name, on, file: file.clone(), profile: profile.to_string() });
        }
    }
    out.sort_by(|a, b| a.profile.cmp(&b.profile));
    Ok(out)
}

/// Whether a file may write the setting as several tables: the items of a
/// list, whose keys are then written once for each.
fn holds_items(kind: &Kind) -> bool {
    match kind {
        Kind::List(_) | Kind::Other => true,
        Kind::Map(k) => holds_items(k),
        Kind::Enum(_, holding) => !holding.is_empty(),
        _ => false,
    }
}

/// An entry of the map `p`, a key of the items of the list `p` or of its
/// variant that holds values.
fn check_inside(p: &Prop, e: &Entry, out: &mut Vec<Problem>) {
    let mut kind = &p.kind;
    let mut rest = &e.path[p.path.len()..];
    loop {
        match kind {
            Kind::List(k) => kind = k,
            Kind::Map(k) => {
                rest = &rest[1..];
                if rest.is_empty() {
                    if e.value.kind != VKind::Table {
                        check_value(k, &e.value, None, out);
                    }
                    break;
                }
                if !matches!(**k, Kind::List(_) | Kind::Map(_) | Kind::Enum(..)) {
                    break;
                }
                kind = k;
            }
            Kind::Enum(_, holding) if !holding.is_empty() => {
                if !holding.iter().any(|n| norm(n) == norm(&rest[0])) {
                    if rest.len() == 1 {
                        let known = holding.iter().map(|s| format!("`{s}`")).collect::<Vec<_>>().join(", ");
                        out.push(problem(
                            e.key_range,
                            format!("`{}` has no variant `{}` that holds values: {known}", p.kebab(), rest[0]),
                            None,
                            Severity::Error,
                        ));
                    }
                    return;
                }
                break;
            }
            Kind::Other => break,
            _ => {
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
        }
    }
    warn_plain(p, e, out);
}

/// A secret written in plain text: the setting `p`, or a part of it.
fn warn_plain(p: &Prop, e: &Entry, out: &mut Vec<Problem>) {
    if !p.hides(&e.path) {
        return;
    }
    let inside = &e.path[p.path.len()..];
    let name = std::iter::once(p.kebab()).chain(inside.iter().cloned()).collect::<Vec<_>>().join(".");
    let env = std::iter::once(p.env.clone())
        .chain(inside.iter().map(|k| meta::rename(k, "ScreamingSnake").replace(['-', '.'], "_")))
        .collect::<Vec<_>>()
        .join("_");
    let values = match &e.value.kind {
        VKind::Array(items) => &items[..],
        _ => std::slice::from_ref(&e.value),
    };
    for v in values {
        if !matches!(v.kind, VKind::Str | VKind::Plain) || v.text.is_empty() || v.text.contains("${") {
            continue;
        }
        let pr = problem(
            v.range,
            format!("`{name}` is a secret (`@Hidden`), written here in plain text"),
            Some(format!(
                "read it from the environment or a file: \"${{env:{env}}}\" or \"${{file:/run/secrets/{name}}}\""
            )),
            Severity::Warning,
        );
        let text = quoted_like(v, &format!("${{env:{env}}}"));
        out.push(with_fix(pr, format!("Read it from `{env}`"), v.range, text));
    }
}

fn check_entry(meta: &Meta, e: &Entry, ignored: &dyn Fn(&[String]) -> bool, out: &mut Vec<Problem>) {
    if ignored(&e.path) {
        return;
    }
    // The switches of annotations are the compiler's (13.6), which checks
    // their names, unless the program has a setting of that name.
    if e.path.first().is_some_and(|k| k == "annotations") && meta.prop(&e.path[..1]).is_none() {
        return;
    }
    // The databases that `@Published(to = [...])` may name, which the compiler
    // checks too, unless the program has settings there.
    if e.path.first().is_some_and(|k| norm(k) == "subscribers")
        && !meta.props.iter().any(|p| p.path.first().is_some_and(|k| norm(k) == "subscribers"))
    {
        return;
    }
    if let Some(p) = meta.prop(&e.path) {
        let holds = match &p.kind {
            Kind::Map(_) | Kind::Other => true,
            Kind::Enum(_, holding) => !holding.is_empty(),
            _ => false,
        };
        if e.value.kind == VKind::Table && !holds {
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
        warn_plain(p, e, out);
        return;
    }
    if let Some(p) = meta.renamed(&e.path) {
        let pr = problem(
            e.key_range,
            format!("`{}` was renamed `{}`", e.path.join("."), p.kebab()),
            Some(format!("write `{}`; the old key is still read", p.kebab())),
            Severity::Warning,
        );
        // The same table: only the last key changes.
        let same_table = e.path.len() == p.path.len()
            && norm_path(&e.path[..e.path.len() - 1]) == norm_path(&p.path[..p.path.len() - 1]);
        let last = e.path.last().cloned().unwrap_or_default();
        out.push(if same_table {
            let new = styled(p.path.last().unwrap(), &last);
            with_fix(pr, format!("Write `{new}`"), e.key_range, new)
        } else {
            pr
        });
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
    if let Some(p) = meta.above(&e.path) {
        check_inside(p, e, out);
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
    let suggestion = suggest(meta, &e.path);
    let help = suggestion.as_ref().map(|s| format!("did you mean `{s}`?"));
    let pr = problem(
        e.key_range,
        format!("no setting `{}` in the program's configuration types", e.path.join(".")),
        help,
        Severity::Error,
    );
    out.push(match suggestion {
        Some(sug) => {
            let new = styled(&meta::rename_back(&sug), e.path.last().map_or("", String::as_str));
            with_fix(pr, format!("Change to `{new}`"), e.key_range, new)
        }
        None => pr,
    });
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
            Kind::Enum(vs, holding) => {
                for v in vs.iter().filter(|v| !holding.contains(v)) {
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
            Kind::ByteSize => {
                for v in ["64KiB", "1MiB", "10MB", "1GiB"] {
                    out.push(Item {
                        label: v.into(),
                        insert: quote(v),
                        detail: "ByteSize".into(),
                        doc: None,
                        kind: 12,
                    });
                }
            }
            _ => {}
        }
        if let Some(d) = &p.default
            && !matches!(p.kind, Kind::Enum(..) | Kind::Bool)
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

/// Where each file of a project sets `path`, in read order, with the
/// value as written: the lines hover shows under a setting.
pub fn set_in(meta: &Meta, files: &[(PathBuf, String)], path: &[String]) -> String {
    let n = norm_path(path);
    let mut lines = Vec::new();
    for (p, text) in files {
        let Some(f) = Format::of(p) else { continue };
        for e in files::read(text, f).entries {
            if norm_path(&e.path) == n && !matches!(e.value.kind, VKind::Table) {
                let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                let profile = name.split('.').nth(1).filter(|_| name.matches('.').count() > 1);
                let shown = if e.value.text.chars().count() > 60 {
                    format!("{}…", e.value.text.chars().take(57).collect::<String>())
                } else {
                    e.value.text.clone()
                };
                let shown = match meta.prop(path) {
                    Some(p) if p.hidden => "(hidden)".to_string(),
                    _ => shown,
                };
                lines.push(match profile {
                    Some(pr) => format!("- profile `{pr}` (`{name}`): `{shown}`"),
                    None => format!("- `{name}`: `{shown}`"),
                });
            }
        }
    }
    let mut out = String::new();
    if lines.is_empty() {
        out.push_str("Not set in any configuration file.");
    } else {
        out.push_str("Set in:\n");
        out.push_str(&lines.join("\n"));
    }
    if let Some(p) = meta.prop(path) {
        out.push_str(&format!("\n\nThe environment variable `{}` wins over every file.", p.env));
    }
    out
}

/// Hover on a key, with the value each profile gives it.
pub fn hover_in(
    meta: &Meta,
    files: &[(PathBuf, String)],
    text: &str,
    offset: usize,
    format: Format,
) -> Option<(String, TextRange)> {
    let (mut s, r) = hover(meta, text, offset, format)?;
    let e = entry_at(text, offset, format)?;
    if meta.prop(&e.path).is_some() {
        s.push_str("\n\n");
        s.push_str(&set_in(meta, files, &e.path));
    }
    Some((s, r))
}

/// The setting or group the key at `offset` names: its path.
pub fn path_at(meta: &Meta, text: &str, offset: usize, format: Format) -> Option<Vec<String>> {
    let e = entry_at(text, offset, format)?;
    let p = meta.prop(&e.path).or_else(|| meta.renamed(&e.path));
    match p {
        Some(p) => Some(p.path.clone()),
        None => meta.group(&e.path).map(|g| g.path.clone()),
    }
}

/// The key at `offset` when renaming it renames a field: its range, the
/// text written there and the field.
pub fn renamable_at(
    meta: &Meta,
    text: &str,
    offset: usize,
    format: Format,
) -> Option<(TextRange, String, (dovy_hir::AdtId, usize))> {
    let e = entry_at(text, offset, format)?;
    let (field, follows) = match meta.prop(&e.path) {
        Some(p) => (p.field?, p.follows_name),
        None => {
            let g = meta.group(&e.path)?;
            (g.field?, g.follows_name)
        }
    };
    if !follows {
        return None;
    }
    let written = text[std::ops::Range::<usize>::from(e.key_range)].to_string();
    Some((e.key_range, written, field))
}

/// The problems of a file that carry a fix, as code actions: those whose
/// range meets `range`.
pub fn fixes_in(problems: &[Problem], range: TextRange) -> Vec<(&Problem, &Fix)> {
    problems
        .iter()
        .filter(|p| p.range.start() <= range.end() && range.start() <= p.range.end())
        .filter_map(|p| p.fix.as_ref().map(|f| (p, f)))
        .collect()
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

/// The configuration files of a project ordered as they are read: each
/// base file (`app.toml`) before its profiles' files (`app.prod.toml`).
pub fn read_order(files: &mut [(PathBuf, String)]) {
    files.sort_by_key(|(p, _)| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        (stem.split('.').next().unwrap_or("").to_string(), stem.matches('.').count(), stem)
    });
}

fn sets(text: &str, format: Format) -> Vec<Vec<String>> {
    files::read(text, format).entries.into_iter().map(|e| norm_path(&e.path)).collect()
}

/// A line that sets `p` from its environment variable, in `format`.
fn setting_line(p: &Prop, format: Format) -> Option<String> {
    let key = p.kebab();
    let v = format!("${{env:{}}}", p.env);
    Some(match format {
        Format::Toml => format!("{key} = \"{v}\"\n"),
        Format::Yaml => format!("{key}: \"{v}\"\n"),
        Format::Properties => format!("{key}={v}\n"),
        Format::Json => return None,
    })
}

/// The problems of each file of a project, in the order given: those of
/// the file itself, and the required settings that neither the file nor
/// its base file set (a warning, since an environment variable may give
/// them). The settings of a type of the standard library count when a file
/// has their table: a program that imports `sql` need not read
/// `[datasource]`.
pub fn project_problems(meta: &Meta, files: &[(PathBuf, String)]) -> Vec<Vec<Problem>> {
    let known = keys_of(files);
    let table = |path: &[String]| path.first().map(|k| norm(k));
    let counts = |p: &Prop| !p.library || known.iter().any(|k| table(k) == table(&p.path));
    let checked = meta.props.iter().any(counts);
    let mut out = Vec::new();
    for (path, text) in files {
        let Some(format) = Format::of(path) else {
            out.push(Vec::new());
            continue;
        };
        let mut problems = if checked { check(meta, text, format, &known) } else { Vec::new() };
        let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let base_name = stem.split('.').next().unwrap_or("").to_string();
        let is_base = !stem.contains('.');
        let profiles: Vec<&(PathBuf, String)> = files
            .iter()
            .filter(|(q, _)| q.file_stem().is_some_and(|s| s.to_string_lossy().starts_with(&format!("{base_name}."))))
            .collect();
        // A base file with profiles is checked through each profile's file.
        if !(is_base && !profiles.is_empty()) {
            let mut have = sets(text, format);
            if !is_base
                && let Some((bp, bt)) = files.iter().find(|(q, _)| q.file_stem().is_some_and(|s| *s == *base_name))
                && let Some(bf) = Format::of(bp)
            {
                have.extend(sets(bt, bf));
            }
            for p in meta.props.iter().filter(|p| p.required && counts(p)) {
                let n = norm_path(&p.path);
                if have.contains(&n) {
                    continue;
                }
                let at = TextRange::empty(0.into());
                let pr = problem(
                    at,
                    format!("`{}` is required, and no configuration file of this profile sets it", p.kebab()),
                    Some(format!("it must then come from the environment variable `{}`", p.env)),
                    Severity::Warning,
                );
                problems.push(match setting_line(p, format) {
                    Some(line) => with_fix(pr, format!("Add `{}`", p.kebab()), at, line),
                    None => pr,
                });
            }
        }
        out.push(problems);
    }
    out
}

/// Where each configuration file sets the key `path`: file, text and the
/// range of the key, for every file given.
pub fn key_uses(files: &[(PathBuf, String)], path: &[String]) -> Vec<(PathBuf, String, TextRange)> {
    let n = norm_path(path);
    let mut out = Vec::new();
    for (p, text) in files {
        let Some(f) = Format::of(p) else { continue };
        for e in files::read(text, f).entries {
            if norm_path(&e.path) == n {
                out.push((p.clone(), text.clone(), e.key_range));
            }
        }
    }
    out
}

/// The edits that rename the last key of `path` to follow a field renamed
/// `new`, in the style each file writes it.
pub fn rename_edits(
    files: &[(PathBuf, String)],
    path: &[String],
    new: &str,
) -> Vec<(PathBuf, String, TextRange, String)> {
    key_uses(files, path)
        .into_iter()
        .map(|(p, text, r)| {
            let written = text[std::ops::Range::<usize>::from(r)].trim_matches('"').to_string();
            let replaced = styled(new, &written);
            (p, text, r, replaced)
        })
        .collect()
}

/// The problems of every configuration file of the project at `root`,
/// for `dovy check` and builds: each file with its text and problems.
pub fn check_project(meta: &Meta, root: &Path) -> Vec<(PathBuf, String, Vec<Problem>)> {
    let mut texts: Vec<(PathBuf, String)> =
        project_files(root).into_iter().filter_map(|p| std::fs::read_to_string(&p).ok().map(|t| (p, t))).collect();
    read_order(&mut texts);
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
    for ((p, t), probs) in texts.iter().zip(project_problems(meta, &texts)) {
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
    let srcs: Vec<meta::Source> = parses
        .iter()
        .enumerate()
        .map(|(i, p)| meta::Source {
            root: p.syntax(),
            library: unit.files.get(i).is_some_and(|f| f.display.starts_with("<std>/")),
        })
        .collect();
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
            println!("wrote target/config/app.schema.json");
            Ok(())
        }
    }
}

/// The databases the project's configuration lists under `subscribers`
/// (`[subscribers.billing]`, `subscribers.billing.password = ...`): those
/// a `@Published(to = [...])` of the program may name.
pub fn listed_subscribers(root: &Path) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in project_files(root) {
        let Some(format) = Format::of(&p) else { continue };
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        for e in files::read(&text, format).entries {
            let path = norm_path(&e.path);
            if path.len() >= 2 && path[0] == "subscribers" && !out.contains(&path[1]) {
                out.push(path[1].clone());
            }
        }
    }
    out
}

/// A `@Published(to = [...])` that names a database the configuration
/// does not list: the owner lists each database it publishes to, with the
/// password it authenticates with, before an annotation may name it.
pub fn unlisted_subscribers(
    published: &[(String, String, i64, Vec<String>, TextRange)],
    listed: &[String],
) -> Vec<Problem> {
    let mut out = Vec::new();
    for (ty, name, version, to, range) in published {
        for n in to {
            if listed.iter().any(|l| norm(l) == norm(n)) {
                continue;
            }
            let near = listed.iter().min_by_key(|l| edit_distance(l, n)).filter(|l| edit_distance(l, n) <= 2);
            let help = match near {
                Some(l) => format!(
                    "did you mean `{l}`? Otherwise add `[subscribers.{n}]` with `password = \"${{env:...}}\"` to config/app.toml"
                ),
                None => format!("add `[subscribers.{n}]` with `password = \"${{env:...}}\"` to config/app.toml"),
            };
            out.push(problem(
                *range,
                format!(
                    "`{ty}` publishes `{name}` version {version} to `{n}`, a database the configuration does not list"
                ),
                Some(help),
                Severity::Error,
            ));
        }
    }
    out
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
            hidden_in: Vec::new(),
            required: false,
            min: Some(1),
            max: Some(500),
            renamed: vec![vec!["pool".into(), "max-idle".into()]],
            deprecated: None,
            fixed: false,
            env: "APP_X".into(),
            owner: "AppConfig".into(),
            def: None,
            field: None,
            follows_name: true,
            library: false,
        }
    }

    fn meta() -> Meta {
        let mut m = Meta::default();
        m.props.push(prop("port", Kind::Int));
        m.props.push(prop("pool.maxSize", Kind::Int));
        m.props.push(prop("pool.minIdle", Kind::Int));
        m.props.push(prop("mode", Kind::Enum(vec!["Normal".into(), "ReadOnly".into()], vec![])));
        m.props.push(prop("labels", Kind::Map(Box::new(Kind::Str))));
        m.groups.push(Group {
            path: vec!["pool".into()],
            ty: "PoolConfig".into(),
            doc: None,
            def: None,
            field: None,
            follows_name: true,
        });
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

    /// `[datasource]` of `sql.DataSourceConfig`: a program that imports
    /// `sql` has the type, whether it reads the table or not.
    #[test]
    fn library_settings_count_where_their_table_is() {
        let mut url = prop("datasource.url", Kind::Str);
        url.required = true;
        url.library = true;
        let mut pool = prop("datasource.pool", Kind::Int);
        pool.library = true;
        let library = Meta { props: vec![url, pool], groups: Vec::new() };
        let messages = |m: &Meta, text: &str| -> Vec<String> {
            let files = vec![(PathBuf::from("config/app.toml"), text.to_string())];
            project_problems(m, &files).remove(0).into_iter().map(|p| p.message).collect()
        };
        assert!(messages(&library, "[subscribers.sync]\npassword = \"x\"\n").is_empty());
        assert_eq!(
            messages(&library, "[datasource]\npol = 3\n"),
            [
                "no setting `datasource.pol` in the program's configuration types",
                "`datasource.url` is required, and no configuration file of this profile sets it"
            ]
        );
        // Beside the program's own types.
        let mut both = meta();
        both.props.extend(library.props);
        assert!(messages(&both, "port = 1\n").is_empty());
        assert_eq!(messages(&both, "prot = 1\n"), ["no setting `prot` in the program's configuration types"]);
    }

    #[test]
    fn required_settings_per_profile() {
        let mut m = meta();
        let mut key = prop("apiKey", Kind::Str);
        key.required = true;
        key.env = "APP_API_KEY".into();
        m.props.push(key);
        let mut files = vec![
            (PathBuf::from("config/app.prod.yaml"), "port: 1\n".to_string()),
            (PathBuf::from("config/app.toml"), "port = 1\n".to_string()),
            (PathBuf::from("config/app.dev.properties"), "api-key=dev\n".to_string()),
        ];
        read_order(&mut files);
        assert_eq!(files[0].0, PathBuf::from("config/app.toml"));
        let all = project_problems(&m, &files);
        // The base file is checked through its profiles.
        assert!(all[0].is_empty(), "{:?}", all[0]);
        let dev = files.iter().position(|(p, _)| p.ends_with("app.dev.properties")).unwrap();
        assert!(all[dev].is_empty(), "{:?}", all[dev]);
        let prod = files.iter().position(|(p, _)| p.ends_with("app.prod.yaml")).unwrap();
        assert_eq!(all[prod].len(), 1);
        let fix = all[prod][0].fix.as_ref().unwrap();
        assert_eq!(fix.text, "api-key: \"${env:APP_API_KEY}\"\n");
        // A key used in two files, and the edits that rename it.
        let edits = rename_edits(&files, &["port".to_string()], "listenPort");
        let new: Vec<&str> = edits.iter().map(|e| e.3.as_str()).collect();
        assert_eq!(new, ["listen-port", "listen-port"]);
        let dotted = vec![(PathBuf::from("a.properties"), "pool.max-size=3\n".to_string())];
        let e = rename_edits(&dotted, &["pool".into(), "maxSize".into()], "largest");
        assert_eq!((u32::from(e[0].2.start()), e[0].3.as_str()), (5, "largest"));
    }
}
