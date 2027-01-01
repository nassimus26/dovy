// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `/` and `%` of a sum by a positive constant in a clause (chapter 32.1),
//! `(a + b) % 2 == 0`: a number of its own, which is made from the names of
//! the clause in exact integers.

use dovy_syntax::SyntaxNode;

use super::{Asks, HELP, Named, Reader, Refused, Sum};
use crate::check::known::Linear;
use crate::{BinOp, IntTy, Ty};

/// What a sum is divided by: the sum is over the places of its clause, the
/// ones before it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Divided {
    pub sum: Linear,
    pub op: BinOp,
    pub by: i64,
}

/// The place of the first of them while a clause is read, when what it
/// names is not all known.
const WHILE_READ: usize = 1 << 20;

/// The place of the first of them in a clause that names `named` places,
/// each with a second one for the rank from below of a float.
pub(crate) fn first_sum(named: usize) -> usize {
    2 * named
}

/// `sum`, once the clause is known to name `named` places.
pub(super) fn placed(sum: &mut Linear, named: usize) {
    for t in sum.terms.iter_mut().filter(|t| t.0 >= WHILE_READ) {
        t.0 = t.0 - WHILE_READ + first_sum(named);
    }
}

impl Reader<'_> {
    pub(super) fn divided_sum(&mut self, node: &SyntaxNode, sum: Linear, by: i64, op: BinOp) -> Result<Sum, Refused> {
        let (low, high) = self.ends(&sum);
        if op == BinOp::Div && (low / i128::from(by) < IntTy::I64.min() || high / i128::from(by) > IntTy::I64.max()) {
            let what = "the result of this division may not fit an `Int`";
            return Err((node.text_range(), what.into(), HELP.into()));
        }
        let one = Divided { sum, op, by };
        let at = self.sums.iter().position(|s| *s == one).unwrap_or_else(|| {
            self.sums.push(one);
            self.sums.len() - 1
        });
        Ok(Sum { sum: Linear::place(WHILE_READ + at), size: 1 })
    }

    /// The least and the greatest value the types allow `sum`.
    fn ends(&self, sum: &Linear) -> (i128, i128) {
        let (mut low, mut high) = (sum.k, sum.k);
        for &(p, c) in &sum.terms {
            let (a, b) = match p.checked_sub(WHILE_READ) {
                Some(at) => match &self.sums[at] {
                    Divided { op: BinOp::Rem, by, .. } => (1 - i128::from(*by), i128::from(*by) - 1),
                    _ => (IntTy::I64.min(), IntTy::I64.max()),
                },
                None => match self.named[p] {
                    Named { asks: Asks::Count, .. } => (0, IntTy::I64.max()),
                    Named { ty: Ty::Int(t), .. } => (t.min(), t.max()),
                    _ => (IntTy::I64.min(), IntTy::I64.max()),
                },
            };
            let c = i128::from(c);
            low += if c > 0 { c * a } else { c * b };
            high += if c > 0 { c * b } else { c * a };
        }
        (low, high)
    }
}
