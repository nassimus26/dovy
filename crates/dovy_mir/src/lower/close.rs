// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Closing (chapters 9.7 and 10.12): `use` closes its binding when its
//! block ends, on every path, and the runtime closes a dying `Closeable`
//! instance before releasing its fields. `close()` runs at most once per
//! object: its body starts by testing and setting the instance's closed
//! flag. A failure of `close()` never stops a cleanup: it is reported, or
//! attached to the failure being unwound, and the cleanup goes on.

use super::{FnLower, Lower, Work};
use crate::{
    Abi, Base, Block, BlockId, Callee, FuncId, Function, LocalId, MTy, OBJECT_HEADER, Operand, Place, RuntimeFn,
    Rvalue, Statement, Stmt, Terminator, mangle,
};
use dovy_hir::{ExprId, Ty};

impl Lower<'_> {
    /// The function the runtime calls to close a dying instance of `ty`.
    pub(super) fn close_fn(&mut self, ty: Ty) -> Option<FuncId> {
        self.close_method(ty)?;
        if let Some(c) = self.closers.get(&ty) {
            return Some(*c);
        }
        let id = self.new_func(Work::Close(ty));
        self.closers.insert(ty, id);
        Some(id)
    }

    /// The function made by `Work::Close(ty)`: takes the block's address
    /// and calls `close()` on it; a failure is reported, and the runtime
    /// goes on destroying the object.
    pub(super) fn close_glue(&mut self, ty: Ty, id: FuncId, package: &[&str]) -> Function {
        let shown = self.show(ty);
        let plain: String = shown.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        let method = self.close_method(ty).expect("a `Closeable` class");
        let (method, targs) = self.instance_for(method, ty);
        let callee = self.func_id(method, targs);
        let loc = self.loc(self.hir.func(method).span);
        let me = Operand::Copy(Place::local(LocalId(0), MTy::Ptr));
        let exn = Operand::Copy(Place::local(LocalId(1), MTy::Ptr));
        let call = Stmt::Call { dest: None, callee: Callee::Func(callee), args: vec![me] };
        let report = Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::CloseFailed), args: vec![exn] };
        // In a class line the flag is tested here, as at any call.
        let mut first = Vec::new();
        if self.in_line(ty)
            && let Some(off) = self.closed_flag(ty)
        {
            let flag = Place { base: Base::Deref(LocalId(0)), offset: OBJECT_HEADER + off, ty: MTy::I8 };
            first.push(Block {
                stmts: Vec::new(),
                term: Terminator::Branch { cond: Operand::Copy(flag), then: BlockId(3), els: BlockId(1) },
                term_loc: loc,
                unwind: None,
            });
        }
        let base = first.len() as u32;
        let flag_set = (base > 0).then(|| {
            let off = self.closed_flag(ty).unwrap();
            let flag = Place { base: Base::Deref(LocalId(0)), offset: OBJECT_HEADER + off, ty: MTy::I8 };
            Statement {
                kind: Stmt::Assign(flag, Rvalue::Use(Operand::Const(crate::Const::Int(1, MTy::I8)))),
                loc,
                unwind: None,
            }
        });
        let mut blocks = first;
        blocks.push(Block {
            stmts: flag_set
                .into_iter()
                .chain([Statement { kind: call, loc, unwind: Some(BlockId(base + 1)) }])
                .collect(),
            term: Terminator::Return,
            term_loc: loc,
            unwind: None,
        });
        blocks.push(Block {
            stmts: vec![Statement { kind: report, loc, unwind: None }],
            term: Terminator::Return,
            term_loc: loc,
            unwind: None,
        });
        if base > 0 {
            // Closed already: nothing to do.
            blocks.push(Block { stmts: Vec::new(), term: Terminator::Return, term_loc: loc, unwind: None });
        }
        Function {
            name: format!("close {shown}"),
            symbol: mangle(package, &format!("close$${}$${plain}", id.0)),
            locals: vec![MTy::Ptr, MTy::Ptr],
            params: vec![LocalId(0)],
            ret: None,
            ret_local: None,
            blocks,
            loc,
            vars: Vec::new(),
            abi: Abi::C,
            exn: Some(LocalId(1)),
            ret_refs: Vec::new(),
            local_refs: Default::default(),
            by_ref: Default::default(),
            given: Vec::new(),
            optimize: false,
            inline: crate::Inline::Default,
            hot: false,
            marks: Default::default(),
            fields: Default::default(),
            vcalls: Default::default(),
            field_at: Default::default(),
            list_blocks: Default::default(),
            elem_ranges: Default::default(),
            idiom: None,
        }
    }
}

impl FnLower<'_, '_> {
    /// In the `close()` of a `Closeable` class: return at once if the
    /// instance is closed already, and mark it closed otherwise.
    pub(super) fn close_once(&mut self) {
        let Some(i) = self.body.locals.iter().position(|l| l.is_self) else { return };
        let self_ty = self.local_tys[i];
        let Some(close) = self.l.close_method(self_ty) else { return };
        // One that reflects on its type's parameters runs as an expansion.
        let mine = close == self.owner || self.l.hir.late.iter().any(|((f, _), x)| *f == close && *x == self.owner);
        if !mine || self.l.in_line(self_ty) {
            return;
        }
        let (Some(me), Some(off)) = (self.locals[i], self.l.closed_flag(self_ty)) else { return };
        let flag = Place { base: Base::Deref(me), offset: OBJECT_HEADER + off, ty: MTy::I8 };
        let (done, go) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: Operand::Copy(flag), then: done, els: go }, done);
        self.term_to(Terminator::Return, go);
        let one = self.int(1, MTy::I8);
        self.assign(flag, Rvalue::Use(one));
    }

    /// `use local = init`: the variable owns its value, and `close` runs
    /// before it is released.
    pub(super) fn use_binding(&mut self, local: dovy_hir::LocalId, init: ExprId, close: ExprId) {
        let v = self.expr(init);
        let Some(l) = self.locals[local.0 as usize] else { return };
        let ty = self.func.locals[l.0 as usize];
        let lty = self.local_tys[local.0 as usize];
        let v = self.take(v, lty);
        self.store(Place::local(l, ty), v);
        self.uses.insert(l, close);
        self.add_var(l, lty);
    }

    /// Call `close()` on a `use` binding. A failure of it is reported, or,
    /// in a handler, attached to the failure being unwound; then the
    /// cleanup goes on.
    pub(super) fn close_use(&mut self, close: ExprId) {
        let exn = self.exn_local();
        let exn_place = Place::local(exn, MTy::Ptr);
        let first = self.in_handler.then(|| {
            let saved = self.new_local(MTy::Ptr);
            self.assign(Place::local(saved, MTy::Ptr), Rvalue::Use(Operand::Copy(exn_place)));
            // The cleanup of a failing block is not interrupted: a
            // cancellation from outside waits until it returns (11.4).
            self.shield(1);
            saved
        });
        let (report, after) = (self.new_block(), self.new_block());
        let outer = self.forced_unwind.replace(report);
        let was = std::mem::replace(&mut self.in_handler, true);
        self.expr(close);
        self.in_handler = was;
        self.forced_unwind = outer;
        self.term_to(Terminator::Goto(after), report);
        match first {
            Some(saved) => {
                let saved = Place::local(saved, MTy::Ptr);
                let args = vec![Operand::Copy(saved), Operand::Copy(exn_place)];
                self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Suppress), args });
                self.assign(exn_place, Rvalue::Use(Operand::Copy(saved)));
            }
            None => {
                let args = vec![Operand::Copy(exn_place)];
                self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::CloseFailed), args });
            }
        }
        self.term_to(Terminator::Goto(after), after);
        if first.is_some() {
            self.shield(-1);
        }
    }

    fn shield(&mut self, by: i64) {
        let args = vec![self.int(by, MTy::I64)];
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Shield), args });
    }
}
