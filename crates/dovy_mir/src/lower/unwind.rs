// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Handlers for failures (chapter 9.6).
//!
//! A failure unwinds the fiber, so each frame releases what it owns, as it
//! would on `return`. A statement that may fail while the function owns
//! temporaries or variables gets a handler: a block that releases them,
//! as `unwind` does for `return`, then raises the failure again from this
//! frame. Statements in the same ownership state share one handler. A
//! statement that fails while nothing is owned has none, and the failure
//! leaves the function directly.

use super::FnLower;
use crate::{
    BinOp, BlockId, Callee, LocalId, MTy, Num, Operand, Place, RuntimeFn, Rvalue, Statement, Stmt, Terminator,
};

/// Whether a statement may raise a failure: a call to Dovy code, a raising
/// runtime function, or arithmetic that is checked.
pub(crate) fn may_raise(s: &Stmt) -> bool {
    match s {
        Stmt::Call { callee: Callee::Func(_) | Callee::Indirect(_), .. } => true,
        Stmt::Call { callee: Callee::Runtime(rt), .. } => rt.raises(),
        // The wrapping operations are the ones that cannot fail.
        Stmt::Assign(_, Rvalue::Bin(BinOp::AddWrap | BinOp::SubWrap | BinOp::MulWrap, ..)) => false,
        Stmt::Assign(_, Rvalue::Bin(op, Num::Int { .. }, ..)) => !op.is_comparison(),
        Stmt::Assign(_, Rvalue::Un(_, Num::Int { .. }, ..)) => true,
        Stmt::Assign(_, Rvalue::Cast { .. }) => true,
        _ => false,
    }
}

/// The runtime function a prelude function made of one call to it is.
pub(super) fn runtime_intrinsic(name: &str) -> Option<RuntimeFn> {
    Some(match name {
        "checkCancelled" => RuntimeFn::CheckCancelled,
        "armTimeout" => RuntimeFn::TimeoutArm,
        "disarmTimeout" => RuntimeFn::TimeoutDisarm,
        "fireTimeout" => RuntimeFn::TimeoutFire,
        "isTimeout" => RuntimeFn::IsTimeout,
        "nowNanos" => RuntimeFn::Now,
        "__wallNanos" => RuntimeFn::WallNow,
        "__cpuNanos" => RuntimeFn::CpuNow,
        "lockBoth" => RuntimeFn::MonitorEnterPair,
        "unlockBoth" => RuntimeFn::MonitorExitPair,
        "__cMark" => RuntimeFn::CMark,
        "__bufferHold" => RuntimeFn::BufferHold,
        "__pinEnter" => RuntimeFn::CallbackEnter,
        "__dedicatedEnter" => RuntimeFn::DedicatedEnter,
        "__dedicatedLeave" => RuntimeFn::DedicatedLeave,
        "__simEnter" => RuntimeFn::SimEnter,
        "__simLeave" => RuntimeFn::SimLeave,
        "__clockGroup" | "__clockSettle" => RuntimeFn::ClockGroup,
        "__pinLeave" => RuntimeFn::CallbackLeave,
        "__bufferRelease" => RuntimeFn::BufferRelease,
        "__cRelease" => RuntimeFn::CRelease,
        "__argCount" => RuntimeFn::ArgCount,
        "__setExitStatus" => RuntimeFn::SetExitStatus,
        "__fsStatus" => RuntimeFn::FsStatus,
        "__contextGet" => RuntimeFn::ContextGet,
        "__contextSwap" => RuntimeFn::ContextSwap,
        "__fiberScopeGet" => RuntimeFn::FiberScopeGet,
        "__fiberScopeSwap" => RuntimeFn::FiberScopeSwap,
        "__countShared" => RuntimeFn::HandOver,
        "__cancelTask" => RuntimeFn::TaskCancel,
        "__atomicLoad" => RuntimeFn::AtomicLoad,
        "__atomicStore" => RuntimeFn::AtomicStore,
        "__atomicSwap" => RuntimeFn::AtomicSwap,
        "__atomicCas" => RuntimeFn::AtomicCas,
        "__atomicAdd" => RuntimeFn::AtomicAdd,
        "__wordOf" => RuntimeFn::WordOf,
        "__wordRef" => RuntimeFn::WordRef,
        "__wordRelease" => RuntimeFn::WordRelease,
        "__wordRetire" => RuntimeFn::WordRetire,
        "__epochEnter" => RuntimeFn::EpochEnter,
        "__epochLeave" => RuntimeFn::EpochLeave,
        "__stripe" => RuntimeFn::Stripe,
        _ => return None,
    })
}

impl FnLower<'_, '_> {
    /// The local a handler finds its failure in.
    pub(super) fn exn_local(&mut self) -> LocalId {
        if let Some(l) = self.func.exn {
            return l;
        }
        let l = self.new_local(MTy::Ptr);
        self.func.exn = Some(l);
        l
    }

    /// The handler for a failure raised here, if anything here is owned.
    ///
    /// Handlers are a chain: what is owned is a stack (the variables of
    /// the open scopes, then the temporaries), and the handler of a stack
    /// releases its top and goes on to the handler of the rest, which the
    /// calls before it share; the handler of nothing raises the failure
    /// again. One block for each stack the function has, so their size
    /// grows with the function's, not with calls times values owned (a
    /// `main` of 100 lines holding 30 tensors was 22,000 releases).
    pub(super) fn handler(&mut self) -> Option<BlockId> {
        if self.in_handler {
            return None;
        }
        let vars: Vec<_> = self.scopes.iter().flatten().copied().collect();
        if self.owned.is_empty() && vars.is_empty() {
            return None;
        }
        let owned = self.owned.clone();
        let count = vars.len() + owned.len();
        let exn = self.exn_local();
        let back = self.cur;
        self.in_handler = true;
        let mut key = String::new();
        let mut below = None;
        for k in 0..=count {
            use std::fmt::Write as _;
            if k > 0 {
                let _ = match k - 1 < vars.len() {
                    true => write!(key, "v{:?},", vars[k - 1]),
                    false => write!(key, "o{:?},", owned[k - 1 - vars.len()]),
                };
            }
            if let Some(b) = self.handlers.get(&key) {
                below = Some(*b);
                continue;
            }
            let b = self.new_block();
            self.switch(b);
            match below {
                None => {
                    let args = vec![Operand::Copy(Place::local(exn, MTy::Ptr))];
                    self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Rethrow), args });
                    self.set_term(Terminator::Unreachable);
                }
                Some(next) => {
                    if k - 1 < vars.len() {
                        let (l, ty) = vars[k - 1];
                        self.release_var(l, ty);
                    } else {
                        let (p, ty) = owned[k - 1 - vars.len()];
                        self.release(super::rc::at(p), ty);
                    }
                    self.set_term(Terminator::Goto(next));
                }
            }
            self.handlers.insert(key.clone(), b);
            below = Some(b);
        }
        self.in_handler = false;
        self.switch(back);
        below
    }

    /// The prelude's `runCaught(body)`: call the function value, with a
    /// handler giving its failure as the result; null if it returns.
    pub(super) fn run_caught_intrinsic(&mut self) {
        let p = self.body.params[0];
        let ret = self.func.ret_local.expect("`runCaught` returns a value");
        let ret = Place::local(ret, MTy::Ptr);
        if let Some(l) = self.locals[p.0 as usize] {
            let f = Place::local(l, self.func.locals[l.0 as usize]);
            let ptr = self.l.program.ptr_bytes;
            // A catch region: a failure of a task started inside fails
            // the fiber only until the region ends (chapter 11.3).
            let outer = self.new_local(MTy::I64);
            let outer = Place::local(outer, MTy::I64);
            self.push(Stmt::Call { dest: Some(outer), callee: Callee::Runtime(RuntimeFn::CatchEnter), args: vec![] });
            let exn = self.exn_local();
            let caught = self.new_block();
            let call = Stmt::Call {
                dest: None,
                callee: Callee::Indirect(f.field(0, MTy::Ptr)),
                args: vec![Operand::Copy(f.field(ptr, MTy::Ptr))],
            };
            let loc = self.loc;
            self.func.blocks[self.cur.0 as usize].stmts.push(Statement { kind: call, loc, unwind: Some(caught) });
            let null = self.int(0, MTy::Ptr);
            self.assign(ret, Rvalue::Use(null));
            let leave = Stmt::Call {
                dest: None,
                callee: Callee::Runtime(RuntimeFn::CatchLeave),
                args: vec![Operand::Copy(outer)],
            };
            self.push(leave.clone());
            self.term_to(Terminator::Return, caught);
            self.assign(ret, Rvalue::Use(Operand::Copy(Place::local(exn, MTy::Ptr))));
            self.push(leave);
        }
        self.term(Terminator::Return);
    }

    /// A prelude function that only calls the runtime with its parameters.
    pub(super) fn call_intrinsic(&mut self, rt: RuntimeFn) {
        let args: Vec<Operand> = self
            .body
            .params
            .clone()
            .iter()
            .filter_map(|p| self.locals[p.0 as usize])
            .map(|l| Operand::Copy(Place::local(l, self.func.locals[l.0 as usize])))
            .collect();
        let mut args = args;
        if rt == RuntimeFn::TaskCancel {
            // `__cancelTask(task)`: the runtime finds the fiber in the block.
            args.push(Operand::Const(crate::Const::Int(i64::from(super::task::TASK_FIBER), MTy::Ptr)));
        }
        let dest = self.func.ret_local.map(|r| Place::local(r, self.func.locals[r.0 as usize]));
        self.push(Stmt::Call { dest, callee: Callee::Runtime(rt), args });
        self.term(Terminator::Return);
    }

    /// The prelude's `readLine(): String?`: the runtime writes the line
    /// into the payload and says whether there is one.
    pub(super) fn read_line_intrinsic(&mut self) {
        let ret = self.func.ret_local.expect("`readLine` returns a `String?`");
        let place = Place::local(ret, self.func.locals[ret.0 as usize]);
        let payload = self.payload_place(place, self.ret_ty).expect("a string has a layout");
        let flag = place.field(0, MTy::I8);
        let args = vec![Operand::Addr(payload)];
        self.push(Stmt::Call { dest: Some(flag), callee: Callee::Runtime(RuntimeFn::ReadLine), args });
        self.term(Terminator::Return);
    }

    /// The prelude's `__argAt(index): String` and `__printError(text)`,
    /// whose strings the runtime takes and gives by address.
    pub(super) fn string_intrinsic(&mut self, name: &str) {
        let p = self.locals[self.body.params[0].0 as usize].expect("a parameter");
        let ty = self.func.locals[p.0 as usize];
        if name == "__argAt" {
            let r = self.func.ret_local.expect("`__argAt` gives a string");
            let out = Place::local(r, self.func.locals[r.0 as usize]);
            let args = vec![Operand::Addr(out), Operand::Copy(Place::local(p, ty))];
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::ArgAt), args });
        } else {
            let args = vec![Operand::Addr(Place::local(p, ty))];
            self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::PrintError), args });
        }
        self.term(Terminator::Return);
    }

    /// The prelude's `__errorTrace(): String`, the fiber's error return
    /// trace (chapter 9.3).
    pub(super) fn err_trace_intrinsic(&mut self) {
        let r = self.func.ret_local.expect("`__errorTrace` gives a string");
        let out = Place::local(r, self.func.locals[r.0 as usize]);
        self.push(Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::ErrTrace),
            args: vec![Operand::Addr(out)],
        });
        self.term(Terminator::Return);
    }

    /// The prelude's `__fs(op, a, b): String`: the runtime reads both
    /// strings by address and writes the result.
    pub(super) fn fs_intrinsic(&mut self) {
        let param = |f: &Self, i: usize| {
            let p = f.locals[f.body.params[i].0 as usize].expect("a parameter");
            Place::local(p, f.func.locals[p.0 as usize])
        };
        let (op, a, b) = (param(self, 0), param(self, 1), param(self, 2));
        let r = self.func.ret_local.expect("`__fs` gives a string");
        let out = Place::local(r, self.func.locals[r.0 as usize]);
        let args = vec![Operand::Addr(out), Operand::Copy(op), Operand::Addr(a), Operand::Addr(b)];
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Fs), args });
        self.term(Terminator::Return);
    }

    /// The prelude's `raise(failure)`: raise a caught failure again.
    pub(super) fn raise_intrinsic(&mut self) {
        let p = self.locals[self.body.params[0].0 as usize].expect("`raise` takes a failure");
        let f = Operand::Copy(Place::local(p, MTy::Ptr));
        // The failure is borrowed; raising takes a reference.
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain), args: vec![f] });
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Rethrow), args: vec![f] });
        self.term(Terminator::Unreachable);
    }

    /// The getters of the prelude's `Failure`, whose blocks the runtime
    /// makes.
    pub(super) fn failure_intrinsic(&mut self, name: &str) {
        let i = self.body.locals.iter().position(|l| l.is_self).expect("a getter has `self`");
        let me = self.locals[i].expect("`self` of a failure");
        let ret = self.func.ret_local.expect("a failure's getters return a string");
        let part = self.int(i64::from(name.rsplit('.').next() == Some("trace")), MTy::I32);
        let out = Place::local(ret, self.func.locals[ret.0 as usize]);
        let args = vec![Operand::Copy(Place::local(me, MTy::Ptr)), part, Operand::Addr(out)];
        self.push(Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::FailureText), args });
        self.term(Terminator::Return);
    }
}
