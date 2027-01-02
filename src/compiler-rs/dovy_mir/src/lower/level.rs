// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lists of one type that always have the same length (chapter 27.4).
//!
//! ```text
//! class Packets {
//!     var links: List<Int> = []
//!     var kinds: List<Int> = []
//!     fun add(kind: Int) {
//!         links.add(-1)
//!         kinds.add(kind)
//!     }
//!     fun last(at: Int): Bool = links[at] < 0 and kinds[at] == 0
//! }
//! ```
//!
//! What one list for each field of a record comes to, and what `@Soa`
//! writes. An index that is in range for one of them is in range for all, so
//! each of their checks reads the count of the first: the backend then sees
//! one check of `at` in `last`, and not two.
//!
//! They have the same length because every instance starts with them all
//! empty, and because the program changes their lengths only in runs of
//! statements that do the same to each of them, one right after the other:
//! so many times `add`, `removeLast` or `clear`. Nothing can see them halfway:
//!
//! - what a run gives to `add`, after its first statement, is a literal, a
//!   constant, a variable, a field or a comparison of these. None of it can
//!   fail, call code of the program or read a list;
//! - `add` fails only where the program ends, for want of memory;
//! - `removeLast` and `clear` are followed only for elements without
//!   references: letting go of one could run a `close()`;
//! - a `shared class`, whose fields other fibers use, is left out, and so is
//!   every type of a program with interrupt handlers.
//!
//! Anything else that could change the length of one of them, or that is not
//! understood here, takes it out. A list is a value: a copy of one that is
//! changed elsewhere changes none of these.

use std::collections::{BTreeMap, HashMap, HashSet};

use dovy_hir::{AdtId, AdtKind, Body, ExprId, ExprKind, FuncId, FuncKind, Hir, LocalId, Stmt, Ty};

use super::alone::{once, under};

/// The changes of a length that are followed.
const STEPS: [&str; 3] = ["List.add", "List.removeLast", "List.clear"];
/// What changes a list and not its length.
const KEEPS: [&str; 3] = ["List.set", "List.reserve", "List.reserveExtra"];

/// The lists that are looked at, and what was found.
pub(super) struct Level<'h> {
    hir: &'h Hir,
    /// Per type: the fields that may still have the same length, in groups.
    groups: BTreeMap<AdtId, Vec<Vec<usize>>>,
    /// The fields that a parameter of a constructor fills.
    filled: Vec<(FuncId, usize, AdtId, usize)>,
    /// Per constructor and parameter: whether some call gives it anything
    /// but an empty list.
    given: HashSet<(FuncId, usize)>,
    /// The parameters that some call leaves to their default.
    left: HashSet<(FuncId, usize)>,
}

/// One statement that changes the length of a list: the field, the path to
/// the object that has it, and which of [`STEPS`] it is.
struct Step {
    call: ExprId,
    adt: AdtId,
    field: usize,
    base: ExprId,
    what: usize,
}

impl<'h> Level<'h> {
    pub(super) fn new(hir: &'h Hir) -> Self {
        let mut groups = BTreeMap::new();
        for (i, def) in hir.adts.iter().enumerate() {
            let list = |t: Ty| hir.tys.adt_of(t).is_some_and(|(a, _)| Some(a) == hir.list);
            let lists: Vec<usize> =
                def.fields.iter().enumerate().filter(|(_, f)| !f.weak && list(f.ty)).map(|(k, _)| k).collect();
            let ours = hir.funcs.get(def.ctor.0 as usize).is_some_and(|c| c.span.file != hir.prelude_file);
            if lists.len() > 1
                && ours
                && def.kind != AdtKind::Enum
                && !def.open
                && def.parent.is_none()
                && !def.shared
                && hir.interrupts.is_empty()
            {
                groups.insert(AdtId(i as u32), vec![lists]);
            }
        }
        Level { hir, groups, filled: Vec::new(), given: HashSet::new(), left: HashSet::new() }
    }

    /// The fields found, each with the first of its group, once every body
    /// that the program may run was read.
    pub(super) fn found(&mut self) -> HashMap<(AdtId, usize), usize> {
        let hir = self.hir;
        // What the runtime calls gives what nobody here sees.
        let mut apart: HashSet<FuncId> = hir.exports.iter().chain(hir.runtime_calls.values()).copied().collect();
        apart.extend(hir.late.values().chain(hir.text_forms.values()));
        apart.extend(hir.gates.iter().chain(&hir.kernels).flat_map(|(a, b)| [*a, *b]));
        for (ctor, p, adt, field) in std::mem::take(&mut self.filled) {
            let default = || {
                let d = hir.func(ctor).params.get(p).and_then(|q| q.default);
                d.and_then(|d| hir.func(d).body.as_ref()).is_some_and(|b| b.root.is_some_and(|r| self.empty(b, r)))
            };
            let ok = !apart.contains(&ctor)
                && !self.given.contains(&(ctor, p))
                && (!self.left.contains(&(ctor, p)) || default());
            if !ok {
                self.out(adt, field);
            }
        }
        let mut found = HashMap::new();
        for (adt, groups) in &self.groups {
            for g in groups.iter().filter(|g| g.len() > 1) {
                found.extend(g.iter().map(|k| ((*adt, *k), g[0])));
            }
        }
        found
    }

    /// Whether `e` is a list just made, with no element.
    fn empty(&self, body: &Body, e: ExprId) -> bool {
        match &body.expr(e).kind {
            ExprKind::ListLit(elems) => elems.is_empty(),
            ExprKind::Call { func, args, .. } => {
                matches!(self.hir.func(*func).kind, FuncKind::Ctor { adt } if Some(adt) == self.hir.list)
                    && args.is_empty()
            }
            _ => false,
        }
    }

    /// The field that `e` reads, when it is one of those looked at.
    fn field(&self, body: &Body, e: ExprId) -> Option<(AdtId, usize, ExprId)> {
        let ExprKind::Field { base, index } = body.expr(e).kind else { return None };
        let (adt, _) = self.hir.adt_of(body.expr(base).ty)?;
        self.groups.get(&adt)?.iter().any(|g| g.contains(&index)).then_some((adt, index, base))
    }

    /// Something else may change the length of this list.
    fn out(&mut self, adt: AdtId, field: usize) {
        for g in self.groups.get_mut(&adt).into_iter().flatten() {
            g.retain(|k| *k != field);
        }
    }

    fn drop_field(&mut self, body: &Body, e: ExprId) {
        if let Some((adt, field, _)) = self.field(body, e) {
            self.out(adt, field);
        }
    }

    /// Read a function that the program may run.
    pub(super) fn body(&mut self, f: FuncId, body: &Body) {
        let Some(root) = body.root else { return };
        if self.groups.is_empty() {
            return;
        }
        let mut all = under(body, root, true);
        for (_, _, written) in &body.live_lanes {
            all.extend(under(body, *written, true));
        }
        // The runs first: what they change is not looked at again.
        let mut seen = HashSet::new();
        for &e in &all {
            if let ExprKind::Block { stmts, tail } = &body.expr(e).kind {
                self.runs(body, stmts, *tail, &mut seen);
            }
        }
        for &e in &all {
            match &body.expr(e).kind {
                ExprKind::Call { func, receiver, args, defaults, .. } => {
                    let def = self.hir.func(*func);
                    let changes = matches!(def.kind, FuncKind::Method { mutates: true, .. });
                    if let Some(r) = receiver
                        && changes
                        && !seen.contains(&e)
                        && !(self.of_list(*func) && KEEPS.contains(&def.name.as_str()))
                    {
                        self.drop_field(body, *r);
                    }
                    for (p, a) in args {
                        if def.params.get(*p).is_none_or(|q| q.inout) {
                            self.drop_field(body, *a);
                        }
                    }
                    if matches!(def.kind, FuncKind::Ctor { adt } if self.groups.contains_key(&adt)) {
                        for (p, a) in args {
                            if !self.empty(body, *a) {
                                self.given.insert((*func, *p));
                            }
                        }
                        self.left.extend(defaults.iter().map(|p| (*func, *p)));
                    }
                }
                ExprKind::CallValue { args, .. } | ExprKind::CallC { args, .. } => {
                    args.iter().for_each(|a| self.drop_field(body, *a));
                }
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        if let Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. } = s {
                            self.drop_field(body, *target);
                        }
                    }
                }
                ExprKind::New { adt, fields } if self.groups.contains_key(adt) => {
                    for (k, v) in fields.iter().enumerate() {
                        self.starts(f, body, root, (*adt, k), *v);
                    }
                }
                _ => {}
            }
        }
    }

    /// The field `k` of a new instance is given `v`.
    fn starts(&mut self, f: FuncId, body: &Body, root: ExprId, (adt, k): (AdtId, usize), v: ExprId) {
        if self.empty(body, v) {
            return;
        }
        // A variable of the constructor, which it names nowhere else.
        if let ExprKind::Local(l) = body.expr(v).kind
            && once(body, l)
        {
            if let Some(p) = body.params.iter().position(|x| *x == l) {
                if self.hir.adt(adt).ctor == f {
                    self.filled.push((f, p, adt, k));
                    return;
                }
            } else if self.made_empty(body, root, l) {
                return;
            }
        }
        self.out(adt, k);
    }

    /// Whether the variable `l` is a list made empty where it is declared.
    fn made_empty(&self, body: &Body, root: ExprId, l: LocalId) -> bool {
        under(body, root, false).into_iter().any(|e| {
            let ExprKind::Block { stmts, .. } = &body.expr(e).kind else { return false };
            stmts.iter().any(|s| matches!(s, Stmt::Let { local, init: Some(v) } if *local == l && self.empty(body, *v)))
        })
    }

    fn of_list(&self, f: FuncId) -> bool {
        let def = self.hir.func(f);
        matches!(def.kind, FuncKind::Method { adt, .. } if Some(adt) == self.hir.list)
            && def.span.file == self.hir.prelude_file
    }

    /// The runs of `stmts` and `tail`, which follows them: each splits the
    /// groups of its type by how often it changes each list. What it covers
    /// is added to `seen`.
    fn runs(&mut self, body: &Body, stmts: &[Stmt], tail: Option<ExprId>, seen: &mut HashSet<ExprId>) {
        let expr = |s: &Stmt| if let Stmt::Expr(e) = s { Some(*e) } else { None };
        let mut left: Vec<Option<ExprId>> = stmts.iter().map(expr).collect();
        left.push(tail);
        let mut run: Vec<Step> = Vec::new();
        for e in left {
            let step = e.and_then(|e| self.step(body, e));
            let goes_on = step.as_ref().is_some_and(|s| {
                run.first().is_some_and(|r| r.what == s.what && r.adt == s.adt && same_base(body, r.base, s.base))
                    && self.steady_args(body, s.call)
            });
            if !goes_on {
                self.split(&run);
                run.clear();
            }
            if let Some(s) = step {
                seen.insert(s.call);
                run.push(s);
            }
        }
        self.split(&run);
    }

    /// The change of a length that the statement `e` is.
    fn step(&self, body: &Body, e: ExprId) -> Option<Step> {
        let ExprKind::Call { func, receiver: Some(r), defaults, .. } = &body.expr(e).kind else { return None };
        let (adt, field, base) = self.field(body, *r)?;
        let what = STEPS.iter().position(|s| *s == self.hir.func(*func).name)?;
        let (_, of) = self.hir.tys.adt_of(body.expr(*r).ty)?;
        let quiet = what == 0 || self.plain(*of.first()?);
        (self.of_list(*func) && defaults.is_empty() && quiet && path(body, base)).then_some(Step {
            call: e,
            adt,
            field,
            base,
            what,
        })
    }

    /// Whether a value of type `ty` holds no references.
    fn plain(&self, ty: Ty) -> bool {
        matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char)
    }

    /// Whether what the call `e` gives neither fails, runs code of the
    /// program nor reads a list.
    fn steady_args(&self, body: &Body, e: ExprId) -> bool {
        let ExprKind::Call { args, .. } = &body.expr(e).kind else { return false };
        args.iter().all(|(_, a)| self.steady(body, *a))
    }

    fn steady(&self, body: &Body, e: ExprId) -> bool {
        match &body.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => true,
            ExprKind::Field { base, index } => {
                let weak = self.hir.adt_of(body.expr(*base).ty).is_none_or(|(a, _)| {
                    self.hir.adt(a).kind == AdtKind::Enum || self.hir.adt(a).fields.get(*index).is_none_or(|f| f.weak)
                });
                !weak && self.steady(body, *base)
            }
            ExprKind::Lift(x) | ExprKind::Upcast(x) => self.steady(body, *x),
            ExprKind::Binary(op, a, b) => {
                op.is_comparison() && self.plain(body.expr(*a).ty) && self.steady(body, *a) && self.steady(body, *b)
            }
            ExprKind::Logic(_, a, b) => self.steady(body, *a) && self.steady(body, *b),
            // A constant, which was computed before the program runs.
            ExprKind::Call { func, receiver: None, args, .. } if args.is_empty() => {
                let def = self.hir.func(*func);
                let value = def.body.as_ref().and_then(|b| b.root.map(|r| matches!(b.expr(r).kind, ExprKind::Lit(_))));
                matches!(def.kind, FuncKind::Free) && def.params.is_empty() && value == Some(true)
            }
            _ => false,
        }
    }

    fn split(&mut self, run: &[Step]) {
        let Some(first) = run.first() else { return };
        let times = |k: usize| run.iter().filter(|s| s.field == k).count();
        let mut out: Vec<Vec<usize>> = Vec::new();
        for g in self.groups.remove(&first.adt).into_iter().flatten() {
            let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            g.into_iter().for_each(|k| parts.entry(times(k)).or_default().push(k));
            out.extend(parts.into_values());
        }
        self.groups.insert(first.adt, out);
    }
}

/// Whether `e` names a variable, or a field of one: reading it runs nothing.
fn path(body: &Body, e: ExprId) -> bool {
    match body.expr(e).kind {
        ExprKind::Local(_) => true,
        ExprKind::Field { base, .. } => path(body, base),
        _ => false,
    }
}

/// Whether `a` and `b` are the same path. Nothing between two statements of
/// a run changes what it names: they change lists only.
fn same_base(body: &Body, a: ExprId, b: ExprId) -> bool {
    match (&body.expr(a).kind, &body.expr(b).kind) {
        (ExprKind::Local(x), ExprKind::Local(y)) => x == y,
        (ExprKind::Field { base: a, index: i }, ExprKind::Field { base: b, index: j }) => {
            i == j && same_base(body, *a, *b)
        }
        _ => false,
    }
}
