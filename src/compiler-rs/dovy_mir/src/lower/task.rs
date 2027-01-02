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
    Base, Block, BlockId, Callee, Const, FuncId, Function, Loc, LocalId, MTy, OBJECT_HEADER, Operand, Place, RuntimeFn,
    Rvalue, Statement, Stmt, Terminator, mangle,
};

/// Where the parts of a task's block are.
pub(super) const TASK_FN: u32 = OBJECT_HEADER;
pub(super) const TASK_FIBER: u32 = OBJECT_HEADER + 16;
/// The task's failure, if it failed; bit 0 is set once it is awaited.
pub(super) const TASK_FAILURE: u32 = OBJECT_HEADER + 24;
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
        // A failure of the task's function is kept in the block, for
        // `await` to raise again.
        let exn = Operand::Copy(Place::local(LocalId(1), MTy::Ptr));
        let stored = Stmt::Assign(block(TASK_FAILURE, MTy::Ptr), Rvalue::Use(exn));
        // The owner hears of it at once: its other tasks are cancelled.
        let told = Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::TaskFailed), args: vec![exn] };
        Function {
            name: format!("start {}", self.show(ty)),
            symbol: mangle(package, &format!("task$${}", id.0)),
            locals: vec![MTy::Ptr, MTy::Ptr],
            params: vec![LocalId(0)],
            ret: None,
            ret_local: None,
            blocks: vec![
                Block {
                    stmts: vec![Statement { kind: call, loc, unwind: Some(BlockId(1)) }],
                    term: Terminator::Return,
                    term_loc: loc,
                    unwind: None,
                },
                Block {
                    stmts: vec![
                        Statement { kind: stored, loc, unwind: None },
                        Statement { kind: told, loc, unwind: None },
                    ],
                    term: Terminator::Return,
                    term_loc: loc,
                    unwind: None,
                },
            ],
            loc,
            vars: Vec::new(),
            abi: crate::Abi::C,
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
            list_elems: Default::default(),
            elem_ranges: Default::default(),
            idiom: None,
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
        let none = self.int(0, MTy::Ptr);
        self.assign(obj.field(TASK_FAILURE, MTy::Ptr), Rvalue::Use(none));
        // A task that fails never writes its result, which its drop
        // releases: it starts empty.
        if let Some(m) = self.l.mty(result) {
            self.zero(obj.field(TASK_RESULT, m));
        }
        let layout = self.l.fn_layout();
        self.store(obj.field(TASK_FN, MTy::Agg(layout)), closure);
        let entry = self.l.task_entry_id(ty);
        let fiber = obj.field(TASK_FIBER, MTy::Ptr);
        // A scope's task belongs to the scope, not to the call that
        // started it: its failure cancels nothing (chapter 11.3).
        let owned = i64::from(self.func.name != "TaskScope.spawn");
        let owned = self.int(owned, MTy::Ptr);
        let args = vec![Operand::Const(Const::FuncAddr(entry)), Operand::Copy(ptr), owned];
        self.push(Stmt::Call { dest: Some(fiber), callee: Callee::Runtime(RuntimeFn::FiberStart), args });
        self.own(Val::Op(Operand::Copy(ptr)), ty)
    }

    /// `await task`: the task's result once its fiber has finished,
    /// copied from the task.
    pub(super) fn await_task(&mut self, task: ExprId, ty: Ty) -> Val {
        let v = self.expr(task);
        let p = self.op(v, MTy::Ptr);
        let t = self.temp(MTy::Ptr);
        self.assign(t, Rvalue::Use(p));
        let Base::Local(tl) = t.base else { unreachable!() };
        let fiber = Place { base: Base::Deref(tl), offset: TASK_FIBER, ty: MTy::Ptr };
        let args = vec![Operand::Copy(fiber)];
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::FiberWait), args });
        // A failed task fails the fiber awaiting it.
        let slot = Place { base: Base::Deref(tl), offset: TASK_FAILURE, ty: MTy::Ptr };
        let failure = self.temp(MTy::Ptr);
        let args = vec![Operand::Addr(slot)];
        self.push(Stmt::Call { dest: Some(failure), callee: Callee::Runtime(RuntimeFn::TaskFailure), args });
        let site = self.l.program.add_data(Vec::new());
        let zero = self.int(0, MTy::Ptr);
        let bits = self.l.program.ptr_bytes as u8 * 8;
        let num = crate::Num::Int { bits, signed: false };
        let failed = self.compute(MTy::I8, Rvalue::Bin(crate::BinOp::Ne, num, Operand::Copy(failure), zero, site));
        let (bad, ok) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: failed, then: bad, els: ok }, bad);
        let args = vec![Operand::Copy(failure)];
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Rethrow), args });
        self.term_to(Terminator::Unreachable, ok);
        // The result is copied out: the task may be a local whose scope
        // ends, releasing it, before the value is used (a block's tail).
        match self.l.mty(ty) {
            Some(m) => {
                let v = at(Place { base: Base::Deref(tl), offset: TASK_RESULT, ty: m });
                if self.l.managed(ty) {
                    self.pin(v, ty)
                } else {
                    let copy = self.temp(m);
                    self.store(copy, v);
                    at(copy)
                }
            }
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

    /// Whether the fields of the class `id` come after room for a lock:
    /// when a class of its line has one, all have the room, so that a field
    /// is at one place in all of them.
    pub(super) fn lock_room(&self, id: dovy_hir::AdtId) -> bool {
        let locks = |d: &dovy_hir::AdtDef| d.shared && d.fields.iter().any(|f| f.mutable);
        let def = self.hir.adt(id);
        if !def.shared || locks(def) || !def.open && def.parent.is_none() {
            return locks(def);
        }
        let top = |mut at: dovy_hir::AdtId| {
            while let Some((up, _)) = self.hir.adt(at).parent.and_then(|p| self.tys.adt_of(p)) {
                at = up;
            }
            at
        };
        let first = top(id);
        (0..self.hir.adts.len()).any(|i| {
            let d = &self.hir.adts[i];
            d.parent.is_some() && locks(d) && top(dovy_hir::AdtId(i as u32)) == first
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
        // The class whose methods are short by design (see the prelude).
        let hir = self.l.hir;
        let prelude = hir.func(self.owner).span.file == hir.prelude_file;
        let (enter, exit) = if prelude && hir.adt(adt).name == "ChannelItems" {
            (RuntimeFn::ShortEnter, RuntimeFn::ShortExit)
        } else {
            (RuntimeFn::MonitorEnter, RuntimeFn::MonitorExit)
        };
        let floc = self.func.loc;
        let call = move |rt| Statement {
            kind: Stmt::Call { dest: None, callee: Callee::Runtime(rt), args: vec![me] },
            loc: floc,
            unwind: None,
        };
        self.func.blocks[0].stmts.insert(0, call(enter));
        let rethrows = |b: &Block| {
            b.stmts
                .last()
                .is_some_and(|s| matches!(s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::Rethrow), .. }))
        };
        // A failure gives the lock back too: handlers do before raising
        // again, and code with no handler gets one that only does that.
        let mut plain = None;
        let count = self.func.blocks.len();
        for i in 0..count {
            let b = &self.func.blocks[i];
            if b.term == Terminator::Return {
                let loc = b.term_loc;
                self.func.blocks[i].stmts.push(Statement { loc, ..call(exit) });
            } else if rethrows(b) {
                let at = b.stmts.len() - 1;
                let loc = b.stmts[at].loc;
                self.func.blocks[i].stmts.insert(at, Statement { loc, ..call(exit) });
                continue;
            }
            let needs = |s: &Statement| s.unwind.is_none() && super::unwind::may_raise(&s.kind);
            let b = &self.func.blocks[i];
            let term_raises = matches!(b.term, Terminator::Fail { .. } | Terminator::Trap { .. }) && b.unwind.is_none();
            if !(term_raises || b.stmts.iter().any(needs)) {
                continue;
            }
            let h = match plain {
                Some(h) => h,
                None => {
                    let exn = self.exn_local();
                    let loc = self.func.loc;
                    let rethrow = Stmt::Call {
                        dest: None,
                        callee: Callee::Runtime(RuntimeFn::Rethrow),
                        args: vec![Operand::Copy(Place::local(exn, MTy::Ptr))],
                    };
                    self.func.blocks.push(Block {
                        stmts: vec![call(exit), Statement { kind: rethrow, loc, unwind: None }],
                        term: Terminator::Unreachable,
                        term_loc: loc,
                        unwind: None,
                    });
                    let h = BlockId(self.func.blocks.len() as u32 - 1);
                    plain = Some(h);
                    h
                }
            };
            let b = &mut self.func.blocks[i];
            for s in &mut b.stmts {
                if needs(s) {
                    s.unwind = Some(h);
                }
            }
            if term_raises {
                b.unwind = Some(h);
            }
        }
    }

    /// `waitUntil { condition }`: while the condition is false, give back
    /// the lock and park until another method of the object returns or
    /// waits. The first wait wakes the fibers already waiting, since the
    /// method may have changed the object; a wait after the condition was
    /// only checked again does not, so two waiters do not wake each other
    /// forever.
    ///
    /// A condition that reads nothing but the object is the same for every
    /// fiber waiting at it, so the wait carries a key naming the place
    /// (see [`same_for_all`]): of the fibers waiting with one key, the
    /// runtime wakes one at a time. A channel with a hundred thousand
    /// receivers waiting wakes one of them for an item, not all.
    pub(super) fn wait_until(&mut self, me: ExprId, cond: ExprId) -> Val {
        let key = self.wait_key(me, cond);
        let me = self.expr(me);
        let me = self.op(me, MTy::Ptr);
        // A condition written in place, the usual case, is checked in
        // place: no closure is made, so a `waitUntil` whose condition
        // already holds (a send to a channel with room) allocates nothing.
        if let dovy_hir::ExprKind::Lambda { params, body, .. } = &self.body.expr(cond).kind
            && params.is_empty()
            && !returns(self.body, *body)
        {
            let body = *body;
            self.give_lambda_locals(cond);
            let again = self.temp(MTy::I8);
            let no = self.int(0, MTy::I8);
            self.assign(again, Rvalue::Use(no));
            let (head, wait, done) = (self.new_block(), self.new_block(), self.new_block());
            self.term_to(Terminator::Goto(head), head);
            // What a check makes is let go of before the wait: the next
            // check makes its own.
            let ok = self.condition(body);
            self.term_to(Terminator::Branch { cond: ok, then: done, els: wait }, wait);
            self.park_in_wait(me, key, again, head, done);
            return Val::None;
        }
        let f = self.expr(cond);
        let layout = self.l.fn_layout();
        let f = self.mem(f, MTy::Agg(layout));
        let p = self.l.program.ptr_bytes;
        let again = self.temp(MTy::I8);
        let no = self.int(0, MTy::I8);
        self.assign(again, Rvalue::Use(no));
        let (head, wait, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let ok = self.temp(MTy::I8);
        let args = vec![Operand::Copy(f.field(p, MTy::Ptr))];
        self.push(Stmt::Call { dest: Some(ok), callee: Callee::Indirect(f.field(0, MTy::Ptr)), args });
        self.term_to(Terminator::Branch { cond: Operand::Copy(ok), then: done, els: wait }, wait);
        self.park_in_wait(me, key, again, head, done);
        Val::None
    }

    /// The parking of a `waitUntil`, in the current block: `MonitorWait`
    /// the first time, `MonitorRewait` after, then back to `head`; ends
    /// in `done`.
    fn park_in_wait(&mut self, me: Operand, key: i64, again: Place, head: BlockId, done: BlockId) {
        let (first, later) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: Operand::Copy(again), then: later, els: first }, first);
        let yes = self.int(1, MTy::I8);
        self.assign(again, Rvalue::Use(yes));
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::MonitorWait),
            args: vec![me, self.int(key, MTy::I64)],
        });
        self.term_to(Terminator::Goto(head), later);
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::MonitorRewait),
            args: vec![me, self.int(key, MTy::I64)],
        });
        self.term_to(Terminator::Goto(head), done);
    }

    /// The key of a `waitUntil` whose condition is the same for every
    /// fiber waiting at it, made of where it is written; 0 for any other.
    fn wait_key(&self, me: ExprId, cond: ExprId) -> i64 {
        let is_self = |e: ExprId| matches!(self.body.expr(e).kind, dovy_hir::ExprKind::Local(l) if self.body.locals[l.0 as usize].is_self);
        let dovy_hir::ExprKind::Lambda { params, body, .. } = &self.body.expr(cond).kind else { return 0 };
        if !is_self(me) || !params.is_empty() || !same_for_all(self.l.hir, self.body, *body) {
            return 0;
        }
        let at = self.l.loc(self.body.expr(cond).span);
        let key =
            ((i64::from(at.file) + 1) << 40) | (i64::from(at.line & 0xFF_FFFF) << 16) | i64::from(at.col & 0xFFFF);
        if self.waits_first(cond) { key | WAIT_FIRST } else { key }
    }

    /// Whether the `waitUntil` of the condition `cond` is the first thing
    /// a method does: the method has not changed the object when it
    /// waits, so the fibers already waiting need not check again.
    fn waits_first(&self, cond: ExprId) -> bool {
        use dovy_hir::{ExprKind as K, Stmt};
        if !matches!(self.l.hir.func(self.owner).kind, dovy_hir::FuncKind::Method { .. }) {
            return false;
        }
        let Some(root) = self.body.root else { return false };
        let K::Block { stmts, tail } = &self.body.expr(root).kind else { return false };
        let first = match stmts.first() {
            Some(Stmt::Expr(e)) => Some(*e),
            Some(_) => None,
            None => *tail,
        };
        first.is_some_and(
            |e| matches!(&self.body.expr(e).kind, K::Builtin(dovy_hir::Builtin::WaitUntil, args) if args[1] == cond),
        )
    }
}

/// In the key of a `waitUntil` (see `RuntimeFn::MonitorWait`): the wait is
/// the first thing its method does.
const WAIT_FIRST: i64 = 1 << 62;

/// The getters a condition may call and still be the same for every fiber
/// (see [`same_for_all`]): they read their receiver and nothing else.
const PLAIN_GETTERS: [&str; 7] =
    ["List.count", "List.isEmpty", "Map.count", "Map.isEmpty", "Set.count", "Set.isEmpty", "String.isEmpty"];

/// Whether the condition `e` of a `waitUntil` has the same value whichever
/// fiber checks it: it reads only fields of `self`, with literals,
/// operators on numbers, booleans, characters and strings, `if`, and
/// whether a collection is empty or how much it holds. A local, or a call of anything else (which may
/// read what belongs to the fiber, such as a context value), makes it a
/// condition of its own.
fn same_for_all(hir: &dovy_hir::Hir, body: &dovy_hir::Body, e: ExprId) -> bool {
    use dovy_hir::{ExprKind as K, Ty};
    let plain = |x: ExprId| matches!(body.expr(x).ty, Ty::Bool | Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Str);
    let ok = match &body.expr(e).kind {
        K::Lit(_) | K::Field { .. } | K::Logic(..) | K::If { els: Some(_), .. } => true,
        K::Local(l) => body.locals[l.0 as usize].is_self,
        K::Block { stmts, tail } => stmts.is_empty() && tail.is_some(),
        K::Unary(_, a) => plain(*a),
        K::Binary(_, a, b) => plain(*a) && plain(*b),
        K::Call { func, receiver: Some(_), args, defaults, .. } => {
            args.is_empty() && defaults.is_empty() && PLAIN_GETTERS.contains(&hir.funcs[func.0 as usize].name.as_str())
        }
        _ => false,
    };
    ok && dovy_hir::expr_children(body, e).into_iter().all(|c| same_for_all(hir, body, c))
}

/// Whether `e` holds a `return`, which in a lambda's body leaves the
/// lambda and so cannot be written into the enclosing function as it is.
fn returns(body: &dovy_hir::Body, e: ExprId) -> bool {
    matches!(body.expr(e).kind, dovy_hir::ExprKind::Return(_))
        || dovy_hir::expr_children(body, e).into_iter().any(|c| returns(body, c))
}
