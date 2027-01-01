// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `unsafe` blocks and what only they may do (chapters 10.8 and 15.2):
//! call an `unsafe fun` or a C function, use `Ptr<T>`, and pass text to
//! C with `toC()`.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange, ast};

use super::{BodyCk, Expect, child};
use crate::collect::Item;
use crate::{Builtin, ExprId, ExprKind, FuncId, Stmt, Ty};

impl BodyCk<'_> {
    /// `unsafe { ... }`. A block that made C strings frees them when it
    /// ends, however it ends: it is `{ use scratch = CScratch(mark); ... }`.
    pub(super) fn unsafe_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let Some(block) = child(node, BLOCK) else { return self.error_expr(range) };
        self.unsafe_blocks.push(false);
        let e = self.block(&block, expect);
        let made_strings = self.unsafe_blocks.pop().unwrap_or(false);
        if !made_strings {
            return e;
        }
        let (Some(Item::Adt(scratch)), Some(Item::Func(mark)), Some(closeable)) =
            (self.cx.prelude_item("CScratch"), self.cx.prelude_item("__cMark"), self.cx.hir.closeable)
        else {
            return e;
        };
        let ty = Ty::Adt(scratch);
        let ctor = self.cx.hir.adts[scratch.0 as usize].ctor;
        let none = || (Vec::new(), Vec::new(), Vec::new());
        let (a, d, t) = none();
        let mark =
            self.alloc(ExprKind::Call { func: mark, receiver: None, args: a, defaults: d, targs: t }, Ty::INT, range);
        let init = self.alloc(
            ExprKind::Call {
                func: ctor,
                receiver: None,
                args: vec![(0, mark)],
                defaults: Vec::new(),
                targs: Vec::new(),
            },
            ty,
            range,
        );
        let local = self.add_local("<c strings>".into(), ty, false, false);
        let recv = self.alloc(ExprKind::Local(local), ty, range);
        let close_fn = self.cx.hir.trait_def(closeable).members[0].func;
        let close = self.alloc(
            ExprKind::Call {
                func: close_fn,
                receiver: Some(recv),
                args: Vec::new(),
                defaults: Vec::new(),
                targs: vec![ty],
            },
            Ty::Unit,
            range,
        );
        let t = self.ty(e);
        self.alloc(ExprKind::Block { stmts: vec![Stmt::Use { local, init, close }], tail: Some(e) }, t, range)
    }

    fn in_unsafe(&self) -> bool {
        !self.unsafe_blocks.is_empty()
    }

    pub(super) fn needs_unsafe(&mut self, what: &str, range: TextRange) {
        if !self.in_unsafe() {
            self.error_help(
                range,
                format!("{what} only inside `unsafe {{ ... }}`"),
                "the compiler cannot check what C does with memory; wrap the call in `unsafe`, once, in a safe function",
            );
        }
    }

    /// A call of an `unsafe fun` or a C function.
    pub(super) fn check_unsafe_call(&mut self, func: FuncId, range: TextRange) {
        if !self.cx.hir.unsafe_funcs.contains(&func) {
            return;
        }
        let name = self.cx.hir.funcs[func.0 as usize].name.clone();
        let what = if self.cx.hir.foreign.contains(&func) {
            format!("`{name}` is a C function, which can be called")
        } else {
            format!("`{name}` is `unsafe`, so it can be called")
        };
        self.needs_unsafe(&what, range);
    }

    /// `Ptr<T>` reads and writes only what has the same layout in C and in
    /// Dovy (chapter 25.8).
    pub(super) fn check_ptr_elem(&mut self, func: FuncId, targs: &[Ty], range: TextRange) {
        let def = &self.cx.hir.funcs[func.0 as usize];
        let crate::FuncKind::Method { adt, .. } = def.kind else { return };
        if Some(adt) != self.cx.hir.ptr || !matches!(def.name.rsplit('.').next(), Some("read" | "write" | "offset")) {
            return;
        }
        let Some(&t) = targs.first() else { return };
        if t == Ty::Error || crate::foreign::crosses(self.cx, t) {
            return;
        }
        // `T: CLayout`: each type `T` stands for crosses.
        if let Ty::Param(p) = t
            && self.cx.hir.params[p.0 as usize].bounds.iter().any(|b| Some(b.trait_) == self.cx.hir.c_layout_trait)
        {
            return;
        }
        let shown = self.show(t);
        self.error_help(
            range,
            format!("a `Ptr<{shown}>` cannot be read or written: {} has no C layout", super::a(&shown)),
            "point to numbers, `Bool`, `Char`, other pointers or `@Layout(C)` values",
        );
    }

    /// A top-level function where a `@Convention(C)` function is expected:
    /// its address, if its type is the one C calls. `None` when no C
    /// function is expected.
    pub(super) fn c_callback(&mut self, f: FuncId, expect: Expect, range: TextRange) -> Option<ExprId> {
        let (Expect::Ty(want) | Expect::Hint(want)) = expect else { return None };
        let want = self.strip(want);
        let want = match want {
            Ty::Nullable(_) => self.cx.hir.inner(want)?,
            t => t,
        };
        let (adt, args) = self.cx.hir.adt_of(want)?;
        if Some(adt) != self.cx.hir.cfn {
            return None;
        }
        let fty = args[0];
        let def = &self.cx.hir.funcs[f.0 as usize];
        let name = def.name.clone();
        if def.kind != crate::FuncKind::Free || !def.generics.is_empty() {
            self.error_help(
                range,
                format!("`{name}` cannot be called by C"),
                "C calls a top-level function without type parameters",
            );
            return Some(self.error_expr(range));
        }
        let params: Vec<Ty> = def.params.iter().map(|p| p.ty).collect();
        let ret = def.ret;
        let (want_params, want_ret) = self.cx.hir.fn_of(fty).map(|(p, r)| (p.to_vec(), r))?;
        if params != want_params || ret != want_ret {
            let got = self.cx.hir.fn_(params, ret);
            let (g, w) = (self.show(got), self.show(fty));
            self.error_help(
                range,
                format!("`{name}` is a `{g}`, but C calls a `{w}` here"),
                "a C callback has exactly the parameter and result types C calls it with",
            );
            return Some(self.error_expr(range));
        }
        Some(self.alloc(ExprKind::CCallback(f), want, range))
    }

    /// `s.toC()`.
    pub(super) fn text_to_c(&mut self, recv: ExprId, args: &[ast::Arg], range: TextRange) -> ExprId {
        if !args.is_empty() {
            self.error(range, "`toC` takes no arguments");
        }
        self.needs_unsafe("`toC()` gives memory that C reads, so it is used", range);
        if let Some(last) = self.unsafe_blocks.last_mut() {
            *last = true;
        }
        let Some(cstr) = self.cx.hir.cstr else { return self.error_expr(range) };
        self.alloc(ExprKind::Builtin(Builtin::ToC, vec![recv]), Ty::Adt(cstr), range)
    }

    /// `String.fromC(p)`.
    pub(super) fn text_from_c(&mut self, args: &[ast::Arg], range: TextRange) -> ExprId {
        let Some(cstr) = self.cx.hir.cstr else { return self.error_expr(range) };
        let [arg] = args else {
            self.error_help(range, "`String.fromC` takes the C string", "`String.fromC(p)`, with `p` a `c.Str`");
            return self.error_expr(range);
        };
        let Some(node) = arg.expr() else { return self.error_expr(range) };
        self.needs_unsafe("`String.fromC` reads C memory, so it is used", range);
        let p = self.expr(&node, Expect::Hint(Ty::Adt(cstr)));
        let t = self.ty(p);
        let bytes = self.cx.hir.adt_of(t).is_some_and(|(a, args)| {
            Some(a) == self.cx.hir.ptr && matches!(args, [Ty::Int(crate::IntTy::I8 | crate::IntTy::U8)])
        });
        if t != Ty::Adt(cstr) && !bytes && t != Ty::Error {
            let shown = self.show(t);
            self.error_help(
                self.range(p),
                format!("`String.fromC` reads a `c.Str`, and this is {}", super::a(&shown)),
                "pass a `c.Str`, or a `Ptr<c.Char>` or `Ptr<u8>` to bytes ending in a zero byte",
            );
        }
        self.alloc(ExprKind::Builtin(Builtin::FromC, vec![p]), Ty::Str, range)
    }
}
