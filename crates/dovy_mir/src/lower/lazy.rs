// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `lazy let` (chapter 3.1): a getter that runs the initializer once, from
//! whichever fiber reads the value first, and gives a copy of it to every
//! reader after. The runtime keeps the state in a cell of static memory
//! and parks the fibers that read while another one computes.

use super::closure::Slot;
use super::rc::at;
use super::*;

/// What the name of a `lazy let` starts with, for the runtime, when its
/// value may hold a task.
const HOLDS_TASKS: u8 = 1;

impl FnLower<'_, '_> {
    /// The body of the getter of a `lazy let` whose initializer is `init`.
    pub(super) fn lazy_getter(&mut self, init: hir::FuncId) {
        let name = self.l.hir.func(self.owner).name.clone();
        let cell = match self.l.session {
            None => {
                let g = self.l.program.globals;
                self.l.program.globals += 1;
                Operand::Const(Const::Global(g))
            }
            // One cell for every library of a live session, until the
            // notebook declares the name again.
            Some(cells) => {
                let hir = self.l.hir;
                let file = hir.func(self.owner).span.file;
                let package = hir.file_packages.get(file).map_or("", String::as_str);
                let own = file != hir.prelude_file && !package.starts_with("std.");
                let n = if own { cells.get(&name).copied().unwrap_or(0) } else { 0 };
                let ty = hir::live::type_key(hir, &self.l.tys, self.ret_ty);
                let mut key = format!("{package}.{name}@{n}: {ty}").into_bytes();
                key.push(0);
                let key = Operand::Const(Const::Data(self.l.program.add_data(key)));
                let cell = self.temp(MTy::Ptr);
                self.push(Stmt::Call {
                    dest: Some(cell),
                    callee: Callee::Runtime(RuntimeFn::LiveGlobal),
                    args: vec![key],
                });
                Operand::Copy(cell)
            }
        };
        let ty = self.ret_ty;
        // The end of the program releases first what may hold tasks, which
        // read the others while they run: the name says it.
        let mut text = if self.l.holds_task(ty) { vec![HOLDS_TASKS] } else { Vec::new() };
        text.extend(name.into_bytes());
        text.push(0);
        let name = Operand::Const(Const::Data(self.l.program.add_data(text)));
        let mty = self.l.mty(ty);

        let (compute, check, ready) = (self.new_block(), self.new_block(), self.new_block());
        let first = self.temp(MTy::I8);
        self.push(Stmt::Call {
            dest: Some(first),
            callee: Callee::Runtime(RuntimeFn::OnceBegin),
            args: vec![cell, name],
        });
        self.term_to(Terminator::Branch { cond: Operand::Copy(first), then: compute, els: check }, compute);

        // The first reader: compute the value and keep it in a cell of
        // the heap, which the runtime owns from then on.
        let callee = Callee::Func(self.l.func_id(init, Vec::new()));
        let value = mty.map(|t| self.temp(t));
        let exn = self.exn_local();
        let failed = self.new_block();
        let loc = self.loc;
        let call = Stmt::Call { dest: value, callee, args: Vec::new() };
        self.func.blocks[self.cur.0 as usize].stmts.push(Statement { kind: call, loc, unwind: Some(failed) });
        let (ptr, offsets) = self.alloc_env(&[Slot::Val(ty)]);
        if let (Some(v), Some((off, t))) = (value, offsets[0]) {
            let Base::Local(pl) = ptr.base else { unreachable!() };
            self.store(Place { base: Base::Deref(pl), offset: off, ty: t }, at(v));
        }
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::OnceDone),
            args: vec![cell, Operand::Copy(ptr)],
        });
        self.term_to(Terminator::Goto(ready), failed);

        // The initializer failed: every later read fails the same way.
        let f = Operand::Copy(Place::local(exn, MTy::Ptr));
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain), args: vec![f] });
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::OnceFail), args: vec![cell, f] });
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Rethrow), args: vec![f] });
        self.term_to(Terminator::Unreachable, check);

        // Computed before: by now, or failed.
        let failed_before = self.temp(MTy::I8);
        let rethrow = self.new_block();
        self.push(Stmt::Call {
            dest: Some(failed_before),
            callee: Callee::Runtime(RuntimeFn::OnceFailed),
            args: vec![cell],
        });
        self.term_to(Terminator::Branch { cond: Operand::Copy(failed_before), then: rethrow, els: ready }, rethrow);
        let failure = self.temp(MTy::Ptr);
        self.push(Stmt::Call {
            dest: Some(failure),
            callee: Callee::Runtime(RuntimeFn::OnceFailure),
            args: vec![cell],
        });
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::Rethrow),
            args: vec![Operand::Copy(failure)],
        });
        self.term_to(Terminator::Unreachable, ready);

        // A copy of the value for this reader.
        let boxed = self.temp(MTy::Ptr);
        self.push(Stmt::Call { dest: Some(boxed), callee: Callee::Runtime(RuntimeFn::OnceValue), args: vec![cell] });
        if let (Some(r), Some((off, t))) = (self.func.ret_local, offsets[0]) {
            let Base::Local(bl) = boxed.base else { unreachable!() };
            let v = at(Place { base: Base::Deref(bl), offset: off, ty: t });
            self.retain(v, ty);
            self.store(Place::local(r, self.func.locals[r.0 as usize]), v);
        }
        self.term(Terminator::Return);
    }
}
