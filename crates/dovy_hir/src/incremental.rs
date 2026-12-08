// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Incremental checking (chapter 21.3): the queries `parse(file)`,
//! `items`, `check(fn)`, `effects(fn)` and `lockOrder(program)`, with the
//! dependencies each one read recorded and early cut-off. The last two
//! are in [`crate::effects`].
//!
//! - `parse(file)` is cached by the file's text.
//! - `items` (the first pass) always runs: it reads only headers and is
//!   cheap. Its result is summarized by a fingerprint of every token
//!   outside function bodies, positions and comments left out. While that
//!   fingerprint holds, every declaration keeps its id, and every type
//!   keeps its id because the type table persists across checks.
//! - `check(fn)` is cached by the text of the function's declaration. A
//!   cached body is reused when that text is unchanged and every fact it
//!   read from other bodies (an inferred result type, the inferred types of
//!   a constructor's fields) is unchanged: editing a body that keeps its
//!   inferred result type re-checks that function alone. The body's
//!   positions are moved by however far its declaration moved.
//!
//! In debug builds, a test edits the conformance programs at random and
//! compares every incremental result with a check from scratch.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, Parse, SyntaxNode, TextRange, TextSize, WalkEvent};

use crate::collect::Source;
use crate::{Body, Diagnostic, FuncId, Hir, PRELUDE, Ty, TyTable, effects};

/// What checking one function produced, and what it read to produce it.
#[derive(Debug, Clone)]
pub(crate) struct Cached {
    /// The declaration's text and file.
    pub key: u64,
    /// Where the function's span started when it was checked.
    pub start: TextSize,
    pub body: Body,
    /// What other bodies may read of this one: see [`exports`].
    pub exports: Vec<Ty>,
    pub diags: Vec<Diagnostic>,
    /// The functions whose exports it read, and what they were.
    pub reads: Vec<(FuncId, Vec<Ty>)>,
}

/// The incremental state the checker sees during one check.
#[derive(Debug, Default)]
pub(crate) struct Incr {
    pub enabled: bool,
    /// From the previous check, when the items are unchanged.
    pub prior: HashMap<FuncId, Cached>,
    /// For the next check.
    pub produced: HashMap<FuncId, Cached>,
    /// The reads of each body being checked, innermost last.
    pub reading: Vec<Vec<FuncId>>,
    /// The functions whose result type is inferred from their body.
    pub inferred: Vec<bool>,
    /// The types with a field whose type the constructor infers.
    pub inferred_fields: Vec<usize>,
    /// The bodies taken from the previous check.
    pub reused: HashSet<FuncId>,
    /// `effects(fn)` and the walk of each body, from the previous check
    /// and for the next.
    pub prior_effects: HashMap<FuncId, effects::Collected>,
    pub effects: HashMap<FuncId, effects::Collected>,
    /// `lockOrder(program)`, from the previous check and for the next.
    pub prior_solved: Option<effects::Solved>,
    pub solved: Option<effects::Solved>,
    pub stats: Stats,
}

/// How much work the last check did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    /// Files parsed again because their text changed.
    pub parsed: usize,
    /// Bodies checked.
    pub checked: usize,
    /// Bodies taken from the previous check.
    pub reused: usize,
    /// Whether the items changed, so that no body could be reused.
    pub items_changed: bool,
    /// Bodies whose effects were collected again (`effects(fn)`).
    pub effects: usize,
    /// Whether the lock facts were solved again (`lockOrder(program)`).
    pub lock_order_solved: bool,
    /// Bodies walked again for lock-order edges and parking under a lock.
    pub walked: usize,
}

/// A package checked again and again as its files change, doing only the
/// work the changes need.
#[derive(Default)]
pub struct Session {
    parses: Vec<(u64, Parse)>,
    prelude: Option<Parse>,
    tys: TyTable,
    items: Option<u64>,
    cache: HashMap<FuncId, Cached>,
    effects: HashMap<FuncId, effects::Collected>,
    solved: Option<effects::Solved>,
    stats: Stats,
    /// The package of each file (chapter 12.1); the root's when missing.
    packages: Vec<String>,
    /// The project of each file, with dependencies (chapter 12.4).
    file_scope: Vec<usize>,
    scopes: Vec<crate::ProjectScope>,
    /// Checking a C library (chapter 15.2), which has no `fun main`.
    pub library: bool,
}

impl Session {
    pub fn new() -> Session {
        Session::default()
    }

    /// Say which package each file of the next checks belongs to, as
    /// [`crate::check_project`] takes them.
    pub fn set_packages(&mut self, packages: &[&str]) {
        self.packages = packages.iter().map(|p| p.to_string()).collect();
    }

    /// Say which project each file belongs to, as
    /// [`crate::check_with_dependencies`] takes them.
    pub fn set_projects(&mut self, file_scope: &[usize], scopes: &[crate::ProjectScope]) {
        self.file_scope = file_scope.to_vec();
        self.scopes = scopes.to_vec();
    }

    fn package_list(&self, files: usize) -> Vec<&str> {
        (0..=files).map(|i| self.packages.get(i).map_or("", String::as_str)).collect()
    }

    /// Check the package made of `files` (their texts, in order). The same
    /// result as [`crate::check_package`] on their parses.
    pub fn check(&mut self, files: &[&str]) -> (Hir, Vec<Diagnostic>) {
        let mut stats = Stats::default();
        self.parses.truncate(files.len());
        for (i, text) in files.iter().enumerate() {
            let h = hash(text);
            if self.parses.get(i).is_none_or(|(old, _)| *old != h) {
                let p = dovy_syntax::parse(text);
                stats.parsed += 1;
                if i < self.parses.len() {
                    self.parses[i] = (h, p);
                } else {
                    self.parses.push((h, p));
                }
            }
        }
        let prelude = self.prelude.get_or_insert_with(|| dovy_syntax::parse(PRELUDE)).clone();
        let mut all: Vec<Parse> = self.parses.iter().map(|(_, p)| p.clone()).collect();
        all.push(prelude);

        let scopes: Vec<(&str, &Vec<(String, String)>)> =
            self.scopes.iter().map(|s| (s.prefix.as_str(), &s.deps)).collect();
        let items = hash(&(items_fingerprint(&all), self.package_list(files.len()), &self.file_scope, scopes));
        stats.items_changed = self.items != Some(items);
        if stats.items_changed {
            self.cache.clear();
            self.effects.clear();
            self.solved = None;
        }
        self.items = Some(items);
        let incr = Incr {
            enabled: true,
            prior: std::mem::take(&mut self.cache),
            prior_effects: std::mem::take(&mut self.effects),
            prior_solved: self.solved.take(),
            ..Incr::default()
        };
        let tys = std::mem::take(&mut self.tys);
        let pkgs = self.package_list(files.len());
        let layout = crate::Layout {
            packages: &pkgs,
            file_scope: &self.file_scope,
            scopes: &self.scopes,
            tests: None,
            library: self.library,
        };
        let (hir, diags, incr) = crate::check_parses(&all, &layout, tys, incr);
        self.tys = hir.tys.clone();
        self.cache = incr.produced;
        self.effects = incr.effects;
        self.solved = incr.solved;
        stats.checked = incr.stats.checked;
        stats.reused = incr.stats.reused;
        stats.effects = incr.stats.effects;
        stats.lock_order_solved = incr.stats.lock_order_solved;
        stats.walked = incr.stats.walked;
        self.stats = stats;
        (hir, diags)
    }

    /// The work the last [`Session::check`] did.
    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Check `files` from scratch, reusing nothing, but interning types in a
    /// copy of this session's table: after a [`Session::check`] of the same
    /// files, every type is already there, so the two results can be
    /// compared exactly. For testing the incremental check.
    pub fn check_from_scratch(&self, files: &[&str]) -> (Hir, Vec<Diagnostic>) {
        let mut all: Vec<Parse> = files.iter().map(|t| dovy_syntax::parse(t)).collect();
        all.push(dovy_syntax::parse(PRELUDE));
        let pkgs = self.package_list(files.len());
        let layout = crate::Layout {
            packages: &pkgs,
            file_scope: &self.file_scope,
            scopes: &self.scopes,
            tests: None,
            library: self.library,
        };
        let (hir, diags, _) = crate::check_parses(&all, &layout, self.tys.clone(), Incr::default());
        (hir, diags)
    }
}

pub(crate) fn hash<T: Hash + ?Sized>(t: &T) -> u64 {
    // A fixed hasher: the same text gives the same fingerprint in every run.
    let mut h = std::hash::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

/// Every token outside function and property bodies, in order: what the
/// first pass reads. A body is reduced to its shape (`= expression`,
/// `{ block }`, or broken), which decides whether its result type is
/// inferred.
fn items_fingerprint(files: &[Parse]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    for p in files {
        let mut walk = p.syntax().preorder_with_tokens();
        while let Some(event) = walk.next() {
            let WalkEvent::Enter(el) = event else { continue };
            match el {
                NodeOrToken::Node(n) if is_body(&n) => {
                    // What the first pass reads of a body: whether there is
                    // one, and whether its result type is inferred.
                    let eq = n.children_with_tokens().any(|t| t.kind() == EQ);
                    let first = n.children().next().map(|c| c.kind() == BLOCK);
                    (eq, first).hash(&mut h);
                    walk.skip_subtree();
                }
                NodeOrToken::Node(_) => {}
                NodeOrToken::Token(t) if t.kind().is_trivia() => {}
                NodeOrToken::Token(t) => {
                    t.kind().hash(&mut h);
                    t.text().hash(&mut h);
                }
            }
        }
        0xFFu8.hash(&mut h);
    }
    h.finish()
}

/// The body of a `fun` or a `get`, which only `check(fn)` reads.
fn is_body(n: &SyntaxNode) -> bool {
    n.kind() == FUN_BODY && n.parent().is_some_and(|p| matches!(p.kind(), FUN_DECL | PROPERTY))
}

/// The text a function's body is checked from, and its file: the key of
/// `check(fn)`. Everything else it reads is an item, or a recorded read.
pub(crate) fn key(source: &Source, func: FuncId) -> u64 {
    match source {
        Source::Fun { file, node }
        | Source::Const { file, node }
        | Source::Ctor { file, node }
        | Source::Test { file, node } => hash(&(0u8, *file, node.text().to_string())),
        Source::Default { file, expr } => hash(&(1u8, *file, expr.text().to_string())),
        Source::ParentInit { file, node } => hash(&(4u8, *file, node.text().to_string())),
        Source::Lazy { file, node } => hash(&(5u8, *file, node.text().to_string())),
        Source::LazyGetter { file, node, init } => hash(&(6u8, *file, node.text().to_string(), init.0)),
        Source::FieldGetter { file, adt, index } => hash(&(2u8, *file, adt.0, *index, func.0)),
        Source::Generated { file, node, at } => hash(&(3u8, *file, node.text().to_string(), u32::from(at.start()))),
        Source::Script { file, stmts, .. } => {
            // With where each statement is, after the first: declarations
            // between them may change size.
            let start = stmts.first().map_or(0, |s| u32::from(s.text_range().start()));
            let parts: Vec<(u32, String)> =
                stmts.iter().map(|s| (u32::from(s.text_range().start()) - start, s.text().to_string())).collect();
            hash(&(7u8, *file, parts))
        }
    }
}

/// The range of text a function's body comes from: positions inside it
/// move with the declaration.
pub(crate) fn extent(source: &Source, span: crate::Span) -> (usize, TextRange) {
    match source {
        Source::Fun { file, node }
        | Source::Const { file, node }
        | Source::Ctor { file, node }
        | Source::Test { file, node } => (*file, node.text_range()),
        Source::Default { file, expr } => (*file, expr.text_range()),
        Source::ParentInit { file, node } | Source::Lazy { file, node } | Source::LazyGetter { file, node, .. } => {
            (*file, node.text_range())
        }
        Source::FieldGetter { file, .. } => (*file, span.range),
        Source::Generated { file, at, .. } => (*file, *at),
        Source::Script { file, stmts, .. } => {
            let cover = stmts.iter().map(|s| s.text_range()).reduce(|a, b| a.cover(b));
            (*file, cover.unwrap_or(span.range))
        }
    }
}

/// Move every position in `body` and `diags` by `delta` bytes.
pub(crate) fn shift(body: &mut Body, diags: &mut [Diagnostic], delta: i64) {
    if delta == 0 {
        return;
    }
    let mv = |r: TextRange| move_range(r, delta);
    for e in &mut body.exprs {
        e.span.range = mv(e.span.range);
    }
    for p in &mut body.pats {
        p.span.range = mv(p.span.range);
    }
    for d in diags {
        d.range = mv(d.range);
    }
}

/// `r` moved by `delta` bytes.
pub(crate) fn move_range(r: TextRange, delta: i64) -> TextRange {
    let at = |x: TextSize| TextSize::from((u32::from(x) as i64 + delta) as u32);
    TextRange::new(at(r.start()), at(r.end()))
}

/// Whether every position the body and its diagnostics name lies in its
/// own declaration, so that moving the declaration moves them all. A body
/// that reports a problem elsewhere is checked again each time.
pub(crate) fn self_contained(body: &Body, diags: &[Diagnostic], file: usize, extent: TextRange) -> bool {
    let inside = |f: usize, r: TextRange| f == file && extent.contains_range(r);
    body.exprs.iter().all(|e| inside(e.span.file, e.span.range))
        && body.pats.iter().all(|p| inside(p.span.file, p.span.range))
        && diags.iter().all(|d| inside(d.file, d.range))
}
