// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The kind of a value (chapter 32.1), where a clause of the program asks
//! for one: which variant of an enum it is, a number among those of its
//! variants, and whether it is of a type, a yes or a no.

use super::{Flow, Form, Ineq, Linear, Stamps, compared, near};
use crate::check::opaque::{Arg, Written};
use crate::contracts::Asks;
use crate::contracts::kinds::{enum_of, own_eq};
use crate::{AdtId, AdtKind, BinOp, ExprId, ExprKind, FuncKind, Lit, PatId, PatKind, Ty};

/// A number, with the stamps its places had.
type Held = (Linear, Stamps);

/// What the patterns of a `match` ask of its subject.
#[derive(Default)]
pub(super) struct Subject {
    /// The integer it is, or the variant, or whether it is true.
    number: Option<Held>,
    null: Option<Held>,
    kinds: Vec<(Ty, Held)>,
    /// The text or the enum it is, where a clause asks for no variant.
    value: Option<Arg>,
}

impl Flow<'_, '_> {
    /// The enum that `ty` is, and how many variants it has.
    pub(super) fn variants(&self, ty: Ty) -> Option<(AdtId, usize)> {
        let adt = enum_of(&self.ck.cx.hir, ty)?;
        Some((adt, self.ck.cx.hir.adt(adt).variants.len()))
    }

    /// The value of `e`, just computed: what is sure of its kind is kept.
    pub(super) fn note_kind(&mut self, e: ExprId) {
        let from = match *self.ck.kind(e) {
            ExprKind::Variant { variant, .. } => {
                return self.learn_part(e, Vec::new(), Asks::Variant, Linear::constant(variant as i128));
            }
            ExprKind::Lift(x)
            | ExprKind::NonNull(x)
            | ExprKind::Upcast(x)
            | ExprKind::Downcast(x)
            | ExprKind::ToDyn(x) => Some(x),
            _ => None,
        };
        if let Some(x) = from
            && self.variants(self.ck.ty(x)).is_some()
            && let Some(v) = self.asked_part(x, Asks::Variant)
        {
            self.learn_part(e, Vec::new(), Asks::Variant, v);
        }
        for t in self.kinds.clone() {
            let v = match self.is_of(e, t) {
                Some(yes) => Some(Linear::constant(yes.into())),
                None => from.and_then(|x| self.asked_part(x, Asks::Is(t))),
            };
            if let Some(v) = v {
                self.learn_part(e, Vec::new(), Asks::Is(t), v);
            }
        }
    }

    /// Whether the value of `e` is a `t`, where its type, or the
    /// constructor that made it, says it.
    fn is_of(&mut self, e: ExprId, t: Ty) -> Option<bool> {
        let ty = self.ck.ty(e);
        let hir = &mut self.ck.cx.hir;
        let class = hir.adt_of(t).map(|(a, _)| a).filter(|a| hir.adt(*a).kind == AdtKind::Class);
        if ty == t || class.is_some_and(|c| hir.ancestor(ty, c) == Some(t)) {
            return Some(true);
        }
        match *self.ck.kind(e) {
            ExprKind::Lift(x) | ExprKind::Upcast(x) | ExprKind::ToDyn(x) => self.is_of(x, t),
            ExprKind::Call { func, .. } => {
                let made = matches!(self.ck.cx.hir.funcs[func.0 as usize].kind, FuncKind::Ctor { .. });
                made.then_some(false)
            }
            _ => None,
        }
    }

    /// `a == Color.Red`, both computed.
    pub(super) fn variant_test(&mut self, op: BinOp, a: ExprId, b: ExprId) -> Option<Form> {
        if !self.flags || !matches!(op, BinOp::Eq | BinOp::Ne) {
            return None;
        }
        if self.tests.more() && self.ck.ty(a) == Ty::Bool {
            let (a, b) = (self.asked_or_new(a, Asks::Flag), self.asked_or_new(b, Asks::Flag));
            return compared(op, &a, &b);
        }
        let alone = |f: &Self, e: ExprId| match *f.ck.kind(e) {
            ExprKind::Variant { adt, variant, .. } => {
                let alone = f.ck.cx.hir.adt(adt).variants[variant].fields.is_empty() && !own_eq(&f.ck.cx.hir, adt);
                alone.then_some(variant as i128)
            }
            _ => None,
        };
        let (x, n) = match (alone(self, a), alone(self, b)) {
            (_, Some(n)) => (a, n),
            (Some(n), None) => (b, n),
            _ => return None,
        };
        self.variants(self.ck.ty(x))?;
        let at = self.asked_or_new(x, Asks::Variant);
        compared(op, &at, &Linear::constant(n))
    }

    /// What the patterns `pats` ask of the value of `e`, just computed; `v`
    /// is the integer it is.
    pub(super) fn subject(&mut self, e: ExprId, pats: &[PatId], v: Option<Linear>) -> Subject {
        let held = |f: &Self, v: Linear| (v.clone(), f.stamps_of(&v));
        let ty = self.ck.ty(e);
        if !self.flags || matches!(ty, Ty::Int(_)) {
            let value = if self.asks_same(e) { self.opaque.given.get(&e).copied() } else { None };
            return Subject { number: v.map(|v| held(self, v)), value, ..Subject::default() };
        }
        let mut out = Subject::default();
        if matches!(ty, Ty::Nullable(_)) {
            let at = self.asked_or_new(e, Asks::Null);
            out.null = Some(held(self, at));
        } else if ty == Ty::Bool || self.variants(ty).is_some() {
            let at = self.asked_or_new(e, if ty == Ty::Bool { Asks::Flag } else { Asks::Variant });
            out.number = Some(held(self, at));
        }
        for t in targets(self.ck, pats) {
            if self.kinds.contains(&t) {
                let at = self.asked_or_new(e, Asks::Is(t));
                out.kinds.push((t, held(self, at)));
            }
        }
        out
    }

    /// Whether what the text or the enum `e` is the same as is kept: which
    /// variant it is is a number where a clause asks for one.
    pub(super) fn asks_same(&self, e: ExprId) -> bool {
        near::is_same_asked(self.ck, e) && (!self.flags || self.ck.ty(e) == Ty::Str)
    }

    /// What `v` meets when it matches `p`, and whether that is all the
    /// pattern asks.
    pub(super) fn pattern(&mut self, p: PatId, v: &Subject) -> (Option<Form>, bool) {
        let kind = self.ck.body.pat(p).kind.clone();
        if let PatKind::Or(parts) = &kind {
            let all: Vec<(Option<Form>, bool)> = parts.iter().map(|p| self.pattern(*p, v)).collect();
            let forms = all.iter().map(|a| a.0.clone()).collect::<Option<Vec<_>>>();
            return (forms.map(Form::Any), all.iter().all(|a| a.1));
        }
        let written = match kind {
            PatKind::Lit(Lit::Str(s)) => Some(Written::Text(s.to_string())),
            PatKind::Variant { adt, variant, fields } if fields.is_empty() => Some(Written::Variant(adt, variant)),
            _ => None,
        };
        if let Some((w, value)) = written.zip(v.value) {
            let w = self.written(w);
            return (Some(self.is_written_as(value, w)), true);
        }
        let ty = self.ck.body.pat(p).ty;
        let now = |h: &Held| self.still(&h.0, &h.1).then(|| h.0.clone());
        let number = v.number.as_ref().and_then(now);
        let int = |l: &Lit| match l {
            Lit::Int(n) if matches!(ty, Ty::Int(_)) => Some(*n),
            Lit::Bool(b) if self.flags => Some(i128::from(*b)),
            _ => None,
        };
        let between = |v: &Linear, lo: i128, hi: i128| {
            Some(Form::All(vec![Linear::constant(lo).at_most(v, 0)?, v.at_most(&Linear::constant(hi), 0)?]))
        };
        let within = |lo: i128, hi: i128| between(number.as_ref()?, lo, hi);
        let takes_all = |p: &PatId| matches!(self.ck.body.pat(*p).kind, PatKind::Wild | PatKind::Bind(_));
        let (f, all) = match &self.ck.body.pat(p).kind {
            PatKind::Wild | PatKind::Bind(_) => (Some(Form::All(Vec::new())), true),
            PatKind::Lit(l) => (int(l).and_then(|n| within(n, n)), true),
            PatKind::Range { lo, hi, inclusive } => {
                let ends = int(lo).zip(int(hi));
                (ends.and_then(|(lo, hi)| within(lo, if *inclusive { hi } else { hi - 1 })), true)
            }
            PatKind::Variant { variant, fields, .. } if self.flags => {
                (within(*variant as i128, *variant as i128), fields.iter().all(|f| takes_all(&f.1)))
            }
            PatKind::Null => (v.null.as_ref().and_then(now).and_then(|n| between(&n, 1, 1)), true),
            PatKind::Some(p) => (v.null.as_ref().and_then(now).and_then(|n| between(&n, 0, 0)), takes_all(p)),
            PatKind::Type { target, .. } => {
                let at = v.kinds.iter().find(|k| k.0 == *target).and_then(|k| now(&k.1));
                (at.and_then(|at| between(&at, 1, 1)), true)
            }
            _ => (None, false),
        };
        let whole = all && f.is_some();
        (f, whole)
    }

    /// The place `at` of a variant, and the enum.
    fn variant_place(&self, i: &Ineq) -> Option<(usize, i64, AdtId)> {
        let &[(p, c)] = i.terms.as_slice() else { return None };
        Some((p, c, self.places.get(p)?.variants?))
    }

    /// A fact about which variant a value is, `i` with `op` as `shown_line`
    /// takes them, as the program would say it.
    pub(super) fn shown_variant(&self, i: &Ineq, op: &str) -> Option<String> {
        let (p, c, adt) = self.variant_place(i)?;
        let all = &self.ck.cx.hir.adt(adt).variants;
        let k = i.k.number()?;
        let name = self.shown_place(p);
        let one = |n: i128| usize::try_from(n).ok().and_then(|n| all.get(n)).map(|v| v.name.clone());
        match op {
            "==" => return Some(format!("{name} is {}", one(k * i128::from(c))?)),
            // `x <= k or k + 2 <= x`.
            "!=" => return Some(format!("{name} is not {}", one(k + 1)?)),
            _ => {}
        }
        let meets = |n: &usize| i128::from(c) * (*n as i128) <= k;
        let (yes, no): (Vec<usize>, Vec<usize>) = (0..all.len()).partition(meets);
        let names = |of: &[usize]| of.iter().map(|&n| all[n].name.as_str()).collect::<Vec<_>>().join(" or ");
        Some(match no.as_slice() {
            [n] if yes.len() > 1 => format!("{name} is not {}", all[*n].name),
            _ => format!("{name} is {}", names(&yes)),
        })
    }

    /// Whether `f` is a bound that the number of no variant meets.
    pub(super) fn is_no_variant(&self, f: &Form) -> bool {
        let Form::One(i) = f else { return false };
        let (Some((_, c, adt)), Some(k)) = (self.variant_place(i), i.k.number()) else { return false };
        (0..self.ck.cx.hir.adt(adt).variants.len()).all(|n| i128::from(c) * (n as i128) > k)
    }

    /// Whether `i` says something of the variant of one value.
    pub(super) fn is_of_variant(&self, i: &Ineq) -> bool {
        self.variant_place(i).is_some()
    }
}

/// The types that the patterns test for.
fn targets(ck: &crate::check::BodyCk, pats: &[PatId]) -> Vec<Ty> {
    let mut out = Vec::new();
    for p in pats {
        match &ck.body.pat(*p).kind {
            PatKind::Type { target, .. } if !out.contains(target) => out.push(*target),
            PatKind::Or(parts) => out.extend(targets(ck, parts)),
            _ => {}
        }
    }
    out
}

/// The types that the clauses of the program test for, in the order of the
/// functions.
pub(super) fn tested_for(hir: &crate::Hir) -> Vec<Ty> {
    let mut funcs: Vec<_> = hir.contracts.iter().collect();
    funcs.sort_unstable_by_key(|f| f.0.0);
    let mut out = Vec::new();
    let of_types = hir.conds.iter().flat_map(|c| &c.sums);
    for n in funcs.into_iter().flat_map(|f| f.1).chain(of_types).flat_map(|c| &c.named) {
        if let Asks::Is(t) = n.asks
            && !out.contains(&t)
        {
            out.push(t);
        }
    }
    out
}
