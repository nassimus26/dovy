// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What an operation on two values that are no constants gives, by the least
//! and the greatest each of them can be (chapter 32.9, 12): `y * width`,
//! `i % n`, `n & 255`. The compiler written in Dovy does the same
//! (`src/compiler/src/check/ranges.dovy`).

use super::{Flow, Key, Linear, Unnamed};
use crate::check::prove::ASKED;
use crate::conds::{LEAST, MOST, Subject};
use crate::{BinOp, ExprId, IntTy, Ty};

/// The least and the greatest a value can be, where they are an `Int`.
type Range = (Option<i64>, Option<i64>);

/// Whether the type says more of a number than that it is an `Int`.
pub(super) fn is_narrow(t: IntTy) -> bool {
    t.max() < i64::MAX.into()
}

/// The range of what each branch gives of an `if`, a `match` or a `??`, the
/// widest of those read so far.
pub(super) struct Branches {
    /// None for a value that is no integer, or once a branch says nothing.
    t: Option<IntTy>,
    all: Option<(i64, i64)>,
}

impl Branches {
    pub(super) fn of(ty: Ty) -> Branches {
        let t = if let Ty::Int(t) = ty { Some(t) } else { None };
        Branches { t, all: None }
    }

    fn add(&mut self, r: Range) {
        let Some((l, m)) = r.0.zip(r.1) else {
            self.t = None;
            return;
        };
        self.all = Some(self.all.map_or((l, m), |a| (a.0.min(l), a.1.max(m))));
    }
}

impl Flow<'_, '_> {
    /// The branch `at` ends here, and gives `v`: one that does not end gives
    /// nothing.
    pub(super) fn one_of(&mut self, of: &mut Branches, at: ExprId, v: Option<Linear>) {
        if let Some(t) = of.t.filter(|_| self.st.live && self.ck.ty(at) != Ty::Never) {
            of.add(self.range(v.as_ref(), t));
        }
    }

    /// So does what is in `at`, a value that can be null, by the condition
    /// inside its type.
    pub(super) fn one_inside(&mut self, of: &mut Branches, at: ExprId) {
        let Some(t) = of.t else { return };
        let cond = self.ck.known_in.get(&at).map(|c| &self.ck.cx.hir.conds[*c as usize]);
        let set = cond.filter(|c| c.subject == Subject::It).map(|c| &c.set.0);
        let (least, most) = match set.and_then(|s| s.first().zip(s.last())) {
            // The ends of a set that has none are no numbers.
            Some((low, high)) => (
                if low.0 == LEAST { t.min() } else { low.0.max(t.min()) },
                if high.1 == MOST { t.max() } else { high.1.min(t.max()) },
            ),
            None => (t.min(), t.max()),
        };
        of.add((i64::try_from(least).ok(), i64::try_from(most).ok()));
    }

    /// What `e` gives, whose branches were all read: a place of its own
    /// between the ends of `of`, when they say more than its type.
    pub(super) fn of_branches(&mut self, e: ExprId, of: Branches) -> Option<Linear> {
        let (t, (least, most)) = of.t.zip(of.all)?;
        let (least, most) = (i128::from(least), i128::from(most));
        (t.min() < least || most < t.max()).then(|| Linear::place(self.place(Key::Value(Unnamed::At(e)), least, most)))
    }

    /// The range of `v`, a value of the type `t`.
    fn range(&self, v: Option<&Linear>, t: IntTy) -> Range {
        let (least, most) = match v {
            Some(v) if v.terms.is_empty() => (Some(v.k), Some(v.k)),
            Some(v) => Linear::place(ASKED).equals(v).map_or((None, None), |same| self.st.facts.range(&same)),
            None => (None, None),
        };
        let least = least.map_or(t.min(), |n| n.max(t.min()));
        let most = most.map_or(t.max(), |n| n.min(t.max()));
        (i64::try_from(least).ok(), i64::try_from(most).ok())
    }

    /// What `a op b` at `e` gives, as a place of its own, when the ranges of
    /// both say what it lies between; `x` and `y` are where they stand.
    pub(super) fn ranged(
        &mut self,
        e: ExprId,
        op: BinOp,
        (a, x): (Option<&Linear>, ExprId),
        (b, y): (Option<&Linear>, ExprId),
        t: IntTy,
    ) -> Option<Linear> {
        if matches!(op, BinOp::Add | BinOp::Sub) {
            return None;
        }
        let (Ty::Int(ta), Ty::Int(tb)) = (self.ck.ty(x), self.ck.ty(y)) else { return None };
        let (ra, rb) = (self.range(a, ta), self.range(b, tb));
        let (least, most) = between(op, ra, rb, t)?;
        if least < t.min() || t.max() < most {
            return None;
        }
        let v = Linear::place(self.place(Key::Value(Unnamed::At(e)), least, most));
        self.computes(&v, [a, b]);
        // What is left is less than what divides, and neither is more than
        // what is divided.
        let below = (op == BinOp::Rem).then(|| b.and_then(|b| v.at_most(b, -1))).flatten();
        let divides = matches!(op, BinOp::Div | BinOp::Rem) && ra.0.is_some_and(|n| n >= 0);
        let within = divides.then(|| a.and_then(|a| v.at_most(a, 0))).flatten();
        for f in [below, within].iter().flatten() {
            self.st.facts.add(f);
        }
        Some(v)
    }
}

/// The least and the greatest of `a op b`, for a result of the type `t`.
fn between(op: BinOp, a: Range, b: Range, t: IntTy) -> Option<(i128, i128)> {
    let wide = |r: Range| r.0.zip(r.1).map(|(l, m)| (i128::from(l), i128::from(m)));
    let positive = |r: Range| r.0.is_some_and(|n| n >= 0);
    match op {
        BinOp::Mul => {
            let ((al, am), (bl, bm)) = (wide(a)?, wide(b)?);
            let all = [al * bl, al * bm, am * bl, am * bm];
            Some((*all.iter().min()?, *all.iter().max()?))
        }
        BinOp::Div => {
            let ((al, am), (bl, bm)) = (wide(a)?, wide(b)?);
            // Rounded toward zero, the least divisor gives the furthest.
            let by = |n: i128, near: i128, far: i128| if n < 0 { n / near } else { n / far };
            (bl >= 1).then(|| (by(al, bl, bm), -by(-am, bl, bm)))
        }
        BinOp::Rem => {
            let (bl, bm) = wide(b)?;
            let most = a.1.map_or(bm - 1, |n| (bm - 1).min(i128::from(n).max(0)));
            (bl >= 1).then_some((if positive(a) { 0 } else { 1 - bm }, most))
        }
        BinOp::BitAnd => {
            let most = [a, b].into_iter().filter(|r| positive(*r)).filter_map(|r| r.1).min()?;
            Some((0, most.into()))
        }
        BinOp::BitOr | BinOp::BitXor if positive(a) && positive(b) => {
            let most = a.1?.max(b.1?) as u64;
            Some((0, i128::from(u64::MAX.checked_shr(most.leading_zeros()).unwrap_or(0))))
        }
        BinOp::Shl | BinOp::Shr => {
            let ((al, am), (by, same)) = (wide(a)?, wide(b)?);
            let bits = 128 - (t.max() - t.min()).leading_zeros();
            if by != same || by < 0 || by >= bits.into() {
                return None;
            }
            match op {
                BinOp::Shr => Some((al >> by, am >> by)),
                _ => (al >= 0).then_some((al << by, am << by)),
            }
        }
        _ => None,
    }
}
