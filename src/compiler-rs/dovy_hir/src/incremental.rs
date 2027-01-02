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
//! When only a header changes, the bodies checked again are those that name
//! the item, those that handle a type that holds it (see [`Holds`]) and
//! those with errors.
//!
//! In debug builds, a test edits the conformance programs at random and
//! compares every incremental result with a check from scratch.

use crate::check::flow::callers::Left;
use crate::check::prove::Form;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{NodeOrToken, Parse, SyntaxNode, TextRange, TextSize, WalkEvent};

use crate::collect::Source;
use crate::packages::ImportKind;
use crate::within::Within;
use crate::{Body, Diagnostic, FuncId, Hir, TraitId, Ty, TyData, TyTable, effects};

/// What checking one function produced, and what it read to produce it.
#[derive(Debug, Clone)]
pub(crate) struct Cached {
    /// The declaration's text and file.
    pub key: u64,
    /// Where the function's span started when it was checked.
    pub start: TextSize,
    pub body: Body,
    /// Whether it was reflective, so its body was left unchecked.
    pub template: bool,
    /// What other bodies may read of this one: see [`exports`].
    pub exports: Vec<(Ty, Within)>,
    /// What its body says of its result (32.6), and what those of the
    /// functions it calls said to it.
    pub word: Option<Form>,
    pub words: Vec<(FuncId, Option<Form>, bool)>,
    /// The checks it leaves to the calls of its function, and what is known
    /// at those it makes (32.6).
    pub left: Option<Left>,
    pub diags: Vec<Diagnostic>,
    pub warnings: Vec<Diagnostic>,
    /// The functions whose exports it read, and what they were.
    pub reads: Vec<(FuncId, Vec<(Ty, Within)>)>,
    /// The names its text mentions (hashed): the free functions whose
    /// signature it may have read (`signature(item)`).
    pub idents: Vec<u64>,
    /// The traits its body uses as types, checked once all bodies are
    /// (`check_dyn`): replayed when the body is reused.
    pub dyn_uses: Vec<(crate::TraitId, usize, TextRange)>,
    /// The imports its body uses, each as its file, its kind, and its name
    /// in the package and in the file: what the warning of an unused one
    /// needs when the body is reused.
    pub imports: Vec<(usize, ImportKind, String, String)>,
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
    /// The functions whose bodies are being checked, innermost last, and
    /// of each those whose word it read (32.6).
    pub running: Vec<(FuncId, Vec<FuncId>)>,
    /// The diagnostics of the bodies checked so far, in the order they were
    /// done: those of a body checked while another was being checked are
    /// not the other's.
    pub made: Vec<Diagnostic>,
    pub made_warnings: Vec<Diagnostic>,
    /// The functions that call themselves, by others or not, each with the
    /// first of its cycle to be checked: they say nothing of their results.
    pub cycles: std::collections::HashMap<FuncId, FuncId>,
    /// Those of them that do it by others, and what was read too deep: the
    /// next check reads them again.
    pub unsettled: std::collections::HashSet<FuncId>,
    /// The functions whose result type is inferred from their body.
    pub inferred: Vec<bool>,
    /// The types with a field whose type the constructor infers.
    pub inferred_fields: Vec<usize>,
    /// The fields of those types that a body read while the constructor was
    /// still being checked.
    pub read_early: HashSet<(crate::AdtId, usize)>,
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
    /// When the ids may have moved (`resolve(item)`): the identity of each
    /// function of the previous check, by its old id; and, once the
    /// declarations are collected, the old id of each new one.
    pub prior_ids: Vec<String>,
    pub old_of: Option<HashMap<FuncId, FuncId>>,
    /// What the declarations gave before any body was checked: of the
    /// previous check, then of this one.
    pub collected: Collected,
    /// The ids moved when they were to hold: nothing was reused.
    pub moved: bool,
}

/// The functions and the types a check declared before it read a body.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Collected {
    funcs: Vec<String>,
    types: Vec<String>,
    /// What the clauses and the conditions of the program make the reading
    /// of every body follow (`flow::follows`).
    follows: Vec<String>,
}

/// Drop what the previous check left when its bodies were read for other
/// facts, or when this one's declarations did not keep its ids: a kept body names types and functions by id, and what
/// goes through the bodies would look one up that is another now, or none.
pub(crate) fn keep_or_drop(cx: &mut crate::collect::Cx) {
    if !cx.incr.enabled {
        return;
    }
    let now =
        Collected { funcs: declared(&cx.hir), types: types(&cx.hir), follows: crate::check::flow::follows(&cx.hir) };
    let before = std::mem::take(&mut cx.incr.collected);
    // With `prior_ids`, bodies are moved to the new ids of functions.
    let held = now.types == before.types
        && now.follows == before.follows
        && (!cx.incr.prior_ids.is_empty() || now.funcs == before.funcs);
    if !held && !cx.incr.prior.is_empty() {
        cx.incr = Incr { enabled: true, moved: true, ..Incr::default() };
    }
    cx.incr.collected = now;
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
    /// Free functions whose signature changed while every other item held:
    /// only the bodies that name them were checked again.
    pub signatures_changed: usize,
    /// Free functions added, removed or changed while every other item
    /// held (`resolve(item)`): the declarations' ids moved, every body
    /// kept was moved to the new ids, and only the bodies that name those
    /// functions were checked again.
    pub declarations_changed: usize,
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
    /// What the last check compared of each file, by the hash of its text.
    outlines: Vec<Option<(Option<u64>, std::rc::Rc<Outline>)>>,
    prelude: Option<Parse>,
    tys: TyTable,
    items: Option<u64>,
    /// `items` without the types in free functions' headers, and those
    /// headers one by one: see [`split_items`].
    shape: Option<u64>,
    rest: Option<u64>,
    headers: Vec<Head>,
    /// The functions of the last check, by name in order: a check after a
    /// signature-only change must declare the same ones.
    funcs: Vec<String>,
    collected: Collected,
    /// The types and traits of the last check, in the order of their ids.
    types: Vec<String>,
    cache: HashMap<FuncId, Cached>,
    /// The tokens of every annotation declaration: see [`annotations_fingerprint`].
    annotations: Option<u64>,
    effects: HashMap<FuncId, effects::Collected>,
    solved: Option<effects::Solved>,
    holds: Holds,
    stats: Stats,
    /// The package of each file (chapter 12.1); the root's when missing.
    packages: Vec<String>,
    /// The project of each file, with dependencies (chapter 12.4).
    file_scope: Vec<usize>,
    scopes: Vec<crate::ProjectScope>,
    /// Checking a C library (chapter 15.2), which has no `fun main`.
    pub library: bool,
    /// Nothing is built from the checks: which operations cannot fail is
    /// found only while a file says `@NoFail`.
    pub only_checks: bool,
    /// Whether the last check left that out.
    left_out: bool,
    /// The files that may be scripts (chapter 18.7), parsed as snippets.
    scripts: Vec<bool>,
    /// Check the test view (chapter 19.2) instead of the program: test
    /// blocks and test files are checked, as `dovy test` checks them.
    tests: Option<crate::testing::TestView>,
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

    /// Say which files may be scripts (chapter 18.7): a single file
    /// outside any project, whose statements at the top are the program.
    pub fn set_scripts(&mut self, scripts: &[bool]) {
        self.scripts = scripts.to_vec();
    }

    /// Check the test view from now on, with these files as test code;
    /// `None` for the program.
    pub fn set_tests(&mut self, tests: Option<crate::testing::TestView>) {
        self.tests = tests;
    }

    /// The parse of each file of the last check, the prelude's last.
    pub fn parses(&self) -> Vec<Parse> {
        self.parses.iter().map(|(_, p)| p.clone()).chain(self.prelude.clone()).collect()
    }

    fn package_list(&self, files: usize) -> Vec<&str> {
        (0..=files).map(|i| self.packages.get(i).map_or("", String::as_str)).collect()
    }

    /// Parse those of `files` that changed since the last check, and say how
    /// many that was.
    pub fn parse(&mut self, files: &[&str]) -> usize {
        let mut parsed = 0;
        self.parses.truncate(files.len());
        for (i, text) in files.iter().enumerate() {
            let script = self.scripts.get(i).copied().unwrap_or(false);
            let h = hash(&(text, script));
            if self.parses.get(i).is_none_or(|(old, _)| *old != h) {
                let p = if script { dovy_syntax::parse_snippet(text) } else { dovy_syntax::parse(text) };
                parsed += 1;
                if i < self.parses.len() {
                    self.parses[i] = (h, p);
                } else {
                    self.parses.push((h, p));
                }
            }
        }
        parsed
    }

    /// Check the package made of `files` (their texts, in order). The same
    /// result as [`crate::check_package`] on their parses.
    pub fn check(&mut self, files: &[&str]) -> (Hir, Vec<Diagnostic>) {
        let mut stats = Stats::default();
        // Whether the declarations' ids may have moved since the last check.
        let mut remap = false;
        stats.parsed = self.parse(files);
        if self.only_checks {
            let marked =
                crate::facts_report::marks_no_fail(files.iter().copied().zip(self.parses.iter().map(|p| &p.1)));
            if marked {
                crate::facts_report::prove_checks();
                if self.left_out {
                    self.cache.clear();
                    self.effects.clear();
                    self.solved = None;
                }
            } else {
                crate::facts_report::only_check();
            }
            self.left_out = !marked;
        }
        let prelude = self.prelude.get_or_insert_with(crate::prelude).clone();
        let mut all: Vec<Parse> = self.parses.iter().map(|(_, p)| p.clone()).collect();
        all.push(prelude);

        let scopes: Vec<(&str, &Vec<(String, String)>)> =
            self.scopes.iter().map(|s| (s.prefix.as_str(), &s.deps)).collect();
        let view = self.tests.as_ref().map(|t| (&t.test_files, t.runner));
        // Each file's outline, the prelude's last.
        let mut outlines = Vec::with_capacity(all.len());
        self.outlines.resize_with(all.len(), || None);
        // The prelude's is that of no text.
        let keys = self.parses.iter().map(|(h, _)| Some(*h)).chain([None]);
        for ((key, p), kept) in keys.zip(&all).zip(&mut self.outlines) {
            let outline = match kept {
                Some((k, o)) if *k == key => o.clone(),
                _ => std::rc::Rc::new(Outline::of(p)),
            };
            *kept = Some((key, outline.clone()));
            outlines.push(outline);
        }
        let all_items: Vec<u64> = outlines.iter().map(|o| o.items).collect();
        let items = hash(&(all_items, self.package_list(files.len()), &self.file_scope, scopes, view));
        let split = split_items(&outlines);
        let shape = hash(&(split.shape, items_scope(self, files.len())));
        if self.items != Some(items) {
            // The effects and lock facts read every header: found again.
            self.effects.clear();
            self.solved = None;
            let changed: Vec<usize> = (0..split.headers.len())
                .filter(|&i| self.headers.get(i).is_none_or(|h| h.hash != split.headers[i].hash))
                .collect();
            let rest = hash(&(split.rest, items_scope(self, files.len())));
            let others = |h: &[Head]| -> Vec<u64> { h.iter().filter(|x| !x.movable).map(|x| x.hash).collect() };
            if self.shape == Some(shape) && self.headers.len() == split.headers.len() {
                // `signature(item)`: only the types in some named items'
                // headers changed. Every declaration keeps its id, and a
                // body that does not name those items read nothing that
                // changed.
                let names: HashSet<u64> =
                    changed.iter().flat_map(|&i| &split.headers[i].names).map(|n| hash(n.as_str())).collect();
                let owners = changed.iter().filter_map(|&i| split.headers[i].owner.as_deref()).collect();
                let handled = self.holds.reaching(&self.tys, &owners);
                self.cache.retain(|_, c| {
                    c.diags.is_empty()
                        && !c.idents.iter().any(|n| names.contains(n))
                        && !self.holds.handles(&self.tys, &handled, &c.body)
                });
                stats.signatures_changed = changed.len();
            } else if self.rest == Some(rest) && others(&self.headers) == others(&split.headers) {
                // `resolve(item)` and `layout(item)`: free functions and
                // fields came, went or changed, and nothing else did. Ids
                // move; the bodies kept are moved to the new ids by name,
                // and those that name a function, or a type or any field
                // of a type, that came, went or changed are checked again.
                let movable = |h: &[Head]| -> Movable {
                    let mut m = Movable::new();
                    for x in h.iter().filter(|x| x.movable) {
                        let e = m.entry((x.names.clone(), x.hash)).or_default();
                        e.0 += 1;
                        e.1.extend(x.siblings.iter().cloned());
                        e.2.clone_from(&x.owner);
                    }
                    m
                };
                let (old, new) = (movable(&self.headers), movable(&split.headers));
                let differ: Vec<&(Vec<String>, u64)> = old
                    .iter()
                    .filter(|(k, n)| new.get(*k).map(|v| v.0) != Some(n.0))
                    .chain(new.iter().filter(|(k, n)| old.get(*k).map(|v| v.0) != Some(n.0)))
                    .map(|(k, _)| k)
                    .collect();
                let names: HashSet<u64> = differ
                    .iter()
                    .flat_map(|k| k.0.iter().chain(old.get(*k).into_iter().chain(new.get(*k)).flat_map(|v| &v.1)))
                    .map(|n| hash(n.as_str()))
                    .collect();
                // A body with errors may suggest names (`did you mean`),
                // which read every name in scope.
                let owners = differ
                    .iter()
                    .flat_map(|k| [old.get(*k), new.get(*k)])
                    .flatten()
                    .filter_map(|v| v.2.as_deref())
                    .collect();
                let handled = self.holds.reaching(&self.tys, &owners);
                self.cache.retain(|_, c| {
                    c.diags.is_empty()
                        && !c.idents.iter().any(|n| names.contains(n))
                        && !self.holds.handles(&self.tys, &handled, &c.body)
                });
                stats.declarations_changed = differ.len();
                remap = true;
            } else {
                stats.items_changed = true;
                self.cache.clear();
            }
        }
        // An annotation's functions decide what the declarations it marks
        // become, which bodies elsewhere read without naming it (a `wrap`
        // that reads `call.site` gives every call of the function it wraps
        // a site argument): any change to one checks every body again.
        let annotations = hash(&outlines.iter().map(|o| o.annotations).collect::<Vec<_>>());
        if self.annotations.is_some_and(|a| a != annotations) && !stats.items_changed {
            stats.items_changed = true;
            self.cache.clear();
            self.effects.clear();
            self.solved = None;
        }
        self.annotations = Some(annotations);
        self.items = Some(items);
        self.shape = Some(shape);
        self.rest = Some(hash(&(split.rest, items_scope(self, files.len()))));
        self.headers = split.headers;
        let incr = Incr {
            enabled: true,
            prior: std::mem::take(&mut self.cache),
            prior_effects: std::mem::take(&mut self.effects),
            prior_solved: self.solved.take(),
            prior_ids: if remap { self.funcs.clone() } else { Vec::new() },
            collected: std::mem::take(&mut self.collected),
            ..Incr::default()
        };
        let tys = std::mem::take(&mut self.tys);
        let pkgs = self.package_list(files.len());
        let layout = crate::Layout {
            packages: &pkgs,
            file_scope: &self.file_scope,
            scopes: &self.scopes,
            tests: self.tests.as_ref(),
            library: self.library,
        };
        let (mut hir, mut diags, mut incr) = crate::check_parses(&all, &layout, tys, incr);
        let funcs = declared(&hir);
        let types = types(&hir);
        // Bodies are moved to the new ids of functions, not of types: those
        // the check writes itself, such as the repository of an
        // `@Repository` trait, come and go as what they are written from
        // parses or not.
        let moved = if remap { types != self.types } else { funcs != self.funcs };
        if incr.moved {
            stats.signatures_changed = 0;
            stats.declarations_changed = 0;
            stats.items_changed = true;
        } else if moved && !stats.items_changed {
            // The declarations did not keep their ids after all, so the
            // bodies kept were read under the wrong ids: check from
            // scratch. Items the check writes itself move ids too: the
            // derivatives of `@Differentiable` functions come and go as
            // the bodies they are written from parse or not.
            stats.signatures_changed = 0;
            stats.declarations_changed = 0;
            stats.items_changed = true;
            let fresh = Incr { enabled: true, ..Incr::default() };
            (hir, diags, incr) = crate::check_parses(&all, &layout, hir.tys.clone(), fresh);
        }
        self.funcs = declared(&hir);
        self.types = types;
        self.tys = hir.tys.clone();
        self.holds = Holds::of(&hir);
        self.cache = incr.produced;
        self.effects = incr.effects;
        self.solved = incr.solved;
        self.collected = incr.collected;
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
        all.push(crate::prelude());
        let pkgs = self.package_list(files.len());
        let layout = crate::Layout {
            packages: &pkgs,
            file_scope: &self.file_scope,
            scopes: &self.scopes,
            tests: self.tests.as_ref(),
            library: self.library,
        };
        let (hir, diags, _) = crate::check_parses(&all, &layout, self.tys.clone(), Incr::default());
        (hir, diags)
    }
}

/// What a check declared, in order: what must hold for the ids of the
/// previous check to mean the same.
fn declared(hir: &Hir) -> Vec<String> {
    let mut out = identities(hir);
    // `T.hasConditions` reads whether a field has a condition, anywhere.
    out.push(format!("{} {} {} {}", hir.params.len(), hir.adts.len(), hir.traits.len(), hir.field_conds));
    out
}

/// The types and traits a check declared, in the order of their ids, and
/// whether a field of one has a condition.
fn types(hir: &Hir) -> Vec<String> {
    let traits = hir.traits.iter().map(|t| format!("trait {}", t.name));
    hir.adts.iter().map(|a| a.name.clone()).chain(traits).chain([format!("{}", hir.field_conds)]).collect()
}

/// Each function's identity across checks: its name, and how many
/// functions of that name come before it.
pub(crate) fn identities(hir: &Hir) -> Vec<String> {
    let mut seen: HashMap<&str, usize> = HashMap::new();
    hir.funcs
        .iter()
        .map(|f| {
            // An annotation argument's function is named after its own id
            // (`@Foreign.symbol$1466`), which moves when a function comes
            // before it: it is known by the name without the id, and its
            // place among the arguments of that name.
            let name = match f.name.rsplit_once('$') {
                Some((base, id)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => base,
                _ => f.name.as_str(),
            };
            let n = seen.entry(name).or_insert(0);
            *n += 1;
            format!("{}#{}", name, *n - 1)
        })
        .collect()
}

/// Move a kept body's function ids from the previous check's to this
/// one's; `None` when it calls a function that no longer exists.
pub(crate) fn remap_ids(body: &mut Body, new_of: &HashMap<FuncId, FuncId>) -> Option<()> {
    for e in &mut body.exprs {
        match &mut e.kind {
            crate::ExprKind::Call { func, .. } | crate::ExprKind::CCallback(func) => {
                *func = *new_of.get(func)?;
            }
            _ => {}
        }
    }
    Some(())
}

/// What `items` depends on beyond the files' text.
fn items_scope(session: &Session, files: usize) -> u64 {
    let scopes: Vec<(&str, &Vec<(String, String)>)> =
        session.scopes.iter().map(|s| (s.prefix.as_str(), &s.deps)).collect();
    hash(&(session.package_list(files), &session.file_scope, scopes))
}

/// `items` split for `signature(item)` and `resolve(item)`.
struct Split {
    /// Every token outside bodies, as [`items_fingerprint`] reads them,
    /// except that in the parameter and result types of named items
    /// (free functions, members, fields) only the shape of each type
    /// counts, not its names: changing `Int` to `String` there keeps the
    /// shape, `Int` to `Int?` does not.
    shape: u64,
    rest: u64,
    /// The same without free functions and fields: what must hold for
    /// them to come and go while every other item keeps its meaning.
    headers: Vec<Head>,
}

/// The items that may come and go, by the names that mark their readers and
/// their header: how many there are, their siblings and their owner.
type Movable = HashMap<(Vec<String>, u64), (usize, Vec<String>, Option<String>)>;

/// What the types of a program hold. A body can use a member without naming
/// it, nor the type it is of: `make() == make()` reads every field, and a
/// lambda given as an `any Sink` is held to the method of the trait. It is
/// checked again when a type it handles holds one that changed.
#[derive(Default)]
struct Holds {
    types: Vec<Held>,
    traits: Vec<Held>,
    /// The bounds of the type parameters.
    bounds: Vec<Vec<TraitId>>,
    /// The parameters and the result of each function.
    funcs: Vec<Vec<Ty>>,
}

/// A type or a trait: its name, and the types it is made of. A trait is
/// made of those of its members too, and of the traits it extends.
struct Held {
    name: String,
    of: Vec<Ty>,
    supers: Vec<TraitId>,
}

/// The types and the traits that hold one that changed.
struct Reaching {
    types: Vec<bool>,
    traits: Vec<bool>,
    any: bool,
}

impl Holds {
    fn of(hir: &Hir) -> Holds {
        let signature =
            |f: &crate::FuncDef| -> Vec<Ty> { f.params.iter().map(|p| p.ty).chain(std::iter::once(f.ret)).collect() };
        let fields = |f: &[crate::FieldDef]| f.iter().map(|f| f.ty).collect::<Vec<Ty>>();
        let types = hir.adts.iter().map(|a| Held {
            name: a.name.clone(),
            of: a.variants.iter().flat_map(|v| fields(&v.fields)).chain(fields(&a.fields)).chain(a.parent).collect(),
            supers: Vec::new(),
        });
        let traits = hir.traits.iter().map(|t| Held {
            name: t.name.clone(),
            of: t
                .members
                .iter()
                .flat_map(|m| signature(&hir.funcs[m.func.0 as usize]))
                .chain(fields(&t.fields))
                .collect(),
            supers: t.supers.iter().map(|s| s.trait_).collect(),
        });
        Holds {
            types: types.collect(),
            traits: traits.collect(),
            bounds: hir.params.iter().map(|p| p.bounds.iter().map(|b| b.trait_).collect()).collect(),
            funcs: hir.funcs.iter().map(signature).collect(),
        }
    }

    /// The types and the traits that hold one of the `owners`, by name.
    fn reaching(&self, tys: &TyTable, owners: &HashSet<&str>) -> Reaching {
        let named = |all: &[Held]| all.iter().map(|h| owners.contains(h.name.as_str())).collect::<Vec<bool>>();
        let mut out = Reaching { types: named(&self.types), traits: named(&self.traits), any: !owners.is_empty() };
        let mut again = out.any;
        while again {
            again = false;
            for (all, is_trait) in [(&self.types, false), (&self.traits, true)] {
                for (i, h) in all.iter().enumerate() {
                    if !(if is_trait { out.traits[i] } else { out.types[i] })
                        && (h.supers.iter().any(|s| out.traits[s.0 as usize])
                            || h.of.iter().any(|t| self.mentions(tys, &out, *t)))
                    {
                        if is_trait {
                            out.traits[i] = true
                        } else {
                            out.types[i] = true
                        }
                        again = true;
                    }
                }
            }
        }
        out
    }

    fn mentions(&self, tys: &TyTable, of: &Reaching, ty: Ty) -> bool {
        let is = |t: &Ty| self.mentions(tys, of, *t);
        // One made since is of a program these say nothing of.
        let has = |all: &[bool], i: u32| all.get(i as usize).copied().unwrap_or(true);
        match ty {
            Ty::Adt(a) => has(&of.types, a.0),
            Ty::Param(p) => self.bounds.get(p.0 as usize).is_none_or(|b| b.iter().any(|t| has(&of.traits, t.0))),
            Ty::Nullable(id) | Ty::App(id) | Ty::Dyn(id) | Ty::Fn(id) => match &tys.types[id.0 as usize] {
                TyData::Nullable(t) => is(t),
                TyData::App(a, args) => has(&of.types, a.0) || args.iter().any(is),
                TyData::Dyn(t) => has(&of.traits, t.trait_.0) || t.args.iter().any(is),
                TyData::Fn(params, ret, _) => params.iter().any(is) || is(ret),
            },
            _ => false,
        }
    }

    /// Whether `body` handles a value of one of these types, or calls a
    /// function that does.
    fn handles(&self, tys: &TyTable, of: &Reaching, body: &Body) -> bool {
        let mut seen: HashMap<Ty, bool> = HashMap::new();
        let mut is = |t: Ty| *seen.entry(t).or_insert_with(|| self.mentions(tys, of, t));
        of.any
            && (body.locals.iter().any(|l| is(l.ty))
                || body.exprs.iter().any(|e| {
                    is(e.ty)
                        || matches!(e.kind, crate::ExprKind::Call { func, .. }
                            if self.funcs.get(func.0 as usize).is_none_or(|f| f.iter().any(|t| is(*t))))
                }))
    }
}

/// The name of the type that declares the field `n`, or of the trait that
/// declares the function `n`.
fn owner_of(n: &SyntaxNode) -> Option<String> {
    let field = matches!(n.kind(), FIELD | BODY_FIELD);
    let is = |k| if field { matches!(k, CLASS_DECL | VALUE_DECL) } else { k == TRAIT_DECL };
    let owner = n.ancestors().skip(1).find(|a| is(a.kind()))?;
    owner.children().find(|c| c.kind() == NAME).map(|c| c.text().to_string())
}

/// A named item of [`Split`].
#[derive(Clone, Debug)]
struct Head {
    /// The names whose mention marks a body as its reader.
    names: Vec<String>,
    /// The whole header, with a field's place among its type's fields.
    hash: u64,
    /// A free function or a field: it may come and go without moving
    /// what `rest` holds (`resolve(item)`, `layout(item)`).
    movable: bool,
    /// For a field, every field of its type: when one comes or goes, the
    /// others move, and the bodies that read them by name are read again.
    siblings: Vec<String>,
    /// The type of a field, or the trait of a member of one.
    owner: Option<String>,
}

/// Members the language calls without their name appearing in the
/// caller's text: operators, indexing, loops, `in`, `use`, string
/// templates, hashing, builders, and what derived members read.
const IMPLICIT: &[&str] = &[
    "compare", "get", "set", "iterator", "next", "hasNext", "contains", "show", "hash", "equals", "close", "invoke",
    "builder", "default", "fromRaw", "parse", "count", "add", "sub", "mul", "div", "rem", "pow", "neg", "bitAnd",
    "bitOr", "bitXor", "bitNot", "shl", "shr", "lt", "le", "gt", "ge",
];

/// A function whose callers all name it: one declared at the top of a
/// file with no receiver, or a member of a class, trait or object that
/// the language never calls implicitly. (Extensions can be called on any
/// value of their type, and are left out.)
fn is_named_item(n: &SyntaxNode) -> bool {
    if n.kind() != FUN_DECL || n.children().any(|c| c.kind() == RECEIVER) {
        return false;
    }
    let name = n.children().find(|c| c.kind() == NAME).map(|c| c.text().to_string()).unwrap_or_default();
    // `main`'s result type decides whether an entry point is generated,
    // and each `some` type is a type parameter of its own.
    if name == "main" || name.starts_with("__") {
        return false;
    }
    if n.descendants().any(|d| d.kind() == SOME_TYPE && !d.ancestors().any(|a| a.kind() == FUN_BODY)) {
        return false;
    }
    match n.parent() {
        Some(p) if p.kind() == SOURCE_FILE => true,
        Some(p) if p.kind() == BODY => {
            p.parent().is_some_and(|t| matches!(t.kind(), CLASS_DECL | VALUE_DECL | ENUM_DECL | TRAIT_DECL))
                && !IMPLICIT.contains(&name.as_str())
        }
        _ => false,
    }
}

/// A field of a class or value type, neither annotated: its readers
/// name it (`p.x`, `x` in a member) or its type (constructor calls and
/// patterns, which may take fields by position).
fn is_named_field(n: &SyntaxNode) -> bool {
    let owner = match n.kind() {
        FIELD => n.parent().filter(|p| p.kind() == HEADER).and_then(|p| p.parent()),
        BODY_FIELD => n.parent().filter(|p| p.kind() == BODY).and_then(|p| p.parent()),
        _ => None,
    };
    // An annotation on the type (`@Builder`, `@Data`, `@Derive`) generates
    // members from the fields' types, which their callers do not name.
    owner.is_some_and(|t| matches!(t.kind(), CLASS_DECL | VALUE_DECL) && !t.children().any(|c| c.kind() == ANNOTATION))
        && !n.children().any(|c| c.kind() == ANNOTATION)
        && !inherited(n)
}

/// The names whose mention in a body's text marks it as a reader of the
/// item `n`: a function's name; a field's name and its type's name.
fn readers_names(n: &SyntaxNode) -> Vec<String> {
    let name = |n: &SyntaxNode| n.children().find(|c| c.kind() == NAME).map(|c| c.text().to_string());
    let mut out: Vec<String> = name(n).into_iter().collect();
    if matches!(n.kind(), FIELD | BODY_FIELD)
        && let Some(owner) = n.ancestors().find(|a| matches!(a.kind(), CLASS_DECL | VALUE_DECL))
    {
        out.extend(name(&owner));
    }
    out
}

/// Whether the field `n` belongs to an `open` class: its subclasses'
/// constructors read its type, and their fields come after it, all under
/// the subclasses' names.
fn inherited(n: &SyntaxNode) -> bool {
    n.ancestors().find(|a| matches!(a.kind(), CLASS_DECL | VALUE_DECL)).is_some_and(|owner| {
        owner
            .children_with_tokens()
            .take_while(|c| c.kind() != NAME)
            .flat_map(|c| match c {
                NodeOrToken::Node(n) => n.descendants_with_tokens().filter_map(|d| d.into_token()).collect(),
                NodeOrToken::Token(t) => vec![t],
            })
            .any(|t| t.text() == "open")
    })
}

/// The names of the fields of the type that declares the field `n`, in
/// order: the header's, then the body's.
fn fields_of(n: &SyntaxNode) -> Vec<String> {
    let Some(owner) = n.ancestors().find(|a| matches!(a.kind(), CLASS_DECL | VALUE_DECL)) else {
        return Vec::new();
    };
    let name = |n: &SyntaxNode| n.children().find(|c| c.kind() == NAME).map(|c| c.text().to_string());
    owner
        .children()
        .filter(|c| matches!(c.kind(), HEADER | BODY))
        .flat_map(|c| c.children())
        .filter(|f| matches!(f.kind(), FIELD | BODY_FIELD))
        .filter_map(|f| name(&f))
        .collect()
}

fn is_type(kind: dovy_syntax::SyntaxKind) -> bool {
    matches!(kind, PATH_TYPE | NULLABLE_TYPE | TUPLE_TYPE | FUN_TYPE | DYN_TYPE | ANY_TYPE | SOME_TYPE | SELF_TYPE)
}

fn split_items(files: &[std::rc::Rc<Outline>]) -> Split {
    let headers = files.iter().flat_map(|f| f.headers.iter().cloned()).collect();
    let of = |one: fn(&Outline) -> u64| hash(&files.iter().map(|f| one(f)).collect::<Vec<_>>());
    Split { shape: of(|f| f.shape), rest: of(|f| f.rest), headers }
}

/// What a check compares of one file, found once for each text of it.
struct Outline {
    items: u64,
    annotations: u64,
    shape: u64,
    rest: u64,
    headers: Vec<Head>,
}

impl Outline {
    fn of(p: &Parse) -> Outline {
        let (shape, headers) = split_pass(p, false);
        let (rest, _) = split_pass(p, true);
        Outline { items: items_fingerprint(p), annotations: annotations_fingerprint(p), shape, rest, headers }
    }
}

fn is_free(n: &SyntaxNode) -> bool {
    n.parent().is_some_and(|p| p.kind() == SOURCE_FILE)
}

fn split_pass(p: &Parse, skip_free: bool) -> (u64, Vec<Head>) {
    let mut shape = std::hash::DefaultHasher::new();
    let mut headers = Vec::new();
    {
        let mut walk = p.syntax().preorder_with_tokens();
        while let Some(event) = walk.next() {
            let WalkEvent::Enter(el) = event else { continue };
            match el {
                NodeOrToken::Node(n) if is_body(&n) => {
                    body_shape(&n).hash(&mut shape);
                    walk.skip_subtree();
                }
                // A generic function's type parameters are numbered in
                // declaration order, and an annotated one may declare more
                // (`@Foreign`, `@Export`): those stay in `rest`, so that
                // adding or removing one keeps every other id.
                NodeOrToken::Node(n)
                    if skip_free
                        && is_named_item(&n)
                        && is_free(&n)
                        && !n.children().any(|c| matches!(c.kind(), TYPE_PARAMS | ANNOTATION)) =>
                {
                    walk.skip_subtree();
                }
                // Fields too, with the commas between them: their readers
                // name them or their type.
                NodeOrToken::Node(n) if skip_free && is_named_field(&n) => walk.skip_subtree(),
                NodeOrToken::Token(t)
                    if skip_free
                        && t.kind() == COMMA
                        && t.parent()
                            .is_some_and(|h| h.kind() == HEADER && h.children().any(|f| is_named_field(&f))) => {}
                NodeOrToken::Node(n) if is_named_item(&n) || is_named_field(&n) => {
                    let mut head = std::hash::DefaultHasher::new();
                    n.kind().hash(&mut shape);
                    header(&n, false, &mut shape, &mut head);
                    let field = matches!(n.kind(), FIELD | BODY_FIELD);
                    let siblings = if field { fields_of(&n) } else { Vec::new() };
                    if field {
                        let name = n.children().find(|c| c.kind() == NAME).map(|c| c.text().to_string());
                        siblings.iter().position(|f| Some(f) == name.as_ref()).hash(&mut head);
                    }
                    let movable = field
                        || (n.kind() == FUN_DECL
                            && is_free(&n)
                            && !n.children().any(|c| matches!(c.kind(), TYPE_PARAMS | ANNOTATION)));
                    headers.push(Head {
                        names: readers_names(&n),
                        hash: head.finish(),
                        movable,
                        siblings,
                        owner: owner_of(&n),
                    });
                    walk.skip_subtree();
                }
                NodeOrToken::Node(n) => {
                    n.kind().hash(&mut shape);
                    said_text(&n).hash(&mut shape);
                }
                NodeOrToken::Token(t) if t.kind().is_trivia() => {}
                NodeOrToken::Token(t) => {
                    t.kind().hash(&mut shape);
                    t.text().hash(&mut shape);
                }
            }
        }
    }
    (shape.finish(), headers)
}

/// What the first pass reads of a body: whether there is one, whether its
/// result type is inferred, and what an `expose { }` block at its top
/// declares, which are members of a type (30.2).
fn body_shape(n: &SyntaxNode) -> (bool, Option<bool>, Option<String>) {
    let eq = n.children_with_tokens().any(|t| t.kind() == EQ);
    let first = n.children().next().map(|c| c.kind() == BLOCK);
    let exposed = n.parent().and_then(|f| crate::collect::exposed_of(&f)).map(|e| format!("{:?}", e.members));
    (eq, first, exposed)
}

/// The text of a clause as the messages of its callers show it, spaces
/// included: a call that is held to it follows more than its tokens.
fn said_text(n: &SyntaxNode) -> Option<String> {
    (n.kind() == CONTRACT).then(|| crate::conds::one_line(&n.text().to_string()))
}

/// Hash a free function's header: everything into `head`, and into
/// `shape` everything but the names inside its parameter and result types.
fn header(n: &SyntaxNode, in_type: bool, shape: &mut impl Hasher, head: &mut impl Hasher) {
    for child in n.children_with_tokens() {
        match child {
            NodeOrToken::Node(c) if is_body(&c) => {
                body_shape(&c).hash(shape);
                body_shape(&c).hash(head);
                // A `@Differentiable` function's body is read to write its
                // derivatives (`f__grad`, ...), which are items.
                if crate::diff::differentiable(n) {
                    c.text().to_string().hash(shape);
                }
            }
            NodeOrToken::Node(c) => {
                let typed = in_type || (is_type(c.kind()) && matches!(n.kind(), PARAM | RET_TYPE | FIELD | BODY_FIELD));
                c.kind().hash(shape);
                c.kind().hash(head);
                said_text(&c).hash(head);
                header(&c, typed, shape, head);
            }
            NodeOrToken::Token(t) if t.kind().is_trivia() => {}
            NodeOrToken::Token(t) => {
                t.kind().hash(head);
                t.text().hash(head);
                t.kind().hash(shape);
                if !in_type {
                    t.text().hash(shape);
                }
            }
        }
    }
}

/// The names a body's text mentions, hashed.
pub(crate) fn idents(source: &Source) -> Vec<u64> {
    let nodes: Vec<&SyntaxNode> = match source {
        Source::Fun { node, .. }
        | Source::Const { node, .. }
        | Source::Ctor { node, .. }
        | Source::Test { node, .. }
        | Source::ParentInit { node, .. }
        | Source::Lazy { node, .. }
        | Source::LazyGetter { node, .. }
        | Source::Setter { node, .. }
        | Source::LazyField { node, .. }
        | Source::Generated { node, .. }
        | Source::TraitInit { node, .. } => vec![node],
        Source::Default { expr, .. } => vec![expr],
        Source::Script { node, stmts, .. } => std::iter::once(node).chain(stmts).collect(),
        Source::FieldGetter { .. } | Source::FieldSetter { .. } | Source::TraitField { .. } => Vec::new(),
    };
    let mut out: Vec<u64> = nodes
        .iter()
        .flat_map(|n| n.descendants_with_tokens())
        .filter_map(|e| e.into_token())
        .filter(|t| t.text().starts_with(|c: char| c.is_alphabetic() || c == '_'))
        .map(|t| hash(t.text()))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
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
fn items_fingerprint(p: &Parse) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    {
        let mut walk = p.syntax().preorder_with_tokens();
        while let Some(event) = walk.next() {
            let WalkEvent::Enter(el) = event else { continue };
            match el {
                // A `@Differentiable` function's body is read to write its
                // derivatives (`f__grad`, ...), which are items.
                NodeOrToken::Node(n) if is_body(&n) && n.parent().is_some_and(|f| crate::diff::differentiable(&f)) => {
                    n.text().to_string().hash(&mut h);
                    walk.skip_subtree();
                }
                NodeOrToken::Node(n) if is_body(&n) => {
                    body_shape(&n).hash(&mut h);
                    walk.skip_subtree();
                }
                // The tree's shape too: the same tokens can parse into other
                // declarations when a line break between them goes.
                NodeOrToken::Node(n) => {
                    n.kind().hash(&mut h);
                    said_text(&n).hash(&mut h);
                }
                NodeOrToken::Token(t) if t.kind().is_trivia() => {}
                NodeOrToken::Token(t) => {
                    t.kind().hash(&mut h);
                    t.text().hash(&mut h);
                }
            }
        }
    }
    h.finish()
}

/// Every token of every annotation declaration, comments and spacing
/// left out: their bodies included, which [`items_fingerprint`] skips.
fn annotations_fingerprint(p: &Parse) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    {
        for decl in p.syntax().descendants().filter(|n| n.kind() == ANNOTATION_DECL) {
            for t in decl.descendants_with_tokens().filter_map(|e| e.into_token()) {
                if !t.kind().is_trivia() {
                    t.kind().hash(&mut h);
                    t.text().hash(&mut h);
                }
            }
        }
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
        Source::FieldSetter { file, adt, index } => hash(&(11u8, *file, adt.0, *index, func.0)),
        Source::TraitField { file, node } => hash(&(10u8, *file, node.text().to_string(), func.0)),
        Source::TraitInit { file, node, trait_ } => hash(&(12u8, *file, node.text().to_string(), trait_.0)),
        Source::Setter { file, node, guard } => hash(&(8u8, *file, node.text().to_string(), *guard)),
        Source::LazyField { file, node, field } => hash(&(9u8, *file, node.text().to_string(), *field)),
        // With all of the range that asked for it, which its positions are.
        Source::Generated { file, node, at } => {
            hash(&(3u8, *file, node.text().to_string(), u32::from(at.start()), u32::from(at.end())))
        }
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
        Source::ParentInit { file, node }
        | Source::Lazy { file, node }
        | Source::LazyGetter { file, node, .. }
        | Source::Setter { file, node, .. }
        | Source::LazyField { file, node, .. }
        | Source::TraitField { file, node }
        | Source::TraitInit { file, node, .. } => (*file, node.text_range()),
        Source::FieldGetter { file, .. } | Source::FieldSetter { file, .. } => (*file, span.range),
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
    for l in &mut body.locals {
        l.def = l.def.map(mv);
    }
    for t in &mut body.tested {
        t.shift(delta);
    }
    for k in &mut body.known {
        k.range = mv(k.range);
        for f in &mut k.facts {
            f.1 = (i64::from(f.1) + delta) as u32;
        }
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
