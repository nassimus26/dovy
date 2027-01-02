// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --facts` (chapter 32.12): each index, and each place where a
//! value must meet the condition of a type, whether it is proved or checked, and the facts
//! that decide it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use dovy_syntax::TextRange;

use crate::{Body, Diagnostic, ExprKind, FuncId, Hir};

/// One condition of the listing.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    pub file: usize,
    pub func: String,
    /// `index`, `conversion`, `division`, `overflow`, `requires`, `ensures`
    /// or `type`.
    pub kind: &'static str,
    /// The value.
    pub range: TextRange,
    /// The type, empty for an index or a call, and what is needed.
    pub name: String,
    /// Shown in place of the value: `ensures result >= 0`.
    pub label: String,
    pub needs: String,
    pub proved: bool,
    /// The limit of 32.9 that stopped the proof, `places`, `inequalities`
    /// or `cases`; empty when none did.
    pub limit: &'static str,
    /// The facts of the proof, or those known of the value, with where
    /// each was established.
    pub facts: Vec<(String, u32)>,
    /// For a named fact (13.6), the package that gives it: empty for the
    /// root package.
    pub given: Option<String>,
    /// How a test of the value is remembered.
    pub held: Held,
}

impl Entry {
    /// Moves the condition by `delta` bytes, with the body it stands in.
    pub fn shift(&mut self, delta: i64) {
        let mv = |at: u32| (i64::from(at) + delta) as u32;
        self.range = crate::incremental::move_range(self.range, delta);
        self.needs = shifted(&self.needs, mv);
        for (text, at) in &mut self.facts {
            *text = shifted(text, mv);
            *at = mv(*at);
        }
        if let Held::Let(at) = &mut self.held {
            *at = mv(*at);
        }
    }
}

/// `text` with the ranges of [`text_at`] moved by `mv`.
fn shifted(text: &str, mv: impl Fn(u32) -> u32) -> String {
    if !text.contains('\u{1}') {
        return text.to_string();
    }
    let part = |(n, part): (usize, &str)| match part.split_once('-').filter(|_| n % 2 == 1) {
        Some((a, b)) => match (a.parse(), b.parse()) {
            (Ok(a), Ok(b)) => format!("{}-{}", mv(a), mv(b)),
            _ => part.to_string(),
        },
        None => part.to_string(),
    };
    text.split('\u{1}').enumerate().map(part).collect::<Vec<_>>().join("\u{1}")
}

/// Whether a test of a value says something of it later: only a place has
/// facts (32.1).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Held {
    /// No test is proposed.
    #[default]
    Unknown,
    /// What has to be put in a `let` first.
    Loose,
    /// A variable, or a field that only the code in sight changes.
    Place,
    /// A `let`, given its value there.
    Let(u32),
    /// A parameter of a function that is not a method: its type can say it.
    Parameter,
}

/// What to write for `value`, the text of `e`, to be known to meet its
/// condition: a test ready to copy, and where (32.13).
fn remedy(e: &Entry, value: &str, line: impl Fn(u32) -> usize) -> String {
    let is_name = value.split('.').all(|w| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_'));
    let test = |x: &str| format!("`if {x} is {} {{ ... }}`", e.name);
    match e.held {
        Held::Unknown => "test it before, as with `if` or `require`".into(),
        Held::Loose => own_name(&e.name, &test),
        _ if !is_name => own_name(&e.name, &test),
        Held::Parameter => format!("take it as `{value}: {}`, or test it first: {}", e.name, test(value)),
        Held::Let(at) if line(at) != line(e.range.start().into()) => {
            format!("it gets its value on line {}: test it after that, as {}", line(at), test(value))
        }
        Held::Place | Held::Let(_) => format!("test it first: {}", test(value)),
    }
}

/// The test of a value that has no name, put in a `let` named after the
/// type `name`.
fn own_name(name: &str, test: &dyn Fn(&str) -> String) -> String {
    let last = name.rsplit('.').next().unwrap_or(name);
    let own: String = last.chars().take(1).map(|c| c.to_ascii_lowercase()).chain(last.chars().skip(1)).collect();
    const TAKEN: &[&str] = &[
        "async", "await", "break", "class", "const", "enum", "extend", "for", "fun", "if", "import", "in", "is", "let",
        "match", "not", "or", "self", "static", "super", "test", "trait", "var", "weak", "where", "while",
    ];
    let own = if TAKEN.contains(&own.as_str()) { format!("{own}Value") } else { own };
    format!("put it in a `let` and test that, as {}", test(&own))
}

/// Where a condition stands in the listing, among those the lint
/// `unproved-condition` reports, and in `Body::conditions`.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Listed {
    pub report: Option<usize>,
    pub unproved: Option<usize>,
    pub body: Option<usize>,
}

/// The conditions of a body ([`keep_known`]), which [`conditions_of`] gives.
#[derive(Debug, Clone, Default)]
pub struct Conditions(pub(crate) Vec<Entry>);

/// One condition as data (`--facts --json`, and for an editor), its texts
/// whole.
#[derive(Debug, Clone, PartialEq)]
pub struct Condition {
    pub file: usize,
    pub function: String,
    pub range: TextRange,
    pub kind: &'static str,
    /// The type the value must be, or empty.
    pub name: String,
    pub needs: String,
    pub proved: bool,
    /// Each with where it was established.
    pub facts: Vec<(String, usize)>,
    pub limit: &'static str,
    /// The package that gives a named fact, empty for the root package.
    pub given: Option<String>,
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

/// Whether the bodies are only checked: which operations are proved not to
/// fail then matters to the listing alone.
static ONLY_CHECKED: AtomicBool = AtomicBool::new(false);

/// Says that nothing is built from the next check, which then leaves those
/// proofs out.
pub fn only_check() {
    ONLY_CHECKED.store(true, Ordering::Relaxed);
}

/// Whether what is known of each variable read is kept, for an editor, and
/// the conditions of each body.
static KEEPS_KNOWN: AtomicBool = AtomicBool::new(false);

/// Keeps it in every check from now on (`Body::known`,
/// [`conditions_of`]).
pub fn keep_known() {
    KEEPS_KNOWN.store(true, Ordering::Relaxed);
}

pub(crate) fn keeps_known() -> bool {
    KEEPS_KNOWN.load(Ordering::Relaxed)
}

/// Says that the next check needs them after all.
pub fn prove_checks() {
    ONLY_CHECKED.store(false, Ordering::Relaxed);
}

/// Whether one of the files, each with its text, writes `@NoFail`, on a
/// function or in a function type: it is proved with the operations that
/// cannot fail. Its name in a string or a comment asks for no proof.
pub fn marks_no_fail<'a>(files: impl IntoIterator<Item = (&'a str, &'a dovy_syntax::Parse)>) -> bool {
    let marked = |p: &dovy_syntax::Parse| {
        let mut all = p.syntax().descendants().filter(|n| n.kind() == dovy_syntax::SyntaxKind::ANNOTATION);
        all.any(|n| n.text().to_string().contains("NoFail"))
    };
    files.into_iter().any(|(text, p)| text.contains("NoFail") && marked(p))
}

/// Whether the operations that can fail are to be proved.
pub(crate) fn of_checks() -> bool {
    asked() || !ONLY_CHECKED.load(Ordering::Relaxed)
}

pub(crate) fn asked() -> bool {
    REPORT.lock().unwrap().is_some()
}

/// Adds a condition to the listing, and gives where it stands there.
pub(crate) fn record(entry: Entry) -> Option<usize> {
    if let Some((name, found)) = &mut *REPORT.lock().unwrap()
        && (name.is_empty() || entry.func == *name || entry.func.ends_with(&format!(".{name}")))
    {
        found.push(entry);
        return Some(found.len() - 1);
    }
    None
}

/// The condition that stands at `at` in the listing is proved by the calls
/// of its function, each in a file and at a place of it.
pub(crate) fn proved_by_calls(at: usize, calls: impl Iterator<Item = (usize, u32)>) {
    if let Some((_, found)) = &mut *REPORT.lock().unwrap()
        && let Some(e) = found.get_mut(at)
    {
        by_calls(e, calls);
    }
}

/// The same of the condition `e`.
pub(crate) fn by_calls(e: &mut Entry, calls: impl Iterator<Item = (usize, u32)>) {
    e.proved = true;
    e.limit = "";
    let mut from: Vec<u32> = calls.filter(|c| c.0 == e.file).map(|c| c.1).collect();
    from.sort_unstable();
    from.dedup();
    e.facts = from.into_iter().map(|at| ("the call".into(), at)).collect();
}

/// The program's own conditions among `found`, in order and each once.
fn in_order(mut found: Vec<Entry>, files: &[(&str, &str)]) -> Vec<Entry> {
    // The standard library is not the program's, and the code of a member an
    // annotation makes stands after the text of the file.
    found.retain(|e| {
        files.get(e.file).is_some_and(|f| !f.0.starts_with('<') && usize::from(e.range.end()) <= f.1.len())
    });
    found.sort_by_key(|e| (e.file, e.range.start(), e.range.end()));
    found.dedup_by(|a, b| a.file == b.file && a.range == b.range && a.name == b.name && a.needs == b.needs);
    found
}

/// Who gives a named fact, as the listing says it.
pub(crate) fn given_by(package: &str) -> String {
    if package.is_empty() { "given by the root package".into() } else { format!("given by package {package}") }
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` with the program's own text, as `show` shows it, where
/// [`text_at`] stands: every other part is a range of the file.
fn filled(text: &str, source: &str, show: impl Fn(&str) -> String) -> String {
    let part = |(n, part): (usize, &str)| match part.split_once('-').filter(|_| n % 2 == 1) {
        Some((a, b)) => match (a.parse::<usize>(), b.parse::<usize>()) {
            (Ok(a), Ok(b)) => show(&source[a..b]),
            _ => part.to_string(),
        },
        None => part.to_string(),
    };
    text.split('\u{1}').enumerate().map(part).collect()
}

/// What the last check found for [`request_report`], as data.
pub fn take_conditions(files: &[(&str, &str)]) -> Option<Vec<Condition>> {
    let (_, found) = REPORT.lock().unwrap().take()?;
    Some(in_order(found, files).into_iter().map(|e| condition(e, files)).collect())
}

fn condition(e: Entry, files: &[(&str, &str)]) -> Condition {
    let source = files[e.file].1;
    Condition {
        file: e.file,
        range: e.range,
        kind: e.kind,
        needs: filled(&e.needs, source, one_line),
        proved: e.proved,
        facts: e.facts.iter().map(|(text, at)| (filled(text, source, one_line), *at as usize)).collect(),
        limit: e.limit,
        given: e.given,
        function: e.func,
        name: e.name,
    }
}

/// The conditions of the program that `wanted` picks, when they are kept
/// ([`keep_known`]).
fn kept(hir: &Hir, files: &[(&str, &str)], wanted: impl Fn(&Body, &Entry) -> bool) -> Vec<Condition> {
    let bodies = hir.funcs.iter().filter_map(|f| f.body.as_ref());
    let wanted = &wanted;
    let found: Vec<Entry> = bodies.flat_map(|b| b.conditions.0.iter().filter(move |e| wanted(b, e))).cloned().collect();
    in_order(found, files).into_iter().map(|e| condition(e, files)).collect()
}

/// Those of the file `file` that stand in `within`, or touch it.
pub fn conditions_of(hir: &Hir, files: &[(&str, &str)], file: usize, within: TextRange) -> Vec<Condition> {
    kept(hir, files, |_, e| e.file == file && e.range.intersect(within).is_some())
}

/// Those that the clause `text` of `func` asks for: of its calls for a
/// `requires`, and where it ends for an `ensures`.
pub fn conditions_of_clause(
    hir: &Hir,
    files: &[(&str, &str)],
    func: FuncId,
    ensures: bool,
    text: &str,
) -> Vec<Condition> {
    let span = hir.func(func).span;
    let same = |f: FuncId| hir.func(f).span == span;
    if ensures {
        let bodies = hir.funcs.iter().filter(|f| f.span == span).filter_map(|f| f.body.as_ref());
        let found = bodies.flat_map(|b| &b.conditions.0).filter(|e| e.kind == "ensures" && e.needs == text);
        return in_order(found.cloned().collect(), files).into_iter().map(|e| condition(e, files)).collect();
    }
    let calls = |b: &Body, at: TextRange| {
        b.exprs.iter().any(|x| x.span.range == at && matches!(x.kind, ExprKind::Call { func, .. } if same(func)))
    };
    kept(hir, files, |b, e| e.kind == "requires" && e.needs == text && calls(b, e.range))
}

/// Those of the values that must meet the condition `text` of the type
/// called `name`.
pub fn conditions_of_type(hir: &Hir, files: &[(&str, &str)], name: &str, text: &str) -> Vec<Condition> {
    kept(hir, files, |_, e| e.kind == "type" && e.name == name && e.needs == text)
}

/// The type of a parameter as written, when it is one with a condition.
pub fn type_of_param(hir: &Hir, func: FuncId, index: usize) -> Option<String> {
    let of = hir.func(func).params[index].ty;
    hir.param_conds.get(&(func, index)).map(|c| &hir.conds[*c as usize]).filter(|c| c.ty == of).map(|c| c.name.clone())
}

/// The same of the result.
pub fn type_of_result(hir: &Hir, func: FuncId) -> Option<String> {
    let of = hir.func(func).ret;
    hir.ret_conds.get(&func).map(|c| &hir.conds[*c as usize]).filter(|c| c.ty == of).map(|c| c.name.clone())
}

/// What `func` asks of its callers and promises them (32.2, 32.6), a line
/// each: its clauses, then the types of its parameters and of its result
/// that have a condition.
pub fn contract_of(hir: &Hir, func: FuncId) -> Vec<String> {
    let clauses = hir.contracts.get(&func).into_iter().flatten();
    let mut out: Vec<String> =
        clauses.map(|c| format!("{} {}", if c.ensures { "ensures" } else { "requires" }, one_line(&c.text))).collect();
    let params = (0..hir.func(func).params.len()).filter_map(|i| hir.param_conds.get(&(func, i)));
    for c in params.chain(hir.ret_conds.get(&func)) {
        let c = &hir.conds[*c as usize];
        let line = format!("type {} = {} where {}", c.name, hir.show(c.ty), one_line(&c.text));
        if !out.contains(&line) {
            out.push(line);
        }
    }
    out
}

/// The lint `unproved-condition` (32.8), for a program without errors: each
/// condition of the project's own code that is checked at run time, but in
/// what `@Suppress` names.
pub(crate) fn unproved(cx: &crate::collect::Cx, all: &[dovy_syntax::Parse], scopes: &[usize]) -> Vec<Diagnostic> {
    const LINT: &str = "unproved-condition";
    if cx.unproved.is_empty() {
        return Vec::new();
    }
    let texts: Vec<String> = all
        .iter()
        .enumerate()
        .map(|(i, p)| if scopes.get(i) == Some(&0) { p.syntax().text().to_string() } else { String::new() })
        .collect();
    let mut found: Vec<&(crate::FuncId, Entry)> = cx
        .unproved
        .iter()
        .filter(|(f, e)| {
            let own = texts.get(e.file).is_some_and(|t| !t.is_empty() && usize::from(e.range.end()) <= t.len());
            own && !e.proved && !cx.hir.lint_suppressed(*f, LINT)
        })
        .collect();
    let key = |e: &Entry| (e.file, e.range.start(), e.range.end());
    found.sort_by_key(|(_, e)| key(e));
    found.dedup_by(|(_, a), (_, b)| key(a) == key(b) && a.name == b.name && a.needs == b.needs);
    let said = |(_, e): &(crate::FuncId, Entry)| {
        let source = &texts[e.file];
        let line = |at: u32| source[..at as usize].matches('\n').count() + 1;
        let needs = filled(&e.needs, source, one_line);
        let what = if e.name.is_empty() {
            format!("needs {needs}")
        } else {
            format!("needs a `{}`, which meets `{needs}`", e.name)
        };
        let facts: Vec<String> = e
            .facts
            .iter()
            .map(|(text, at)| format!("{} (line {})", filled(text, source, one_line), line(*at)))
            .collect();
        let known = if facts.is_empty() {
            "nothing is known of it here".into()
        } else {
            format!("known: {}", facts.join(", "))
        };
        Diagnostic {
            file: e.file,
            range: e.range,
            message: format!("{LINT}: this {what}, and that is only checked when it runs"),
            help: Some(format!(
                "{known}; {}, or write `@Suppress(\"{LINT}\")` on the function to accept its checks",
                remedy(e, &source[e.range], line)
            )),
        }
    };
    found.into_iter().map(said).collect()
}

/// The report the last check made for [`request_report`]. `files` are the
/// names and the texts of the program's files, by number.
pub fn take_report(files: &[(&str, &str)]) -> Option<String> {
    let (name, found) = REPORT.lock().unwrap().take()?;
    let found = in_order(found, files);
    if found.is_empty() {
        return Some(if name.is_empty() {
            "nothing to prove: no index, no arithmetic that can fail, no clause of a function, and no value of a type with a condition\n".into()
        } else {
            format!(
                "no index, no arithmetic that can fail, no clause of a function, and no value of a type with a condition, in a function called `{name}`\n"
            )
        });
    }
    let line = |e: &Entry, at: usize| files[e.file].1.get(..at).unwrap_or("").matches('\n').count() + 1;
    let short = |text: &str| {
        let text = one_line(text);
        let short: String = text.chars().take(30).collect();
        if short.len() < text.len() { format!("{short}...") } else { text }
    };
    let what = |e: &Entry| {
        if !e.label.is_empty() {
            return short(&e.label);
        }
        let text = short(&files[e.file].1[e.range]);
        if e.name.is_empty() { text } else { format!("{text}: {}", e.name) }
    };
    let filled = |e: &Entry, text: &str| filled(text, files[e.file].1, short);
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
            (true, true) => e.given.as_deref().map_or("known while compiling".into(), given_by),
            (true, false) => facts.join(", "),
            (false, true) => format!("needs {}", filled(e, &e.needs)),
            (false, false) => format!("needs {}; known: {}", filled(e, &e.needs), facts.join(", ")),
        };
        let how = if e.proved { "proved " } else { "checked" };
        out += &format!("  {:>4}  {how}  {:<width$}  {why}\n", line(e, e.range.start().into()), what(e));
    }
    let count = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let proved = found.iter().filter(|e| e.proved).count();
    let given = match found.iter().filter(|e| e.given.is_some()).count() {
        0 => String::new(),
        n => format!(" ({n} on a given fact)"),
    };
    out += &format!(
        "{}: {}, {proved} proved{given}, {} checked\n",
        count(in_files, "file"),
        count(found.len(), "condition"),
        found.len() - proved
    );
    Some(out)
}
