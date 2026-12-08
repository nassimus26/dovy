// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `Array<T, N>` (chapter 2.8).
//!
//! An array is laid out as a value with `N` fields of type `T`, so copies,
//! equality, hashing, releasing and the cycle collector's visits treat it
//! as any other value. A literal is made as a value's fields are. The
//! prelude declares `Array`; its members whose body is `intrinsic()` are
//! made here, and they index the elements at run time.

use dovy_hir::Ty;

use super::rc::at;
use super::{FnLower, Val};
use crate::{Base, BinOp, LocalId, MTy, Num, Operand, Place, Rvalue, Terminator, TrapKind};

impl FnLower<'_, '_> {
    pub(super) fn array_intrinsic(&mut self, name: &str) {
        let params: Vec<LocalId> = self.body.params.iter().filter_map(|p| self.locals[p.0 as usize]).collect();
        let self_index = self.body.locals.iter().position(|l| l.is_self);
        let at_ty = match self_index {
            Some(i) => self.local_tys[i],
            None => self.ret_ty,
        };
        let (elem, n) = self.l.array_of(at_ty).expect("array intrinsics are members of `Array`");
        let param = |f: &Self, i: usize| Place::local(params[i], f.func.locals[params[i].0 as usize]);
        let result = match name.rsplit('.').next().unwrap_or(name) {
            "filled" => {
                let mty = self.func.ret.unwrap();
                let out = self.temp(mty);
                let base = Operand::Addr(out);
                self.count_loop(n, |f, i| {
                    if let Some(place) = f.elem_at(base, i, elem) {
                        let v = f.take(at(param(f, 0)), elem);
                        f.store(place, v);
                    }
                });
                self.own(Val::Mem(out), at_ty)
            }
            "get" => {
                let me = params[0];
                let index = Operand::Copy(param(self, 1));
                self.check_bound(index, n);
                let base = self.array_base(me);
                match self.elem_at(base, index, elem) {
                    Some(place) => self.take(at(place), elem),
                    None => Val::None,
                }
            }
            "set" => {
                let me = params[0];
                let index = Operand::Copy(param(self, 1));
                self.check_bound(index, n);
                let base = self.array_base(me);
                if let Some(place) = self.elem_at(base, index, elem) {
                    let value = at(param(self, 2));
                    self.replace(place, value, elem);
                }
                Val::None
            }
            other => panic!("no intrinsic `{other}` on `Array`"),
        };
        if let Some(r) = self.func.ret_local {
            let t = self.func.ret.unwrap();
            self.store(Place::local(r, t), result);
        }
        self.term(Terminator::Return);
    }

    /// The address of the array `self`: the caller's in a `mut fun`.
    fn array_base(&mut self, me: LocalId) -> Operand {
        if self.self_by_ref {
            Operand::Copy(Place::local(me, MTy::Ptr))
        } else {
            Operand::Addr(Place::local(me, self.func.locals[me.0 as usize]))
        }
    }

    /// Where element `index` of the array at `base` is; `None` when the
    /// elements take no space.
    fn elem_at(&mut self, base: Operand, index: Operand, elem: Ty) -> Option<Place> {
        let emty = self.l.mty(elem)?;
        let size = self.int(i64::from(self.l.program.size_of(emty)), MTy::Ptr);
        let num = self.l.ptr_num();
        let site = self.l.program.add_data(Vec::new());
        let off = self.compute(MTy::Ptr, Rvalue::Bin(BinOp::Mul, num, index, size, site));
        let addr = self.compute(MTy::Ptr, Rvalue::Bin(BinOp::Add, num, base, off, site));
        let l = self.ptr_local(addr);
        Some(Place { base: Base::Deref(l), offset: 0, ty: emty })
    }

    /// Fail unless `0 <= index < n`.
    fn check_bound(&mut self, index: Operand, n: u32) {
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: false };
        let n = self.int(i64::from(n), MTy::I64);
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, index, n, site));
        let (good, bad) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: good, els: bad }, bad);
        let site = self.site_here();
        self.term_to(Terminator::Trap { kind: TrapKind::IndexOutOfRange, site }, good);
    }

    /// `body` for each index from 0 to `n - 1`.
    fn count_loop(&mut self, n: u32, mut body: impl FnMut(&mut Self, Operand)) {
        let i = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(i, Rvalue::Use(zero));
        let (cond, body_b, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(cond), cond);
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: false };
        let end = self.int(i64::from(n), MTy::I64);
        let go = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), end, site));
        self.term_to(Terminator::Branch { cond: go, then: body_b, els: exit }, body_b);
        body(self, Operand::Copy(i));
        let one = self.int(1, MTy::I64);
        self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
        self.term_to(Terminator::Goto(cond), exit);
    }
}
