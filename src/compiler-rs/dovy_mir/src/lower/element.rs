// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Changing one field of an element where it is (chapter 27.4).
//!
//! `tasks[i].waiting = true` and `tasks[i].sent += 1`, with elements that
//! are values, mean: read the element, change the copy, store it again, as
//! `var t = tasks[i]`, `t.queue.add(x)`, `tasks[i] = t` says in full. The
//! copy counts every reference that the element holds, and a list in it
//! would be copied to be changed. When the change neither runs code of the program nor stops
//! halfway, only the field is written, in the list's own block. The same
//! goes for an element of a row, `rows[i][j].seen = true`, and for several
//! changes in a row, of which only the first may fail.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Stmt as HStmt, Ty};

use super::FnLower;
use crate::{MTy, Operand, Rvalue};

/// An element taken from a list, changed and stored again.
pub(super) struct Change<'a> {
    /// The read `xs[i]`, or `rows[i][j]`.
    read: ExprId,
    /// The variable that has the element meanwhile.
    local: hir::LocalId,
    steps: &'a [HStmt],
}

impl Change<'_> {
    /// How many statements it is: the read, the changes and the store.
    pub(super) fn count(&self) -> usize {
        self.steps.len() + 2
    }
}

impl<'a> FnLower<'_, 'a> {
    /// `var t = xs[i]`, changes of `t` and `xs[i] = t`, at the start of
    /// `stmts`, when neither the rest nor `tail`, which ends the block,
    /// names `t`.
    pub(super) fn element_change(&mut self, stmts: &'a [HStmt], tail: Option<ExprId>) -> Option<Change<'a>> {
        let [HStmt::Let { local, init: Some(read) }, after @ ..] = stmts else { return None };
        let (local, read) = (*local, *read);
        let (list, index) = self.list_get(read)?;
        let is_store = |s: &HStmt| match s {
            HStmt::Expr(e) => self.map_call(*e, "List.set").is_some_and(|(_, args)| {
                args.iter().any(|(p, v)| *p == 1 && matches!(self.body.expr(*v).kind, ExprKind::Local(l) if l == local))
            }),
            _ => false,
        };
        // The changes end at the first statement that is none of `t`, so
        // that a long run of reads is not gone through once for each.
        let changes = |s: &HStmt| match s {
            HStmt::Assign { target, .. } | HStmt::CompoundAssign { target, .. } => self.part_of(*target, local),
            HStmt::Expr(e) | HStmt::Let { init: Some(e), .. } => match self.body.expr(*e).kind {
                ExprKind::Call { receiver: Some(r), .. } => self.part_of(r, local),
                _ => false,
            },
            HStmt::Use { .. } | HStmt::Let { init: None, .. } => false,
        };
        let last = after.iter().take_while(|s| changes(s)).count();
        if last == 0 || !after.get(last).is_some_and(is_store) {
            return None;
        }
        let (steps, rest) = (&after[..last], &after[last + 1..]);
        let HStmt::Expr(store) = after[last] else { return None };
        let (to, args) = self.map_call(store, "List.set")?;
        let again = args.iter().find(|(i, _)| *i == 0).map(|(_, e)| *e)?;
        let ty = self.local_tys[local.0 as usize];
        let value = self.l.tys.adt_of(ty).is_some_and(|(a, _)| self.l.hir.adt(a).kind == hir::AdtKind::Value);
        if !value
            || !self.same_row(list, to)
            || !self.same_index(index, again)
            || self.body.local(local).boxed
            || self.cells[local.0 as usize]
            || self.borrowed.contains(&local)
            || !self.l.mty(ty).is_some_and(|m| m.is_agg())
        {
            return None;
        }
        let root = self.path_root(self.rows_of(list))?;
        if !self.changes_once(&steps[0], local, list, root)
            || !steps[1..].iter().all(|s| self.changes_surely(s, local, root))
            || !rest.iter().all(|s| self.unnamed_in(s, local))
            || !tail.is_none_or(|e| self.unnamed(e, local))
        {
            return None;
        }
        Some(Change { read, local, steps })
    }

    /// The list that `e` is, or is a row of: `rows` for `rows[i][j]`.
    fn rows_of(&self, mut e: ExprId) -> ExprId {
        while let Some((list, _)) = self.list_get(e) {
            e = list;
        }
        e
    }

    /// Whether `a` and `b`, two readings of one written list, are the same
    /// path or the same row of one.
    fn same_row(&self, a: ExprId, b: ExprId) -> bool {
        match (self.list_get(a), self.list_get(b)) {
            (Some((a, i)), Some((b, j))) => self.same_row(a, b) && self.same_index(i, j),
            (None, None) => self.same_path(a, b),
            _ => false,
        }
    }

    /// Whether `a` and `b`, two readings of one written index, are the same
    /// variables, numbers and operators.
    fn same_index(&self, a: ExprId, b: ExprId) -> bool {
        match (&self.body.expr(a).kind, &self.body.expr(b).kind) {
            (ExprKind::Binary(o, a, c), ExprKind::Binary(p, b, d)) => {
                o == p && self.same_index(*a, *b) && self.same_index(*c, *d)
            }
            (ExprKind::Unary(o, a), ExprKind::Unary(p, b)) => o == p && self.same_index(*a, *b),
            _ => self.same_path(a, b),
        }
    }

    /// Whether `s` changes a field of `t`, an element of `list`, as its
    /// last act, after computing what it needs, and what it lets go of runs
    /// no code of the program. The path to `list` starts at `root`.
    fn changes_once(&mut self, s: &'a HStmt, t: hir::LocalId, list: ExprId, root: hir::LocalId) -> bool {
        match s {
            HStmt::Assign { target, value } | HStmt::CompoundAssign { target, value, .. } => {
                let ty = self.ty(*target);
                self.part_of(*target, t) && self.l.ends_quietly(ty, 0) && self.comes_first(*value, t, list, root)
            }
            HStmt::Expr(e) | HStmt::Let { init: Some(e), .. } => {
                let body: &'a hir::Body = self.body;
                let ExprKind::Call { receiver: Some(r), args, .. } = &body.expr(*e).kind else { return false };
                let ty = self.ty(*r);
                self.part_of(*r, t)
                    && self.changes_quietly(*e, ty)
                    && args.iter().all(|(_, a)| self.comes_first(*a, t, list, root))
            }
            HStmt::Use { .. } | HStmt::Let { init: None, .. } => false,
        }
    }

    /// Whether `s`, which follows a change of `t`, changes it too and
    /// cannot fail: the list would be left with half of the changes.
    fn changes_surely(&mut self, s: &'a HStmt, t: hir::LocalId, root: hir::LocalId) -> bool {
        match s {
            HStmt::Assign { target, value } | HStmt::CompoundAssign { target, value, .. } => {
                let ty = self.ty(*target);
                let sure = matches!(s, HStmt::Assign { .. }) || matches!(ty, Ty::Float(_)) || self.proved(*target);
                sure && self.part_of(*target, t)
                    && self.l.ends_quietly(ty, 0)
                    && self.holds_steady(*value)
                    && self.unnamed(*value, root)
            }
            HStmt::Expr(e) => {
                let body: &'a hir::Body = self.body;
                let ExprKind::Call { receiver: Some(r), args, .. } = &body.expr(*e).kind else { return false };
                let ty = self.ty(*r);
                self.part_of(*r, t)
                    && self.adds(*e, ty)
                    && args.iter().all(|(_, a)| self.holds_steady(*a) && self.unnamed(*a, root))
            }
            HStmt::Use { .. } | HStmt::Let { .. } => false,
        }
    }

    /// Whether `e` can be computed before the element is changed where it
    /// is: it changes nothing that the element is found through. When it
    /// reads `t`, it does so in the list, and keeps no part of it.
    fn comes_first(&mut self, e: ExprId, t: hir::LocalId, list: ExprId, root: hir::LocalId) -> bool {
        if self.unnamed(e, t) {
            return self.made_quietly(e) || (self.out_of_reach(list) && self.only_read_in(e, root));
        }
        let ty = self.ty(e);
        !self.may_write(e) && !self.l.managed(ty) && self.unnamed(e, root)
    }

    /// Whether evaluating `e` changes nothing: a value may be made too.
    fn made_quietly(&mut self, e: ExprId) -> bool {
        let body: &'a hir::Body = self.body;
        if let ExprKind::Call { func, receiver: None, args, defaults, targs } = &body.expr(e).kind
            && matches!(self.l.hir.func(*func).kind, hir::FuncKind::Ctor { .. })
        {
            let targs: Vec<Ty> = targs.iter().map(|t| self.l.tys.subst(*t, &self.subst)).collect();
            return defaults.is_empty()
                && !body.direct.contains(&e)
                && self.l.closed(*func, &targs)
                && args.iter().all(|(_, a)| self.made_quietly(*a));
        }
        !self.may_write(e)
    }

    /// Whether no function that is called can reach `list`, but through
    /// what it is given: a variable of this function has it.
    fn out_of_reach(&self, list: ExprId) -> bool {
        let mut e = self.rows_of(list);
        while let ExprKind::Field { base, .. } = self.body.expr(e).kind {
            if !self.in_value(base) {
                return false;
            }
            e = base;
        }
        matches!(self.body.expr(e).kind, ExprKind::Local(l) if {
            let def = self.body.local(l);
            !def.inout && !def.is_self
        })
    }

    /// Whether all that `e` does with the list in the variable `root` is to
    /// read its elements and its count.
    fn only_read_in(&self, e: ExprId, root: hir::LocalId) -> bool {
        let wrote = std::cell::Cell::new(false);
        let ok = |f: &hir::FuncDef, _: &[(usize, ExprId)]| super::inplace::in_place(self.l.hir, f, &wrote);
        hir::uses::only(self.l.hir, self.body, e, root, false, &ok) && !wrote.get()
    }

    /// Whether `e` cannot fail, and only computes with numbers or names a
    /// variable or a field.
    fn holds_steady(&self, e: ExprId) -> bool {
        match self.body.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => true,
            ExprKind::Field { base, .. } => self.holds_steady(base),
            ExprKind::Unary(op, a) => (op != hir::UnOp::Neg || self.never_fails(e)) && self.holds_steady(a),
            ExprKind::Binary(op, a, b) => {
                use hir::BinOp::{Eq, Ge, Gt, Le, Lt, Ne};
                let numbers = matches!(self.ty(a), Ty::Int(_) | Ty::Float(_));
                numbers
                    && (matches!(op, Eq | Ne | Lt | Le | Gt | Ge) || self.never_fails(e))
                    && self.holds_steady(a)
                    && self.holds_steady(b)
            }
            ExprKind::Logic(_, a, b) => self.holds_steady(a) && self.holds_steady(b),
            _ => false,
        }
    }

    /// Whether the operator `e` cannot fail.
    fn never_fails(&self, e: ExprId) -> bool {
        matches!(self.ty(e), Ty::Float(_)) || self.proved(e)
    }

    fn in_value(&self, e: ExprId) -> bool {
        self.l.tys.adt_of(self.ty(e)).is_some_and(|(a, _)| self.l.hir.adt(a).kind == hir::AdtKind::Value)
    }

    /// Whether `e` is a field of `t`, or of a value in it.
    fn part_of(&self, e: ExprId, t: hir::LocalId) -> bool {
        let ExprKind::Field { base, .. } = self.body.expr(e).kind else { return false };
        self.in_value(base)
            && (matches!(self.body.expr(base).kind, ExprKind::Local(l) if l == t) || self.part_of(base, t))
    }

    fn unnamed(&self, e: ExprId, t: hir::LocalId) -> bool {
        hir::uses::only(self.l.hir, self.body, e, t, false, &|_, _| false)
    }

    fn unnamed_in(&self, s: &HStmt, t: hir::LocalId) -> bool {
        match *s {
            HStmt::Let { init, .. } => init.is_none_or(|e| self.unnamed(e, t)),
            HStmt::Use { init, .. } => self.unnamed(init, t),
            HStmt::Expr(e) => self.unnamed(e, t),
            HStmt::Assign { target, value } | HStmt::CompoundAssign { target, value, .. } => {
                self.unnamed(target, t) && self.unnamed(value, t)
            }
        }
    }

    /// Whether the call `e` on a collection of type `ty` changes it at
    /// once, or fails before it does, and runs no code of the program.
    fn changes_quietly(&mut self, e: ExprId, ty: Ty) -> bool {
        self.adds(e, ty)
            || (["List.set", "List.removeLast", "List.clear"].iter().any(|name| self.map_call(e, name).is_some())
                && self.l.ends_quietly(ty, 0))
    }

    /// Whether `e` reads a field whose list nothing else refers to.
    pub(super) fn field_alone(&mut self, e: ExprId) -> bool {
        let hir = self.l.hir;
        let ExprKind::Field { base, index } = self.body.expr(e).kind else { return false };
        let Some((adt, _)) = hir.adt_of(self.body.expr(base).ty) else { return false };
        if self.l.shared_lists || self.l.session.is_some() || crate::patched_build() {
            return false;
        }
        self.l.alone.get_or_insert_with(|| super::alone::find(hir)).fields.contains(&(adt, index))
    }

    /// The change `c`, made in the block of the list.
    pub(super) fn change_element(&mut self, c: &Change<'a>) {
        let outer = self.loc;
        // The reads of the rows and of the element, from the first on.
        let mut reads = vec![c.read];
        while let Some((list, _)) = self.list_get(reads[reads.len() - 1]) {
            if self.list_get(list).is_none() {
                break;
            }
            reads.push(list);
        }
        reads.reverse();
        let body: &'a hir::Body = self.body;
        let whole = self.rows_of(c.read);
        // The row found so far, and where in each list the next one is.
        let mut row: Option<Operand> = None;
        let mut at = Vec::new();
        for &read in &reads {
            let (list, index) = self.list_get(read).expect("a read of a list");
            self.loc = self.l.loc(body.expr(read).span);
            let index = self.expr(index);
            let index = self.snapshot(index);
            let index = self.arg(index, MTy::I64);
            let inner = read != c.read;
            if inner || row.is_some() || !self.proved(read) {
                let block = match row {
                    Some(block) => block,
                    None => {
                        let list = self.expr(list);
                        self.op(list, MTy::Ptr)
                    }
                };
                if !self.proved(read) {
                    self.check_index(block, index);
                }
                if inner {
                    let ty = self.ty(read);
                    let place = self.elem_place(block, index, ty).expect("lists take space");
                    row = Some(self.compute(MTy::Ptr, Rvalue::Use(Operand::Copy(place))));
                }
            }
            at.push(index);
        }
        self.loc = outer;
        // What the first change needs comes first: it may fail, or keep the
        // list, whose block is then no longer the list's alone.
        let early = self.stage_by_stage.len();
        let values: Vec<ExprId> = match &c.steps[0] {
            HStmt::Assign { value, .. } | HStmt::CompoundAssign { value, .. } => vec![*value],
            HStmt::Expr(e) | HStmt::Let { init: Some(e), .. } => match &body.expr(*e).kind {
                ExprKind::Call { args, .. } => args.iter().map(|(_, a)| *a).collect(),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        for a in values {
            // A value that reads the element reads it in the list.
            if matches!(body.expr(a).kind, ExprKind::Lit(_)) || !self.unnamed(a, c.local) {
                continue;
            }
            let ty = self.ty(a);
            let v = self.expr(a);
            let v = if self.l.managed(ty) { self.pin(v, ty) } else { self.snapshot(v) };
            self.stage_by_stage.push((a, v));
        }
        // The list of the rows needs no test where its field alone has it.
        let mut own = self.field_alone(whole);
        let mut slot = self.place(whole).expect("lists take space");
        for (&read, &index) in reads.iter().zip(&at) {
            let (list, _) = self.list_get(read).expect("a read of a list");
            let lt = self.ty(list);
            if !std::mem::take(&mut own) {
                self.reserve(Operand::Addr(slot), lt, 0);
            }
            let elem = self.l.list_elem(lt).expect("a list");
            slot = self.elem_place(Operand::Copy(slot), index, elem).expect("elements take space");
        }
        let address = self.compute(MTy::Ptr, Rvalue::Use(Operand::Addr(slot)));
        let address = self.ptr_local(address);
        let own = self.locals[c.local.0 as usize].replace(address);
        let viewed = self.viewed.replace(c.local);
        for s in c.steps {
            self.stmt_inner(s);
        }
        self.viewed = viewed;
        self.locals[c.local.0 as usize] = own;
        self.stage_by_stage.truncate(early);
    }
}
