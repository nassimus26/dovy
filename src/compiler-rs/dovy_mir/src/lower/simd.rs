// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `Simd<T, N>` and `Mask<N>` (chapter 27.5).
//!
//! Both are laid out as an `Array`: `N` lanes stored inline, a mask's
//! lanes as `Bool`s. Each member whose body is `intrinsic()` is written out
//! here lane by lane, as straight-line code over fixed offsets with no
//! index checks, so the optimizer of a release build turns it into vector
//! instructions; each lane has the meaning of the scalar operation.

use dovy_hir as hir;
use dovy_hir::{ExprKind, FuncKind, Ty};

use super::rc::at;
use super::{FnLower, Val};
use crate::{BinOp, LocalId, MTy, Num, Operand, Place, Rvalue, Terminator, TrapKind, UnOp};

/// The lanes of a vector or mask type.
#[derive(Clone, Copy)]
struct Lanes {
    elem: Ty,
    n: u32,
    mty: MTy,
    size: u32,
}

impl Lanes {
    fn at(self, p: Place, i: u32) -> Place {
        p.field(i * self.size, self.mty)
    }
}

impl FnLower<'_, '_> {
    fn lanes_of(&mut self, ty: Ty) -> Lanes {
        let (elem, n) = self.l.array_of(ty).expect("a vector or mask type");
        let mty = self.l.mty(elem).expect("lanes take space");
        let size = self.l.program.size_of(mty);
        Lanes { elem, n, mty, size }
    }

    /// `v.shuffle([1, 0, ...])` with the lanes written as numbers: each lane
    /// copied from where it is, at a fixed offset, with no call and no
    /// check. The optimizer makes one instruction of the copies; through
    /// the call, which reads lanes at computed addresses, it sees what they
    /// are too late. `None` for any other call.
    pub(super) fn known_shuffle(&mut self, e: hir::ExprId) -> Option<Val> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return None };
        let def = self.l.hir.func(func);
        let FuncKind::Method { adt, .. } = def.kind else { return None };
        if Some(adt) != self.l.hir.simd || def.name.rsplit('.').next() != Some("shuffle") || args.len() != 1 {
            return None;
        }
        let ExprKind::ListLit(ref elems) = self.body.expr(args[0].1).kind else { return None };
        let elems = elems.clone();
        let ty = self.ty(e);
        let lanes = self.lanes_of(ty);
        if elems.len() != lanes.n as usize {
            return None;
        }
        let order: Option<Vec<u32>> = elems
            .iter()
            .map(|x| match self.body.expr(*x).kind {
                ExprKind::Lit(hir::Lit::Int(k)) => u32::try_from(k).ok().filter(|k| *k < lanes.n),
                _ => None,
            })
            .collect();
        let order = order?;
        let mty = self.l.mty(ty)?;
        let from = self.expr(r);
        let from = self.mem(from, mty);
        let out = self.temp(mty);
        for (i, k) in order.into_iter().enumerate() {
            self.store(lanes.at(out, i as u32), at(lanes.at(from, k)));
        }
        Some(Val::Mem(out))
    }

    /// `v.get(2)` with the lane written as a number: copied from where it
    /// is, for the reason of `known_shuffle`. Through the call the vector
    /// goes to memory whole, to be read back at a computed address. `None`
    /// for any other call.
    pub(super) fn known_lane(&mut self, e: hir::ExprId) -> Option<Val> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return None };
        let def = self.l.hir.func(func);
        let FuncKind::Method { adt, .. } = def.kind else { return None };
        if Some(adt) != self.l.hir.simd || def.name.rsplit('.').next() != Some("get") || args.len() != 1 {
            return None;
        }
        let ExprKind::Lit(hir::Lit::Int(k)) = self.body.expr(args[0].1).kind else { return None };
        let ty = self.ty(r);
        let lanes = self.lanes_of(ty);
        let k = u32::try_from(k).ok().filter(|k| *k < lanes.n)?;
        let mty = self.l.mty(ty)?;
        let from = self.expr(r);
        let from = self.mem(from, mty);
        Some(Val::Op(self.compute(lanes.mty, Rvalue::Use(Operand::Copy(lanes.at(from, k))))))
    }

    /// The vector a whole `Simd` is viewed as, for lanes a vector moves:
    /// every number but the halves, which are worked on as `f32`.
    fn vec_of(&mut self, lanes: Lanes) -> Option<MTy> {
        if matches!(self.l.num(lanes.elem), Num::Half { .. }) {
            return None;
        }
        let lane = crate::Lane::of(lanes.mty)?;
        u8::try_from(lanes.n).ok().filter(|n| *n >= 2).map(|n| MTy::Vec(lane, n))
    }

    /// The vector for lanes a vector also computes on: floats, whose
    /// arithmetic cannot fail. Integer lanes are checked one by one.
    fn arith_vec_of(&mut self, lanes: Lanes) -> Option<MTy> {
        if !matches!(self.l.num(lanes.elem), Num::Float { .. }) {
            return None;
        }
        self.vec_of(lanes)
    }

    /// `op` on whole vectors: a new vector of the return type.
    fn vec_bin(&mut self, v: MTy, op: BinOp, num: Num, a: Place, b: Place, site: crate::Site) -> Val {
        let out = self.temp(self.func.ret.unwrap());
        let rv = Rvalue::Bin(op, num, Operand::Copy(a.field(0, v)), Operand::Copy(b.field(0, v)), site);
        self.assign(out.field(0, v), rv);
        Val::Mem(out)
    }

    /// `a op b` on whole vectors: a lane of 0 or 1 for each of `mask`'s.
    fn vec_compare(&mut self, mask: Place, v: MTy, op: BinOp, num: Num, a: Place, b: Place, site: crate::Site) {
        let MTy::Vec(_, n) = v else { unreachable!("a vector") };
        let rv = Rvalue::Bin(op, num, Operand::Copy(a.field(0, v)), Operand::Copy(b.field(0, v)), site);
        self.assign(mask.field(0, MTy::Vec(crate::Lane::I8, n)), rv);
    }

    /// Lane by lane of whole vectors, `a` where `mask` is set, else `b`: a
    /// new vector of the return type.
    fn vec_select(&mut self, v: MTy, num: Num, mask: Place, a: Place, b: Place) -> Val {
        let MTy::Vec(_, n) = v else { unreachable!("a vector") };
        let out = self.temp(self.func.ret.unwrap());
        let c = Operand::Copy(mask.field(0, MTy::Vec(crate::Lane::I8, n)));
        let rv = Rvalue::Select(num, c, Operand::Copy(a.field(0, v)), Operand::Copy(b.field(0, v)));
        self.assign(out.field(0, v), rv);
        Val::Mem(out)
    }

    /// The shift count `bits`, an `Int`, as a value of the lane type
    /// `elem`: converted, with the check that it fits, for narrower lanes.
    fn narrow_shift(&mut self, bits: Place, elem: Ty, site: crate::Site) -> Val {
        let num = self.l.num(elem);
        if num.mty() == MTy::I64 {
            return at(bits);
        }
        let from = Num::Int { bits: 64, signed: true };
        Val::Op(self.compute(num.mty(), Rvalue::Cast { from, to: num, value: Operand::Copy(bits), site }))
    }

    fn param_place(&self, i: usize) -> Place {
        let l: LocalId = self.locals[self.body.params[i].0 as usize].expect("a parameter");
        Place::local(l, self.func.locals[l.0 as usize])
    }

    pub(super) fn simd_intrinsic(&mut self, name: &str, mask: bool) {
        // A member is a few vector instructions once optimized, but its
        // lanes are written out one by one (and `min`, `max`, `abs` and
        // the reductions branch in each), too long for the backend to
        // inline by itself: a call then moves the vectors through memory
        // in halves and stalls on every one.
        self.func.inline = crate::Inline::Always;
        let short = name.rsplit('.').next().unwrap_or(name).to_string();
        let is_method = self.body.locals.iter().any(|l| l.is_self);
        let self_ty = if is_method {
            let i = self.body.locals.iter().position(|l| l.is_self).unwrap();
            self.local_tys[i]
        } else {
            self.ret_ty
        };
        let lanes = self.lanes_of(self_ty);
        let site = self.site_here();
        let result = if mask { self.mask_member(&short, lanes, site) } else { self.simd_member(&short, lanes, site) };
        if let Some(r) = self.func.ret_local {
            let t = self.func.ret.unwrap();
            self.store(Place::local(r, t), result);
        }
        self.term(Terminator::Return);
    }

    /// A new vector of the return type, lane `i` from `lane(self, i)`.
    fn build(&mut self, mut lane: impl FnMut(&mut Self, u32) -> Val) -> Val {
        let ty = self.ret_ty;
        let out_lanes = self.lanes_of(ty);
        let out = self.temp(self.func.ret.unwrap());
        for i in 0..out_lanes.n {
            let v = lane(self, i);
            self.store(out_lanes.at(out, i), v);
        }
        Val::Mem(out)
    }

    fn simd_member(&mut self, name: &str, lanes: Lanes, site: crate::Site) -> Val {
        let elem = lanes.elem;
        let arith = self.arith_vec_of(lanes);
        let num = self.l.num(elem);
        // `v * k` with a scalar `k` (the methods named `mul$1`, ...): every
        // lane with `k`, as `v * Simd.splat(k)`.
        let scalar = name.contains('$');
        let name = name.split('$').next().unwrap_or(name);
        let bin = |f: &mut Self, op: hir::BinOp| {
            let (a, b) = (f.param_place(0), f.param_place(1));
            let b = if scalar {
                let wide = f.temp(f.func.ret.unwrap());
                match f.vec_of(lanes) {
                    Some(v) => f.assign(wide.field(0, v), Rvalue::Splat(Operand::Copy(b))),
                    None => {
                        for i in 0..lanes.n {
                            f.store(lanes.at(wide, i), at(b));
                        }
                    }
                }
                wide
            } else {
                b
            };
            let mir = match op {
                hir::BinOp::Add => Some(BinOp::Add),
                hir::BinOp::Sub => Some(BinOp::Sub),
                hir::BinOp::Mul => Some(BinOp::Mul),
                hir::BinOp::Div => Some(BinOp::Div),
                _ => None,
            };
            if let (Some(v), Some(mir)) = (arith, mir) {
                return f.vec_bin(v, mir, num, a, b, site);
            }
            f.build(|f, i| f.binary(site, op, elem, at(lanes.at(a, i)), at(lanes.at(b, i))))
        };
        match name {
            "splat" => {
                let x = self.param_place(0);
                if let Some(v) = self.vec_of(lanes) {
                    let out = self.temp(self.func.ret.unwrap());
                    self.assign(out.field(0, v), Rvalue::Splat(Operand::Copy(x)));
                    return Val::Mem(out);
                }
                self.build(|_, _| at(x))
            }
            "of" | "toArray" => {
                let src = self.param_place(0);
                self.build(|_, i| at(lanes.at(src, i)))
            }
            "load" | "loadPartial" => self.load(name == "loadPartial", lanes),
            "loadUnchecked" => {
                let list = Operand::Copy(self.param_place(0));
                let start = Operand::Copy(self.param_place(1));
                let out = self.temp(self.func.ret.unwrap());
                self.load_whole(out, lanes, list, start);
                Val::Mem(out)
            }
            "loadPtr" => {
                // Through a raw pointer: nothing is checked (10.8).
                let p = Operand::Copy(self.param_place(0));
                let l = self.ptr_local(p);
                let first = Place { base: crate::Base::Deref(l), offset: 0, ty: lanes.mty };
                let out = self.temp(self.func.ret.unwrap());
                self.load_from(out, lanes, first);
                Val::Mem(out)
            }
            "storePtr" => {
                let (me, p) = (self.param_place(0), Operand::Copy(self.param_place(1)));
                let l = self.ptr_local(p);
                let first = Place { base: crate::Base::Deref(l), offset: 0, ty: lanes.mty };
                self.store_to(first, me, lanes);
                Val::None
            }
            "gather" => {
                let list = Operand::Copy(self.param_place(0));
                let indices = self.param_place(1);
                let len = self.list_len(list);
                let unsigned = Num::Int { bits: 64, signed: false };
                let isize = self.l.program.size_of(MTy::I64);
                // Every index is checked before any lane is read.
                for i in 0..lanes.n {
                    let index = Operand::Copy(indices.field(i * isize, MTy::I64));
                    let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, index, len, site));
                    self.trap_unless(ok);
                }
                self.build(|f, i| {
                    let index = Operand::Copy(indices.field(i * isize, MTy::I64));
                    match f.elem_place(list, index, elem) {
                        Some(p) => at(p),
                        None => Val::None,
                    }
                })
            }
            "shuffle" => {
                let (me, order) = (self.param_place(0), self.param_place(1));
                let isize = self.l.program.size_of(MTy::I64);
                for i in 0..lanes.n {
                    self.lane_bound(Operand::Copy(order.field(i * isize, MTy::I64)), lanes.n);
                }
                self.build(|f, i| f.lane_at(Operand::Addr(me), Operand::Copy(order.field(i * isize, MTy::I64)), lanes))
            }
            "convert" => {
                let me = self.param_place(0);
                let to_elem = self.lanes_of(self.ret_ty).elem;
                let to = self.l.num(to_elem);
                self.build(|f, i| {
                    let x = Operand::Copy(lanes.at(me, i));
                    if to == num {
                        return Val::Op(x);
                    }
                    Val::Op(f.compute(to.mty(), Rvalue::Cast { from: num, to, value: x, site }))
                })
            }
            "bits" => {
                let me = self.param_place(0);
                let to = self.lanes_of(self.ret_ty);
                if to.size != lanes.size {
                    let never = self.int(0, MTy::I8);
                    self.trap_unless(never);
                }
                self.build(|_, i| Val::Op(Operand::Copy(Place { ty: to.mty, ..lanes.at(me, i) })))
            }
            "get" => {
                let me = self.param_place(0);
                let index = Operand::Copy(self.param_place(1));
                self.lane_bound(index, lanes.n);
                let base = Operand::Addr(me);
                self.lane_at(base, index, lanes)
            }
            "add" => bin(self, hir::BinOp::Add),
            "sub" => bin(self, hir::BinOp::Sub),
            "mul" => bin(self, hir::BinOp::Mul),
            "div" => bin(self, hir::BinOp::Div),
            "rem" => bin(self, hir::BinOp::Rem),
            "bitAnd" | "bitOr" | "bitXor" => {
                let (op, mir) = match name {
                    "bitAnd" => (hir::BinOp::BitAnd, BinOp::And),
                    "bitOr" => (hir::BinOp::BitOr, BinOp::Or),
                    _ => (hir::BinOp::BitXor, BinOp::Xor),
                };
                if let (Some(v), Num::Int { .. }) = (self.vec_of(lanes), num) {
                    let (a, b) = (self.param_place(0), self.param_place(1));
                    return self.vec_bin(v, mir, num, a, b, site);
                }
                bin(self, op)
            }
            "wrappingAdd" | "wrappingSub" | "wrappingMul" => {
                // Lane by lane, wrapping around instead of failing (17.1);
                // float lanes cannot overflow, and compute as `+`, `-`, `*`.
                let mir = match (name, num) {
                    ("wrappingAdd", Num::Int { .. }) => BinOp::AddWrap,
                    ("wrappingSub", Num::Int { .. }) => BinOp::SubWrap,
                    ("wrappingMul", Num::Int { .. }) => BinOp::MulWrap,
                    ("wrappingAdd", _) => BinOp::Add,
                    ("wrappingSub", _) => BinOp::Sub,
                    _ => BinOp::Mul,
                };
                let (a, b) = (self.param_place(0), self.param_place(1));
                self.build(|f, i| {
                    let x = f.op(at(lanes.at(a, i)), num.mty());
                    let y = f.op(at(lanes.at(b, i)), num.mty());
                    Val::Op(f.compute(num.mty(), Rvalue::Bin(mir, num, x, y, site)))
                })
            }
            "bitNot" => {
                let a = self.param_place(0);
                self.build(|f, i| {
                    let o = f.op(at(lanes.at(a, i)), num.mty());
                    Val::Op(f.compute(num.mty(), Rvalue::Un(UnOp::Not, num, o, site)))
                })
            }
            "shl" | "shr" => {
                let op = if name == "shl" { hir::BinOp::Shl } else { hir::BinOp::Shr };
                let (a, bits) = (self.param_place(0), self.param_place(1));
                // The count is an `Int`; a narrower lane shifts by it as
                // a value of its own type, after the check that it fits.
                self.build(|f, i| {
                    let n = f.narrow_shift(bits, elem, site);
                    f.binary(site, op, elem, at(lanes.at(a, i)), n)
                })
            }
            "neg" => {
                let a = self.param_place(0);
                if let Some(v) = arith {
                    let out = self.temp(self.func.ret.unwrap());
                    self.assign(out.field(0, v), Rvalue::Un(UnOp::Neg, num, Operand::Copy(a.field(0, v)), site));
                    return Val::Mem(out);
                }
                self.build(|f, i| {
                    let o = f.op(at(lanes.at(a, i)), num.mty());
                    Val::Op(f.compute(num.mty(), Rvalue::Un(UnOp::Neg, num, o, site)))
                })
            }
            "sqrt" => {
                let a = self.param_place(0);
                if let Some(v) = arith {
                    let out = self.temp(self.func.ret.unwrap());
                    self.assign(out.field(0, v), Rvalue::Un(UnOp::Sqrt, num, Operand::Copy(a.field(0, v)), site));
                    return Val::Mem(out);
                }
                let wide = Num::Float { bits: 64 };
                self.build(|f, i| {
                    let o = f.op(at(lanes.at(a, i)), num.mty());
                    if let Num::Float { .. } | Num::Half { .. } = num {
                        return Val::Op(f.compute(num.mty(), Rvalue::Un(UnOp::Sqrt, num, o, site)));
                    }
                    // An integer lane: the root through `f64`, rounded to
                    // the nearest whole number by adding and taking away
                    // 2^52, then one less when that rounded up, so the
                    // conversion back is exact. A negative lane is NaN,
                    // which the conversion refuses.
                    let x = f.compute(MTy::F64, Rvalue::Cast { from: num, to: wide, value: o, site });
                    let y = f.compute(MTy::F64, Rvalue::Un(UnOp::Sqrt, wide, x, site));
                    let big = Operand::Const(crate::Const::F64(4_503_599_627_370_496.0));
                    let up = f.compute(MTy::F64, Rvalue::Bin(BinOp::Add, wide, y, big, site));
                    let near = f.compute(MTy::F64, Rvalue::Bin(BinOp::Sub, wide, up, big, site));
                    let over = f.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, wide, near, y, site));
                    let t = f.temp(MTy::F64);
                    f.assign(t, Rvalue::Use(near));
                    let (yes, done) = (f.new_block(), f.new_block());
                    f.term_to(Terminator::Branch { cond: over, then: yes, els: done }, yes);
                    let one = Operand::Const(crate::Const::F64(1.0));
                    f.assign(t, Rvalue::Bin(BinOp::Sub, wide, near, one, site));
                    f.term_to(Terminator::Goto(done), done);
                    Val::Op(f.compute(num.mty(), Rvalue::Cast { from: wide, to: num, value: Operand::Copy(t), site }))
                })
            }
            "fma" => {
                let (a, b, c) = (self.param_place(0), self.param_place(1), self.param_place(2));
                // Fused, rounded once (27.5). Integer lanes are exact
                // either way, and checked for overflow.
                if let Some(v) = arith {
                    let out = self.temp(self.func.ret.unwrap());
                    let [a, b, c] = [a, b, c].map(|p| Operand::Copy(p.field(0, v)));
                    self.assign(out.field(0, v), Rvalue::Fma(num, a, b, c));
                    return Val::Mem(out);
                }
                if let Num::Float { .. } = num {
                    return self.build(|f, i| {
                        let [a, b, c] = [a, b, c].map(|p| f.op(at(lanes.at(p, i)), num.mty()));
                        Val::Op(f.compute(num.mty(), Rvalue::Fma(num, a, b, c)))
                    });
                }
                self.build(|f, i| {
                    let p = f.binary(site, hir::BinOp::Mul, elem, at(lanes.at(a, i)), at(lanes.at(b, i)));
                    f.binary(site, hir::BinOp::Add, elem, p, at(lanes.at(c, i)))
                })
            }
            "min" | "max" => {
                let (a, b) = (self.param_place(0), self.param_place(1));
                if let Some(v) = self.vec_of(lanes) {
                    let op = if name == "min" { BinOp::Lt } else { BinOp::Gt };
                    // The mask in the first bytes of room for a vector.
                    let mask = self.temp(self.func.ret.unwrap());
                    self.vec_compare(mask, v, op, num, a, b, site);
                    return self.vec_select(v, num, mask, a, b);
                }
                let op = if name == "min" { hir::BinOp::Lt } else { hir::BinOp::Gt };
                self.build(|f, i| f.pick(site, op, elem, lanes.at(a, i), lanes.at(b, i)))
            }
            "abs" => {
                let a = self.param_place(0);
                if let Some(v) = arith {
                    let room = self.func.ret.unwrap();
                    let (mask, zeros, minus) = (self.temp(room), self.temp(room), self.temp(room));
                    let zero = if lanes.mty == MTy::F32 { crate::Const::F32(0.0) } else { crate::Const::F64(0.0) };
                    self.assign(zeros.field(0, v), Rvalue::Splat(Operand::Const(zero)));
                    self.vec_compare(mask, v, BinOp::Lt, num, a, zeros, site);
                    self.assign(minus.field(0, v), Rvalue::Un(UnOp::Neg, num, Operand::Copy(a.field(0, v)), site));
                    return self.vec_select(v, num, mask, minus, a);
                }
                let num = self.l.num(elem);
                self.build(|f, i| {
                    let x = lanes.at(a, i);
                    let zero = f.temp(lanes.mty);
                    f.zero(zero);
                    let neg = f.binary(site, hir::BinOp::Lt, elem, at(x), at(zero));
                    let cond = f.op(neg, MTy::I8);
                    let out = f.temp(lanes.mty);
                    f.store(out, at(x));
                    let (yes, done) = (f.new_block(), f.new_block());
                    f.term_to(Terminator::Branch { cond, then: yes, els: done }, yes);
                    let o = f.op(at(x), num.mty());
                    let n = f.compute(num.mty(), Rvalue::Un(UnOp::Neg, num, o, site));
                    f.store(out, Val::Op(n));
                    f.term_to(Terminator::Goto(done), done);
                    at(out)
                })
            }
            "sum" | "product" => {
                let a = self.param_place(0);
                let op = if name == "sum" { hir::BinOp::Add } else { hir::BinOp::Mul };
                let acc = self.temp(lanes.mty);
                self.store(acc, at(lanes.at(a, 0)));
                for i in 1..lanes.n {
                    let v = self.binary(site, op, elem, at(acc), at(lanes.at(a, i)));
                    self.store(acc, v);
                }
                at(acc)
            }
            "reduceMin" | "reduceMax" => {
                let a = self.param_place(0);
                let op = if name == "reduceMin" { hir::BinOp::Lt } else { hir::BinOp::Gt };
                let acc = self.temp(lanes.mty);
                self.store(acc, at(lanes.at(a, 0)));
                for i in 1..lanes.n {
                    let v = self.pick(site, op, elem, lanes.at(a, i), acc);
                    self.store(acc, v);
                }
                at(acc)
            }
            "lt" | "le" | "gt" | "ge" | "eq" | "ne" => {
                let op = match name {
                    "lt" => hir::BinOp::Lt,
                    "le" => hir::BinOp::Le,
                    "gt" => hir::BinOp::Gt,
                    "ge" => hir::BinOp::Ge,
                    "eq" => hir::BinOp::Eq,
                    _ => hir::BinOp::Ne,
                };
                let (a, b) = (self.param_place(0), self.param_place(1));
                if let Some(v) = self.vec_of(lanes) {
                    let mir = match op {
                        hir::BinOp::Lt => BinOp::Lt,
                        hir::BinOp::Le => BinOp::Le,
                        hir::BinOp::Gt => BinOp::Gt,
                        hir::BinOp::Ge => BinOp::Ge,
                        hir::BinOp::Eq => BinOp::Eq,
                        _ => BinOp::Ne,
                    };
                    let out = self.temp(self.func.ret.unwrap());
                    self.vec_compare(out, v, mir, num, a, b, site);
                    return Val::Mem(out);
                }
                self.build(|f, i| f.binary(site, op, elem, at(lanes.at(a, i)), at(lanes.at(b, i))))
            }
            other => panic!("no intrinsic `{other}` on `Simd`"),
        }
    }

    /// `a` when `a op b` holds, otherwise `b`.
    fn pick(&mut self, site: crate::Site, op: hir::BinOp, elem: Ty, a: Place, b: Place) -> Val {
        let test = self.binary(site, op, elem, at(a), at(b));
        let cond = self.op(test, MTy::I8);
        let num = self.l.num(elem);
        Val::Op(self.compute(a.ty, Rvalue::Select(num, cond, Operand::Copy(a), Operand::Copy(b))))
    }

    /// `Simd.load(list, start)` and `Simd.loadPartial(list, start)`.
    ///
    /// When every lane is inside the list, the lanes are read from
    /// consecutive elements at fixed offsets from the first one, with no
    /// check per lane, which a release build turns into one vector load.
    /// `loadPartial` reads lane by lane, zeros past the end, only when
    /// some lane is outside.
    fn load(&mut self, partial: bool, lanes: Lanes) -> Val {
        let list = Operand::Copy(self.param_place(0));
        let start = Operand::Copy(self.param_place(1));
        let len = self.list_len(list);
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        let byte = Num::Int { bits: 8, signed: false };
        let ok = self.lanes_inside(len, start, lanes.n);
        let out = self.temp(self.func.ret.unwrap());
        if !partial {
            self.trap_unless(ok);
            self.load_whole(out, lanes, list, start);
            return Val::Mem(out);
        }
        // The lanes inside the list go straight to the result, and the
        // function returns there. Otherwise the lanes are read one by one,
        // zeros past the end.
        let res = match self.func.ret_local {
            Some(r) => Place::local(r, self.func.ret.unwrap()),
            None => out,
        };
        let (whole, part) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: whole, els: part }, whole);
        self.load_whole(res, lanes, list, start);
        self.term_to(Terminator::Return, part);
        self.zero(out);
        for i in 0..lanes.n {
            // `0 <= start + i < count`, computed so it cannot overflow:
            // `-i <= start < count - i`.
            let k = self.int(-i64::from(i), MTy::I64);
            let lo = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start, k, site));
            let ki = self.int(i64::from(i), MTy::I64);
            let hi_bound = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, signed, len, ki, site));
            let hi = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, signed, start, hi_bound, site));
            let inside = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, lo, hi, site));
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: inside, then: yes, els: next }, yes);
            let index = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, signed, start, ki, site));
            if let Some(p) = self.elem_place(list, index, lanes.elem) {
                self.store(lanes.at(out, i), at(p));
            }
            self.term_to(Terminator::Goto(next), next);
        }
        Val::Mem(out)
    }

    /// Whether elements `start..start + n` are all inside a list of `len`:
    /// `0 <= start` and `start <= len - n` where `len >= n`, so nothing
    /// overflows.
    fn lanes_inside(&mut self, len: Operand, start: Operand, n: u32) -> Operand {
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        let byte = Num::Int { bits: 8, signed: false };
        let zero = self.int(0, MTy::I64);
        let n = self.int(i64::from(n), MTy::I64);
        let ok0 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start, zero, site));
        let ok1 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, len, n, site));
        let room = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, signed, len, n, site));
        let ok2 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, signed, start, room, site));
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok0, ok1, site));
        self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, ok2, site))
    }

    /// The same for a list whose count was read before the loop (14.5), in
    /// two comparisons: a count is never negative, so `len - n` cannot
    /// overflow, and where the list has fewer than `n` elements it is
    /// below every `start` that passed the first. The count does not
    /// change in the loop, so nothing about it is asked again each turn.
    fn lanes_within(&mut self, len: Operand, start: Operand, n: u32) -> Operand {
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        let byte = Num::Int { bits: 8, signed: false };
        let zero = self.int(0, MTy::I64);
        let n = self.int(i64::from(n), MTy::I64);
        let ok0 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start, zero, site));
        let room = self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, signed, len, n, site));
        let ok1 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, signed, start, room, site));
        self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok0, ok1, site))
    }

    /// `list.store(start, v)` and `list.storePartial(start, v)`, as
    /// [`Self::load`]: one check of the whole range, the list made unique
    /// once, and one vector store when every lane is inside; lane by lane,
    /// skipping the lanes outside, only for a partial store that needs it.
    /// `list` gives the list's block, read again after it is made unique.
    pub(super) fn simd_store(
        &mut self,
        partial: bool,
        slot: Operand,
        lt: Ty,
        v: (Place, Ty),
        list: &dyn Fn(&Self) -> Operand,
        start: Operand,
    ) {
        let lanes = self.lanes_of(v.1);
        let v = v.0;
        let len = self.list_len(list(self));
        let ok = self.lanes_inside(len, start, lanes.n);
        let zero = self.int(0, MTy::Ptr);
        if !partial {
            self.trap_unless(ok);
            self.reserve_op(slot, lt, zero);
            self.store_whole(list(self), start, v, lanes);
            return;
        }
        let (whole, part, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: whole, els: part }, whole);
        self.reserve_op(slot, lt, zero);
        self.store_whole(list(self), start, v, lanes);
        self.term_to(Terminator::Goto(done), part);
        self.reserve_op(slot, lt, zero);
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        let byte = Num::Int { bits: 8, signed: false };
        for i in 0..lanes.n {
            // `0 <= start + i < count`, as in `load`.
            let k = self.int(-i64::from(i), MTy::I64);
            let lo = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start, k, site));
            let ki = self.int(i64::from(i), MTy::I64);
            let hi_bound = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, signed, len, ki, site));
            let hi = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, signed, start, hi_bound, site));
            let inside = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, lo, hi, site));
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: inside, then: yes, els: next }, yes);
            let index = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, signed, start, ki, site));
            if let Some(p) = self.elem_place(list(self), index, lanes.elem) {
                self.store(p, at(lanes.at(v, i)));
            }
            self.term_to(Terminator::Goto(next), next);
        }
        self.term_to(Terminator::Goto(done), done);
    }

    /// Elements `start..start + N` of `list` from the lanes of `v`, all of
    /// them inside the list, which is unique.
    fn store_whole(&mut self, list: Operand, start: Operand, v: Place, lanes: Lanes) {
        if let Some(first) = self.elem_place(list, start, lanes.elem) {
            self.store_to(first, v, lanes);
        }
    }

    /// The lanes of `v` to the `N` elements from `first` on.
    fn store_to(&mut self, first: Place, v: Place, lanes: Lanes) {
        if let Some(vec) = self.vec_of(lanes) {
            self.assign(Place { ty: vec, ..first }, Rvalue::Use(Operand::Copy(v.field(0, vec))));
            return;
        }
        for i in 0..lanes.n {
            let p = Place { offset: first.offset + i * lanes.size, ..first };
            self.store(p, at(lanes.at(v, i)));
        }
    }

    /// Lanes `0..N` of `out` from elements `start..start + N` of `list`,
    /// which the caller checked are all inside it.
    fn load_whole(&mut self, out: Place, lanes: Lanes, list: Operand, start: Operand) {
        if let Some(first) = self.elem_place(list, start, lanes.elem) {
            self.load_from(out, lanes, first);
        }
    }

    /// Lanes `0..N` of `out` from the `N` elements from `first` on.
    fn load_from(&mut self, out: Place, lanes: Lanes, first: Place) {
        if let Some(v) = self.vec_of(lanes) {
            self.assign(out.field(0, v), Rvalue::Use(Operand::Copy(Place { ty: v, ..first })));
            return;
        }
        for i in 0..lanes.n {
            let p = Place { offset: first.offset + i * lanes.size, ..first };
            self.store(lanes.at(out, i), at(p));
        }
    }

    /// The vector of type `ty` at the element `first`: `value` stored
    /// there, or read from there.
    pub(super) fn whole_vector(&mut self, first: Place, ty: Ty, value: Option<Val>) -> Val {
        let lanes = self.lanes_of(ty);
        let mty = self.l.mty(ty).expect("a vector takes space");
        if let Some(v) = value {
            let v = self.mem(v, mty);
            self.store_to(first, v, lanes);
            return Val::None;
        }
        let out = self.temp(mty);
        self.load_from(out, lanes, first);
        Val::Mem(out)
    }

    /// `y.store(start, v)` for a list a loop writes in place, whose block
    /// and count are known (chapter 14.5).
    pub(super) fn store_in_place(
        &mut self,
        e: hir::ExprId,
        block: Operand,
        count: Operand,
        start: hir::ExprId,
        value: hir::ExprId,
    ) -> Val {
        let start = self.expr(start);
        let start = self.op(start, MTy::I64);
        let start = self.compute(MTy::I64, Rvalue::Use(start));
        let ty = self.ty(value);
        let v = self.expr(value);
        let lanes = self.lanes_of(ty);
        if !self.proved(e) {
            let ok = self.lanes_within(count, start, lanes.n);
            self.trap_unless(ok);
        }
        match self.elem_place(block, start, lanes.elem) {
            Some(first) => self.whole_vector(first, ty, Some(v)),
            None => Val::None,
        }
    }

    /// `y.storePartial(start, v)` for such a list: one vector store when
    /// every lane is inside, lane by lane otherwise.
    pub(super) fn store_part_in_place(
        &mut self,
        block: Operand,
        count: Operand,
        start: hir::ExprId,
        value: hir::ExprId,
    ) -> Val {
        let start = self.expr(start);
        let start = self.op(start, MTy::I64);
        let start = self.compute(MTy::I64, Rvalue::Use(start));
        let ty = self.ty(value);
        let v = self.expr(value);
        let lanes = self.lanes_of(ty);
        let mty = self.l.mty(ty).expect("a vector takes space");
        let v = self.mem(v, mty);
        let ok = self.lanes_within(count, start, lanes.n);
        let (whole, part, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: whole, els: part }, whole);
        self.store_whole(block, start, v, lanes);
        self.term_to(Terminator::Goto(done), part);
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        let byte = Num::Int { bits: 8, signed: false };
        for i in 0..lanes.n {
            let k = self.int(-i64::from(i), MTy::I64);
            let lo = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start, k, site));
            let ki = self.int(i64::from(i), MTy::I64);
            let hi_bound = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, signed, count, ki, site));
            let hi = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, signed, start, hi_bound, site));
            let inside = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, lo, hi, site));
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: inside, then: yes, els: next }, yes);
            let index = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, signed, start, ki, site));
            if let Some(p) = self.elem_place(block, index, lanes.elem) {
                self.store(p, at(lanes.at(v, i)));
            }
            self.term_to(Terminator::Goto(next), next);
        }
        self.term_to(Terminator::Goto(done), done);
        Val::None
    }

    /// The call `e`, `Simd.loadPartial(list, start)`, for such a list: one
    /// vector read when every lane is inside, lane by lane otherwise,
    /// zeros past the end.
    pub(super) fn load_part_in_place(
        &mut self,
        e: hir::ExprId,
        block: Operand,
        count: Operand,
        start: Operand,
    ) -> Option<Val> {
        let ty = self.ty(e);
        let lanes = self.lanes_of(ty);
        let mty = self.l.mty(ty)?;
        let ok = self.lanes_within(count, start, lanes.n);
        let out = self.temp(mty);
        let (whole, part, done) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: whole, els: part }, whole);
        self.load_whole(out, lanes, block, start);
        self.term_to(Terminator::Goto(done), part);
        self.zero(out);
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        let byte = Num::Int { bits: 8, signed: false };
        for i in 0..lanes.n {
            let k = self.int(-i64::from(i), MTy::I64);
            let lo = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start, k, site));
            let ki = self.int(i64::from(i), MTy::I64);
            let hi_bound = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, signed, count, ki, site));
            let hi = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, signed, start, hi_bound, site));
            let inside = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, lo, hi, site));
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: inside, then: yes, els: next }, yes);
            let index = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, signed, start, ki, site));
            if let Some(p) = self.elem_place(block, index, lanes.elem) {
                self.store(lanes.at(out, i), at(p));
            }
            self.term_to(Terminator::Goto(next), next);
        }
        self.term_to(Terminator::Goto(done), done);
        Some(Val::Mem(out))
    }

    /// The call `e`, `Simd.load(list, start)`, for such a list.
    pub(super) fn vector_in_place(
        &mut self,
        e: hir::ExprId,
        block: Operand,
        count: Operand,
        start: Operand,
    ) -> Option<Val> {
        let ty = self.ty(e);
        let lanes = self.lanes_of(ty);
        if !self.proved(e) {
            let ok = self.lanes_within(count, start, lanes.n);
            self.trap_unless(ok);
        }
        let first = self.elem_place(block, start, lanes.elem)?;
        Some(self.whole_vector(first, ty, None))
    }

    fn trap_unless(&mut self, ok: Operand) {
        let (good, bad) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: ok, then: good, els: bad }, bad);
        let site = self.site_here();
        self.term_to(Terminator::Trap { kind: TrapKind::IndexOutOfRange, site }, good);
    }

    /// Fail unless `0 <= index < n`.
    fn lane_bound(&mut self, index: Operand, n: u32) {
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: false };
        let n = self.int(i64::from(n), MTy::I64);
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, index, n, site));
        self.trap_unless(ok);
    }

    /// Lane `index` of the vector or mask at `base`.
    fn lane_at(&mut self, base: Operand, index: Operand, lanes: Lanes) -> Val {
        let size = self.int(i64::from(lanes.size), MTy::Ptr);
        let num = self.l.ptr_num();
        let site = self.l.program.add_data(Vec::new());
        let off = self.compute(MTy::Ptr, Rvalue::Bin(BinOp::Mul, num, index, size, site));
        let addr = self.compute(MTy::Ptr, Rvalue::Bin(BinOp::Add, num, base, off, site));
        let l = self.ptr_local(addr);
        at(Place { base: crate::Base::Deref(l), offset: 0, ty: lanes.mty })
    }

    fn mask_member(&mut self, name: &str, lanes: Lanes, site: crate::Site) -> Val {
        let byte = Num::Int { bits: 8, signed: false };
        let logic = |f: &mut Self, op: BinOp| {
            let (a, b) = (f.param_place(0), f.param_place(1));
            if let Some(v) = f.vec_of(lanes) {
                return f.vec_bin(v, op, byte, a, b, site);
            }
            f.build(|f, i| {
                let (x, y) = (Operand::Copy(lanes.at(a, i)), Operand::Copy(lanes.at(b, i)));
                Val::Op(f.compute(MTy::I8, Rvalue::Bin(op, byte, x, y, site)))
            })
        };
        match name {
            "firstN" => {
                let n = Operand::Copy(self.param_place(0));
                let signed = Num::Int { bits: 64, signed: true };
                self.build(|f, i| {
                    let k = f.int(i64::from(i), MTy::I64);
                    Val::Op(f.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, signed, k, n, site)))
                })
            }
            "splat" => {
                let x = self.param_place(0);
                self.build(|_, _| at(x))
            }
            "get" => {
                let me = self.param_place(0);
                let index = Operand::Copy(self.param_place(1));
                self.lane_bound(index, lanes.n);
                self.lane_at(Operand::Addr(me), index, lanes)
            }
            "any" | "all" => {
                let a = self.param_place(0);
                let op = if name == "any" { BinOp::Or } else { BinOp::And };
                let acc = self.temp(MTy::I8);
                let start = self.int(i64::from(name == "all"), MTy::I8);
                self.assign(acc, Rvalue::Use(start));
                for i in 0..lanes.n {
                    let x = Operand::Copy(lanes.at(a, i));
                    self.assign(acc, Rvalue::Bin(op, byte, Operand::Copy(acc), x, site));
                }
                at(acc)
            }
            "trueCount" => {
                let a = self.param_place(0);
                let acc = self.temp(MTy::I64);
                let zero = self.int(0, MTy::I64);
                self.assign(acc, Rvalue::Use(zero));
                let wide = Num::Int { bits: 64, signed: true };
                for i in 0..lanes.n {
                    let x = Operand::Copy(lanes.at(a, i));
                    let w = self.compute(MTy::I64, Rvalue::Cast { from: byte, to: wide, value: x, site });
                    self.assign(acc, Rvalue::Bin(BinOp::Add, wide, Operand::Copy(acc), w, site));
                }
                at(acc)
            }
            "select" => {
                let (m, yes, no) = (self.param_place(0), self.param_place(1), self.param_place(2));
                let out_ty = self.ret_ty;
                let v = self.lanes_of(out_ty);
                let num = self.l.num(v.elem);
                if let Some(whole) = self.vec_of(v) {
                    return self.vec_select(whole, num, m, yes, no);
                }
                self.build(|f, i| {
                    let cond = Operand::Copy(lanes.at(m, i));
                    let (a, b) = (Operand::Copy(v.at(yes, i)), Operand::Copy(v.at(no, i)));
                    Val::Op(f.compute(v.mty, Rvalue::Select(num, cond, a, b)))
                })
            }
            "bitAnd" => logic(self, BinOp::And),
            "bitOr" => logic(self, BinOp::Or),
            "bitXor" => logic(self, BinOp::Xor),
            "bitNot" => {
                let a = self.param_place(0);
                self.build(|f, i| {
                    let one = f.int(1, MTy::I8);
                    let x = Operand::Copy(lanes.at(a, i));
                    Val::Op(f.compute(MTy::I8, Rvalue::Bin(BinOp::Xor, byte, x, one, site)))
                })
            }
            other => panic!("no intrinsic `{other}` on `Mask`"),
        }
    }
}
