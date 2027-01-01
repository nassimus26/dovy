// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Floats and strings along a body (chapter 32.1, 32.9). A string is known
//! by its `byteCount`, as a list is by its count. A float is two places,
//! one after the other: its rank from above and its rank from below
//! (`conds.rs`), which only NaN tells apart. What `flow.rs` passes on as
//! the value of a float is the first, or the rank of a constant.

use super::{Flow, Key, Linear};
use crate::check::known::{said_of, said_with, said_with_calls};
use crate::check::prove::{Form, Ineq};
use crate::conds::{Subject, of_rank, rank};
use crate::contracts::{Clause, Named};
use crate::{BinOp, Builtin, ExprId, ExprKind, FloatTy, FuncId, Ty};

impl Flow<'_, '_> {
    /// The type `ty`, when facts are kept of its floats.
    pub(super) fn float(&self, ty: Ty) -> Option<FloatTy> {
        match ty {
            Ty::Float(t @ (FloatTy::F64 | FloatTy::F32)) if self.floats => Some(t),
            _ => None,
        }
    }

    /// Whether a value of this type is known by a number: an integer, a
    /// float, or the count of what it holds.
    pub(super) fn measured(&self, ty: Ty) -> bool {
        matches!(ty, Ty::Int(_)) || self.has_count(ty) || self.float(ty).is_some()
    }

    /// Whether what is known of a value of this type is its count.
    pub(super) fn has_count(&self, ty: Ty) -> bool {
        ty == Ty::Str || self.is_counted(ty)
    }

    /// The constant `x`, of the type `t`.
    pub(super) fn float_constant(x: f64, t: FloatTy) -> Option<Linear> {
        let x = t.round(x);
        (!x.is_nan()).then(|| Linear::constant(rank(x)))
    }

    /// The float `key` is; `cond` is the condition of the type of a field.
    pub(super) fn float_place(&mut self, key: Key, t: FloatTy, cond: Option<u32>) -> Linear {
        if !matches!(key, Key::Value(_) | Key::Old(..))
            && let Some(at) = self.places.iter().position(|p| p.key == key)
        {
            return Linear::place(at);
        }
        let low = match key.path() {
            Some((l, path)) => Key::Low(l, path.to_vec()),
            None => key.clone(),
        };
        let above = self.add_place(key, Some(t), cond, |_| Vec::new());
        // Equal for a number; below every rank and above every one for NaN.
        self.add_place(low, Some(t), cond, |below| below.at_most(&Linear::place(above), 0).into_iter().collect());
        Linear::place(above)
    }

    /// The rank from below of the float `v`.
    pub(super) fn low(v: &Linear) -> Linear {
        match v.terms.as_slice() {
            [] => v.clone(),
            terms => Linear { terms: terms.iter().map(|&(p, c)| (p + 1, c)).collect(), k: v.k },
        }
    }

    /// What `a op b` says of floats, one of which is a constant.
    pub(super) fn float_compared(op: BinOp, a: &Linear, b: &Linear) -> Option<Form> {
        if a.terms.is_empty() == b.terms.is_empty() {
            return None;
        }
        match op {
            BinOp::Lt => a.at_most(&Self::low(b), -1),
            BinOp::Le => a.at_most(&Self::low(b), 0),
            BinOp::Gt => b.at_most(&Self::low(a), -1),
            BinOp::Ge => b.at_most(&Self::low(a), 0),
            _ => None,
        }
    }

    /// Whether `e` compares floats: where it is false, nothing is concluded
    /// (32.1).
    pub(super) fn is_float_test(&self, e: ExprId) -> bool {
        matches!(*self.ck.kind(e), ExprKind::Binary(_, a, _) if matches!(self.ck.ty(a), Ty::Float(_)))
    }

    /// The float `place` now holds `v`.
    pub(super) fn assign_float(&mut self, place: usize, v: Option<Linear>) {
        let v = v.map(|v| [v.clone(), Self::low(&v)]);
        if v.as_ref().is_some_and(|v| v[0] == Linear::place(place)) {
            return;
        }
        let both = [place, place + 1];
        let kept: Vec<_> = both.iter().zip(v.iter().flatten()).flat_map(|(p, v)| self.kept(*p, v)).collect();
        for p in both {
            self.change(p, None);
        }
        for f in kept {
            self.st.facts.add_one(f);
        }
        for (p, v) in both.iter().zip(v.iter().flatten()) {
            if let Some(f) = Linear::place(*p).equals(v) {
                self.st.facts.add(&f);
            }
        }
    }

    /// `form`, the condition of a type on `subject`, said of `what`: of an
    /// `f16` nothing is known.
    pub(super) fn said(&self, form: &Form, subject: Subject, what: &Linear) -> Option<Form> {
        match subject {
            Subject::Float if what.terms.iter().any(|t| self.places[t.0].float.is_none()) => None,
            Subject::Float => said_with(form, &[what.clone(), Self::low(what)]),
            _ => said_of(form, what),
        }
    }

    /// The clause `c` said of `each`, the values of what it names, and of
    /// `calls`, the places of its calls of predicates.
    pub(in crate::check) fn said_of_all(&self, c: &Clause, each: &[Linear], calls: &[usize]) -> Option<Form> {
        let known = |(n, v): (&Named, &Linear)| {
            n.float().is_none_or(|t| self.float(Ty::Float(t)).is_some())
                && (n.float().is_none() || v.terms.iter().all(|t| self.places[t.0].float.is_some()))
        };
        if each.len() != c.named.len() + c.sums.len() || !c.named.iter().zip(each).all(known) {
            return None;
        }
        let (each, sums) = each.split_at(c.named.len());
        // An integer has no other rank, and its place there is never named.
        let low = c.named.iter().zip(each).map(|(n, v)| if n.float().is_some() { Self::low(v) } else { v.clone() });
        let both: Vec<Linear> = each.iter().cloned().chain(low).chain(sums.iter().cloned()).collect();
        said_with_calls(&c.form, &both, calls)
    }

    /// Whether `func` is the `isEmpty` of a string.
    pub(super) fn is_empty_text(&self, func: FuncId, of: ExprId) -> bool {
        self.ck.ty(of) == Ty::Str
            && self.ck.cx.hir.funcs[func.0 as usize].span.file == self.ck.cx.hir.prelude_file
            && self.member(func) == "isEmpty"
    }

    /// `s` in `s.byteCount`.
    pub(super) fn counted_text(&self, e: &ExprKind) -> Option<ExprId> {
        match e {
            ExprKind::Builtin(Builtin::ByteCount, args) => args.first().copied().filter(|x| self.ck.ty(*x) == Ty::Str),
            _ => None,
        }
    }

    /// `0 <= x`, `x < 1`: an inequality about one float.
    pub(super) fn shown_bound(&self, i: &Ineq) -> Option<String> {
        let &[(p, c)] = i.terms.as_slice() else { return None };
        let t = self.places[p].float?;
        let k = i.k.number()?;
        let name = self.shown_place(p);
        // A bound was written as `<` where the next float is a shorter one.
        let text = |n: i128| of_rank(n).map(|x| (t.round(x) == x, t.show(x)));
        let (near, next) = if c > 0 { (k, k + 1) } else { (-k, -k - 1) };
        let (sign, n) = match (text(near), text(next)) {
            (Some((true, a)), Some((exact, b))) if !exact || a.len() <= b.len() => ("<=", a),
            (_, Some((_, b))) => ("<", b),
            (Some((_, a)), None) => ("<=", a),
            (None, None) => return None,
        };
        Some(if c > 0 { format!("{name} {sign} {n}") } else { format!("{n} {sign} {name}") })
    }

    /// The float a constant `v` is, as a message says it.
    pub(super) fn shown_float(v: &Linear, t: FloatTy) -> Option<String> {
        of_rank(v.k).filter(|_| v.terms.is_empty()).map(|x| t.show(x))
    }
}
