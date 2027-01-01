// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `f16` and `bf16` (25.9): held as 16 bits, and computed in `f32` with
//! one rounding back, so results are the same on every target. No backend
//! sees [`Num::Half`]: every operation on it is written out here, as
//! conversions through the runtime around `f32` arithmetic.

use super::FnLower;
use crate::{BinOp, Callee, Const, MTy, Num, Operand, Place, RuntimeFn, Rvalue, Stmt, Terminator, TrapKind, UnOp};

const F32: Num = Num::Float { bits: 32 };
const F64: Num = Num::Float { bits: 64 };
const BITS: Num = Num::Int { bits: 16, signed: false };

/// Whether `rv` computes on a half, and so needs [`FnLower::assign_half`].
pub(super) fn on_half(rv: &Rvalue) -> bool {
    match rv {
        Rvalue::Bin(_, n, ..) | Rvalue::Un(_, n, ..) | Rvalue::Fma(n, ..) => matches!(n, Num::Half { .. }),
        Rvalue::Cast { from, to, .. } => matches!(from, Num::Half { .. }) || matches!(to, Num::Half { .. }),
        Rvalue::Use(_) | Rvalue::Splat(_) | Rvalue::Offset(..) | Rvalue::Select(..) => false,
    }
}

impl FnLower<'_, '_> {
    /// Store `rv`, an operation on halves, into `dst`.
    pub(super) fn assign_half(&mut self, dst: Place, rv: Rvalue) {
        match rv {
            Rvalue::Bin(op, Num::Half { brain }, a, b, site) => {
                let (wa, wb) = (self.half_widen(a, brain), self.half_widen(b, brain));
                if op.is_comparison() {
                    self.assign(dst, Rvalue::Bin(op, F32, wa, wb, site));
                    return;
                }
                let r = self.temp(MTy::F32);
                if op == BinOp::Rem {
                    self.push(Stmt::Call {
                        dest: Some(r),
                        callee: Callee::Runtime(RuntimeFn::RemF32),
                        args: vec![wa, wb],
                    });
                } else {
                    self.assign(r, Rvalue::Bin(op, F32, wa, wb, site));
                }
                self.half_narrow(dst, Operand::Copy(r), F32, brain);
            }
            // In `f32`, rounded once: the `f32` root of a half is exact
            // enough that rounding it gives the correctly rounded half.
            Rvalue::Un(UnOp::Sqrt, Num::Half { brain }, a, site) => {
                let w = self.half_widen(a, brain);
                let r = self.compute(MTy::F32, Rvalue::Un(UnOp::Sqrt, F32, w, site));
                self.half_narrow(dst, r, F32, brain);
            }
            // The sign bit alone, as IEEE 754 negation is.
            Rvalue::Un(UnOp::Neg, Num::Half { .. }, a, site) => {
                let sign = Operand::Const(Const::Int(0x8000, MTy::I16));
                self.assign(dst, Rvalue::Bin(BinOp::Xor, BITS, a, sign, site));
            }
            Rvalue::Cast { from: Num::Half { brain }, to, value, site } => {
                let w = self.half_widen(value, brain);
                match to {
                    Num::Float { bits: 32 } => self.assign(dst, Rvalue::Use(w)),
                    Num::Half { brain: to } => self.half_cast(dst, w, F32, to, site),
                    to => self.assign(dst, Rvalue::Cast { from: F32, to, value: w, site }),
                }
            }
            Rvalue::Cast { from, to: Num::Half { brain }, value, site } => {
                // From a double, rounded once; integers and `f32` become
                // one exactly, but for integers beyond 2^53.
                let wide = match from {
                    Num::Float { bits: 64 } => value,
                    _ => self.compute(MTy::F64, Rvalue::Cast { from, to: F64, value, site }),
                };
                self.half_cast(dst, wide, F64, brain, site);
            }
            rv => unreachable!("not an operation on halves: {rv:?}"),
        }
    }

    /// The `f32` value of the half `h`.
    fn half_widen(&mut self, h: Operand, brain: bool) -> Operand {
        let rt = if brain { RuntimeFn::Bf16ToF32 } else { RuntimeFn::F16ToF32 };
        let out = self.temp(MTy::F32);
        self.push(Stmt::Call { dest: Some(out), callee: Callee::Runtime(rt), args: vec![h] });
        Operand::Copy(out)
    }

    /// Round `x` (an `f32` or `f64`, as `num` says) to a half in `dst`.
    fn half_narrow(&mut self, dst: Place, x: Operand, num: Num, brain: bool) {
        let rt = match (num, brain) {
            (Num::Float { bits: 32 }, false) => RuntimeFn::F32ToF16,
            (Num::Float { bits: 32 }, true) => RuntimeFn::F32ToBf16,
            (_, false) => RuntimeFn::F64ToF16,
            (_, true) => RuntimeFn::F64ToBf16,
        };
        self.push(Stmt::Call { dest: Some(dst), callee: Callee::Runtime(rt), args: vec![x] });
    }

    /// A conversion to a half: rounds to nearest even, and fails when a
    /// finite `x` is too large for it, as conversions to `f32` do.
    fn half_cast(&mut self, dst: Place, x: Operand, num: Num, brain: bool, site: crate::Site) {
        let h = self.temp(MTy::I16);
        self.half_narrow(h, x, num, brain);
        let infinity = if brain { 0x7F80 } else { 0x7C00 };
        let magnitude =
            self.compute(MTy::I16, Rvalue::Bin(BinOp::And, BITS, Operand::Copy(h), self.int(0x7FFF, MTy::I16), site));
        let is_inf = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, BITS, magnitude, self.int(infinity, MTy::I16), site));
        let (inf, ninf) = match num {
            Num::Float { bits: 32 } => (Const::F32(f32::INFINITY), Const::F32(f32::NEG_INFINITY)),
            _ => (Const::F64(f64::INFINITY), Const::F64(f64::NEG_INFINITY)),
        };
        let below = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, x, Operand::Const(inf), site));
        let above = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, num, x, Operand::Const(ninf), site));
        let byte = Num::Int { bits: 8, signed: false };
        let finite = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, below, above, site));
        let over = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, is_inf, finite, site));
        let (bad, ok) = (self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: over, then: bad, els: ok }, bad);
        self.term_to(Terminator::Trap { kind: TrapKind::LossyConversion, site }, ok);
        self.assign(dst, Rvalue::Use(Operand::Copy(h)));
    }
}
