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

use dovy_syntax::SyntaxKind::{self, *};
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
    /// `@Profile(cpu = true)`: what is recorded of it (19.14).
    pub profile: Option<Profile>,
    /// The parameters of a `bench` block, each with its values (19.14).
    pub params: Vec<BenchParam>,
    /// The `K` of the block's function, and what the runner calls it with.
    pub func: usize,
    pub args: String,
    /// The name as written: that of a run with values ends with them.
    pub of: String,
    /// Annotations that are not understood, with why.
    pub problems: Vec<(TextRange, String)>,
}

/// What a test is recorded with: the processor's time, allocations, waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    pub cpu: bool,
    pub memory: bool,
    pub locks: bool,
}

/// `{ size: Int -> ... }` with `@Param("size", [100, 10_000])`.
#[derive(Debug, Clone)]
pub struct BenchParam {
    pub name: String,
    pub range: TextRange,
    /// Each value as the source has it, and as names show it.
    pub values: Vec<(String, String)>,
}

impl TestDecl {
    /// One of these for each combination of the parameters' values, named
    /// `sorting[size=100]`; the last parameter changes first.
    fn runs(self) -> Vec<TestDecl> {
        let mut all: Vec<(Vec<String>, Vec<String>)> = vec![Default::default()];
        for p in self.params.iter().filter(|p| !p.values.is_empty()) {
            let mut next = Vec::new();
            for (args, names) in &all {
                for (written, shown) in &p.values {
                    let (mut args, mut names) = (args.clone(), names.clone());
                    args.push(written.clone());
                    names.push(format!("{}={shown}", p.name));
                    next.push((args, names));
                }
            }
            all = next;
        }
        all.into_iter()
            .map(|(args, names)| {
                let name =
                    if names.is_empty() { self.of.clone() } else { format!("{}[{}]", self.of, names.join(", ")) };
                TestDecl { name, args: args.join(", "), ..self.clone() }
            })
            .collect()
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
/// declaration, which counts the `K` of `__test_K`; a benchmark with
/// parameters is there once for each combination of their values.
pub fn tests_in(files: &[Parse]) -> Vec<TestDecl> {
    let mut out = Vec::new();
    for (file, parse) in files.iter().enumerate() {
        for decl in parse.tree().decls().filter(|d| matches!(d.kind(), TEST_DECL | BENCH_DECL)) {
            out.push(read(file, &decl));
        }
    }
    out.into_iter().enumerate().flat_map(|(func, t)| TestDecl { func, ..t }.runs()).collect()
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
        name: name.clone(),
        range: TextRange::new(start, end.max(start)),
        ignore: None,
        serial: false,
        softly: false,
        timeout_nanos: None,
        tags: Vec::new(),
        table: decl.children_with_tokens().any(|e| e.kind() == FOR_KW),
        bench: decl.kind() == BENCH_DECL,
        profile: None,
        params: Vec::new(),
        func: 0,
        args: String::new(),
        of: name,
        problems: Vec::new(),
    };
    let types = read_params(&mut t, decl);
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
            ("Profile", _) => match profile_of(&a) {
                Some(p) => t.profile = Some(p),
                None => t.problems.push((
                    range,
                    "`@Profile` says what to record: `@Profile(cpu = true, memory = true)`, or `locks = true`".into(),
                )),
            },
            ("Param", args) if t.bench => read_values(&mut t, &types, range, args),
            ("Param", _) => t.problems.push((
                range,
                "`@Param` is for `bench` blocks: a test of several values is a table, `test \"...\" for row in rows`".into(),
            )),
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
    for p in t.params.iter().filter(|p| p.values.is_empty()) {
        // Values that were refused have their own message.
        if t.problems.is_empty() {
            t.problems.push((
                p.range,
                format!("`{0}` has no values: give them with `@Param(\"{0}\", [...])` above the benchmark", p.name),
            ));
            break;
        }
    }
    t
}

/// The arguments of `@Profile`; the processor's time without any.
fn profile_of(a: &SyntaxNode) -> Option<Profile> {
    let args: Vec<SyntaxNode> = a
        .children()
        .find(|n| n.kind() == ARG_LIST)
        .map(|l| l.children().filter(|n| n.kind() == ARG).collect())
        .unwrap_or_default();
    let mut p = Profile { cpu: args.is_empty(), memory: false, locks: false };
    for arg in &args {
        let name = arg.children().find(|n| n.kind() == NAME)?.text().to_string();
        let on = match arg.children().last()?.text().to_string().trim() {
            "true" => true,
            "false" => false,
            _ => return None,
        };
        match name.trim() {
            "cpu" => p.cpu = on,
            "memory" => p.memory = on,
            "locks" => p.locks = on,
            _ => return None,
        }
    }
    (p.cpu || p.memory || p.locks).then_some(p)
}

/// What a benchmark's parameter may be: its values are written out.
const PARAM_TYPES: [&str; 5] = ["Int", "Float", "String", "Bool", "Duration"];

/// The parameters a block starts with, and the type of each as written.
fn read_params(t: &mut TestDecl, decl: &SyntaxNode) -> Vec<String> {
    let mut types = Vec::new();
    for p in params_of(decl) {
        let range = p.text_range();
        if !t.bench {
            t.problems.push((range, "a test takes no parameters; only a `bench` block does, with `@Param`".into()));
            break;
        }
        match param_parts(&p) {
            Some((name, Some(ty))) => {
                t.params.push(BenchParam { name, range, values: Vec::new() });
                types.push(ty.text().to_string().trim().to_string());
            }
            _ => t.problems.push((
                range,
                "a benchmark's parameter is a name and its type, one of `Int`, `Float`, `String`, `Bool` and `Duration`: `{ size: Int -> ... }`".into(),
            )),
        }
    }
    types
}

/// The parameters that the block of a `bench` starts with.
pub(crate) fn params_of(decl: &SyntaxNode) -> Vec<SyntaxNode> {
    decl.children()
        .find(|n| n.kind() == LAMBDA)
        .and_then(|l| l.children().find(|n| n.kind() == LAMBDA_PARAMS))
        .map(|l| l.children().filter(|n| n.kind() == LAMBDA_PARAM).collect())
        .unwrap_or_default()
}

/// A parameter's name, and its type when it is one that may be there.
pub(crate) fn param_parts(param: &SyntaxNode) -> Option<(String, Option<SyntaxNode>)> {
    let text = |n: &SyntaxNode| n.text().to_string().trim().to_string();
    let name = param.children().find(|n| n.kind() == BIND_PAT)?;
    let ty = param.children().find(|n| crate::collect::is_type_node(n.kind()));
    Some((text(&name), ty.filter(|n| PARAM_TYPES.contains(&text(n).as_str()))))
}

/// `@Param("size", [100, 10_000])`.
fn read_values(t: &mut TestDecl, types: &[String], range: TextRange, args: &[SyntaxNode]) {
    let name = args.first().and_then(|n| ast::StringLit::cast(n.clone())).and_then(|s| s.value());
    let values: Vec<SyntaxNode> = match args {
        [_, list] if list.kind() == LIST_EXPR => list.children().collect(),
        _ => Vec::new(),
    };
    let (Some(name), false) = (name, values.is_empty()) else {
        t.problems.push((
            range,
            "`@Param` takes the name of a parameter and its values: `@Param(\"size\", [100, 10_000])`".into(),
        ));
        return;
    };
    let Some(i) = t.params.iter().position(|p| p.name == name) else {
        // A parameter that was refused has its own message.
        if t.problems.is_empty() {
            t.problems.push((
                range,
                format!(
                    "this benchmark has no parameter `{name}`: its block starts with them, `{{ {name}: Int -> ... }}`"
                ),
            ));
        }
        return;
    };
    if !t.params[i].values.is_empty() {
        t.problems.push((range, format!("the values of `{name}` are given twice")));
        return;
    }
    for v in &values {
        let written = v.text().to_string().trim().to_string();
        let found = literal_type(v);
        if found != Some(types[i].as_str()) {
            let ty = &types[i];
            let why = match found {
                Some(other) => format!("`{name}` is of type `{ty}`, and this value is of type `{other}`"),
                None => format!("a value of `{name}` is written out, as a literal of type `{ty}`"),
            };
            t.problems.push((v.text_range(), why));
            return;
        }
        let shown = ast::StringLit::cast(v.clone()).and_then(|s| s.value()).unwrap_or_else(|| written.clone());
        if t.params[i].values.iter().any(|(_, s)| *s == shown) {
            t.problems.push((v.text_range(), format!("this value of `{name}` is there twice")));
            return;
        }
        t.params[i].values.push((written, shown));
    }
}

/// The type of a literal, a number with its sign included.
fn literal_type(node: &SyntaxNode) -> Option<&'static str> {
    if let Some(s) = ast::StringLit::cast(node.clone()) {
        return s.value().is_some_and(|v| !v.contains(['\n', '\t', '\r'])).then_some("String");
    }
    let signed = node.kind() == PREFIX_EXPR;
    let lit = if signed { node.children().next()? } else { node.clone() };
    let tokens: Vec<SyntaxKind> =
        node.children_with_tokens().filter(|e| e.as_token().is_some()).map(|e| e.kind()).collect();
    if signed && !tokens.contains(&MINUS) || lit.children().next().is_some() {
        return None;
    }
    lit.children_with_tokens().find_map(|e| match e.kind() {
        INT_NUMBER => Some("Int"),
        FLOAT_NUMBER => Some("Float"),
        DURATION if !signed => Some("Duration"),
        TRUE_KW | FALSE_KW if !signed => Some("Bool"),
        _ => None,
    })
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
