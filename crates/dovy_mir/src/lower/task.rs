// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `async`, `await` and `Task<T>` (chapter 11.2).
//!
//! A task is a counted block: the header, the function value the fiber
//! runs, the fiber, then the result, which the fiber writes. A task lives
//! in the block that started it, so releasing it is the end of that
//! block: its drop waits for the fiber, then releases the function and
//! the result. That is structured concurrency (11.3) with no extra
//! bookkeeping.

use dovy_hir::{ExprId, Ty};

use super::rc::at;
use super::{FnLower, Lower, Val, Work};
use crate::{
    Base, Block, Callee, Const, FuncId, Function, Loc, LocalId, MTy, OBJECT_HEADER, Operand, Place, RuntimeFn, Rvalue,
    Statement, Stmt, Terminator, mangle,
};

/// Where the parts of a task's block are.
pub(super) const TASK_FN: u32 = OBJECT_HEADER;
pub(super) const TASK_FIBER: u32 = OBJECT_HEADER + 16;
pub(super) const TASK_RESULT: u32 = OBJECT_HEADER + 32;

impl Lower<'_> {
    pub(super) fn is_task(&self, ty: Ty) -> bool {
        self.tys.adt_of(ty).is_some_and(|(id, _)| Some(id) == self.hir.task)
    }

    /// `T` of `Task<T>`.
    pub(super) fn task_result(&self, ty: Ty) -> Ty {
        self.tys.adt_of(ty).expect("a task type").1[0]
    }

    /// The function a fiber running a `Task<ty>` starts in.
    fn task_entry_id(&mut self, ty: Ty) -> FuncId {
        if let Some(id) = self.task_entries.get(&ty) {
            return *id;
        }
        let id = self.new_func(Work::TaskEntry(ty));
        self.task_entries.insert(ty, id);
        id
    }

    /// The function made by `Work::TaskEntry`: takes the task's block,
    /// calls its function and stores the result in the block.
    pub(super) fn task_entry(&mut self, ty: Ty, id: FuncId, package: &[&str]) -> Function {
        let result = self.task_result(ty);
        let loc = Loc { file: 0, line: 1, col: 1 };
        let block = |offset, ty| Place { base: Base::Deref(LocalId(0)), offset, ty };
        let p = self.program.ptr_bytes;
        let dest = self.mty(result).map(|m| block(TASK_RESULT, m));
        let call = Stmt::Call {
            dest,
            callee: Callee::Indirect(block(TASK_FN, MTy::Ptr)),
            args: vec![Operand::Copy(block(TASK_FN + p, MTy::Ptr))],
        };
        Function {
            name: format!("start {}", self.show(ty)),
            symbol: mangle(package, &format!("task$${}", id.0)),
            locals: vec![MTy::Ptr],
            params: vec![LocalId(0)],
            ret: None,
            ret_local: None,
            blocks: vec![Block { stmts: vec![Statement { kind: call, loc }], term: Terminator::Return, term_loc: loc }],
            loc,
            vars: Vec::new(),
        }
    }
}

impl FnLower<'_, '_> {
    /// `async { ... }`: a task block running the lambda `f` on a new fiber.
    pub(super) fn start_task(&mut self, f: ExprId, ty: Ty) -> Val {
        let result = self.l.task_result(ty);
        let fty = self.ty(f);
        let closure = self.expr(f);
        let closure = self.take(closure, fty);
        let size = TASK_RESULT + self.l.mty(result).map_or(0, |m| self.l.program.size_of(m));
        let size = self.int(size as i64, MTy::Ptr);
        let align = self.int(16, MTy::Ptr);
        let ptr = self.temp(MTy::Ptr);
        self.push(Stmt::Call { dest: Some(ptr), callee: Callee::Runtime(RuntimeFn::Alloc), args: vec![size, align] });
        let Base::Local(pl) = ptr.base else { unreachable!() };
        let obj = Place { base: Base::Deref(pl), offset: 0, ty: MTy::I64 };
        self.header(obj, ty);
        let layout = self.l.fn_layout();
        self.store(obj.field(TASK_FN, MTy::Agg(layout)), closure);
        let entry = self.l.task_entry_id(ty);
        let fiber = obj.field(TASK_FIBER, MTy::Ptr);
        let args = vec![Operand::Const(Const::FuncAddr(entry)), Operand::Copy(ptr)];
        self.push(Stmt::Call { dest: Some(fiber), callee: Callee::Runtime(RuntimeFn::FiberStart), args });
        self.own(Val::Op(Operand::Copy(ptr)), ty)
    }

    /// `await task`: the task's result once its fiber has finished,
    /// borrowed from the task.
    pub(super) fn await_task(&mut self, task: ExprId, ty: Ty) -> Val {
        let v = self.expr(task);
        let p = self.op(v, MTy::Ptr);
        let t = self.temp(MTy::Ptr);
        self.assign(t, Rvalue::Use(p));
        let Base::Local(tl) = t.base else { unreachable!() };
        let fiber = Place { base: Base::Deref(tl), offset: TASK_FIBER, ty: MTy::Ptr };
        let args = vec![Operand::Copy(fiber)];
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::FiberWait), args });
        match self.l.mty(ty) {
            Some(m) => at(Place { base: Base::Deref(tl), offset: TASK_RESULT, ty: m }),
            None => Val::None,
        }
    }

    /// The body of the prelude's `sleep(duration)`.
    pub(super) fn sleep_intrinsic(&mut self) {
        let p = self.body.params[0];
        if let Some(l) = self.locals[p.0 as usize] {
            let nanos = Place::local(l, self.func.locals[l.0 as usize]).field(0, MTy::I64);
            let args = vec![Operand::Copy(nanos)];
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Sleep), args });
        }
        self.term(Terminator::Return);
    }
}

impl Lower<'_> {
    /// Whether instances of `ty` have a lock: a `shared class` with `var`
    /// fields (chapter 11.6).
    pub(super) fn locked(&self, ty: Ty) -> bool {
        self.tys.adt_of(ty).is_some_and(|(id, _)| {
            let def = self.hir.adt(id);
            def.shared && def.fields.iter().any(|f| f.mutable)
        })
    }
}

impl FnLower<'_, '_> {
    /// A method of a `shared class` with `var` fields holds the instance's
    /// lock from its start to every return.
    pub(super) fn hold_lock(&mut self, adt: dovy_hir::AdtId) {
        let Some(i) = self.body.locals.iter().position(|l| l.is_self) else { return };
        let self_ty = self.local_tys[i];
        if !self.l.locked(self_ty) || self.l.tys.adt_of(self_ty).map(|a| a.0) != Some(adt) {
            return;
        }
        let Some(me) = self.locals[i] else { return };
        let me = Operand::Copy(Place::local(me, MTy::Ptr));
        let call = |rt| Statement {
            kind: Stmt::Call { dest: None, callee: Callee::Runtime(rt), args: vec![me] },
            loc: self.func.loc,
        };
        self.func.blocks[0].stmts.insert(0, call(RuntimeFn::MonitorEnter));
        for b in &mut self.func.blocks {
            if b.term == Terminator::Return {
                let loc = b.term_loc;
                b.stmts.push(Statement { loc, ..call(RuntimeFn::MonitorExit) });
            }
        }
    }

    /// `waitUntil { condition }`: while the condition is false, give back
    /// the lock and park until another method of the object returns.
    pub(super) fn wait_until(&mut self, me: ExprId, cond: ExprId) -> Val {
        let me = self.expr(me);
        let me = self.op(me, MTy::Ptr);
        let f = self.expr(cond);
        let layout = self.l.fn_layout();
        let f = self.mem(f, MTy::Agg(layout));
        let p = self.l.program.ptr_bytes;
        let (head, wait, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let ok = self.temp(MTy::I8);
        let args = vec![Operand::Copy(f.field(p, MTy::Ptr))];
        self.push(Stmt::Call { dest: Some(ok), callee: Callee::Indirect(f.field(0, MTy::Ptr)), args });
        self.term_to(Terminator::Branch { cond: Operand::Copy(ok), then: done, els: wait }, wait);
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::MonitorWait), args: vec![me] });
        self.term_to(Terminator::Goto(head), done);
        Val::None
    }
}
