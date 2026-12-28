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

/// A value held in a local, for the field `field`, which asks `cond`.
pub(super) struct Part {
    pub field: String,
    pub cond: u32,
    pub local: LocalId,
    pub ty: Ty,
}

impl BodyCk<'_> {
    /// Whether the parameters of `func` are fields of what it makes: a
    /// constructor, or what computes the fields a trait gives.
    pub(super) fn makes_fields(&self, func: FuncId) -> bool {
        matches!(self.cx.hir.funcs[func.0 as usize].kind, FuncKind::Ctor { .. })
            || self.cx.hir.trait_inits.values().any(|t| t.0 == func)
    }

    /// The field that `value`, an argument of a constructor or a part of a
    /// new instance, is for: its check tells a decoder.
    pub(super) fn part_of(&mut self, value: ExprId, field: String) {
        if function(self.cx, "__unmet").is_some() {
            self.parts.insert(value, field);
        }
    }

    /// The names of the parts of `e`, a constructor's call or a new
    /// instance.
    pub(super) fn name_parts(&mut self, e: ExprId) {
        let hir = &self.cx.hir;
        let named: Vec<(ExprId, String)> = match self.kind(e) {
            ExprKind::Call { func, args, .. } => {
                let def = &hir.funcs[func.0 as usize];
                if !self.makes_fields(*func) {
                    return;
                }
                args.iter().map(|&(i, a)| (a, def.params[i].name.clone())).collect()
            }
            ExprKind::New { adt, fields } => {
                let of = &hir.adts[adt.0 as usize].fields;
                of.iter().zip(fields).map(|(f, &a)| (a, f.name.clone())).collect()
            }
            ExprKind::Variant { adt, variant, fields } => {
                let of = &hir.adts[adt.0 as usize].variants[*variant].fields;
                fields.iter().map(|&(i, a)| (a, of[i].name.clone())).collect()
            }
            _ => return,
        };
        for (a, name) in named {
            self.part_of(a, name);
        }
    }

    /// `if test {} else { __unmet(field, "must be ...", "Port") }`.
    pub(super) fn note_unmet(&mut self, field: &str, test: ExprId, cond: &Cond, range: TextRange) -> Option<Stmt> {
        let f = function(self.cx, "__unmet")?;
        let words = [field.to_string(), must(cond), cond.name.clone()];
        let args = words.map(|w| self.alloc(ExprKind::Lit(Lit::Str(w)), Ty::Str, range)).to_vec();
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
        let hir = &self.cx.hir;
        let parts: Vec<Part> = held
            .iter()
            .filter_map(|&(i, local, ty)| {
                let cond = *hir.param_conds.get(&(ctor, i))?;
                Some(Part { field: hir.funcs[ctor.0 as usize].params[i].name.clone(), cond, local, ty })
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
        parts: Vec<Part>,
        owner: Ty,
        held: &[(usize, LocalId, Ty)],
        range: TextRange,
    ) -> Option<Stmt> {
        let (collects, unmade) = (function(self.cx, "__collects")?, function(self.cx, "__unmade")?);
        let mut whole: Option<ExprId> = None;
        let mut runs = false;
        let mut notes = Vec::new();
        for Part { field, cond, local, ty } in parts {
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
            notes.push(self.note_unmet(&field, again, &cond, range)?);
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
