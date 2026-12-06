// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The generated `Eq` and `Hash` (chapter 4.8): values, enums, nullable
//! types and lists compare and hash their contents, part by part. Equal
//! contents give equal hashes.

use dovy_hir::{AdtKind, Ty};

use super::rc::at;
use super::{FnLower, Val};
use crate::{BinOp, BlockId, Callee, MTy, Num, Operand, Place, RuntimeFn, Rvalue, STRING, Stmt, Terminator};

impl FnLower<'_, '_> {
    /// 1 when `a` and `b`, of type `ty`, have equal contents; 0 otherwise.
    pub(super) fn equal(&mut self, a: Val, b: Val, ty: Ty) -> Operand {
        let out = self.temp(MTy::I8);
        let one = self.int(1, MTy::I8);
        self.assign(out, Rvalue::Use(one));
        let (fail, join) = (self.new_block(), self.new_block());
        self.eq_into(a, b, ty, fail);
        self.term_to(Terminator::Goto(join), fail);
        let zero = self.int(0, MTy::I8);
        self.assign(out, Rvalue::Use(zero));
        self.term_to(Terminator::Goto(join), join);
        Operand::Copy(out)
    }

    /// Continue when `a` equals `b`; otherwise go to `fail`.
    fn eq_into(&mut self, a: Val, b: Val, ty: Ty, fail: BlockId) {
        let Some(mty) = self.l.mty(ty) else { return };
        let site = self.l.program.add_data(Vec::new());
        match ty {
            Ty::Str => {
                let (pa, pb) = (self.mem(a, MTy::Agg(STRING)), self.mem(b, MTy::Agg(STRING)));
                let eq = self.temp(MTy::I8);
                self.push(Stmt::Call {
                    dest: Some(eq),
                    callee: Callee::Runtime(RuntimeFn::StrEq),
                    args: vec![Operand::Addr(pa), Operand::Addr(pb)],
                });
                self.guard_or(Operand::Copy(eq), fail);
            }
            Ty::Nullable(_) if !self.l.niche(ty) => {
                let inner = self.l.tys.inner(ty).unwrap();
                let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
                let (fa, fb) = (Operand::Copy(pa.field(0, MTy::I8)), Operand::Copy(pb.field(0, MTy::I8)));
                let num = Num::Int { bits: 8, signed: false };
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, fa, fb, site));
                self.guard_or(same, fail);
                let (some, join) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: fa, then: some, els: join }, some);
                if let (Some(ia), Some(ib)) = (self.payload_place(pa, ty), self.payload_place(pb, ty)) {
                    self.eq_into(at(ia), at(ib), inner, fail);
                }
                self.term_to(Terminator::Goto(join), join);
            }
            _ if self.l.list_elem(ty).is_some() => {
                let elem = self.l.list_elem(ty).unwrap();
                let (pa, pb) = (self.op(a, MTy::Ptr), self.op(b, MTy::Ptr));
                let (la, lb) = (self.list_len(pa), self.list_len(pb));
                let num = Num::Int { bits: 64, signed: false };
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, la, lb, site));
                self.guard_or(same, fail);
                self.each_index(la, |f, i| {
                    if let (Some(ea), Some(eb)) = (f.elem_place(pa, i, elem), f.elem_place(pb, i, elem)) {
                        f.eq_into(at(ea), at(eb), elem, fail);
                    }
                });
            }
            Ty::Adt(_) | Ty::App(_) if !self.l.is_class(ty) => {
                let (id, _) = self.l.tys.adt_of(ty).unwrap();
                let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
                if self.l.hir.adt(id).kind == AdtKind::Value {
                    for i in 0..self.l.hir.adt(id).fields.len() {
                        let fty = self.l.field_ty(ty, i);
                        if let Some((off, fm)) = self.l.field(ty, i) {
                            self.eq_into(at(pa.field(off, fm)), at(pb.field(off, fm)), fty, fail);
                        }
                    }
                    return;
                }
                let tag = self.l.tag_mty(id);
                let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
                let (ta, tb) = (Operand::Copy(pa.field(0, tag)), Operand::Copy(pb.field(0, tag)));
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, ta, tb, site));
                self.guard_or(same, fail);
                self.each_variant(ty, pa, |f, vi, fields| {
                    for (i, fty) in fields.into_iter().enumerate() {
                        if let Some((off, fm)) = f.l.variant_field(ty, vi, i) {
                            f.eq_into(at(pa.field(off, fm)), at(pb.field(off, fm)), fty, fail);
                        }
                    }
                });
            }
            _ => {
                // Numbers, `Bool`, `Char`; class references and trait
                // values by identity.
                let (oa, ob) = match mty {
                    MTy::Agg(_) => {
                        let (pa, pb) = (self.mem(a, mty), self.mem(b, mty));
                        (Operand::Copy(pa.field(0, MTy::Ptr)), Operand::Copy(pb.field(0, MTy::Ptr)))
                    }
                    _ => (self.op(a, mty), self.op(b, mty)),
                };
                let num = match mty {
                    MTy::Ptr | MTy::Agg(_) => self.l.ptr_num(),
                    _ => self.l.num(ty),
                };
                let same = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, oa, ob, site));
                self.guard_or(same, fail);
            }
        }
    }

    /// The body of the generated `hash()` of the type of `self`.
    pub(super) fn hash_intrinsic(&mut self) {
        let (i, _) = self.body.locals.iter().enumerate().find(|(_, l)| l.is_self).expect("`hash` is a method");
        let ty = self.local_tys[i];
        let me = self.locals[i];
        let value = match me {
            Some(l) => at(Place::local(l, self.func.locals[l.0 as usize])),
            None => Val::None,
        };
        let acc = self.temp(MTy::I64);
        let seed = self.int(0x2545_f491_4f6c_dd1d, MTy::I64);
        self.assign(acc, Rvalue::Use(seed));
        self.hash_into(acc, value, ty);
        if let Some(r) = self.func.ret_local {
            self.assign(Place::local(r, MTy::I64), Rvalue::Use(Operand::Copy(acc)));
        }
        self.term(Terminator::Return);
    }

    fn mix(&mut self, acc: Place, x: Operand) {
        self.push(Stmt::Call {
            dest: Some(acc),
            callee: Callee::Runtime(RuntimeFn::HashMix),
            args: vec![Operand::Copy(acc), x],
        });
    }

    /// Mix the hash of `v`, of type `ty`, into `acc`.
    fn hash_into(&mut self, acc: Place, v: Val, ty: Ty) {
        let Some(mty) = self.l.mty(ty) else { return };
        let site = self.l.program.add_data(Vec::new());
        match ty {
            Ty::Str => {
                let p = self.mem(v, MTy::Agg(STRING));
                let h = self.temp(MTy::I64);
                self.push(Stmt::Call {
                    dest: Some(h),
                    callee: Callee::Runtime(RuntimeFn::HashStr),
                    args: vec![Operand::Addr(p)],
                });
                self.mix(acc, Operand::Copy(h));
            }
            Ty::Float(_) => {
                let mut x = self.op(v, mty);
                if mty == MTy::F32 {
                    let (from, to) = (Num::Float { bits: 32 }, Num::Float { bits: 64 });
                    x = self.compute(MTy::F64, Rvalue::Cast { from, to, value: x, site });
                }
                let h = self.temp(MTy::I64);
                self.push(Stmt::Call { dest: Some(h), callee: Callee::Runtime(RuntimeFn::HashF64), args: vec![x] });
                self.mix(acc, Operand::Copy(h));
            }
            Ty::Int(_) | Ty::Bool | Ty::Char => {
                let x = self.op(v, mty);
                let x = self.widen(x, self.l.num(ty));
                self.mix(acc, x);
            }
            Ty::Nullable(_) if !self.l.niche(ty) => {
                let inner = self.l.tys.inner(ty).unwrap();
                let p = self.mem(v, mty);
                let flag = Operand::Copy(p.field(0, MTy::I8));
                let wide = self.widen(flag, Num::Int { bits: 8, signed: false });
                self.mix(acc, wide);
                let (some, join) = (self.new_block(), self.new_block());
                self.term_to(Terminator::Branch { cond: flag, then: some, els: join }, some);
                if let Some(ip) = self.payload_place(p, ty) {
                    self.hash_into(acc, at(ip), inner);
                }
                self.term_to(Terminator::Goto(join), join);
            }
            _ if self.l.list_elem(ty).is_some() => {
                let elem = self.l.list_elem(ty).unwrap();
                let p = self.op(v, MTy::Ptr);
                let n = self.list_len(p);
                self.mix(acc, n);
                self.each_index(n, |f, i| {
                    if let Some(e) = f.elem_place(p, i, elem) {
                        f.hash_into(acc, at(e), elem);
                    }
                });
            }
            Ty::Adt(_) | Ty::App(_) if !self.l.is_class(ty) => {
                let (id, _) = self.l.tys.adt_of(ty).unwrap();
                let p = self.mem(v, mty);
                if self.l.hir.adt(id).kind == AdtKind::Value {
                    for i in 0..self.l.hir.adt(id).fields.len() {
                        let fty = self.l.field_ty(ty, i);
                        if let Some((off, fm)) = self.l.field(ty, i) {
                            self.hash_into(acc, at(p.field(off, fm)), fty);
                        }
                    }
                    return;
                }
                let tag = self.l.tag_mty(id);
                let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
                let wide = self.widen(Operand::Copy(p.field(0, tag)), num);
                self.mix(acc, wide);
                self.each_variant(ty, p, |f, vi, fields| {
                    for (i, fty) in fields.into_iter().enumerate() {
                        if let Some((off, fm)) = f.l.variant_field(ty, vi, i) {
                            f.hash_into(acc, at(p.field(off, fm)), fty);
                        }
                    }
                });
            }
            _ => {
                // Class references and trait values: by identity.
                let x = match mty {
                    MTy::Agg(_) => Operand::Copy(self.mem(v, mty).field(0, MTy::Ptr)),
                    _ => self.op(v, mty),
                };
                let x = self.compute(MTy::I64, Rvalue::Use(x));
                self.mix(acc, x);
            }
        }
    }

    /// An integer as 64 bits, for hashing.
    fn widen(&mut self, x: Operand, from: Num) -> Operand {
        let Num::Int { bits, signed } = from else { return x };
        if bits == 64 {
            return x;
        }
        let site = self.l.program.add_data(Vec::new());
        self.compute(MTy::I64, Rvalue::Cast { from, to: Num::Int { bits: 64, signed }, value: x, site })
    }

    /// Run `body` for each index below `n`.
    fn each_index(&mut self, n: Operand, mut body: impl FnMut(&mut Self, Operand)) {
        let i = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(i, Rvalue::Use(zero));
        let (head, step, exit) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: false };
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), n, site));
        self.term_to(Terminator::Branch { cond: more, then: step, els: exit }, step);
        body(self, Operand::Copy(i));
        let one = self.int(1, MTy::I64);
        self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
        self.term_to(Terminator::Goto(head), exit);
    }

    /// For the variant the enum at `p` holds, if it has fields: `body`
    /// with its index and field types.
    fn each_variant(&mut self, ty: Ty, p: Place, mut body: impl FnMut(&mut Self, usize, Vec<Ty>)) {
        let (id, _) = self.l.tys.adt_of(ty).unwrap();
        let tag = self.l.tag_mty(id);
        let num = Num::Int { bits: (self.l.program.size_of(tag) * 8) as u8, signed: false };
        let site = self.l.program.add_data(Vec::new());
        let join = self.new_block();
        let shape: Vec<usize> = self.l.hir.adt(id).variants.iter().map(|v| v.fields.len()).collect();
        for (vi, n) in shape.into_iter().enumerate() {
            if n == 0 {
                continue;
            }
            let fields: Vec<Ty> = (0..n).map(|i| self.l.variant_field_ty(ty, vi, i)).collect();
            let k = self.int(vi as i64, tag);
            let is = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, num, Operand::Copy(p.field(0, tag)), k, site));
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: is, then: yes, els: next }, yes);
            body(self, vi, fields);
            self.term_to(Terminator::Goto(join), next);
        }
        self.term_to(Terminator::Goto(join), join);
    }
}
