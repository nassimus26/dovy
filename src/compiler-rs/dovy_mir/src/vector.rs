// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Vectors ([`MTy::Vec`]): the lanes of a `Simd` worked on at once
//! (chapter 27.5).
//!
//! A vector is never a local: it is a view of memory, a place of vector
//! type inside an aggregate or behind a pointer, whose lanes sit side by
//! side. An assignment to such a place reads vectors from places of the
//! same type, or splats a scalar, and works on every lane. LLVM keeps it
//! whole, so a `Simd` held across a loop stays in a vector register; a
//! backend without vectors writes it out lane by lane with [`lanes`].

use crate::{MTy, Operand, Place, Rvalue, Stmt};

/// The lane `i` of a vector place.
fn lane_of(p: Place, i: u32) -> Place {
    let MTy::Vec(lane, _) = p.ty else { return p };
    p.field(i * lane.size(), lane.mty())
}

fn lane_op(o: &Operand, i: u32) -> Operand {
    match *o {
        Operand::Copy(p) if p.ty.is_vec() => Operand::Copy(lane_of(p, i)),
        other => other,
    }
}

/// A vector assignment as one scalar assignment per lane, in lane order;
/// `None` for any other statement.
pub fn lanes(s: &Stmt) -> Option<Vec<Stmt>> {
    let Stmt::Assign(dst, rv) = s else { return None };
    let MTy::Vec(_, n) = dst.ty else { return None };
    Some(
        (0..u32::from(n))
            .map(|i| {
                let rv = match rv {
                    Rvalue::Use(o) | Rvalue::Splat(o) => Rvalue::Use(lane_op(o, i)),
                    Rvalue::Bin(op, num, a, b, site) => Rvalue::Bin(*op, *num, lane_op(a, i), lane_op(b, i), *site),
                    Rvalue::Un(op, num, a, site) => Rvalue::Un(*op, *num, lane_op(a, i), *site),
                    Rvalue::Fma(num, a, b, c) => Rvalue::Fma(*num, lane_op(a, i), lane_op(b, i), lane_op(c, i)),
                    Rvalue::Select(num, a, b, c) => Rvalue::Select(*num, lane_op(a, i), lane_op(b, i), lane_op(c, i)),
                    other => other.clone(),
                };
                Stmt::Assign(lane_of(*dst, i), rv)
            })
            .collect(),
    )
}
