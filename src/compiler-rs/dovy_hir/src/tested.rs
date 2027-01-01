// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The lint `known-condition` (chapter 18.4): a test whose answer is known
//! before it runs, from the facts of chapter 32. Whatever gives a fact
//! there gives it here. The tests are noted while the facts of a body are
//! followed (`check/flow/tested.rs`); here those worth a word are chosen.
//! Both compilers report the same (`src/compiler/src/check/tested.dovy`).
//!
//! A test is left alone when the answer rests on a constant of the program,
//! which another build may change, or when the code around it is made for
//! several types. One whose answer rests on a `let` with its value written
//! there, `let debug = false`, is only shown in the editor.

use std::collections::{HashMap, HashSet};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, Parse, SyntaxNode, TextRange};

use crate::{Diagnostic, FuncId, Hir};

const KNOWN: &str = "known-condition";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Test,
    Require,
    /// The pattern of an arm.
    Arm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Always,
    Never,
    Open,
}

/// A test of a body, and what the facts say of it.
#[derive(Debug, Clone)]
pub struct Tested {
    pub range: TextRange,
    pub kind: Kind,
    pub verdict: Verdict,
    /// The facts that decide it, with where each was learned.
    pub facts: Vec<(String, u32)>,
    /// One of them is the value written for a `let`.
    pub written: bool,
}

impl Tested {
    /// A test of which nothing is said.
    pub(crate) fn open(range: TextRange) -> Tested {
        Tested { range, kind: Kind::Test, verdict: Verdict::Open, facts: Vec::new(), written: false }
    }

    pub(crate) fn shift(&mut self, delta: i64) {
        self.range = crate::incremental::move_range(self.range, delta);
        for f in &mut self.facts {
            f.1 = (i64::from(f.1) + delta) as u32;
        }
    }
}

/// Adds the warnings and the hints of the lint to those of the project.
pub(crate) fn check(hir: &mut Hir, files: &[Parse], file_scope: &[usize]) {
    let std_files: HashSet<usize> = hir.std_files.iter().copied().collect();
    // Code read more than once, for several types, has one answer only
    // where each reading gives it.
    let mut known: HashMap<(usize, TextRange), Option<&Tested>> = HashMap::new();
    // How often each code was read, and each test in it, with that code.
    let mut reads: HashMap<(usize, TextRange), u32> = HashMap::new();
    let mut seen: HashMap<(usize, TextRange), (u32, TextRange)> = HashMap::new();
    for (i, def) in hir.funcs.iter().enumerate() {
        let file = def.span.file;
        let Some((body, root)) = def.body.as_ref().and_then(|b| Some((b, b.root?))) else { continue };
        if std_files.contains(&file) || file >= files.len() || file_scope.get(file).is_some_and(|s| *s != 0) {
            continue;
        }
        let whole = body.expr(root).span.range;
        *reads.entry((file, whole)).or_default() += 1;
        if body.tested.is_empty() || hir.lint_suppressed(FuncId(i as u32), KNOWN) {
            continue;
        }
        let here: HashSet<TextRange> = body.tested.iter().map(|t| t.range).collect();
        for range in here {
            seen.entry((file, range)).or_insert((0, whole)).0 += 1;
        }
        for t in &body.tested {
            known
                .entry((file, t.range))
                .and_modify(|k| *k = k.filter(|k| k.verdict == t.verdict))
                .or_insert(Some(t).filter(|t| t.verdict != Verdict::Open));
        }
    }
    let told: HashSet<(usize, TextRange)> = hir.warnings.iter().map(|w| (w.file, w.range)).collect();
    let mut found: Vec<(bool, Diagnostic)> = Vec::new();
    for ((file, range), t) in known {
        let each = seen.get(&(file, range)).is_some_and(|(n, whole)| reads.get(&(file, *whole)) == Some(n));
        let Some(t) = t.filter(|_| each && !told.contains(&(file, range))) else { continue };
        let root = files[file].syntax();
        if let Some(n) = written_at(&root, t) {
            found.push((t.written, said(file, &root.text().to_string(), t, &n)));
        }
    }
    found.sort_by_key(|(_, d)| (d.file, d.range.start(), d.range.end()));
    for (written, d) in found {
        if written { hir.hints.push(d) } else { hir.warnings.push(d) }
    }
}

/// The test the program has there, and not something the compiler writes
/// one for, such as an argument whose field is validated.
fn written_at(root: &SyntaxNode, t: &Tested) -> Option<SyntaxNode> {
    if t.range.end() > root.text_range().end() {
        return None;
    }
    let found = match root.covering_element(t.range) {
        NodeOrToken::Node(n) => Some(n),
        NodeOrToken::Token(t) => t.parent(),
    };
    let n = found.filter(|n| n.text_range() == t.range)?;
    let written = match n.kind() {
        BIN_EXPR => !n.children_with_tokens().any(|c| matches!(c.kind(), QUESTION2 | QUESTION2_EQ)),
        IS_EXPR | FIELD_EXPR | CALL_EXPR | NAME_REF | PATH_EXPR | PAREN_EXPR | PREFIX_EXPR => true,
        _ => t.kind == Kind::Arm,
    };
    written.then_some(n)
}

/// What the whole condition around the test `n` answers when `n` answers
/// `yes`, through `not`, `and` and `or`: nothing where the other side of
/// one of them still decides.
fn whole(n: &SyntaxNode, mut yes: bool) -> Option<bool> {
    for up in n.ancestors().skip(1) {
        let has = |k| up.children_with_tokens().any(|c| c.kind() == k);
        match up.kind() {
            PAREN_EXPR => {}
            PREFIX_EXPR if has(NOT_KW) => yes = !yes,
            BIN_EXPR if has(AND_KW) || has(OR_KW) => {
                if yes == has(AND_KW) {
                    return None;
                }
            }
            _ => break,
        }
    }
    Some(yes)
}

fn said(file: usize, text: &str, t: &Tested, n: &SyntaxNode) -> Diagnostic {
    let line = |at: u32| text[..text.floor_char_boundary(at as usize)].matches('\n').count() + 1;
    let whole = whole(n, t.verdict == Verdict::Always);
    let what = match (t.kind, t.verdict) {
        (Kind::Arm, _) => "this arm is never taken",
        (Kind::Require, _) if whole == Some(false) => "this `require` always fails",
        (Kind::Require, _) if whole == Some(true) => "this `require` always holds",
        (_, Verdict::Never) => "this test is always false",
        _ => "this test is always true",
    };
    let why = reason(t, line);
    let help = match (t.kind, whole) {
        (Kind::Arm, _) => "remove the arm",
        (_, Some(false)) => "remove the code it guards, or change the test",
        _ => "remove the test",
    };
    Diagnostic {
        file,
        range: t.range,
        message: format!("{KNOWN}: {what}: {why}"),
        help: Some(format!("{help}; `@Suppress(\"{KNOWN}\")` on the function keeps it as it is")),
    }
}

/// What decides the test, with the lines that say it.
fn reason(t: &Tested, line: impl Fn(u32) -> usize) -> String {
    let mut lines: Vec<usize> = t.facts.iter().map(|f| line(f.1)).collect();
    lines.sort_unstable();
    lines.dedup();
    match (lines.as_slice(), t.facts.as_slice()) {
        ([], _) if t.written => "the values written for it leave no other answer".into(),
        ([], _) => "its type leaves no other answer".into(),
        ([at], [(f, _)]) if !f.is_empty() => format!("`{f}` is known from line {at}"),
        ([at], [(f, _), (g, _)]) if !f.is_empty() && !g.is_empty() => {
            format!("`{f}` and `{g}` are known from line {at}")
        }
        (_, [(f, a), (g, b)]) if !f.is_empty() && !g.is_empty() => {
            format!("`{f}` is known from line {} and `{g}` from line {}", line(*a), line(*b))
        }
        ([at], _) => format!("it follows from line {at}"),
        ([first @ .., last], _) => {
            let first: Vec<String> = first.iter().map(usize::to_string).collect();
            format!("it follows from lines {} and {last}", first.join(", "))
        }
    }
}
