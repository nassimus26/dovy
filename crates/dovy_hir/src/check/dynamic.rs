// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dyn` (chapter 2.15). A `dyn` is the prelude's `Dynamic`: the value it
//! holds, as an `any Anything`, and functions that reach its fields and
//! elements by name. Converting a value to `dyn` calls the prelude's
//! reflective `__toDyn`, expanded for the value's type, which builds them.

use super::*;
use crate::collect::{Item, Member};

/// Where the program names a Python module, for `--python-types`: the file,
/// the offset and the module.
pub type PythonUsed = std::collections::BTreeSet<(usize, usize, String)>;

static PYTHON_USED: std::sync::Mutex<Option<PythonUsed>> = std::sync::Mutex::new(None);

/// Asks the next check where the program names Python modules.
pub fn request_python_used() {
    *PYTHON_USED.lock().unwrap() = Some(PythonUsed::new());
}

/// What the last check found for [`request_python_used`].
pub fn take_python_used() -> Option<PythonUsed> {
    PYTHON_USED.lock().unwrap().take()
}

impl BodyCk<'_> {
    /// Replace `e`, a `got`, by its conversion to `dyn`.
    #[allow(clippy::wrong_self_convention)]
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
        self.wrapped(e, moved);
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

    /// `x.name(args)` on a `dyn`: the public method of that name of the
    /// value held, found when the program runs, with the arguments
    /// converted to `dyn`.
    pub(super) fn dyn_call(&mut self, recv: ExprId, name: &str, args: &[ast::Arg], range: TextRange) -> ExprId {
        let Some(adt) = self.cx.hir.dynamic else { return self.error_expr(range) };
        let Some(Member::Method(f)) = self.cx.members[adt.0 as usize].get("__invoke").copied() else {
            return self.error_expr(range);
        };
        let Some(list) = self.cx.hir.list else { return self.error_expr(range) };
        let ty = Ty::Adt(adt);
        let mut ids = Vec::new();
        // Named arguments go last, by name, for a language that takes
        // keyword arguments (Python, chapter 15.3).
        let (mut names, mut named) = (Vec::new(), Vec::new());
        for a in args {
            let Some(e) = a.expr() else { continue };
            let id = self.expr(&e, Expect::Ty(ty));
            match a.name() {
                Some(n) => {
                    names.push(self.alloc(ExprKind::Lit(Lit::Str(n.text().to_string())), Ty::Str, range));
                    named.push(id);
                }
                None if !named.is_empty() => {
                    self.error(self.range(id), "an argument by position comes before the named ones");
                    ids.push(id);
                }
                None => ids.push(id),
            }
        }
        let list_ty = self.cx.hir.app(list, vec![ty]);
        if !named.is_empty() {
            let str_list = self.cx.hir.app(list, vec![Ty::Str]);
            let names = self.alloc(ExprKind::ListLit(names), str_list, range);
            let values = self.alloc(ExprKind::ListLit(named), list_ty, range);
            if let Some(k) = self.prelude_call("__dynKeywords", vec![names, values], range) {
                ids.push(k);
            }
        }
        let args = self.alloc(ExprKind::ListLit(ids), list_ty, range);
        let key = self.alloc(ExprKind::Lit(Lit::Str(name.to_string())), Ty::Str, range);
        self.alloc(
            ExprKind::Call {
                func: f,
                receiver: Some(recv),
                args: vec![(0, key), (1, args)],
                defaults: Vec::new(),
                targs: Vec::new(),
            },
            ty,
            range,
        )
    }

    /// `l op r` where either side is a `dyn`: the other side is converted,
    /// and the operator is applied to the values held when the program
    /// runs.
    pub(super) fn dyn_binary(&mut self, op: BinOp, text: &str, l: ExprId, r: ExprId, range: TextRange) -> ExprId {
        let Some(adt) = self.cx.hir.dynamic else { return self.error_expr(range) };
        let ty = Ty::Adt(adt);
        for e in [l, r] {
            let got = self.ty(e);
            if got == Ty::Error {
                return self.error_expr(range);
            }
            if !self.cx.hir.is_dyn(got) {
                self.to_dyn(e, got, ty);
            }
        }
        let (name, result) = if op.is_comparison() { ("__dynTest", Ty::Bool) } else { ("__dynOp", ty) };
        let Some(Item::Func(f)) = self.cx.prelude_item(name) else { return self.error_expr(range) };
        let key = self.alloc(ExprKind::Lit(Lit::Str(text.to_string())), Ty::Str, range);
        self.alloc(
            ExprKind::Call {
                func: f,
                receiver: None,
                args: vec![(0, key), (1, l), (2, r)],
                defaults: Vec::new(),
                targs: Vec::new(),
            },
            result,
            range,
        )
    }

    /// A call of the prelude's `name` with `args`, of its result type.
    pub(super) fn prelude_call(&mut self, name: &str, args: Vec<ExprId>, range: TextRange) -> Option<ExprId> {
        let Some(Item::Func(f)) = self.cx.prelude_item(name) else { return None };
        let ty = self.ret_of(f, range);
        let args = args.into_iter().enumerate().collect();
        Some(self.alloc(
            ExprKind::Call { func: f, receiver: None, args, defaults: Vec::new(), targs: Vec::new() },
            ty,
            range,
        ))
    }

    /// Whether `e` is a `dyn` outside the prelude, which works on the
    /// fields of `Dynamic` itself.
    pub(super) fn is_dyn_value(&self, e: ExprId) -> bool {
        self.cx.hir.is_dyn(self.ty(e)) && self.cx.pkgs.pkg_of(self.file) != self.cx.pkgs.prelude
    }

    /// `d as T` on a `dyn`: the value `__dynConvert<T>` makes of it (a
    /// failed call fails; a foreign list becomes a `List`), which the
    /// cast then tests.
    pub(super) fn dyn_convert(&mut self, value: ExprId, to: Ty, range: TextRange) -> ExprId {
        if !self.is_dyn_value(value) || self.cx.hir.has_params(to) || self.cx.hir.is_dyn(to) {
            return value;
        }
        let Some(Item::Func(f)) = self.cx.prelude_item("__dynConvert") else { return value };
        let Some(Some(x)) = self.expand(f, &[to], range) else { return value };
        let ty = self.ty(value);
        self.alloc(
            ExprKind::Call { func: x, receiver: None, args: vec![(0, value)], defaults: Vec::new(), targs: Vec::new() },
            ty,
            range,
        )
    }

    /// A Python module imported with `import py "module" as name`, used as
    /// a value: `python.__module("module")`, a `dyn` (chapter 15.3).
    pub(super) fn python_module(&mut self, name: &str, range: TextRange) -> Option<ExprId> {
        let (target, pkg) = self.cx.pkgs.python_module(self.file, name)?;
        if let Some(used) = &mut *PYTHON_USED.lock().unwrap() {
            used.insert((self.file, range.start().into(), target.clone()));
        }
        // With a stub, the typed binding (`dovy` generates it).
        let stub = format!("__stub_{}", target.replace('.', "__"));
        if let Some(Item::Func(f)) = self.cx.pkgs.items[pkg].get(&stub).cloned() {
            let ty = self.ret_of(f, range);
            return Some(self.alloc(
                ExprKind::Call { func: f, receiver: None, args: Vec::new(), defaults: Vec::new(), targs: Vec::new() },
                ty,
                range,
            ));
        }
        let Some(Item::Func(f)) = self.cx.pkgs.items[pkg].get("__module").cloned() else { return None };
        let ty = self.ret_of(f, range);
        let arg = self.alloc(ExprKind::Lit(Lit::Str(target)), Ty::Str, range);
        Some(self.alloc(
            ExprKind::Call { func: f, receiver: None, args: vec![(0, arg)], defaults: Vec::new(), targs: Vec::new() },
            ty,
            range,
        ))
    }

    /// The warning for `dyn` in a package not marked as migrated, once per
    /// package (chapter 2.15). Code working with Python is exempt: its
    /// values are `dyn` by design (15.3). So is a program that reflects
    /// while it runs, whose values cross as `dyn` (13.5), and a folder of
    /// scripts, whose API takes a list of any values as one (31.7).
    fn note_dyn(&mut self, range: TextRange) {
        let pkg = self.cx.pkgs.pkg_of(self.file);
        if self.cx.pkgs.uses_python(self.file)
            || !self.cx.hir.reflected.is_empty()
            || crate::OPEN_FILES.load(std::sync::atomic::Ordering::Relaxed)
        {
            return;
        }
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
