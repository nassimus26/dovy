// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lists that start empty at each turn of a loop (chapter 27.4).
//!
//! ```text
//! for m in motions {
//!     var seen: List<Int> = []
//!     walk(m, &seen)
//! }
//! ```
//!
//! Each turn makes a list, lets it grow and gives its block back. The next
//! turn asks for the same again, so the loop keeps the block instead: at
//! the end of a turn the list is emptied, as `clear()` does, and waits in a
//! variable of the loop, from which the next turn takes it. The block goes
//! back when the loop ends, however it ends.
//!
//! Nothing can tell the difference. A block that something else still holds
//! is let go of as before, which is tested, and the elements hold no
//! reference, so that emptying the list runs nothing. A block of more than
//! [`MOST`] bytes is given back too: a turn that needed much memory does not
//! keep it from the others.
//!
//! The same is done for the lists in a value, such as the columns of an
//! `@Soa` type. The compiler written in Dovy has the same
//! (`src/compiler/src/lower/rooms.dovy`).

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Stmt as HStmt, Ty};

use super::rc::at;
use super::{Filled, FnLower, Val};
use crate::{
    Base, BinOp, Callee, LIST_CAP, LIST_LEN, LIST_UNIQUE_MASK, LocalId, MTy, Num, Operand, Place, Rvalue, Stmt,
    Terminator,
};

/// The bytes of elements that a block kept for the next turn has room for,
/// at most.
const MOST: i64 = 64 * 1024;

/// A list of a variable, and the variable of the loop that has its block
/// between two turns.
#[derive(Clone, Copy)]
pub(super) struct Room {
    /// Where the list is in the variable.
    offset: u32,
    ty: Ty,
    kept: LocalId,
}

impl FnLower<'_, '_> {
    /// Before a loop with this `body`: a variable for each list that starts
    /// empty at each turn. Whether there is one: then `close_rooms` follows
    /// the loop.
    pub(super) fn open_rooms(&mut self, body: ExprId) -> bool {
        if self.l.program.ptr_bytes != 8 {
            return false;
        }
        let whole: &hir::Body = self.body;
        let ExprKind::Block { stmts, .. } = &whole.expr(body).kind else { return false };
        let mut opened = false;
        for s in stmts {
            let HStmt::Let { local, init: Some(init) } = *s else { continue };
            let def = whole.local(local);
            let ty = self.local_tys[local.0 as usize];
            let Some(l) = self.locals[local.0 as usize] else { continue };
            if !def.mutable || def.boxed || self.cells[local.0 as usize] || self.borrowed.contains(&local) {
                continue;
            }
            let mut lists = Vec::new();
            if !self.starts_empty(whole, init, ty, 0, &mut lists) || lists.is_empty() || !self.stays_in_turn(local) {
                continue;
            }
            if !opened {
                self.open_scope();
                opened = true;
            }
            let mut rooms = Vec::with_capacity(lists.len());
            for (offset, ty) in lists {
                let kept = self.new_local(MTy::Ptr);
                let none = self.empty_list();
                self.assign(Place::local(kept, MTy::Ptr), Rvalue::Use(none));
                self.add_var(kept, ty);
                rooms.push(Room { offset, ty, kept });
            }
            self.rooms.insert(l, rooms);
        }
        opened
    }

    /// After the loop: its blocks go back.
    pub(super) fn close_rooms(&mut self) {
        self.close_scope(Val::None, Ty::Unit);
    }

    /// Whether `e`, an expression of `body` that gives a `ty`, makes a value
    /// whose references are all to empty lists. Where those are whose
    /// elements hold no reference, from `offset` on, is added to `lists`. The default of a
    /// parameter, a body of its own, gives its arguments to nothing.
    fn starts_empty(&mut self, body: &hir::Body, e: ExprId, ty: Ty, offset: u32, lists: &mut Vec<(u32, Ty)>) -> bool {
        if !self.l.managed(ty) {
            return true;
        }
        match &body.expr(e).kind {
            ExprKind::Block { stmts, tail: Some(tail) } if stmts.is_empty() => {
                self.starts_empty(body, *tail, ty, offset, lists)
            }
            ExprKind::ListLit(elems) if elems.is_empty() => self.empty_list_of(ty, offset, lists),
            ExprKind::Call { func, receiver: None, args, defaults, .. } => {
                let is_value = |a: hir::AdtId| self.l.hir.adt(a).kind == hir::AdtKind::Value;
                if !self.l.tys.adt_of(ty).is_some_and(|(a, _)| is_value(a)) {
                    return false;
                }
                let Some((_, slots)) = self.l.plain_ctor(*func, ty) else { return false };
                if !std::ptr::eq(body, self.body) && !args.is_empty() {
                    return false;
                }
                let hir = self.l.hir;
                slots.into_iter().enumerate().all(|(i, slot)| {
                    let fty = self.l.field_ty(ty, i);
                    if !self.l.managed(fty) {
                        return true;
                    }
                    let Some((at, _)) = self.l.field(ty, i) else { return false };
                    match slot {
                        Filled::Empty => self.empty_list_of(fty, offset + at, lists),
                        Filled::Lit(_) => false,
                        Filled::Param(p) => {
                            if let Some((_, arg)) = args.iter().find(|(q, _)| *q == p) {
                                return self.starts_empty(body, *arg, fty, offset + at, lists);
                            }
                            let given = hir.func(*func).params[p].default.filter(|_| defaults.contains(&p));
                            given.and_then(|f| hir.func(f).body.as_ref()).is_some_and(|b| {
                                b.root.is_some_and(|root| self.starts_empty(b, root, fty, offset + at, lists))
                            })
                        }
                    }
                })
            }
            _ => false,
        }
    }

    /// Whether `ty` is a list, which is added to `lists` when its elements
    /// take space and hold no reference.
    fn empty_list_of(&mut self, ty: Ty, offset: u32, lists: &mut Vec<(u32, Ty)>) -> bool {
        let Some(elem) = self.l.list_elem(ty) else { return false };
        if !self.l.managed(elem) && self.l.mty(elem).is_some_and(|m| self.l.program.size_of(m) > 0) {
            lists.push((offset, ty));
        }
        true
    }

    /// Whether the variable `x` is only worked on: read, changed by its
    /// members, or lent to a function. One that is stored or given back
    /// moves there without a count when its turn ends, which is left so.
    fn stays_in_turn(&mut self, x: hir::LocalId) -> bool {
        let body: &hir::Body = self.body;
        let hir = self.l.hir;
        let (mut found, mut lent) = (0, 0);
        for (i, e) in body.exprs.iter().enumerate() {
            found += usize::from(self.holds_part(ExprId(i as u32), x));
            match &e.kind {
                ExprKind::Field { base, .. } => lent += usize::from(self.holds_part(*base, x)),
                ExprKind::ForEach { list, .. } => lent += usize::from(self.holds_part(*list, x)),
                ExprKind::Call { func, receiver, args, .. } => {
                    let def = hir.func(*func);
                    let keeps = matches!(def.kind, FuncKind::Ctor { .. })
                        || (def.span.file == hir.prelude_file && matches!(def.kind, FuncKind::Method { .. }));
                    lent += receiver.map_or(0, |r| usize::from(self.holds_part(r, x)));
                    for (p, a) in args {
                        let inout = def.params.get(*p).is_some_and(|q| q.inout);
                        lent += usize::from((inout || !keeps) && self.holds_part(*a, x));
                    }
                }
                _ => {}
            }
        }
        found == lent
    }

    /// Whether `e` is the variable `x` or a field of it, and holds a
    /// reference.
    fn holds_part(&mut self, e: ExprId, x: hir::LocalId) -> bool {
        let mut root = e;
        while let ExprKind::Field { base, .. } = self.body.expr(root).kind {
            root = base;
        }
        matches!(self.body.expr(root).kind, ExprKind::Local(l) if l == x) && {
            let ty = self.ty(e);
            self.l.managed(ty)
        }
    }

    /// The value of `init` for the variable `l`, whose lists take the blocks
    /// that the turn before left. `None` when it has no such lists.
    pub(super) fn build_from_rooms(&mut self, l: LocalId, init: ExprId, ty: Ty) -> Option<Val> {
        let rooms = self.rooms.get(&l).cloned()?;
        Some(self.with_rooms(self.body, init, ty, 0, &rooms))
    }

    /// What `starts_empty` went through, made of `rooms`.
    fn with_rooms(&mut self, body: &hir::Body, e: ExprId, ty: Ty, offset: u32, rooms: &[Room]) -> Val {
        match &body.expr(e).kind {
            ExprKind::Block { tail: Some(tail), .. } => self.with_rooms(body, *tail, ty, offset, rooms),
            ExprKind::Call { func, args, targs, .. } => {
                let hir = self.l.hir;
                let (_, slots) = self.l.plain_ctor(*func, ty).expect("a plain constructor");
                let mut given = vec![None; hir.func(*func).params.len()];
                for (p, arg) in args {
                    let i = slots.iter().position(|s| matches!(s, Filled::Param(q) if q == p));
                    let i = i.expect("each parameter is a field");
                    let fty = self.l.field_ty(ty, i);
                    given[*p] = Some(if self.l.managed(fty) {
                        let at = self.l.field(ty, i).expect("a list takes space").0;
                        self.with_rooms(body, *arg, fty, offset + at, rooms)
                    } else {
                        let v = self.expr(*arg);
                        self.snapshot(v)
                    });
                }
                let mut vals = Vec::with_capacity(slots.len());
                for (i, slot) in slots.into_iter().enumerate() {
                    let fty = self.l.field_ty(ty, i);
                    let at = self.l.field(ty, i).map_or(0, |f| f.0);
                    vals.push(match slot {
                        Filled::Empty => self.room_at(rooms, offset + at, fty),
                        Filled::Lit(lit) => self.lit(lit, fty),
                        Filled::Param(p) if given[p].is_some() => given[p].expect("given"),
                        Filled::Param(p) => {
                            let thunk = hir.func(*func).params[p].default.expect("a default");
                            if self.l.managed(fty) {
                                let b = hir.func(thunk).body.as_ref().expect("a default has a body");
                                self.with_rooms(b, b.root.expect("a default has a value"), fty, offset + at, rooms)
                            } else {
                                let n = hir.func(thunk).generics.len();
                                let targs: Vec<Ty> = targs.iter().map(|t| self.l.tys.subst(*t, &self.subst)).collect();
                                let targs = (0..n).map(|i| targs.get(i).copied().unwrap_or(Ty::Unit)).collect();
                                self.call(thunk, targs, None, &[], &[], fty)
                            }
                        }
                    });
                }
                self.new_value(ty, vals)
            }
            _ => self.room_at(rooms, offset, ty),
        }
    }

    /// The block kept for the list at `offset`, moved out; an empty list of
    /// the type `ty` when none is.
    fn room_at(&mut self, rooms: &[Room], offset: u32, ty: Ty) -> Val {
        let Some(&r) = rooms.iter().find(|r| r.offset == offset) else { return self.list_lit(&[], ty) };
        let kept = Place::local(r.kept, MTy::Ptr);
        let t = self.temp(MTy::Ptr);
        self.assign(t, Rvalue::Use(Operand::Copy(kept)));
        self.zero(kept);
        self.own(Val::Op(Operand::Copy(t)), r.ty)
    }

    /// A turn ends with the variable `l`, which leaves its blocks to the
    /// next one and is then released as any is.
    pub(super) fn leave_rooms(&mut self, l: LocalId) {
        if self.in_handler {
            return;
        }
        let Some(rooms) = self.rooms.get(&l).cloned() else { return };
        let hir = self.l.hir;
        let leave = hir.funcs.iter().position(|f| f.name == "List.__leaveTo" && f.span.file == hir.prelude_file);
        let leave = hir::FuncId(leave.expect("the prelude declares `List.__leaveTo`") as u32);
        let var = Place::local(l, self.func.locals[l.0 as usize]);
        for r in rooms {
            let elem = self.l.list_elem(r.ty).expect("a list");
            let callee = Callee::Func(self.l.func_id(leave, vec![elem]));
            let kept = Place::local(r.kept, MTy::Ptr);
            let args = vec![Operand::Addr(list_at(var, r)), Operand::Addr(kept)];
            self.push(Stmt::Call { dest: None, callee, args });
        }
    }

    /// The body of `list.__leaveTo(&next)`, for the list and the next one at
    /// these places.
    pub(super) fn leave_room(&mut self, list: Place, next: Place, lt: Ty) {
        self.func.inline = crate::Inline::Always;
        let elem = self.l.list_elem(lt).expect("a list");
        let size = self.l.mty(elem).map_or(1, |m| self.l.program.size_of(m)).max(1);
        let plain = self.l.program.ptr_bytes == 8 && self.l.retain_elems_fn(lt).is_none();
        let unsigned = Num::Int { bits: 64, signed: false };
        let site = self.l.program.add_data(Vec::new());
        // `next` is null, as `room_at` left it: nothing to give back.
        self.release(at(next), lt);
        self.zero(next);
        let block = self.ptr_local(Operand::Copy(list));
        let word = |offset| Place { base: Base::Deref(block), offset, ty: MTy::I64 };
        let (check, fits, keep, drop, join) =
            (self.new_block(), self.new_block(), self.new_block(), self.new_block(), self.new_block());
        let null = self.int(0, MTy::Ptr);
        let num = self.l.ptr_num();
        let there = Rvalue::Bin(BinOp::Ne, num, Operand::Copy(Place::local(block, MTy::Ptr)), null, site);
        let there = if plain { self.compute(MTy::I8, there) } else { self.int(0, MTy::I8) };
        self.term_to(Terminator::Branch { cond: there, then: check, els: drop }, check);
        let mask = self.int(LIST_UNIQUE_MASK as i64, MTy::I64);
        let count = self.compute(MTy::I64, Rvalue::Bin(BinOp::And, unsigned, Operand::Copy(word(0)), mask, site));
        let one = self.int(1, MTy::I64);
        let alone = self.compute(MTy::I8, Rvalue::Bin(BinOp::Eq, unsigned, count, one, site));
        self.term_to(Terminator::Branch { cond: alone, then: fits, els: drop }, fits);
        let most = self.int(MOST / i64::from(size), MTy::I64);
        let small = Rvalue::Bin(BinOp::Le, unsigned, Operand::Copy(word(LIST_CAP)), most, site);
        let small = self.compute(MTy::I8, small);
        self.term_to(Terminator::Branch { cond: small, then: keep, els: drop }, keep);
        let zero = self.int(0, MTy::I64);
        self.assign(word(LIST_LEN), Rvalue::Use(zero));
        self.assign(next, Rvalue::Use(Operand::Copy(list)));
        self.zero(list);
        self.term_to(Terminator::Goto(join), drop);
        // An empty block, not null: a loop that adds to the list then has
        // no null to look for.
        self.release(at(list), lt);
        self.zero(list);
        let none = self.empty_list();
        self.assign(next, Rvalue::Use(none));
        self.term_to(Terminator::Goto(join), join);
    }
}

fn list_at(var: Place, r: Room) -> Place {
    Place { offset: var.offset + r.offset, ty: MTy::Ptr, ..var }
}
