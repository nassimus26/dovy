// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Tests (chapter 19): finding the `test` blocks of a project, and the
//! annotations that say how each one runs.
//!
//! A normal build skips test code. `dovy test` checks the project as the
//! program first, then as the test view: test files and test blocks are
//! checked with visibility relaxed (19.2), and each `test` block becomes a
//! function `__test_K`, numbered in file order, that returns
//! `Result<Unit>` so that its body may use `?` (19.4). The runner that
//! `dovy test` generates calls them by those names. `bench` blocks (19.11)
//! are numbered and compiled the same way; `dovy bench` runs them.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::ast::{self, AstNode};
use dovy_syntax::{Parse, SyntaxNode, TextRange};

/// The default time limit of a test (chapter 19.12).
pub const DEFAULT_TIMEOUT_NANOS: i64 = 60_000_000_000;

/// A `test` block, as written.
#[derive(Debug, Clone)]
pub struct TestDecl {
    pub file: usize,
    pub name: String,
    /// The test's keyword and name, for messages.
    pub range: TextRange,
    /// `@Ignore("reason")`.
    pub ignore: Option<String>,
    /// `@Serial`: runs alone.
    pub serial: bool,
    /// `@Softly`: every failed `assertThat` check is reported (19.3).
    pub softly: bool,
    /// `@Timeout(d)`, in nanoseconds.
    pub timeout_nanos: Option<i64>,
    /// `@Tag("slow")`, in the order written.
    pub tags: Vec<String>,
    /// `test "name" for row in rows { ... }`.
    pub table: bool,
    /// A `bench` block (19.11), which only `dovy bench` runs.
    pub bench: bool,
    /// A benchmark's parameters, each with its values (19.14).
    pub params: Vec<BenchParam>,
    /// `@Forks(n)`: how many processes of its own a benchmark runs in.
    pub forks: Option<u32>,
    /// `@Profile(cpu = true, memory = true, waits = true)`: which of the
    /// three are recorded while the test runs (19.14).
    pub profile: Option<[bool; 3]>,
    /// Annotations that are not understood, with why.
    pub problems: Vec<(TextRange, String)>,
}

/// `{ size: Int -> ... }` with `@Param("size", [100, 10_000])`: the name,
/// and the values as they are written.
#[derive(Debug, Clone)]
pub struct BenchParam {
    pub name: String,
    pub values: Vec<String>,
}

impl TestDecl {
    /// What each run of a benchmark gives its parameters: every value of
    /// one with every value of the others, in the order written.
    pub fn runs(&self) -> Vec<Vec<&str>> {
        let mut out = vec![Vec::new()];
        for p in &self.params {
            out = out.iter().flat_map(|r| p.values.iter().map(|v| [r.as_slice(), &[v.as_str()]].concat())).collect();
        }
        out
    }

    pub fn timeout(&self) -> i64 {
        self.timeout_nanos.unwrap_or(DEFAULT_TIMEOUT_NANOS)
    }
}

/// The name a test block's function gets.
pub fn test_fn_name(k: usize) -> String {
    format!("__test_{k}")
}

/// Every `test` block of `files`, in file order, then in order of
/// declaration: the index is the `K` of `__test_K`.
pub fn tests_in(files: &[Parse]) -> Vec<TestDecl> {
    let mut out = Vec::new();
    for (file, parse) in files.iter().enumerate() {
        for decl in parse.tree().decls().filter(|d| matches!(d.kind(), TEST_DECL | BENCH_DECL)) {
            out.push(read(file, &decl));
        }
    }
    out
}

/// The `test` blocks of `files` that this build keeps: a test that
/// `@When` leaves out (`@When(os = "windows")` on Linux) is not compiled,
/// so the runner does not name it (12.7).
pub fn tests_kept(files: &[Parse]) -> Vec<TestDecl> {
    let (kept, _) = crate::when::without_excluded(files, &crate::when::Build::current(true));
    tests_in(kept.as_deref().unwrap_or(files))
}

const PROFILE: &str = "`@Profile` takes what to record: `@Profile(cpu = true, memory = true, waits = true)`";

/// What `@Profile(memory = true)` records: the CPU unless it says no, and of
/// memory and waits those it names.
fn recorded(annotation: &SyntaxNode) -> Option<[bool; 3]> {
    let mut kinds = [true, false, false];
    if let Some(list) = annotation.children().find(|n| n.kind() == ARG_LIST) {
        for arg in list.children().filter(|n| n.kind() == ARG) {
            let text = arg.text().to_string();
            let (name, value) = text.split_once('=')?;
            let k = ["cpu", "memory", "waits"].iter().position(|k| *k == name.trim())?;
            kinds[k] = value.trim().parse().ok()?;
        }
    }
    kinds.contains(&true).then_some(kinds)
}

pub(crate) fn read(file: usize, decl: &SyntaxNode) -> TestDecl {
    let name = decl
        .children()
        .find(|n| n.kind() == STRING_LIT)
        .and_then(ast::StringLit::cast)
        // A name with `$x` in it is no text the compiler knows: as written.
        .map(|s| s.value().unwrap_or_else(|| s.syntax().text().to_string().trim().trim_matches('"').to_string()))
        .unwrap_or_default();
    let start = decl
        .children_with_tokens()
        .find(|e| matches!(e.kind(), TEST_KW | BENCH_KW))
        .map_or(decl.text_range().start(), |t| t.text_range().start());
    let end =
        decl.children().find(|n| n.kind() == STRING_LIT).map_or(decl.text_range().end(), |n| n.text_range().end());
    let mut t = TestDecl {
        file,
        name,
        range: TextRange::new(start, end.max(start)),
        ignore: None,
        serial: false,
        softly: false,
        timeout_nanos: None,
        tags: Vec::new(),
        table: decl.children_with_tokens().any(|e| e.kind() == FOR_KW),
        bench: decl.kind() == BENCH_DECL,
        params: Vec::new(),
        forks: None,
        profile: None,
        problems: Vec::new(),
    };
    for a in decl.children().filter(|n| n.kind() == ANNOTATION) {
        let range = a.text_range();
        let name = a.children().find(|n| n.kind() == PATH).map(|p| p.text().to_string()).unwrap_or_default();
        let args: Vec<SyntaxNode> = a
            .children()
            .find(|n| n.kind() == ARG_LIST)
            .map(|l| l.children().filter(|n| n.kind() == ARG).filter_map(|arg| arg.children().next()).collect())
            .unwrap_or_default();
        let string = |n: &SyntaxNode| ast::StringLit::cast(n.clone()).and_then(|s| s.value());
        match (name.as_str(), args.as_slice()) {
            ("Ignore", []) => t.ignore = Some(String::new()),
            ("Ignore", [r]) if string(r).is_some() => t.ignore = string(r),
            ("Serial", []) => t.serial = true,
            ("Softly", []) => t.softly = true,
            // Read before tests are, by the `@When` pass (12.7).
            ("When", _) => {}
            // The file's, at its top: its tests see only the public API
            // (19.2, `collect::public_api_only`).
            ("PublicApiOnly", []) => {}
            ("Tag", tags) if !tags.is_empty() && tags.iter().all(|n| string(n).is_some()) => {
                t.tags.extend(tags.iter().filter_map(string));
            }
            ("Timeout", [d]) => match duration(d) {
                Some(n) if n > 0 => t.timeout_nanos = Some(n),
                _ => t.problems.push((d.text_range(), "`@Timeout` takes a duration, such as `@Timeout(5s)`".into())),
            },
            ("Param", [n, values]) if t.bench => match (string(n), literals(values)) {
                (Some(name), Some(values)) if t.params.iter().all(|p| p.name != name) => {
                    t.params.push(BenchParam { name, values });
                }
                (Some(name), Some(_)) => {
                    t.problems.push((range, format!("`{name}` has its values already: write one `@Param` for it")));
                }
                _ => t.problems.push((range, PARAM.into())),
            },
            ("Param", _) if t.bench => t.problems.push((range, PARAM.into())),
            ("Forks", [n]) if t.bench => match n.text().to_string().trim().parse::<u32>().ok() {
                Some(n) if (1..=100).contains(&n) => t.forks = Some(n),
                _ => t.problems.push((range, FORKS.into())),
            },
            ("Forks", _) if t.bench => t.problems.push((range, FORKS.into())),
            ("Param" | "Forks", _) => t.problems.push((range, format!("`@{name}` is for benchmarks (`bench`)"))),
            ("Profile", _) if t.bench => t.problems.push((
                range,
                "`@Profile` is for tests (`test`); `dovy bench` times a benchmark, which recording would slow down".into(),
            )),
            // Nothing else may run beside it: what is recorded is the program.
            ("Profile", _) => match recorded(&a) {
                Some(kinds) => (t.profile, t.serial) = (Some(kinds), true),
                None => t.problems.push((range, PROFILE.into())),
            },
            ("Ignore", _) => t.problems.push((range, "`@Ignore` takes a reason: `@Ignore(\"flaky on CI\")`".into())),
            ("Serial", _) => t.problems.push((range, "`@Serial` takes no arguments".into())),
            ("Softly", _) => t.problems.push((range, "`@Softly` takes no arguments".into())),
            ("Tag", _) => t.problems.push((range, "`@Tag` takes names: `@Tag(\"slow\")`".into())),
            ("Timeout", _) => t.problems.push((range, "`@Timeout` takes one duration: `@Timeout(5s)`".into())),
            (other, _) => t.problems.push((
                range,
                format!(
                    "`@{other}` is not an annotation of tests; they take `@Ignore`, `@Profile`, `@Serial`, `@Softly`, `@Tag`, `@Timeout` and `@When`"
                ),
            )),
        }
    }
    // Each parameter has its values, and in the order of the block.
    let written = bench_params(decl);
    for p in &t.params {
        if !written.iter().any(|w| w.0 == p.name) {
            let name = &p.name;
            t.problems
                .push((t.range, format!("`{name}` is no parameter of this benchmark: `{{ {name}: Type -> ... }}`")));
        }
    }
    let mut ordered = Vec::new();
    for (name, range, ty) in &written {
        if ty.is_none() {
            t.problems.push((*range, format!("a benchmark's parameter has its type written: `{name}: Int`")));
        }
        match t.params.iter().find(|p| p.name == *name) {
            Some(p) => ordered.push(p.clone()),
            None => {
                let missing = format!("`{name}` has no values: write `@Param(\"{name}\", [...])` before the benchmark");
                t.problems.push((*range, missing));
            }
        }
    }
    t.params = ordered;
    t
}

const PARAM: &str =
    "`@Param` takes a parameter's name and its values, literals in a list: `@Param(\"size\", [100, 10_000])`";
const FORKS: &str = "`@Forks` takes how many processes the benchmark runs in, from 1 to 100: `@Forks(3)`";

/// The parameters of a benchmark's block: name, place and type.
pub(crate) fn bench_params(decl: &SyntaxNode) -> Vec<(String, TextRange, Option<SyntaxNode>)> {
    let list =
        decl.children().find(|n| n.kind() == BLOCK).and_then(|b| b.children().find(|n| n.kind() == LAMBDA_PARAMS));
    let Some(list) = list else { return Vec::new() };
    let params = list.children().filter(|n| n.kind() == LAMBDA_PARAM);
    params
        .map(|p| {
            let name = p.children().next().map(|n| n.text().to_string().trim().to_string()).unwrap_or_default();
            (name, p.text_range(), crate::collect::written_type(&p))
        })
        .collect()
}

/// The texts of a list of literals; `None` when it is not one.
fn literals(list: &SyntaxNode) -> Option<Vec<String>> {
    if list.kind() != LIST_EXPR {
        return None;
    }
    let mut out = Vec::new();
    for n in list.children() {
        let text = n.text().to_string().trim().to_string();
        let known = match n.kind() {
            STRING_LIT => ast::StringLit::cast(n).and_then(|s| s.value()).is_some(),
            LITERAL => true,
            // `-1`.
            PREFIX_EXPR => text.starts_with('-') && n.children().all(|c| c.kind() == LITERAL),
            _ => false,
        };
        if !known {
            return None;
        }
        out.push(text);
    }
    (!out.is_empty()).then_some(out)
}

/// A duration literal (`250ms`, `5s`, `2min`) in nanoseconds.
fn duration(node: &SyntaxNode) -> Option<i64> {
    let tok = node.descendants_with_tokens().find(|e| e.kind() == DURATION)?;
    let text = tok.as_token()?.text().to_string();
    let split = text.find(|c: char| c.is_ascii_alphabetic())?;
    let (digits, unit) = text.split_at(split);
    let scale: i128 = match unit {
        "ns" => 1,
        "us" => 1_000,
        "ms" => 1_000_000,
        "s" => 1_000_000_000,
        "min" => 60_000_000_000,
        "h" => 3_600_000_000_000,
        _ => return None,
    };
    let v = digits.replace('_', "").parse::<i128>().ok()? * scale;
    i64::try_from(v).ok()
}

/// How a check treats test code.
#[derive(Debug, Clone, Default)]
pub struct TestView {
    /// Per file: test code (a `*_test.dovy` file, or one under `tests/`),
    /// whose references ignore visibility within its project.
    pub test_files: Vec<bool>,
    /// The runner that `dovy test` generates: test code that may also
    /// call the prelude's own helpers and every `__test_K`.
    pub runner: Option<usize>,
}
