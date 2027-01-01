// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The contracts of the functions a body calls, and its own (chapter
//! 32.6). A call of a function with a `requires` computes its arguments
//! first; a statement before the call, empty where every clause is
//! proved, then holds the checks. An `ensures` is checked where the
//! function gives its result, as a type's condition is. `flow.rs` settles
//! both, and takes what a callee ensures as facts.

use dovy_syntax::TextRange;

use super::BodyCk;
use super::infer::Infer;
use super::known::Linear;
use super::typetest::a;
use crate::collect::Item;
use crate::contracts::kinds::enum_of;
use crate::contracts::state::fields_of;
use crate::contracts::{Asks, Clause, Named, Said};
use crate::{
    AdtKind, Arm, BinOp, Builtin, Expr, ExprId, ExprKind, FuncId, FuncKind, IntTy, InterpPart, Lit, LocalId, Logic,
    PatKind, Stmt, Ty,
};

/// The clauses a call must meet, settled where its statement stands.
#[derive(Debug, Clone)]
pub(super) struct Pledge {
    pub func: FuncId,
    pub call: TextRange,
    /// The temporary of each parameter, and the argument it holds; then
    /// those of the object of a method.
    pub args: Vec<Option<(LocalId, ExprId)>>,
    /// The place given to each `inout` parameter.
    pub places: Vec<Option<ExprId>>,
    /// The temporary for each number a clause names of what those places
    /// hold. It is made with the call, among the variables of the lambda
    /// the call stands in.
    pub held: Vec<(Named, LocalId)>,
    /// Where the clauses are those a foreign function ensures, which its
    /// caller checks after the call: what holds the result, if it gives one.
    pub gave: Option<Option<LocalId>>,
}

impl Pledge {
    /// Whether it is of the clauses after `ensures`.
    pub fn ensures(&self) -> bool {
        self.gave.is_some()
    }
}

/// What a test reads for a name of a clause: what is asked of a local, or
/// of a field of it, and what divides it.
struct Read<'n> {
    local: LocalId,
    path: &'n [usize],
    asks: Asks,
    ty: Ty,
    part: Option<(BinOp, i64)>,
    /// The sum it divides, of the reads before it, and nothing of `local`.
    sum: Option<&'n Linear>,
    /// Whether it is a count, or a count divided, which is never negative.
    counts: bool,
}

impl Read<'_> {
    /// The least and the greatest number it can be.
    fn ends(&self) -> Option<(i128, i128)> {
        let Ty::Int(t) = self.ty else { return None };
        Some((if self.counts { 0 } else { t.min() }, t.max()))
    }
}

/// What a test of `c` reads for each of its places: a local that is the
/// number itself or, with `false`, that has it as its part.
fn divided<'n>(reads: &[(LocalId, bool)], c: &'n Clause) -> Vec<Read<'n>> {
    let from = |(&(local, whole), n): (&(LocalId, bool), &'n Named)| {
        let path: &[usize] = if whole { &[] } else { &n.path };
        Read {
            local,
            path,
            asks: if whole { Asks::Itself } else { n.asks },
            ty: n.ty,
            part: n.part,
            sum: None,
            counts: n.asks == Asks::Count,
        }
    };
    let mut out: Vec<Read> = reads.iter().zip(&c.named).map(from).collect();
    // The second place of each name is read by the first.
    if let (Some(&(local, _)), false) = (reads.first(), c.sums.is_empty()) {
        out.extend(reads.iter().zip(&c.named).map(from));
        out.extend(c.sums.iter().map(|s| {
            let (path, asks, part) = (&[][..], Asks::Itself, Some((s.op, s.by)));
            Read { local, path, asks, ty: Ty::INT, part, sum: Some(&s.sum), counts: false }
        }));
    }
    out
}

/// Whether `func` has a clause of this kind.
pub(super) fn has_clause(hir: &crate::Hir, func: FuncId, ensures: bool) -> bool {
    hir.contracts.get(&func).is_some_and(|all| all.iter().any(|c| c.ensures == ensures))
}

/// The parameters that `said`, or with `holds` false its contrary, says are
/// not null, or of a type, whatever else it says.
fn filled(said: &Said, holds: bool, named: &[Named], out: &mut Vec<(usize, Option<Ty>)>) {
    let at = match said {
        Said::All(parts) if holds => return parts.iter().for_each(|p| filled(p, holds, named, out)),
        Said::Any(parts) if !holds => return parts.iter().for_each(|p| filled(p, holds, named, out)),
        Said::Not(a) => return filled(a, !holds, named, out),
        Said::Yes(at) => *at,
        _ => return,
    };
    let Named { param: Some(i), asks, path, old: false, .. } = &named[at] else { return };
    match asks {
        Asks::Null if path.is_empty() && !holds => out.push((*i, None)),
        Asks::Is(t) if path.is_empty() && holds => out.push((*i, Some(*t))),
        _ => {}
    }
}

impl BodyCk<'_> {
    /// The object of which `e` reads a field, and the number of the field,
    /// where it is a place: any field of a value, a `let` field of a class,
    /// and one in the header of a trait, which its property reads.
    pub(super) fn field_read(&self, e: ExprId) -> Option<(ExprId, usize)> {
        match *self.kind(e) {
            ExprKind::Field { base, index } => {
                let (adt, _) = self.cx.hir.adt_of(self.ty(base))?;
                let def = self.cx.hir.adt(adt);
                let fixed = def.kind == AdtKind::Value || def.fields.get(index).is_some_and(|f| !f.mutable);
                fixed.then_some((base, index))
            }
            ExprKind::Call { func, receiver: Some(on), .. } => {
                let FuncKind::Trait { trait_, index } = self.cx.hir.funcs[func.0 as usize].kind else { return None };
                let def = self.cx.hir.trait_def(trait_);
                if def.fields.is_empty() {
                    return None;
                }
                let name = &def.members.get(index).filter(|m| m.getter)?.name;
                let at = def.fields.iter().position(|f| f.name == *name && !f.mutable)?;
                Some((self.object_of(on), at))
            }
            _ => None,
        }
    }

    /// The clauses of a function expanded for its types are not checked.
    pub(super) fn refuse_reflective(&mut self, func: FuncId, name: &str, range: TextRange) {
        if self.cx.hir.contracts.contains_key(&func) {
            self.error_help(
                range,
                format!("`{name}` reads its types while compiling, and its `requires` or `ensures` is not checked yet"),
                "leave the clauses out, and write `require(...)` in the body (32.16)",
            );
        }
    }

    /// Whether `func` has a clause of this kind.
    pub(super) fn has_clause(&self, func: FuncId, ensures: bool) -> bool {
        has_clause(&self.cx.hir, func, ensures)
    }

    /// The clauses of `func` of one kind, in the order written.
    pub(super) fn clauses(&self, func: FuncId, ensures: bool) -> Vec<Clause> {
        let all = self.cx.hir.contracts.get(&func);
        all.into_iter().flatten().filter(|c| c.ensures == ensures).cloned().collect()
    }

    /// A parameter that a `requires` says is not null, or a `T`, is read as
    /// a `T` in the body, as after `if a != null` and `if a is T`.
    pub(super) fn required_types(&mut self) {
        let mut all: Vec<(usize, Option<Ty>)> = Vec::new();
        self.tested_types();
        for c in self.clauses(self.func, false) {
            filled(&c.said, true, &c.named, &mut all);
        }
        let params = self.own_params();
        for (i, of) in all {
            let Some(&l) = params.get(i) else { continue };
            let local = &self.body.locals[l.0 as usize];
            if !local.mutable
                && let Some(t) = of.or_else(|| self.cx.hir.inner(local.ty))
            {
                self.narrow.push((l, t));
            }
        }
    }

    /// Whether a value held by an `any` can be of the type its clauses test
    /// it for.
    fn tested_types(&mut self) {
        let mut all = self.clauses(self.func, false);
        all.extend(self.clauses(self.func, true));
        for c in all {
            for n in &c.named {
                let Asks::Is(to) = n.asks else { continue };
                let from = match n.param {
                    Some(i) => self.named_params().get(i).map(|l| self.body.locals[l.0 as usize].ty),
                    None => Some(self.cx.hir.funcs[self.func.0 as usize].ret),
                };
                let Some(from) = from.map(|t| self.part_ty(t, &n.path)) else { continue };
                // A clause of a trait's member is read where it is written.
                if self.decl.as_ref().is_some_and(|d| d.text_range().contains_range(c.range)) {
                    self.testable(from, to, c.range);
                }
            }
        }
    }

    /// The clauses of code kept beside the body, which was not read, are
    /// checked as it runs.
    pub(super) fn check_the_rest(&mut self) {
        let mut pledges: Vec<_> = std::mem::take(&mut self.pledges).into_iter().collect();
        pledges.sort_by_key(|p| p.0.0);
        for (at, pledge) in pledges {
            let (opaque, clauses): (Vec<_>, Vec<_>) = self
                .clauses(pledge.func, pledge.ensures())
                .into_iter()
                .partition(|c| !c.ensures && !c.calls.is_empty());
            opaque.iter().for_each(|c| self.not_known(c, &pledge));
            self.check_pledge(at, &clauses, &pledge);
        }
        let mut ends: Vec<_> = std::mem::take(&mut self.ends).into_iter().collect();
        ends.sort_by_key(|e| e.0.0);
        let clauses = self.clauses(self.func, true);
        for (value, tmp) in ends {
            self.check_ensured(value, tmp, &clauses);
        }
        let mut tries: Vec<_> = std::mem::take(&mut self.tries).into_iter().collect();
        tries.sort_by_key(|e| e.0);
        for e in tries {
            self.check_early(e, &clauses);
        }
        self.keep_olds();
    }

    /// The arguments of a call of `func`, which has a `requires`: each is
    /// computed into a temporary, those left out too, and the statement
    /// that checks the clauses comes after them.
    pub(super) fn pledge(
        &mut self,
        func: FuncId,
        receiver: Option<ExprId>,
        written: &mut Vec<(usize, ExprId)>,
        inf: &Infer,
        range: TextRange,
    ) -> Vec<Option<(LocalId, ExprId)>> {
        self.pledged.insert((func, range));
        let params = self.cx.hir.funcs[func.0 as usize].params.clone();
        let on = receiver.and_then(|r| self.hold_receiver(func, r, &params, written));
        for (i, p) in params.iter().enumerate() {
            if let Some(d) = p.default
                && !written.iter().any(|(w, _)| *w == i)
            {
                let targs = self.default_targs(d, inf);
                let ty = inf.apply(&mut self.cx.hir, p.ty);
                let kind = ExprKind::Call { func: d, receiver: None, args: Vec::new(), defaults: Vec::new(), targs };
                let value = self.alloc(kind, ty, range);
                written.push((i, value));
            }
        }
        let (mut args, mut places) = (vec![None; params.len() + 1], vec![None; params.len() + 1]);
        let mut held: Vec<(Named, LocalId)> = Vec::new();
        let clauses = self.clauses(func, false);
        let mut hold = |ck: &mut Self, i: usize, ty: Ty| {
            for n in clauses.iter().flat_map(|c| &c.named).filter(|n| n.param == Some(i)) {
                if !held.iter().any(|h| h.0.same(n)) {
                    // The enum may be made of the types of this call.
                    let ty = if n.asks == Asks::Variant { ck.part_ty(ty, &n.path) } else { n.ty };
                    held.push((n.clone(), ck.temp(ty)));
                }
            }
        };
        if let Some(r) = receiver {
            args[params.len()] = on;
            if let (Some((local, _)), Some(&c)) = (on, self.cx.hir.param_conds.get(&(func, crate::conds::RECEIVER))) {
                self.meets(local, c);
            }
            if on.is_none() {
                places[params.len()] = Some(self.object_of(r));
                let ty = self.ty(self.object_of(r));
                hold(self, params.len(), ty);
            }
        }
        // What a C function takes for its `...` is no parameter.
        for (i, e) in written.iter_mut().filter(|w| w.0 < params.len()) {
            if params[*i].inout {
                places[*i] = Some(*e);
                let ty = self.ty(*e);
                hold(self, *i, ty);
                continue;
            }
            let ty = self.ty(*e);
            let local = self.temp(ty);
            self.inout_copies.0.push(Stmt::Let { local, init: Some(*e) });
            // The argument was asked for the condition, and a value left
            // out meets it where it is given.
            if let Some(&c) = self.cx.hir.param_conds.get(&(func, *i)) {
                self.meets(local, c);
            }
            args[*i] = Some((local, *e));
            *e = self.alloc(ExprKind::Local(local), ty, range);
        }
        let at = self.alloc(ExprKind::Block { stmts: Vec::new(), tail: None }, Ty::Unit, range);
        self.inout_copies.0.push(Stmt::Expr(at));
        self.pledges.insert(at, Pledge { func, call: range, args: args.clone(), places, held, gave: None });
        args
    }

    /// Whether the caller of `func` checks what it ensures: C keeps no word
    /// the compiler can prove.
    pub(super) fn ensured_by_caller(&self, func: FuncId) -> bool {
        self.cx.hir.foreign.contains(&func) && self.has_clause(func, true)
    }

    /// `call`, of such a function: the clauses are checked after it.
    pub(super) fn checked_after(&mut self, func: FuncId, args: Vec<Option<(LocalId, ExprId)>>, call: ExprId) -> ExprId {
        let (ty, range) = (self.ty(call), self.range(call));
        let result = (ty != Ty::Unit).then(|| self.temp(ty));
        let at = self.alloc(ExprKind::Block { stmts: Vec::new(), tail: None }, Ty::Unit, range);
        let (places, held) = (vec![None; args.len()], Vec::new());
        self.pledges.insert(at, Pledge { func, call: range, args, places, held, gave: Some(result) });
        let first = match result {
            Some(local) => Stmt::Let { local, init: Some(call) },
            None => Stmt::Expr(call),
        };
        let tail = result.map(|l| self.alloc(ExprKind::Local(l), ty, range));
        self.alloc(ExprKind::Block { stmts: vec![first, Stmt::Expr(at)], tail }, ty, range)
    }

    /// `call`, of a function with a `requires` that is used as a value: the
    /// clauses are checked first, on the parameters of its lambda.
    pub(super) fn checked_entry(&mut self, func: FuncId, args: Vec<Option<(LocalId, ExprId)>>, call: ExprId) -> ExprId {
        let range = self.range(call);
        self.pledged.insert((func, range));
        let at = self.alloc(ExprKind::Block { stmts: Vec::new(), tail: None }, Ty::Unit, range);
        let (places, held) = (vec![None; args.len()], Vec::new());
        self.pledges.insert(at, Pledge { func, call: range, args, places, held, gave: None });
        let kind = ExprKind::Block { stmts: vec![Stmt::Expr(at)], tail: Some(call) };
        self.alloc(kind, self.ty(call), range)
    }

    /// The receiver of the call is computed before the arguments, and so
    /// before the temporaries that hold them. Gives the variable that holds
    /// it and its value, unless the call changes it where it is.
    ///
    /// A variable that may change is read where it is all the same when
    /// nothing runs between it and the call: every argument is written, and
    /// each is a constant or another variable.
    fn hold_receiver(
        &mut self,
        func: FuncId,
        receiver: ExprId,
        params: &[crate::Param],
        written: &[(usize, ExprId)],
    ) -> Option<(LocalId, ExprId)> {
        let at = self.object_of(receiver);
        if let ExprKind::Local(l) = *self.kind(at) {
            let stays = |e: ExprId| match *self.kind(e) {
                ExprKind::Local(other) => other != l,
                ExprKind::Lit(_) => true,
                _ => false,
            };
            let all = params.iter().enumerate().all(|(i, p)| p.default.is_none() || written.iter().any(|w| w.0 == i));
            if !self.body.locals[l.0 as usize].mutable
                || !self.changes_receiver(func) && all && written.iter().all(|w| stays(w.1))
            {
                return Some((l, at));
            }
        }
        let mut pre = Vec::new();
        let mut held = None;
        if self.changes_receiver(func) {
            // It is changed where it is: only what it is reached through
            // is computed first.
            self.settle_base(at, &mut pre);
        } else {
            let (ty, range) = (self.ty(at), self.range(at));
            let local = self.temp(ty);
            let init = self.alloc(self.kind(at).clone(), ty, range);
            self.moved(at, init);
            pre.push(Stmt::Let { local, init: Some(init) });
            self.body.exprs[at.0 as usize].kind = ExprKind::Local(local);
            held = Some((local, init));
        }
        self.inout_copies.0.extend(pre);
        held
    }

    /// The object `receiver` gives, before it is seen as a type above its
    /// own.
    pub(super) fn object_of(&self, receiver: ExprId) -> ExprId {
        let mut at = receiver;
        while let ExprKind::Upcast(x) = *self.kind(at) {
            at = x;
        }
        at
    }

    /// Checks the clauses at `at`, the statement before the call.
    pub(super) fn check_pledge(&mut self, at: ExprId, clauses: &[Clause], pledge: &Pledge) {
        let range = self.range(at);
        let mut stmts = Vec::new();
        let mut kept = Vec::new();
        for c in clauses {
            let mut reads = Vec::new();
            for n in &c.named {
                let Some(i) = n.param else {
                    reads.extend(pledge.gave.flatten().map(|l| (l, false)));
                    continue;
                };
                if let Some((l, _)) = pledge.args[i] {
                    reads.push((l, false));
                } else if let Some(at) = pledge.places[i]
                    && let Some(&(_, local)) = pledge.held.iter().find(|h| h.0.same(n))
                {
                    // An `inout` parameter begins with what its place holds.
                    if !kept.contains(&local) {
                        let secret = self.secret(at).or_else(|| self.secret_path(self.ty(at), &n.path));
                        self.keep_secret(local, secret);
                        let read = self.copied_place(at);
                        let read = self.part_read(read, &n.path, n.asks, range);
                        stmts.push(Stmt::Let { local, init: Some(read) });
                        kept.push(local);
                    }
                    reads.push((local, true));
                }
            }
            let whole = |i: Option<usize>| i.map_or(pledge.gave.flatten(), |i| Some(pledge.args[i]?.0));
            stmts.extend(self.clause_check(pledge.func, c, &reads, &whole, range));
        }
        self.body.exprs[at.0 as usize].kind = ExprKind::Block { stmts, tail: None };
    }

    /// The place `e` read again: a variable, or a field reached from one.
    fn copied_place(&mut self, e: ExprId) -> ExprId {
        let kind = match self.kind(e).clone() {
            ExprKind::Field { base, index } => ExprKind::Field { base: self.copied_place(base), index },
            ExprKind::NonNull(x) => ExprKind::NonNull(self.copied_place(x)),
            ExprKind::Downcast(x) => ExprKind::Downcast(self.copied_place(x)),
            ExprKind::Upcast(x) => ExprKind::Upcast(self.copied_place(x)),
            kind => kind,
        };
        self.alloc(kind, self.ty(e), self.range(e))
    }

    /// Where the function's word is said to be kept for `value`: at the
    /// `}` of a body that gives nothing.
    pub(super) fn end_range(&self, value: ExprId) -> TextRange {
        let range = self.range(value);
        match self.kind(value) {
            ExprKind::Block { tail: None, .. } if !range.is_empty() => {
                TextRange::new(range.end() - dovy_syntax::TextSize::from(1), range.end())
            }
            _ => range,
        }
    }

    /// The checks of the function's clauses on its result, `tmp`.
    fn own_checks(&mut self, clauses: &[Clause], tmp: Option<LocalId>, range: TextRange) -> Vec<Stmt> {
        let mut out = Vec::new();
        for c in clauses {
            let mut reads = Vec::new();
            for n in &c.named {
                match (n.param, tmp) {
                    (Some(i), _) if n.old => {
                        let old = self.old_local(n);
                        let secret = self.secret_part(self.named_params()[i], &n.path);
                        self.keep_secret(old, secret);
                        reads.push((old, true));
                    }
                    (Some(i), _) => reads.push((self.named_params()[i], false)),
                    (None, Some(tmp)) => reads.push((tmp, false)),
                    (None, None) => {}
                }
            }
            let own = self.named_params();
            let whole = |i: Option<usize>| i.map_or(tmp, |i| Some(own[i]));
            out.extend(self.clause_check(self.func, c, &reads, &whole, range));
        }
        out
    }

    /// Checks the clauses of the function on its result, where `value` is
    /// computed, keeping its id. `tmp` holds it, unless it is `()`.
    pub(super) fn check_ensured(&mut self, value: ExprId, tmp: Option<LocalId>, clauses: &[Clause]) {
        let (ty, range) = (self.ty(value), self.end_range(value));
        if let Some(tmp) = tmp {
            let secret = self.secret(value);
            self.keep_secret(tmp, secret);
        }
        let checks = self.own_checks(clauses, tmp, range);
        let tail = tmp.map(|tmp| self.alloc(ExprKind::Local(tmp), ty, range));
        let moved = ExprId(self.body.exprs.len() as u32);
        let mut stmts = vec![match tmp {
            Some(local) => Stmt::Let { local, init: Some(moved) },
            None => Stmt::Expr(moved),
        }];
        stmts.extend(checks);
        self.replace(value, moved, ExprKind::Block { stmts, tail });
    }

    /// `value` is now `kind`, and what it was is `moved`, the next id.
    fn replace(&mut self, value: ExprId, moved: ExprId, kind: ExprKind) {
        let old = self.body.expr(value);
        let whole = Expr { kind, ty: old.ty, span: old.span };
        let old = std::mem::replace(&mut self.body.exprs[value.0 as usize], whole);
        self.body.exprs.push(old);
        self.moved(value, moved);
    }

    /// Checks the clauses where the `?` at `e` ends the function: what it
    /// tests is computed first, and they are checked when it is an `Err`
    /// or null, which is then the function's result.
    pub(super) fn check_early(&mut self, e: ExprId, clauses: &[Clause]) {
        let ExprKind::Try(value) = *self.kind(e) else { return };
        let (ty, range) = (self.ty(value), self.range(e));
        let local = self.temp(ty);
        let read = self.alloc(ExprKind::Local(local), ty, range);
        // The clauses that ask of the result are given it.
        let asked = clauses.iter().any(|c| c.named.iter().any(|n| n.param.is_none()) || !c.calls.is_empty());
        let ret = self.cx.hir.funcs[self.func.0 as usize].ret;
        let mut stmts = Vec::new();
        let mut tmp = None;
        let cond = match (self.cx.hir.result_of(ty), self.cx.hir.result) {
            (Some((_, err)), Some(adt)) => {
                let mut fields = Vec::new();
                if asked && let Some((_, kept)) = self.cx.hir.result_of(ret) {
                    let bound = self.temp(err);
                    fields.push((0, self.alloc_pat(PatKind::Bind(bound), err, range)));
                    let error = self.alloc(ExprKind::Local(bound), err, range);
                    self.coerce(error, kept);
                    tmp = Some(self.alloc(ExprKind::Variant { adt, variant: 1, fields: vec![(0, error)] }, ret, range));
                }
                let pat = self.alloc_pat(PatKind::Variant { adt, variant: 1, fields }, ty, range);
                ExprKind::Matches { value: read, pat }
            }
            _ => {
                if asked && matches!(ret, Ty::Nullable(_)) {
                    tmp = Some(self.alloc(ExprKind::Lit(Lit::Null), ret, range));
                }
                ExprKind::IsNull { value: read, negated: false }
            }
        };
        let tmp = tmp.map(|given| {
            let local = self.temp(ret);
            let secret = self.secret(value);
            self.keep_secret(local, secret);
            stmts.push(Stmt::Let { local, init: Some(given) });
            local
        });
        let cond = self.alloc(cond, Ty::Bool, range);
        stmts.extend(self.own_checks(clauses, tmp, range));
        let then = self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range);
        let test = self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range);
        let again = self.alloc(ExprKind::Local(local), ty, range);
        self.body.exprs[e.0 as usize].kind = ExprKind::Try(again);
        let moved = ExprId(self.body.exprs.len() as u32);
        let stmts = vec![Stmt::Let { local, init: Some(value) }, Stmt::Expr(test)];
        self.replace(e, moved, ExprKind::Block { stmts, tail: Some(moved) });
    }

    /// The temporary that holds what `n` was on entry.
    fn old_local(&mut self, n: &Named) -> LocalId {
        if let Some(o) = self.olds.iter().find(|o| o.0.same(n)) {
            return o.1;
        }
        let local = self.temp(n.ty);
        self.olds.push((n.clone(), local));
        local
    }

    /// The body begins by keeping what its checks read on entry.
    fn keep_olds(&mut self) {
        let Some(root) = self.body.root.filter(|_| !self.olds.is_empty()) else { return };
        let (ty, range) = (self.ty(root), self.range(root));
        let mut stmts = Vec::new();
        for (n, local) in std::mem::take(&mut self.olds) {
            let Some(from) = n.param.map(|i| self.named_params()[i]) else { continue };
            let read = Read {
                local: from,
                path: &n.path,
                asks: n.asks,
                ty: n.ty,
                part: None,
                sum: None,
                counts: n.asks == Asks::Count,
            };
            let read = self.read_named(&[read], 0, range);
            stmts.push(Stmt::Let { local, init: Some(read) });
        }
        let gives = !matches!(ty, Ty::Unit | Ty::Never);
        if !gives {
            stmts.push(Stmt::Expr(root));
        }
        self.body.root = Some(self.alloc(ExprKind::Block { stmts, tail: gives.then_some(root) }, ty, range));
    }

    /// The expression `from` is now `to`: a `super.m()` still runs the
    /// member it names, and what is proved of it stays proved.
    pub(super) fn moved(&mut self, from: ExprId, to: ExprId) {
        self.moves.push((from, to));
        for e in self.body.direct.iter_mut().filter(|e| **e == from) {
            *e = to;
        }
    }

    /// The parameters written in the signature: a method has `self` before
    /// them.
    pub(super) fn own_params(&self) -> Vec<LocalId> {
        let written = self.cx.hir.funcs[self.func.0 as usize].params.len();
        let first = self.body.params.len().saturating_sub(written);
        self.body.params[first..].to_vec()
    }

    /// The variables a clause names by the index of a parameter: `self` is
    /// after them.
    pub(super) fn named_params(&self) -> Vec<LocalId> {
        self.own_params().into_iter().chain(self.self_local).collect()
    }

    /// Whether a call of `func` changes what it is given for the parameter
    /// `i` where it is: the object of a `mut fun` comes after them.
    pub(super) fn takes_inout(&self, func: FuncId, i: usize) -> bool {
        self.cx.hir.funcs[func.0 as usize].params.get(i).map_or_else(|| self.changes_receiver(func), |p| p.inout)
    }

    /// Reports the calls of a function with a `requires` that were not made
    /// by naming it, such as an operator: nothing checks the clauses there.
    pub(super) fn unpledged(&mut self) {
        if self.cx.hir.contracts.is_empty() {
            return;
        }
        let mut found = Vec::new();
        for e in &self.body.exprs {
            if let ExprKind::Call { func, .. } = e.kind
                && self.has_clause(func, false)
                && !self.pledged.contains(&(func, e.span.range))
                && !found.contains(&(func, e.span.range))
            {
                found.push((func, e.span.range));
            }
        }
        for (func, range) in found {
            let name = self.short_name(func);
            self.error_help(
                range,
                format!("`{name}` has a `requires`, which is not checked yet where it is called in this way"),
                format!("call it by its name: `{name}(...)`"),
            );
        }
    }

    /// The clause `c` as a test: what it names is read from `reads`, a local
    /// that is the number itself or, with `false`, that has it as its part,
    /// and `whole` holds what its predicates are called with.
    pub(super) fn clause_test(
        &mut self,
        c: &Clause,
        reads: &[(LocalId, bool)],
        whole: &dyn Fn(Option<usize>) -> Option<LocalId>,
        range: TextRange,
    ) -> Option<ExprId> {
        if reads.len() != c.named.len() {
            return None;
        }
        let calls = c.calls.iter().map(|call| self.clause_call(call, whole, range)).collect::<Option<Vec<_>>>()?;
        let divided = divided(reads, c);
        Some(self.said_test(&c.said, &divided, &calls, range))
    }

    /// `require(clause, "`f` requires `a <= b`: a is 3, b is 1")`.
    fn clause_check(
        &mut self,
        func: FuncId,
        c: &Clause,
        reads: &[(LocalId, bool)],
        whole: &dyn Fn(Option<usize>) -> Option<LocalId>,
        range: TextRange,
    ) -> Option<Stmt> {
        let test = self.clause_test(c, reads, whole, range)?;
        let divided = divided(reads, c);
        let word = if c.ensures { "ensures" } else { "requires" };
        let text = format!("`{}` {word} `{}`", self.short_name(func), c.text);
        let named: Vec<&Named> = c.named.iter().collect();
        let parts = self.shown_names(text, &named, &divided, range);
        let message = self.alloc(ExprKind::Interp(parts), Ty::Str, range);
        Some(Stmt::Expr(self.alloc(ExprKind::Builtin(Builtin::Require, vec![test, message]), Ty::Unit, range)))
    }

    /// `text`, then what each name holds, as `reads` read them: `: a is 3, b
    /// is 1`.
    fn shown_names(&mut self, text: String, named: &[&Named], reads: &[Read], range: TextRange) -> Vec<InterpPart> {
        let (mut parts, mut before) = (Vec::new(), text);
        // What is divided is shown, and not what the division gives.
        for (k, n) in named.iter().enumerate().filter(|(_, n)| n.part.is_none()) {
            before += &format!("{} {} is ", if k == 0 { ":" } else { "," }, n.name);
            if let Some(secret) = self.secret_part(reads[k].local, reads[k].path) {
                before += if secret.is_empty() { "not shown" } else { "`@Hidden`" };
                continue;
            }
            parts.push(InterpPart::Text(std::mem::take(&mut before)));
            let read = self.read_named(reads, k, range);
            let read = self.kind_text(read, n.asks, range);
            parts.push(InterpPart::Expr(read));
        }
        if !before.is_empty() {
            parts.push(InterpPart::Text(before));
        }
        parts
    }

    /// The same for what the conditions `sums` name of the fields of `tmp`,
    /// each once.
    pub(super) fn shown_parts(
        &mut self,
        text: String,
        tmp: LocalId,
        sums: &[Clause],
        range: TextRange,
    ) -> Vec<InterpPart> {
        let mut names: Vec<&Named> = Vec::new();
        for n in sums.iter().flat_map(|c| &c.named).filter(|n| n.part.is_none()) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        let mut reads: Vec<Read> = Vec::new();
        for n in &names {
            reads.push(Read {
                local: tmp,
                path: &n.path,
                asks: n.asks,
                ty: n.ty,
                part: None,
                sum: None,
                counts: n.asks == Asks::Count,
            });
        }
        self.shown_names(text, &names, &reads, range)
    }

    /// The value `read` of what `asks` says, as a message shows it: `null`,
    /// `a Circle`, or the name of a variant.
    fn kind_text(&mut self, read: ExprId, asks: Asks, range: TextRange) -> ExprId {
        let text = |ck: &mut Self, w: &str| ck.alloc(ExprKind::Lit(Lit::Str(w.into())), Ty::Str, range);
        let kind = match asks {
            Asks::Variant => {
                let ty = self.ty(read);
                let Some(adt) = enum_of(&self.cx.hir, ty) else { return read };
                let names: Vec<String> = self.cx.hir.adt(adt).variants.iter().map(|v| v.name.clone()).collect();
                let mut arms = Vec::new();
                for (variant, name) in names.iter().enumerate() {
                    let pat = Some(self.alloc_pat(PatKind::Variant { adt, variant, fields: Vec::new() }, ty, range));
                    let body = text(self, name);
                    arms.push(Arm { pat, guard: None, body });
                }
                ExprKind::Match { scrutinee: Some(read), arms }
            }
            Asks::Null | Asks::Is(_) => {
                let [yes, no] = self.words_of(asks);
                let (then, els) = (text(self, &yes), text(self, &no));
                ExprKind::If { cond: read, then, els: Some(els) }
            }
            _ => return read,
        };
        self.alloc(kind, Ty::Str, range)
    }

    /// How a message says yes and no to what `asks` asks.
    pub(super) fn words_of(&self, asks: Asks) -> [String; 2] {
        match asks {
            Asks::Null => ["null".into(), "not null".into()],
            Asks::Is(t) => {
                let name = self.show(t);
                [format!("{} `{name}`", a(&name)), format!("not {} `{name}`", a(&name))]
            }
            _ => ["true".into(), "false".into()],
        }
    }

    pub(super) fn short_name(&self, func: FuncId) -> String {
        let name = &self.cx.hir.funcs[func.0 as usize].name;
        // `half$body`, the body of a function an annotation wraps, is `half`.
        let last = name.rsplit('.').next().unwrap_or(name);
        last.split('$').next().unwrap_or(last).to_string()
    }

    /// The count of the collection `read`, or the `byteCount` of a string.
    fn count_member(&mut self, read: ExprId, range: TextRange) -> ExprId {
        let member = if self.ty(read) == Ty::Str { "byteCount" } else { "count" };
        self.member_of(read, member, range, range)
    }

    fn read_named(&mut self, reads: &[Read], at: usize, range: TextRange) -> ExprId {
        let r = &reads[at];
        if let (Some(sum), Some((op, by))) = (r.sum, r.part) {
            let sum = self.exact_sum(sum, reads, range);
            let by = self.int_lit(by.into(), IntTy::I64, range);
            return self.exact(if op == BinOp::Div { "__exactDiv" } else { "__exactRem" }, vec![sum, by], range);
        }
        let ty = self.body.locals[r.local.0 as usize].ty;
        let read = self.alloc(ExprKind::Local(r.local), ty, range);
        let read = self.part_read(read, r.path, r.asks, range);
        let Some((op, by)) = r.part else { return read };
        let by = self.alloc(ExprKind::Lit(Lit::Int(by.into())), r.ty, range);
        self.alloc(ExprKind::Binary(op, read, by), r.ty, range)
    }

    /// The type of the field of a `ty` that `path` leads to.
    pub(super) fn part_ty(&mut self, ty: Ty, path: &[usize]) -> Ty {
        let mut ty = ty;
        for &index in path {
            let Some((adt, args)) = self.cx.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else {
                // A field in the header of a trait.
                let Some((raw, s)) = fields_of(&self.cx.hir, ty).map(|(all, s)| (all[index].ty, s)) else { return ty };
                ty = self.cx.hir.subst(raw, &s);
                continue;
            };
            let raw = self.field_ty(adt, index);
            let s: Vec<_> = self.cx.hir.adt(adt).generics.iter().copied().zip(args).collect();
            ty = self.cx.hir.subst(raw, &s);
        }
        ty
    }

    /// What is asked of the field of `base` that `path` leads to. A clause
    /// reads the fields its function sees, wherever it is checked.
    fn part_read(&mut self, base: ExprId, path: &[usize], asks: Asks, range: TextRange) -> ExprId {
        let mut read = base;
        for &index in path {
            let of = self.ty(read);
            if self.cx.hir.adt_of(of).is_none()
                && let Some(name) = fields_of(&self.cx.hir, of).map(|(all, _)| all[index].name.clone())
            {
                read = self.member_of(read, &name, range, range);
                continue;
            }
            let ty = self.part_ty(of, &[index]);
            read = self.alloc(ExprKind::Field { base: read, index }, ty, range);
        }
        match asks {
            Asks::Itself | Asks::Flag | Asks::Variant => read,
            Asks::Count => self.count_member(read, range),
            Asks::Null => self.alloc(ExprKind::IsNull { value: read, negated: false }, Ty::Bool, range),
            // What the value is always is no test.
            Asks::Is(target) if self.ty(read) == target => self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range),
            Asks::Is(target) => self.alloc(ExprKind::TypeTest { value: read, target, negated: false }, Ty::Bool, range),
        }
    }

    fn said_test(&mut self, said: &Said, reads: &[Read], calls: &[ExprId], range: TextRange) -> ExprId {
        match said {
            Said::All(parts) | Said::Any(parts) => {
                // A type whose condition is on a type with conditions has a
                // part for each of them, and none when they are not read.
                let all = matches!(said, Said::All(_));
                let logic = if all { Logic::And } else { Logic::Or };
                let mut test = None;
                for part in parts {
                    let next = self.said_test(part, reads, calls, range);
                    test = Some(match test {
                        Some(before) => self.alloc(ExprKind::Logic(logic, before, next), Ty::Bool, range),
                        None => next,
                    });
                }
                test.unwrap_or_else(|| self.alloc(ExprKind::Lit(Lit::Bool(all)), Ty::Bool, range))
            }
            Said::Not(a) => {
                let a = self.said_test(a, reads, calls, range);
                self.alloc(ExprKind::Unary(crate::UnOp::Not, a), Ty::Bool, range)
            }
            Said::Compare(op, a, b) => self.compare(*op, a, b, reads, range),
            Said::Yes(at) => self.read_named(reads, *at, range),
            Said::Variant(at, adt, variant) => {
                let value = self.read_named(reads, *at, range);
                let kind = PatKind::Variant { adt: *adt, variant: *variant, fields: Vec::new() };
                let pat = self.alloc_pat(kind, self.ty(value), range);
                self.alloc(ExprKind::Matches { value, pat }, Ty::Bool, range)
            }
            Said::Call(k) => calls[*k],
            Said::Bound(op, at, x) => {
                let read = self.read_named(reads, *at, range);
                let x = self.alloc(ExprKind::Lit(Lit::Float(*x)), self.ty(read), range);
                self.alloc(ExprKind::Binary(*op, read, x), Ty::Bool, range)
            }
        }
    }

    /// `a op b` in exact integers (32.1): as it stands when each side is a
    /// place or a constant of the same type, with the constant on the side
    /// that has room for it when there are two places at most, else by the
    /// sign of `a - b`, added up in two halves.
    fn compare(&mut self, op: BinOp, a: &Linear, b: &Linear, reads: &[Read], range: TextRange) -> ExprId {
        let plain = |s: &Linear| match (s.terms.as_slice(), s.k) {
            (&[(p, 1)], 0) => Some((Some(reads[p].ty), 0)),
            (&[], k) => Some((None, k)),
            _ => None,
        };
        if let (Some(l), Some(r)) = (plain(a), plain(b)) {
            let ty = l.0.or(r.0).unwrap_or(Ty::INT);
            let fits = |s: (Option<Ty>, i128)| match (s.0, ty) {
                (Some(t), _) => t == ty,
                (None, Ty::Int(t)) => t.min() <= s.1 && s.1 <= t.max(),
                _ => false,
            };
            if fits(l) && fits(r) {
                let sides = [a, b].map(|s| match s.terms.first() {
                    Some(t) => self.read_named(reads, t.0, range),
                    None => self.alloc(ExprKind::Lit(Lit::Int(s.k)), ty, range),
                });
                return self.alloc(ExprKind::Binary(op, sides[0], sides[1]), Ty::Bool, range);
            }
        }
        // The clause was read with room for the difference.
        let diff = a.minus(b).unwrap_or_default();
        if let Some(test) = self.compare_moved(op, &diff, reads, range) {
            return test;
        }
        let sum = self.exact_sum(&diff, reads, range);
        let sign = self.exact("__exactSign", vec![sum], range);
        let zero = self.int_lit(0, IntTy::I64, range);
        self.alloc(ExprKind::Binary(op, sign, zero), Ty::Bool, range)
    }

    /// `diff op 0` for a place less another and a constant, as in `at + 8 <=
    /// xs.count`: `at <= xs.count - 8`, since a count less a constant above
    /// zero is an `Int`. None when the constant may leave neither side one.
    fn compare_moved(&mut self, op: BinOp, diff: &Linear, reads: &[Read], range: TextRange) -> Option<ExprId> {
        let (mut plus, mut minus) = (None, None);
        for &(p, c) in &diff.terms {
            let side = if c == 1 { &mut plus } else { &mut minus };
            if c.abs() != 1 || side.replace(p).is_some() {
                return None;
            }
        }
        let is_int = |n: i128| IntTy::I64.min() <= n && n <= IntTy::I64.max();
        let room = |side: Option<usize>, k: i128| {
            let (least, most) = side.map_or(Some((0, 0)), |p| reads[p].ends())?;
            Some(is_int(least) && is_int(most) && is_int(least + k) && is_int(most + k))
        };
        // Both sides are read as an `Int`.
        if !(room(plus, 0)? && room(minus, 0)?) {
            return None;
        }
        let (left, right) = if room(minus, -diff.k)? {
            (0, -diff.k)
        } else if room(plus, diff.k)? {
            (diff.k, 0)
        } else {
            return None;
        };
        let sides = [(plus, left), (minus, right)].map(|(side, k)| {
            let Some(p) = side else { return self.int_lit(k, IntTy::I64, range) };
            let mut read = self.read_named(reads, p, range);
            if reads[p].ty != Ty::INT {
                read = self.alloc(ExprKind::Builtin(Builtin::Convert, vec![read]), Ty::INT, range);
            }
            if k == 0 {
                return read;
            }
            let k = self.int_lit(k, IntTy::I64, range);
            self.exact("__exactMoved", vec![read, k], range)
        });
        Some(self.alloc(ExprKind::Binary(op, sides[0], sides[1]), Ty::Bool, range))
    }

    /// `of` in two halves, whatever its size.
    fn exact_sum(&mut self, of: &Linear, reads: &[Read], range: TextRange) -> ExprId {
        let k = self.int_lit(of.k, IntTy::I64, range);
        let mut sum = self.exact("__exact", vec![k], range);
        for &(p, c) in &of.terms {
            let read = self.read_named(reads, p, range);
            let unsigned = reads[p].ty == Ty::Int(IntTy::U64);
            let value = if unsigned || reads[p].ty == Ty::INT {
                read
            } else {
                self.alloc(ExprKind::Builtin(Builtin::Convert, vec![read]), Ty::INT, range)
            };
            let c = self.int_lit(c.into(), IntTy::I64, range);
            sum = self.exact(if unsigned { "__exactPlusBits" } else { "__exactPlus" }, vec![sum, c, value], range);
        }
        sum
    }

    /// A call of a function of the prelude.
    fn exact(&mut self, name: &str, args: Vec<ExprId>, range: TextRange) -> ExprId {
        let Some(Item::Func(func)) = self.cx.prelude_item(name) else { return self.error_expr(range) };
        let ty = self.ret_of(func, range);
        let args = args.into_iter().enumerate().collect();
        self.alloc(ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs: Vec::new() }, ty, range)
    }
}
