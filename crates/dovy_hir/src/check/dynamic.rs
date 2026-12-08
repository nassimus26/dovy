// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dyn` (chapter 2.15). A `dyn` is the prelude's `Dynamic`: the value it
//! holds, as an `any Anything`, and functions that reach its fields and
//! elements by name. Converting a value to `dyn` calls the prelude's
//! reflective `__toDyn`, expanded for the value's type, which builds them.

use super::*;
use crate::collect::{Item, Member};

impl BodyCk<'_> {
    /// Replace `e`, a `got`, by its conversion to `dyn`.
    pub(super) fn to_dyn(&mut self, e: ExprId, got: Ty, target: Ty) {
        let range = self.range(e);
        let span = self.body.exprs[e.0 as usize].span;
        let moved = ExprId(self.body.exprs.len() as u32);
        if got == Ty::Null {
            // `null` itself: nothing to keep.
            let Some(Item::Func(f)) = self.cx.prelude_item("__nullDyn") else { return };
            self.body.exprs[e.0 as usize].ty = target;
            self.body.exprs[e.0 as usize].kind =
                ExprKind::Call { func: f, receiver: None, args: Vec::new(), defaults: Vec::new(), targs: Vec::new() };
            self.note_dyn(range);
            return;
        }
        let Some(Item::Func(f)) = self.cx.prelude_item("__toDyn") else { return };
        let Some(Some(x)) = self.expand(f, &[got], range) else { return };
        let call =
            ExprKind::Call { func: x, receiver: None, args: vec![(0, moved)], defaults: Vec::new(), targs: Vec::new() };
        let old = std::mem::replace(&mut self.body.exprs[e.0 as usize], Expr { kind: call, ty: target, span });
        self.body.exprs.push(old);
        self.note_dyn(range);
    }

    /// `x.name` on a `dyn`: the field of that name, found when the program
    /// runs. `None` for `show` and `get`, the members of `dyn` itself.
    pub(super) fn dyn_field(&mut self, base: ExprId, name: &str, range: TextRange) -> Option<ExprId> {
        let adt = self.cx.hir.dynamic?;
        // The prelude reaches the fields of `Dynamic` itself.
        if matches!(name, "show" | "get") || self.cx.pkgs.pkg_of(self.file) == self.cx.pkgs.prelude {
            return None;
        }
        let Some(Member::Method(f)) = self.cx.members[adt.0 as usize].get("__member").copied() else { return None };
        let key = self.alloc(ExprKind::Lit(Lit::Str(name.to_string())), Ty::Str, range);
        let ty = Ty::Adt(adt);
        Some(self.alloc(
            ExprKind::Call {
                func: f,
                receiver: Some(base),
                args: vec![(0, key)],
                defaults: Vec::new(),
                targs: Vec::new(),
            },
            ty,
            range,
        ))
    }

    /// The warning for `dyn` in a package not marked as migrated, once per
    /// package (chapter 2.15).
    fn note_dyn(&mut self, range: TextRange) {
        let pkg = self.cx.pkgs.pkg_of(self.file);
        if pkg == self.cx.pkgs.prelude || self.cx.pkgs.migrated(pkg) || !self.cx.dyn_warned.insert(pkg) {
            return;
        }
        self.cx.hir.warnings.push(crate::Diagnostic {
            file: self.file,
            range,
            message: "`dyn` checks its operations only when the program runs".into(),
            help: Some(
                "give the value a static type, or mark the package as migrated: `migrated = true` under `[package]` in dovy.toml"
                    .into(),
            ),
        });
    }
}
