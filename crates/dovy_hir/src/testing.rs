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
    /// Annotations that are not understood, with why.
    pub problems: Vec<(TextRange, String)>,
}

impl TestDecl {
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
            ("Ignore", _) => t.problems.push((range, "`@Ignore` takes a reason: `@Ignore(\"flaky on CI\")`".into())),
            ("Serial", _) => t.problems.push((range, "`@Serial` takes no arguments".into())),
            ("Softly", _) => t.problems.push((range, "`@Softly` takes no arguments".into())),
            ("Tag", _) => t.problems.push((range, "`@Tag` takes names: `@Tag(\"slow\")`".into())),
            ("Timeout", _) => t.problems.push((range, "`@Timeout` takes one duration: `@Timeout(5s)`".into())),
            (other, _) => t.problems.push((
                range,
                format!(
                    "`@{other}` is not an annotation of tests; they take `@Ignore`, `@Serial`, `@Softly`, `@Tag`, `@Timeout` and `@When`"
                ),
            )),
        }
    }
    t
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
