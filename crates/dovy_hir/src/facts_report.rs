// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --facts` (chapter 32.12): each place where a value must meet
//! the condition of a type, whether it is proved or checked, and the facts
//! that decide it.

use std::sync::Mutex;

use dovy_syntax::TextRange;

/// One condition of the listing.
pub(crate) struct Entry {
    pub file: usize,
    pub func: String,
    /// The value.
    pub range: TextRange,
    /// The type, and its condition as it is written.
    pub name: String,
    pub needs: String,
    pub proved: bool,
    /// The facts of the proof, or those known of the value, with where
    /// each was established.
    pub facts: Vec<(String, u32)>,
}

/// The name asked for, empty for every function, and what was found.
static REPORT: Mutex<Option<(String, Vec<Entry>)>> = Mutex::new(None);

/// Asks the next check for the conditions in the functions called `name`,
/// or in all of them when it is empty.
pub fn request_report(name: &str) {
    *REPORT.lock().unwrap() = Some((name.to_string(), Vec::new()));
}

/// Stands for the text of the program at `range`, until the report is made.
pub(crate) fn text_at(range: TextRange) -> String {
    format!("\u{1}{}-{}\u{1}", u32::from(range.start()), u32::from(range.end()))
}

pub(crate) fn asked() -> bool {
    REPORT.lock().unwrap().is_some()
}

pub(crate) fn record(entry: Entry) {
    if let Some((name, found)) = &mut *REPORT.lock().unwrap()
        && (name.is_empty() || entry.func == *name || entry.func.ends_with(&format!(".{name}")))
    {
        found.push(entry);
    }
}

/// The report the last check made for [`request_report`]. `files` are the
/// names and the texts of the program's files, by number.
pub fn take_report(files: &[(&str, &str)]) -> Option<String> {
    let (name, mut found) = REPORT.lock().unwrap().take()?;
    found.retain(|e| e.file < files.len());
    found.sort_by_key(|e| (e.file, e.range.start(), e.range.end()));
    found.dedup_by(|a, b| a.file == b.file && a.range == b.range && a.name == b.name);
    if found.is_empty() {
        return Some(if name.is_empty() {
            "no value has to meet the condition of a type\n".into()
        } else {
            format!("no value has to meet the condition of a type in a function called `{name}`\n")
        });
    }
    let line = |e: &Entry, at: usize| files[e.file].1[..at].matches('\n').count() + 1;
    let short = |text: &str| {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let short: String = text.chars().take(30).collect();
        if short.len() < text.len() { format!("{short}...") } else { text }
    };
    let what = |e: &Entry| format!("{}: {}", short(&files[e.file].1[e.range]), e.name);
    // Every other part is a range of the file.
    let filled = |e: &Entry, text: &str| -> String {
        let part = |(n, part): (usize, &str)| match part.split_once('-').filter(|_| n % 2 == 1) {
            Some((a, b)) => match (a.parse::<usize>(), b.parse::<usize>()) {
                (Ok(a), Ok(b)) => short(&files[e.file].1[a..b]),
                _ => part.to_string(),
            },
            None => part.to_string(),
        };
        text.split('\u{1}').enumerate().map(part).collect()
    };
    let width = found.iter().map(|e| what(e).chars().count()).max().unwrap_or(0);
    let (mut out, mut shown) = (String::new(), (usize::MAX, String::new()));
    let mut in_files = 0;
    for e in &found {
        if shown.0 != e.file {
            out += &format!("{}\n", files[e.file].0);
            shown = (e.file, String::new());
            in_files += 1;
        }
        if shown.1 != e.func {
            out += &format!("  {}\n", e.func);
            shown.1.clone_from(&e.func);
        }
        let facts: Vec<String> =
            e.facts.iter().map(|(text, at)| format!("{} (line {})", filled(e, text), line(e, *at as usize))).collect();
        let why = match (e.proved, facts.is_empty()) {
            (true, true) => "known while compiling".into(),
            (true, false) => facts.join(", "),
            (false, true) => format!("needs {}", e.needs),
            (false, false) => format!("needs {}; known: {}", e.needs, facts.join(", ")),
        };
        let how = if e.proved { "proved " } else { "checked" };
        out += &format!("  {:>4}  {how}  {:<width$}  {why}\n", line(e, e.range.start().into()), what(e));
    }
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let proved = found.iter().filter(|e| e.proved).count();
    out += &format!(
        "{}: {}, {proved} proved, {} checked\n",
        count(in_files, "file"),
        count(found.len(), "condition"),
        found.len() - proved
    );
    Some(out)
}
