// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Strings whose bytes a loop reads one at a time (chapter 27.4).
//!
//! `s.byteAt(i)` first finds where the bytes of `s` are: a string of up to
//! 7 bytes holds them itself, a longer one points to them (chapter 2.3).
//! A parameter or a `let` never changes, so for one that a loop reads this
//! way the answer is found once, where the variable gets its value, and
//! each read is a check of the index and one load.

use std::collections::{HashMap, HashSet};

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Ty};

use super::{FnLower, STRING, Val};
use crate::{Base, BinOp, MTy, Num, Operand, Place, Rvalue, TrapKind};

impl FnLower<'_, '_> {
    /// The strings to read this way: the parameters and `let`s with a
    /// `byteAt` in a loop they are declared outside of.
    pub(super) fn looped_texts(&self) -> HashSet<hir::LocalId> {
        let mut found = HashSet::new();
        if let Some(root) = self.body.root {
            self.text_walk(root, 0, &mut HashMap::new(), &mut found);
        }
        found.retain(|l| {
            let d = self.body.local(*l);
            !d.mutable && !d.boxed && !d.inout && !d.is_self && !self.cells[l.0 as usize]
        });
        found
    }

    /// `depth`: how many loops are around `e`. `depths`: how many are around
    /// each variable met so far; none is around a parameter.
    fn text_walk(
        &self,
        e: ExprId,
        depth: usize,
        depths: &mut HashMap<hir::LocalId, usize>,
        found: &mut HashSet<hir::LocalId>,
    ) {
        if let Some((l, ..)) = self.text_byte(e)
            && depth > depths.get(&l).copied().unwrap_or(0)
        {
            found.insert(l);
        }
        if let ExprKind::Block { stmts, .. } = &self.body.expr(e).kind {
            for s in stmts {
                if let hir::Stmt::Let { local, .. } = s {
                    depths.insert(*local, depth);
                }
            }
        }
        if let ExprKind::ForEach { var, .. } = self.body.expr(e).kind {
            depths.insert(var, depth + 1);
        }
        for child in hir::expr_children(self.body, e) {
            let turns = match self.body.expr(e).kind {
                ExprKind::While { cond, body, .. } => child == cond || child == body,
                ExprKind::ForEach { body, .. } | ExprKind::ForRange { body, .. } => child == body,
                _ => false,
            };
            self.text_walk(child, depth + usize::from(turns), depths, found);
        }
    }

    /// The variable and the index of `s.byteAt(index)`, `s` a String, or of
    /// `s.__byte(index)`, the same byte as an `Int` (true).
    fn text_byte(&self, e: ExprId) -> Option<(hir::LocalId, ExprId, bool)> {
        let ExprKind::Call { func, receiver: Some(r), ref args, .. } = self.body.expr(e).kind else { return None };
        let ExprKind::Local(l) = self.body.expr(r).kind else { return None };
        let [(_, index)] = args.as_slice() else { return None };
        let name = self.l.hir.func(func).name.as_str();
        let whole = name == "String.__byte";
        (self.local_tys[l.0 as usize] == Ty::Str && (whole || name == "String.byteAt")).then_some((l, *index, whole))
    }

    /// Finds the bytes of `l`, which has just got its value.
    pub(super) fn start_text(&mut self, l: hir::LocalId) {
        if !self.texts.contains(&l) {
            return;
        }
        let Some(slot) = self.locals[l.0 as usize] else { return };
        let data = self.str_data(Place::local(slot, MTy::Agg(STRING)));
        let data = self.ptr_local(data);
        self.text_data.insert(l, data);
    }

    /// `s.byteAt(i)` for a string whose bytes are found already.
    pub(super) fn read_text(&mut self, e: ExprId) -> Option<Val> {
        let (l, index, whole) = self.text_byte(e)?;
        let data = *self.text_data.get(&l)?;
        let slot = self.locals[l.0 as usize]?;
        let index = self.expr(index);
        let index = self.op(index, MTy::I64);
        let unsigned = Num::Int { bits: 64, signed: false };
        let len = Operand::Copy(Place::local(slot, MTy::Agg(STRING)).field(self.l.program.ptr_bytes, MTy::I64));
        let site = self.l.program.add_data(Vec::new());
        let ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, unsigned, index, len, site));
        self.fail_unless(ok, TrapKind::IndexOutOfRange);
        let at = self.compute(MTy::Ptr, Rvalue::Offset(Operand::Copy(Place::local(data, MTy::Ptr)), index, 1));
        let at = self.ptr_local(at);
        let byte = Operand::Copy(Place { base: Base::Deref(at), offset: 0, ty: MTy::I8 });
        if whole {
            let (from, to) = (Num::Int { bits: 8, signed: false }, Num::Int { bits: 64, signed: true });
            return Some(Val::Op(self.compute(MTy::I64, Rvalue::Cast { from, to, value: byte, site })));
        }
        Some(Val::Op(self.compute(MTy::I8, Rvalue::Use(byte))))
    }
}
