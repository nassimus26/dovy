// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the proof of `@NoAlloc` and `@NoFail` needs from lowering (chapter
//! 34): the marks a function is held to, and, for the calls through
//! function values and method tables, what their types say.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Ty};

use super::{FnLower, Lower};
use crate::effects::{Held, Known, Marks, What};
use crate::{MTy, Place};

impl Lower<'_> {
    /// The marks of the function `f`.
    pub(super) fn marks_of(&self, f: hir::FuncId) -> Marks {
        let held = |by: Option<&hir::FuncId>| {
            by.map(|by| if *by == f { Held::Own } else { Held::As(self.hir.func(*by).name.clone()) })
        };
        Marks {
            no_alloc: held(self.no_alloc.get(&f)),
            no_fail: held(self.no_fail.get(&f)),
            no_count: self.hir.has_builtin(hir::Annotated::Func(f), "NoCount").then_some(Held::Own),
            no_copy: self.hir.no_copy.contains(&f),
            of: Some(f.0),
            ..Marks::default()
        }
    }

    /// The marks of a lambda of type `ty`.
    pub(super) fn lambda_marks(&self, ty: Ty) -> Marks {
        let marks = self.tys.fn_marks(ty);
        let held = |on: bool| on.then(|| Held::Type(self.show(ty)));
        Marks { no_alloc: held(marks.no_alloc), no_fail: held(marks.no_fail), ..Marks::default() }
    }

    /// `f` and the methods that replace it.
    pub(super) fn replaced_by(&self, f: hir::FuncId) -> Vec<u32> {
        let mut out = vec![f.0];
        for g in self.hir.overrides.keys() {
            let mut at = *g;
            while let Some(up) = self.hir.overrides.get(&at) {
                at = *up;
                if at == f {
                    out.push(g.0);
                    break;
                }
            }
        }
        out
    }
}

impl FnLower<'_, '_> {
    pub(super) fn know(&mut self, at: Place, no_alloc: bool, no_fail: bool, what: What) {
        self.func.marks.known.push(Known { base: at.base, offset: at.offset, no_alloc, no_fail, what });
    }

    /// The method `f` is called through `at`.
    pub(super) fn know_method(&mut self, at: Place, f: hir::FuncId, what: What) {
        let (no_alloc, no_fail) = (self.l.no_alloc.contains_key(&f), self.l.no_fail.contains_key(&f));
        self.know(at, no_alloc, no_fail, what);
    }

    /// The value at `at` has this type: worth knowing for a function type
    /// with a mark.
    pub(super) fn know_value(&mut self, at: Place, ty: Ty) {
        let marks = self.l.tys.fn_marks(self.l.tys.inner(ty).unwrap_or(ty));
        if (marks.no_alloc || marks.no_fail)
            && !self.func.marks.known.iter().any(|k| k.base == at.base && k.offset == at.offset)
        {
            self.know(at, marks.no_alloc, marks.no_fail, What::Value(None));
        }
    }

    /// The function value `callee`, held at `at`, is called.
    pub(super) fn know_callee(&mut self, at: Place, callee: ExprId) {
        let name = match &self.body.expr(callee).kind {
            ExprKind::Local(l) => Some(self.body.local(*l).name.clone()).filter(|n| !n.starts_with(['<', '_'])),
            ExprKind::Field { base, index } => {
                let adt = self.l.tys.adt_of(self.ty(*base)).map(|(a, _)| a);
                adt.and_then(|a| Some(self.l.hir.adts[a.0 as usize].fields.get(*index)?.name.clone()))
            }
            _ => None,
        };
        let marks = self.l.tys.fn_marks(self.ty(callee));
        let known = &mut self.func.marks.known;
        known.retain(|k| k.base != at.base || k.offset != at.offset);
        self.know(at, marks.no_alloc, marks.no_fail, What::Value(name));
    }

    /// The variables of a function type: those with a mark, and those that
    /// may be assigned again.
    pub(super) fn know_locals(&mut self) {
        for i in 0..self.locals.len() {
            let ty = self.local_tys[i];
            let Some(l) = self.locals[i] else { continue };
            if self.cells[i] || !matches!(self.l.tys.inner(ty).unwrap_or(ty), Ty::Fn(_)) {
                continue;
            }
            self.know_value(Place::local(l, MTy::Ptr), ty);
            if self.body.locals[i].mutable {
                self.func.marks.vars.push(l);
            }
        }
    }
}
