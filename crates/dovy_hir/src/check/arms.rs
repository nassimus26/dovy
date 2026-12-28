// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! An arm of a `match` that names a type with a condition (chapter 32.8),
//! `Sorted ->`, `is Full<Int> ->` or `Some(Name) ->`: the test that the
//! value meets the condition is a guard of the arm. The ranges of an
//! integer, `Port ->`, are a pattern of their own (`pattern.rs`).

use super::*;
use crate::{PatId, PatKind};

/// A test that a pattern leaves to the guard of its arm.
#[derive(Debug, Clone, Copy)]
pub(super) struct ArmTest {
    /// What holds the value.
    local: LocalId,
    /// Whether the arm names it, `ys is Sorted ->`, for its body to read.
    named: bool,
    cond: u32,
    range: TextRange,
}

impl BodyCk<'_> {
    /// The pattern of a value of the type `ty` that meets the condition `c`
    /// of the type `to`, held by `bound` or by a name of its own. None where
    /// no guard can test it, beside `|` or after `is`.
    pub(super) fn arm_condition(
        &mut self,
        (ty, to, c): (Ty, Ty, u32),
        bound: Option<LocalId>,
        range: TextRange,
    ) -> Option<PatKind> {
        self.arm_tests.as_ref()?;
        if !self.condition_fits(ty, to, c, range) {
            return Some(PatKind::Wild);
        }
        let local = bound.unwrap_or_else(|| self.temp(ty));
        self.arm_tests.as_mut()?.push(ArmTest { local, named: bound.is_some(), cond: c, range });
        Some(PatKind::Bind(local))
    }

    /// The guard of the arm whose pattern is `p`: its `tests`, then the one
    /// `written`. A test of the whole subject reads the variable `subject`,
    /// so that the body knows it of that variable, unless the arm names it.
    pub(super) fn arm_guard(
        &mut self,
        tests: Vec<ArmTest>,
        p: PatId,
        subject: Option<LocalId>,
        written: Option<ExprId>,
    ) -> Option<ExprId> {
        let mut guard = None;
        for t in tests {
            let whole = matches!(self.body.pat(p).kind, PatKind::Bind(l) if l == t.local);
            let from = match subject.filter(|_| whole && !t.named) {
                Some(s) => {
                    self.body.pats[p.0 as usize].kind = PatKind::Wild;
                    s
                }
                None => t.local,
            };
            let ty = self.body.locals[t.local.0 as usize].ty;
            let value = self.alloc(ExprKind::Local(from), ty, t.range);
            let test = self.meets_test(value, t.cond, t.range);
            guard = self.both(guard, Some(test));
        }
        self.both(guard, written)
    }

    fn both(&mut self, a: Option<ExprId>, b: Option<ExprId>) -> Option<ExprId> {
        let (Some(l), Some(r)) = (a, b) else { return a.or(b) };
        let range = self.range(l).cover(self.range(r));
        Some(self.alloc(ExprKind::Logic(Logic::And, l, r), Ty::Bool, range))
    }
}
