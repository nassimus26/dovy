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
use crate::collect::Item;
use crate::contracts::{Clause, Said};
use crate::{BinOp, Builtin, Expr, ExprId, ExprKind, FuncId, IntTy, InterpPart, Lit, LocalId, Logic, Stmt, Ty};

/// The clauses a call must meet, settled where its statement stands.
#[derive(Debug, Clone)]
pub(super) struct Pledge {
    pub func: FuncId,
    pub call: TextRange,
    /// The temporary of each parameter, and the argument it holds.
    pub args: Vec<Option<(LocalId, ExprId)>>,
}

impl BodyCk<'_> {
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
        self.cx.hir.contracts.get(&func).is_some_and(|all| all.iter().any(|c| c.ensures == ensures))
    }

    /// The clauses of `func` of one kind, in the order written.
    pub(super) fn clauses(&self, func: FuncId, ensures: bool) -> Vec<Clause> {
        let all = self.cx.hir.contracts.get(&func);
        all.into_iter().flatten().filter(|c| c.ensures == ensures).cloned().collect()
    }

    /// The clauses of code kept beside the body, which was not read, are
    /// checked as it runs.
    pub(super) fn check_the_rest(&mut self) {
        let mut pledges: Vec<_> = std::mem::take(&mut self.pledges).into_iter().collect();
        pledges.sort_by_key(|p| p.0.0);
        for (at, pledge) in pledges {
            let (opaque, clauses): (Vec<_>, Vec<_>) =
                self.clauses(pledge.func, false).into_iter().partition(|c| !c.calls.is_empty());
            opaque.iter().for_each(|c| self.not_known(c, &pledge));
            self.check_pledge(at, &clauses, &pledge);
        }
        let mut ends: Vec<_> = std::mem::take(&mut self.ends).into_iter().collect();
        ends.sort_by_key(|e| e.0.0);
        let clauses = self.clauses(self.func, true);
        for (value, tmp) in ends {
            self.check_ensured(value, tmp, &clauses);
        }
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
    ) {
        self.pledged.insert((func, range));
        if let Some(r) = receiver {
            self.hold_receiver(func, r);
        }
        let params = self.cx.hir.funcs[func.0 as usize].params.clone();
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
        let mut args = vec![None; params.len()];
        for (i, e) in written.iter_mut() {
            if params[*i].inout {
                continue;
            }
            let ty = self.ty(*e);
            let local = self.temp(ty);
            self.inout_copies.0.push(Stmt::Let { local, init: Some(*e) });
            args[*i] = Some((local, *e));
            *e = self.alloc(ExprKind::Local(local), ty, range);
        }
        let at = self.alloc(ExprKind::Block { stmts: Vec::new(), tail: None }, Ty::Unit, range);
        self.inout_copies.0.push(Stmt::Expr(at));
        self.pledges.insert(at, Pledge { func, call: range, args });
    }

    /// The receiver of the call is computed before the arguments, and so
    /// before the temporaries that hold them.
    fn hold_receiver(&mut self, func: FuncId, receiver: ExprId) {
        let mut at = receiver;
        while let ExprKind::Upcast(x) = *self.kind(at) {
            at = x;
        }
        if let ExprKind::Local(l) = *self.kind(at)
            && !self.body.locals[l.0 as usize].mutable
        {
            return;
        }
        let mut pre = Vec::new();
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
        }
        self.inout_copies.0.extend(pre);
    }

    /// Checks the clauses at `at`, the statement before the call.
    pub(super) fn check_pledge(&mut self, at: ExprId, clauses: &[Clause], pledge: &Pledge) {
        let range = self.range(at);
        let locals: Vec<Option<LocalId>> = pledge.args.iter().map(|a| a.map(|a| a.0)).collect();
        let stmts = clauses.iter().filter_map(|c| self.clause_check(pledge.func, c, &locals, None, range)).collect();
        self.body.exprs[at.0 as usize].kind = ExprKind::Block { stmts, tail: None };
    }

    /// Checks the clauses of the function on its result, where `value` is
    /// computed, keeping its id.
    pub(super) fn check_ensured(&mut self, value: ExprId, tmp: LocalId, clauses: &[Clause]) {
        let (ty, range) = (self.ty(value), self.range(value));
        let locals: Vec<Option<LocalId>> = self.own_params().into_iter().map(Some).collect();
        let checks: Vec<Stmt> =
            clauses.iter().filter_map(|c| self.clause_check(self.func, c, &locals, Some(tmp), range)).collect();
        let tail = self.alloc(ExprKind::Local(tmp), ty, range);
        let moved = ExprId(self.body.exprs.len() as u32);
        let mut stmts = vec![Stmt::Let { local: tmp, init: Some(moved) }];
        stmts.extend(checks);
        let whole = Expr { kind: ExprKind::Block { stmts, tail: Some(tail) }, ty, span: self.body.expr(value).span };
        let old = std::mem::replace(&mut self.body.exprs[value.0 as usize], whole);
        self.body.exprs.push(old);
        self.moved(value, moved);
    }

    /// The expression `from` is now `to`: a `super.m()` still runs the
    /// member it names.
    pub(super) fn moved(&mut self, from: ExprId, to: ExprId) {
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

    /// The clause `c` as a test, where these locals hold what it names.
    pub(super) fn clause_test(
        &mut self,
        c: &Clause,
        params: &[Option<LocalId>],
        result: Option<LocalId>,
        range: TextRange,
    ) -> Option<ExprId> {
        let reads = clause_reads(c, params, result)?;
        let whole = |i: Option<usize>| i.map_or(result, |i| params.get(i).copied().flatten());
        let calls = c.calls.iter().map(|call| self.clause_call(call, whole, range)).collect::<Option<Vec<_>>>()?;
        Some(self.said_test(&c.said, &reads, &calls, range))
    }

    /// `require(clause, "`f` requires `a <= b`: a is 3, b is 1")`.
    fn clause_check(
        &mut self,
        func: FuncId,
        c: &Clause,
        params: &[Option<LocalId>],
        result: Option<LocalId>,
        range: TextRange,
    ) -> Option<Stmt> {
        let test = self.clause_test(c, params, result, range)?;
        let reads = clause_reads(c, params, result)?;
        let word = if c.ensures { "ensures" } else { "requires" };
        let mut parts = Vec::new();
        let mut before = format!("`{}` {word} `{}`", self.short_name(func), c.text);
        for (k, n) in c.named.iter().enumerate() {
            before += &format!("{} {} is ", if k == 0 { ":" } else { "," }, n.name);
            parts.push(InterpPart::Text(std::mem::take(&mut before)));
            parts.push(InterpPart::Expr(self.read_named(reads[k], range)));
        }
        if !before.is_empty() {
            parts.push(InterpPart::Text(before));
        }
        let message = self.alloc(ExprKind::Interp(parts), Ty::Str, range);
        Some(Stmt::Expr(self.alloc(ExprKind::Builtin(Builtin::Require, vec![test, message]), Ty::Unit, range)))
    }

    pub(super) fn short_name(&self, func: FuncId) -> String {
        let name = &self.cx.hir.funcs[func.0 as usize].name;
        name.rsplit('.').next().unwrap_or(name).to_string()
    }

    fn read_named(&mut self, (local, count): (LocalId, bool), range: TextRange) -> ExprId {
        let ty = self.body.locals[local.0 as usize].ty;
        let read = self.alloc(ExprKind::Local(local), ty, range);
        if count { self.member_of(read, "count", range, range) } else { read }
    }

    fn said_test(&mut self, said: &Said, reads: &[(LocalId, bool)], calls: &[ExprId], range: TextRange) -> ExprId {
        match said {
            Said::All(parts) | Said::Any(parts) => {
                let logic = if matches!(said, Said::All(_)) { Logic::And } else { Logic::Or };
                let a = self.said_test(&parts[0], reads, calls, range);
                let b = self.said_test(&parts[1], reads, calls, range);
                self.alloc(ExprKind::Logic(logic, a, b), Ty::Bool, range)
            }
            Said::Not(a) => {
                let a = self.said_test(a, reads, calls, range);
                self.alloc(ExprKind::Unary(crate::UnOp::Not, a), Ty::Bool, range)
            }
            Said::Compare(op, a, b) => self.compare(*op, a, b, reads, range),
            Said::Call(k) => calls[*k],
        }
    }

    /// `a op b` in exact integers (32.1): as it stands when each side is a
    /// place or a constant of the same type, else by the sign of `a - b`,
    /// added up in two halves.
    fn compare(&mut self, op: BinOp, a: &Linear, b: &Linear, reads: &[(LocalId, bool)], range: TextRange) -> ExprId {
        let ty_of = |ck: &Self, p: usize| match reads[p] {
            (_, true) => Ty::INT,
            (l, false) => ck.body.locals[l.0 as usize].ty,
        };
        let plain = |ck: &Self, s: &Linear| match (s.terms.as_slice(), s.k) {
            (&[(p, 1)], 0) => Some((Some(ty_of(ck, p)), 0)),
            (&[], k) => Some((None, k)),
            _ => None,
        };
        if let (Some(l), Some(r)) = (plain(self, a), plain(self, b)) {
            let ty = l.0.or(r.0).unwrap_or(Ty::INT);
            let fits = |s: (Option<Ty>, i128)| match (s.0, ty) {
                (Some(t), _) => t == ty,
                (None, Ty::Int(t)) => t.min() <= s.1 && s.1 <= t.max(),
                _ => false,
            };
            if fits(l) && fits(r) {
                let sides = [a, b].map(|s| match s.terms.first() {
                    Some(t) => self.read_named(reads[t.0], range),
                    None => self.alloc(ExprKind::Lit(Lit::Int(s.k)), ty, range),
                });
                return self.alloc(ExprKind::Binary(op, sides[0], sides[1]), Ty::Bool, range);
            }
        }
        // The clause was read with room for the difference.
        let diff = a.minus(b).unwrap_or_default();
        let k = self.int_lit(diff.k, IntTy::I64, range);
        let mut sum = self.exact("__exact", vec![k], range);
        for &(p, c) in &diff.terms {
            let read = self.read_named(reads[p], range);
            let unsigned = ty_of(self, p) == Ty::Int(IntTy::U64);
            let value = if unsigned || ty_of(self, p) == Ty::INT {
                read
            } else {
                self.alloc(ExprKind::Builtin(Builtin::Convert, vec![read]), Ty::INT, range)
            };
            let c = self.int_lit(c.into(), IntTy::I64, range);
            sum = self.exact(if unsigned { "__exactPlusBits" } else { "__exactPlus" }, vec![sum, c, value], range);
        }
        let sign = self.exact("__exactSign", vec![sum], range);
        let zero = self.int_lit(0, IntTy::I64, range);
        self.alloc(ExprKind::Binary(op, sign, zero), Ty::Bool, range)
    }

    /// A call of a function of the prelude.
    fn exact(&mut self, name: &str, args: Vec<ExprId>, range: TextRange) -> ExprId {
        let Some(Item::Func(func)) = self.cx.prelude_item(name) else { return self.error_expr(range) };
        let ty = self.ret_of(func, range);
        let args = args.into_iter().enumerate().collect();
        self.alloc(ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs: Vec::new() }, ty, range)
    }
}

/// The local that holds each place `c` names, and whether its count is meant.
fn clause_reads(
    c: &Clause,
    params: &[Option<LocalId>],
    result: Option<LocalId>,
) -> Option<Vec<(LocalId, bool)>> {
    let of = |i: Option<usize>| i.map_or(result, |i| params.get(i).copied().flatten());
    c.named.iter().map(|n| Some((of(n.param)?, n.count))).collect()
}
