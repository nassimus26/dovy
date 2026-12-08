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
use dovy_hir::Ty;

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

    fn param_place(&self, i: usize) -> Place {
        let l: LocalId = self.locals[self.body.params[i].0 as usize].expect("a parameter");
        Place::local(l, self.func.locals[l.0 as usize])
    }

    pub(super) fn simd_intrinsic(&mut self, name: &str, mask: bool) {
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
        let bin = |f: &mut Self, op: hir::BinOp| {
            let (a, b) = (f.param_place(0), f.param_place(1));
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
            "fma" => {
                let (a, b, c) = (self.param_place(0), self.param_place(1), self.param_place(2));
                if let Some(v) = arith {
                    let Val::Mem(out) = self.vec_bin(v, BinOp::Mul, num, a, b, site) else { unreachable!() };
                    let sum = Rvalue::Bin(
                        BinOp::Add,
                        num,
                        Operand::Copy(out.field(0, v)),
                        Operand::Copy(c.field(0, v)),
                        site,
                    );
                    self.assign(out.field(0, v), sum);
                    return Val::Mem(out);
                }
                self.build(|f, i| {
                    let p = f.binary(site, hir::BinOp::Mul, elem, at(lanes.at(a, i)), at(lanes.at(b, i)));
                    f.binary(site, hir::BinOp::Add, elem, p, at(lanes.at(c, i)))
                })
            }
            "min" | "max" => {
                let (a, b) = (self.param_place(0), self.param_place(1));
                let op = if name == "min" { hir::BinOp::Lt } else { hir::BinOp::Gt };
                self.build(|f, i| f.pick(site, op, elem, lanes.at(a, i), lanes.at(b, i)))
            }
            "abs" => {
                let a = self.param_place(0);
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
                self.build(|f, i| f.binary(site, op, elem, at(lanes.at(a, i)), at(lanes.at(b, i))))
            }
            other => panic!("no intrinsic `{other}` on `Simd`"),
        }
    }

    /// `a` when `a op b` holds, otherwise `b`.
    fn pick(&mut self, site: crate::Site, op: hir::BinOp, elem: Ty, a: Place, b: Place) -> Val {
        let test = self.binary(site, op, elem, at(a), at(b));
        let cond = self.op(test, MTy::I8);
        let out = self.temp(a.ty);
        self.store(out, at(b));
        let (yes, done) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond, then: yes, els: done }, yes);
        self.store(out, at(a));
        self.term_to(Terminator::Goto(done), done);
        at(out)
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
        let len = self.list_len(list.clone());
        let site = self.l.program.add_data(Vec::new());
        let signed = Num::Int { bits: 64, signed: true };
        // `0 <= start` and `start + N <= count`, without overflow:
        // `start <= count - N` where `count >= N`.
        let zero = self.int(0, MTy::I64);
        let n = self.int(i64::from(lanes.n), MTy::I64);
        let ok0 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start.clone(), zero, site));
        let ok1 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, len.clone(), n, site));
        let room = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, signed, len.clone(), n, site));
        let ok2 = self.compute(MTy::I8, Rvalue::Bin(BinOp::Le, signed, start.clone(), room, site));
        let byte = Num::Int { bits: 8, signed: false };
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok0, ok1, site));
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, ok2, site));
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
        self.load_whole(res, lanes, list.clone(), start.clone());
        self.term_to(Terminator::Return, part);
        self.zero(out);
        for i in 0..lanes.n {
            // `0 <= start + i < count`, computed so it cannot overflow:
            // `-i <= start < count - i`.
            let k = self.int(-i64::from(i), MTy::I64);
            let lo = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, signed, start.clone(), k, site));
            let ki = self.int(i64::from(i), MTy::I64);
            let hi_bound = self.compute(MTy::I64, Rvalue::Bin(BinOp::Sub, signed, len.clone(), ki.clone(), site));
            let hi = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, signed, start.clone(), hi_bound, site));
            let inside = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, lo, hi, site));
            let (yes, next) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: inside, then: yes, els: next }, yes);
            let index = self.compute(MTy::I64, Rvalue::Bin(BinOp::Add, signed, start.clone(), ki, site));
            if let Some(p) = self.elem_place(list.clone(), index, lanes.elem) {
                self.store(lanes.at(out, i), at(p));
            }
            self.term_to(Terminator::Goto(next), next);
        }
        Val::Mem(out)
    }

    /// Lanes `0..N` of `out` from elements `start..start + N` of `list`,
    /// which the caller checked are all inside it.
    fn load_whole(&mut self, out: Place, lanes: Lanes, list: Operand, start: Operand) {
        let v = self.vec_of(lanes);
        if let Some(first) = self.elem_place(list, start, lanes.elem) {
            if let Some(v) = v {
                self.assign(out.field(0, v), Rvalue::Use(Operand::Copy(Place { ty: v, ..first })));
                return;
            }
            for i in 0..lanes.n {
                let p = Place { offset: first.offset + i * lanes.size, ..first };
                self.store(lanes.at(out, i), at(p));
            }
        }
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
                self.build(|f, i| {
                    let out = f.temp(v.mty);
                    f.store(out, at(v.at(no, i)));
                    let cond = Operand::Copy(lanes.at(m, i));
                    let (take, done) = (f.new_block(), f.new_block());
                    f.term_to(Terminator::Branch { cond, then: take, els: done }, take);
                    f.store(out, at(v.at(yes, i)));
                    f.term_to(Terminator::Goto(done), done);
                    at(out)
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
