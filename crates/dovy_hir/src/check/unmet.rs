// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A value made for a decoder or for `T.checked` with a field that breaks
//! the condition of its type (chapter 32.2). The value is not built: what
//! it breaks is noted, the constructor's call ends as a failure does, and
//! `std/validation` gives what was noted.

use super::enforce::function;
use super::*;
use crate::conds::{Cond, LEAST, MOST, Subject};

/// What a decoder says of a value that does not meet `cond`, in the words
/// of the constraints of 24.1.
fn must(cond: &Cond) -> String {
    if !cond.opaque.is_empty() {
        return format!("must meet `{}`", cond.text);
    }
    let what = match cond.subject {
        Subject::It => "",
        Subject::Count => "count ",
        Subject::Bytes => "byteCount ",
        Subject::Float => return format!("must meet `{}`", cond.text),
    };
    match cond.set.0[..] {
        [(1, hi)] if !what.is_empty() && hi >= MOST => "must not be empty".to_string(),
        [(lo, hi)] if lo == hi => format!("{what}must be {lo}"),
        [(lo, hi)] if lo > LEAST && hi < MOST && (what.is_empty() || lo > 0) => {
            format!("{what}must be between {lo} and {hi}")
        }
        [(lo, hi)] if hi >= MOST && lo > LEAST => format!("{what}must be at least {lo}"),
        [(_, hi)] if hi < MOST => format!("{what}must be at most {hi}"),
        _ => format!("must meet `{}`", cond.text),
    }
}

/// The field a value is for: its name, and whether it is `@Hidden`, whose
/// value is told to nobody.
#[derive(Debug, Clone)]
pub(super) struct Part {
    pub name: String,
    pub hidden: bool,
}

/// A value held in a local, for the field `part`, which asks `cond`.
pub(super) struct HeldPart {
    pub part: Part,
    pub cond: u32,
    pub local: LocalId,
    pub ty: Ty,
}

impl BodyCk<'_> {
    /// The field `name` of the type `adt`.
    pub(super) fn part(&self, adt: AdtId, name: &str) -> Part {
        let index = self.cx.hir.adts[adt.0 as usize].fields.iter().position(|f| f.name == name);
        let hidden = index.is_some_and(|i| crate::derive::is_hidden(self.cx, adt, i));
        Part { name: name.to_string(), hidden }
    }

    /// The type whose fields the parameters of `func` are: the one it is
    /// the constructor of, or the fields a trait gives.
    fn made_by(&self, func: FuncId) -> Option<AdtId> {
        match self.cx.hir.funcs[func.0 as usize].kind {
            FuncKind::Ctor { adt } => Some(adt),
            _ => self.cx.hir.trait_inits.values().find(|t| t.0 == func).map(|t| t.1),
        }
    }

    /// The argument `i` of a call of `func`, when it makes fields, is for
    /// one of them.
    pub(super) fn part_of_call(&mut self, func: FuncId, i: usize, arg: ExprId) {
        if let Some(adt) = self.made_by(func) {
            let name = self.cx.hir.funcs[func.0 as usize].params[i].name.clone();
            self.part_of(arg, adt, &name);
        }
    }

    /// The field that `value`, an argument of a constructor or a part of a
    /// new instance, is for: its check tells a decoder.
    pub(super) fn part_of(&mut self, value: ExprId, adt: AdtId, field: &str) {
        let part = self.part(adt, field);
        self.name_part(value, part);
    }

    fn name_part(&mut self, value: ExprId, part: Part) {
        if function(self.cx, "__unmet").is_some() {
            self.parts.insert(value, part);
        }
    }

    /// The names of the parts of `e`, a constructor's call or a new
    /// instance.
    pub(super) fn name_parts(&mut self, e: ExprId) {
        match self.kind(e).clone() {
            ExprKind::Call { func, args, .. } => {
                for (i, a) in args {
                    self.part_of_call(func, i, a);
                }
            }
            ExprKind::New { adt, fields } => {
                let of = self.cx.hir.adts[adt.0 as usize].fields.clone();
                for (f, a) in of.iter().zip(fields) {
                    self.part_of(a, adt, &f.name);
                }
            }
            ExprKind::Variant { adt, variant, fields } => {
                let of = self.cx.hir.adts[adt.0 as usize].variants[variant].fields.clone();
                for (i, a) in fields {
                    self.name_part(a, Part { name: of[i].name.clone(), hidden: false });
                }
            }
            _ => {}
        }
    }

    /// `if test {} else { __unmet(field, "must be ...", "Port", "$v", true) }`,
    /// `v` being the value refused, which is told when it is a number or a
    /// string of a field that is not `@Hidden`.
    pub(super) fn note_unmet(
        &mut self,
        field: &Part,
        (v, ty): (LocalId, Ty),
        test: ExprId,
        cond: &Cond,
        range: TextRange,
    ) -> Option<Stmt> {
        let f = function(self.cx, "__unmet")?;
        let words = [field.name.clone(), must(cond), cond.name.clone()];
        let mut args = words.map(|w| self.alloc(ExprKind::Lit(Lit::Str(w)), Ty::Str, range)).to_vec();
        let tells = !field.hidden && matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Str);
        let refused = if tells {
            let v = self.alloc(ExprKind::Local(v), ty, range);
            ExprKind::Interp(vec![InterpPart::Expr(v)])
        } else {
            ExprKind::Lit(Lit::Str(String::new()))
        };
        args.push(self.alloc(refused, Ty::Str, range));
        args.push(self.alloc(ExprKind::Lit(Lit::Bool(tells)), Ty::Bool, range));
        let told = self.plain_call(f, args, Ty::Unit, range);
        let then = self.alloc(ExprKind::Block { stmts: Vec::new(), tail: None }, Ty::Unit, range);
        let els = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(told)], tail: None }, Ty::Unit, range);
        Some(Stmt::Expr(self.alloc(ExprKind::If { cond: test, then, els: Some(els) }, Ty::Unit, range)))
    }

    /// `test`, run only where a decoder is told when it calls a predicate,
    /// whose work is not a fixed number of comparisons (32.8).
    pub(super) fn told_only(&mut self, test: ExprId, cond: &Cond, range: TextRange) -> Option<ExprId> {
        if cond.opaque.is_empty() {
            return Some(test);
        }
        let told = self.plain_call(function(self.cx, "__collects")?, Vec::new(), Ty::Bool, range);
        let alone = self.alloc(ExprKind::Unary(UnOp::Not, told), Ty::Bool, range);
        Some(self.alloc(ExprKind::Logic(Logic::Or, alone, test), Ty::Bool, range))
    }

    /// `e` is what a lambda without parameters gives, as in `form {
    /// Server(host, port) }`. When that is a constructor's call, whoever
    /// runs the lambda and is told is told everything it breaks, as by
    /// `T.checked`: the arguments are computed first, in temporaries.
    pub(super) fn tell_all(&mut self, e: ExprId) {
        let (func, args) = match self.kind(e).clone() {
            ExprKind::Call { func, receiver: None, args, .. } if self.made_by(func).is_some() => (func, args),
            ExprKind::Block { stmts, tail: Some(t) } => {
                // `{ temporaries; let result = T(...); result }`.
                let made = match (self.kind(t), stmts.last()) {
                    (ExprKind::Local(l), Some(&Stmt::Let { local, init: Some(x) })) if *l == local => x,
                    _ => t,
                };
                return self.tell_all(made);
            }
            _ => return,
        };
        for &(_, a) in &args {
            self.tell_all(a);
        }
        let is_asked = |a: &(usize, ExprId)| self.asks.iter().any(|k| k.value == a.1);
        if !args.iter().any(is_asked) || function(self.cx, "__unmet").is_none() {
            return;
        }
        let range = self.range(e);
        let (mut stmts, mut held, mut given) = (Vec::new(), Vec::new(), Vec::new());
        for &(i, a) in &args {
            let (ty, at) = (self.ty(a), self.range(a));
            let local = self.temp(ty);
            held.push((i, local, ty));
            if let ExprKind::Lit(l) = self.kind(a).clone() {
                // The call keeps the constant, which is checked while compiling.
                let copy = self.alloc(ExprKind::Lit(l), ty, at);
                stmts.push(Stmt::Let { local, init: Some(copy) });
                given.push((i, a));
                continue;
            }
            stmts.push(Stmt::Let { local, init: Some(a) });
            let read = self.alloc(ExprKind::Local(local), ty, at);
            for k in self.asks.iter_mut().filter(|k| k.value == a) {
                k.value = read;
            }
            given.push((i, read));
        }
        for (_, a) in &args {
            self.parts.remove(a);
        }
        stmts.extend(self.settle_parts(func, self.ty(e), &held, range));
        let mut call = self.body.exprs[e.0 as usize].clone();
        if let ExprKind::Call { args, .. } = &mut call.kind {
            *args = given;
        }
        let moved = ExprId(self.body.exprs.len() as u32);
        self.body.exprs.push(call);
        self.body.exprs[e.0 as usize].kind = ExprKind::Block { stmts, tail: Some(moved) };
        self.moved(e, moved);
    }

    /// Whether a constructor asks a condition of one of its arguments.
    pub(super) fn asks_parts(&self, ctor: FuncId) -> bool {
        let n = self.cx.hir.funcs[ctor.0 as usize].params.len();
        (0..n).any(|i| self.cx.hir.param_conds.contains_key(&(ctor, i)))
    }

    /// Before the constructor of `owner` is called with `held`, for a
    /// decoder: when one of them breaks the condition of its field, all
    /// they break is noted, and the value is not made.
    pub(super) fn settle_parts(
        &mut self,
        ctor: FuncId,
        owner: Ty,
        held: &[(usize, LocalId, Ty)],
        range: TextRange,
    ) -> Option<Stmt> {
        let (hir, adt) = (&self.cx.hir, self.made_by(ctor)?);
        let parts: Vec<HeldPart> = held
            .iter()
            .filter_map(|&(i, local, ty)| {
                let cond = *hir.param_conds.get(&(ctor, i))?;
                Some(HeldPart { part: self.part(adt, &hir.funcs[ctor.0 as usize].params[i].name), cond, local, ty })
            })
            .collect();
        if parts.is_empty() {
            return None;
        }
        self.settle(parts, owner, held, range)
    }

    /// The same before a variant is made of `parts`, the values of those of
    /// its fields that ask a condition; `held` are the arguments of a
    /// constructor, whose constraints are noted too.
    pub(super) fn settle(
        &mut self,
        parts: Vec<HeldPart>,
        owner: Ty,
        held: &[(usize, LocalId, Ty)],
        range: TextRange,
    ) -> Option<Stmt> {
        let (collects, unmade) = (function(self.cx, "__collects")?, function(self.cx, "__unmade")?);
        let mut whole: Option<ExprId> = None;
        let mut runs = false;
        let mut notes = Vec::new();
        for HeldPart { part, cond, local, ty } in parts {
            if ty == Ty::Error {
                return None;
            }
            let cond = self.cx.hir.conds[cond as usize].clone();
            runs |= !cond.opaque.is_empty();
            let test = self.test_of(local, ty, &cond, range);
            whole = Some(match whole {
                Some(w) => self.alloc(ExprKind::Logic(Logic::And, w, test), Ty::Bool, range),
                None => test,
            });
            let again = self.test_of(local, ty, &cond, range);
            notes.push(self.note_unmet(&part, (local, ty), again, &cond, range)?);
        }
        let whole = whole?;
        notes.extend(self.parts_check(owner, held, range));
        let name = self.show(owner);
        let name = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
        notes.push(Stmt::Expr(self.plain_call(unmade, vec![name], Ty::Unit, range)));
        let broken = self.alloc(ExprKind::Unary(UnOp::Not, whole), Ty::Bool, range);
        let told = self.plain_call(collects, Vec::new(), Ty::Bool, range);
        // A predicate runs only where a decoder is told.
        let (first, then) = if runs { (told, broken) } else { (broken, told) };
        let cond = self.alloc(ExprKind::Logic(Logic::And, first, then), Ty::Bool, range);
        let then = self.alloc(ExprKind::Block { stmts: notes, tail: None }, Ty::Unit, range);
        Some(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)))
    }
}
