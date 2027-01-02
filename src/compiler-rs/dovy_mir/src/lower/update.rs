// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Adding to a collection that a map holds (chapter 27.4).
//!
//! `groups.update(k) { var l = it ?? []; l.add(x); l }`, and the three
//! statements `var l = groups[k] ?? []`, `l.add(x)`, `groups[k] = l`, read
//! a value that the map holds, change it and put it back. The change would
//! copy the whole list, since the map holds it too. When nothing between
//! the reading and the store can fail or reach the map, the value is moved
//! out of its entry instead, and back into it.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, Stmt as HStmt, Ty};

use super::{FnLower, rc::at};
use crate::{BinOp, Callee, MTy, Num, Operand, Place, Rvalue, Stmt, Terminator};

/// A value taken from a map, changed and stored again.
pub(super) struct Update<'a> {
    map: ExprId,
    key: ExprId,
    /// The variable that has the value meanwhile, and what it starts as
    /// when the map has none.
    local: hir::LocalId,
    default: ExprId,
    steps: &'a [HStmt],
}

impl<'a> FnLower<'_, 'a> {
    /// The three statements above, or more of the second kind, at the start
    /// of `stmts`, and how many they are.
    pub(super) fn update_steps(&mut self, stmts: &'a [HStmt]) -> Option<(Update<'a>, usize)> {
        let (first, rest) = stmts.split_first()?;
        let HStmt::Let { local, init: Some(init) } = *first else { return None };
        let ExprKind::Elvis { value, default } = self.body.expr(init).kind else { return None };
        let (map, args) = self.map_call(value, "Map.get")?;
        let [(_, key)] = args[..] else { return None };
        let last = rest.iter().position(|s| match s {
            HStmt::Expr(e) => self.map_call(*e, "Map.set").is_some_and(|(m, _)| self.same_path(m, map)),
            _ => false,
        })?;
        let HStmt::Expr(store) = rest[last] else { return None };
        let (_, args) = self.map_call(store, "Map.set")?;
        let of = |p: usize| args.iter().find(|(i, _)| *i == p).map(|(_, e)| *e);
        let (key_again, stored) = (of(0)?, of(1)?);
        if !self.same_path(key, key_again)
            || !matches!(self.body.expr(stored).kind, ExprKind::Local(l) if l == local)
            || self.body.local(local).boxed
            || self.cells[local.0 as usize]
            || self.borrowed.contains(&local)
        {
            return None;
        }
        let update = Update { map, key, local, default, steps: &rest[..last] };
        self.can_move(&update, None).then_some((update, last + 2))
    }

    /// `map.update(key) { .. }` with such a lambda.
    pub(super) fn update_lambda(&mut self, e: ExprId) -> Option<(Update<'a>, ExprId)> {
        let body: &'a hir::Body = self.body;
        let (map, args) = self.map_call(e, "Map.update")?;
        let of = |p: usize| args.iter().find(|(i, _)| *i == p).map(|(_, e)| *e);
        let (key, change) = (of(0)?, of(1)?);
        let ExprKind::Lambda { params, body: inner, .. } = &body.expr(change).kind else { return None };
        let [it] = params[..] else { return None };
        let ExprKind::Block { stmts, tail: Some(tail) } = &body.expr(*inner).kind else { return None };
        let (first, steps) = stmts.split_first()?;
        let HStmt::Let { local, init: Some(init) } = *first else { return None };
        let ExprKind::Elvis { value, default } = body.expr(init).kind else { return None };
        let names = |e: ExprId, x: hir::LocalId| matches!(body.expr(e).kind, ExprKind::Local(l) if l == x);
        if !names(value, it) || !names(*tail, local) || body.local(local).boxed || body.local(it).boxed {
            return None;
        }
        let update = Update { map, key, local, default, steps };
        self.can_move(&update, Some(it)).then_some((update, change))
    }

    /// The receiver and the arguments of `e` when it calls `name`, a member
    /// of the prelude.
    pub(super) fn map_call(&self, e: ExprId, name: &str) -> Option<(ExprId, &'a [(usize, ExprId)])> {
        let body: &'a hir::Body = self.body;
        let ExprKind::Call { func, receiver: Some(r), args, defaults, .. } = &body.expr(e).kind else { return None };
        let def = self.l.hir.func(*func);
        (defaults.is_empty() && def.name == name && def.span.file == self.l.hir.prelude_file).then_some((*r, args))
    }

    /// Whether `a` and `b` are one variable, one path of fields from it, or
    /// one literal.
    pub(super) fn same_path(&self, a: ExprId, b: ExprId) -> bool {
        match (&self.body.expr(a).kind, &self.body.expr(b).kind) {
            (ExprKind::Lit(hir::Lit::Int(x)), ExprKind::Lit(hir::Lit::Int(y))) => x == y,
            (ExprKind::Lit(hir::Lit::Str(x)), ExprKind::Lit(hir::Lit::Str(y))) => x == y,
            (ExprKind::Local(x), ExprKind::Local(y)) => x == y,
            (ExprKind::Field { base: a, index: i }, ExprKind::Field { base: b, index: j }) => {
                i == j && self.same_path(*a, *b)
            }
            _ => false,
        }
    }

    /// The variable that the path `e` starts at, when every object on the
    /// way is of a class no other fiber can reach.
    pub(super) fn path_root(&mut self, e: ExprId) -> Option<hir::LocalId> {
        match self.body.expr(e).kind {
            ExprKind::Local(l) => (!self.body.local(l).boxed && !self.cells[l.0 as usize]).then_some(l),
            ExprKind::Field { base, index } => {
                let ty = self.ty(base);
                let object = self.l.is_class(ty);
                if (object && self.l.hir.shareable_with(&mut self.l.tys, ty)) || self.l.is_weak(ty, index) {
                    return None;
                }
                self.path_root(base)
            }
            _ => None,
        }
    }

    /// A number, a truth value, a character or a text: comparing and
    /// reading one runs no code of the program.
    fn plain_type(ty: Ty) -> bool {
        matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str)
    }

    /// Whether the value can leave its entry while the steps run: they add
    /// to it, with arguments that neither fail nor read the map. `it` is
    /// the lambda's parameter.
    fn can_move(&mut self, u: &Update, it: Option<hir::LocalId>) -> bool {
        let (key, value) = (self.ty(u.key), self.local_tys[u.local.0 as usize]);
        let Some(root) = self.path_root(u.map) else { return false };
        if u.steps.is_empty() || !Self::plain_type(key) || !self.added_to(value) || !self.fresh(u.default) {
            return false;
        }
        let hidden = [Some(u.local), it];
        u.steps.iter().all(|s| match s {
            HStmt::Expr(e) => {
                let body = self.body;
                let ExprKind::Call { receiver: Some(r), args, .. } = &body.expr(*e).kind else { return false };
                matches!(body.expr(*r).kind, ExprKind::Local(l) if l == u.local)
                    && self.adds(*e, value)
                    && args.iter().all(|(_, a)| self.sure(*a, root, &hidden))
            }
            HStmt::CompoundAssign { target, op: hir::BinOp::Add, value: x } => {
                value == Ty::Str
                    && matches!(self.body.expr(*target).kind, ExprKind::Local(l) if l == u.local)
                    && self.sure(*x, root, &hidden)
            }
            _ => false,
        })
    }

    /// Whether `e` makes a value and reads nothing: a literal, `[]` or
    /// `[:]` for any collection of the prelude.
    fn fresh(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Lit(_) => true,
            ExprKind::ListLit(xs) | ExprKind::New { fields: xs, .. } => xs.iter().all(|x| self.fresh(*x)),
            ExprKind::Call { func, receiver: None, args, .. } => {
                self.l.hir.func(*func).span.file == self.l.hir.prelude_file && args.iter().all(|(_, a)| self.fresh(*a))
            }
            ExprKind::Block { stmts, tail: Some(tail) } => match (&stmts[..], &self.body.expr(*tail).kind) {
                ([HStmt::Let { local, init: Some(init) }], ExprKind::Local(l)) => l == local && self.fresh(*init),
                _ => false,
            },
            _ => false,
        }
    }

    /// Whether `ty` is a text or a collection of the prelude.
    fn added_to(&self, ty: Ty) -> bool {
        let hir = self.l.hir;
        ty == Ty::Str
            || self.l.list_elem(ty).is_some()
            || self.l.tys.adt_of(ty).is_some_and(|(a, _)| Some(a) == hir.map || Some(a) == hir.set)
    }

    /// Whether the call `e` on a value of type `ty` adds to it and runs no
    /// code of the program, not even for a value that a map had before.
    pub(super) fn adds(&mut self, e: ExprId, ty: Ty) -> bool {
        if self.map_call(e, "List.add").is_some() || self.map_call(e, "List.addAll").is_some() {
            return true;
        }
        let Some((_, targs)) = self.l.tys.adt_of(ty) else { return false };
        let (key, value) = (targs.first().copied(), targs.get(1).copied());
        key.is_some_and(Self::plain_type)
            && (self.map_call(e, "Set.add").is_some()
                || (self.map_call(e, "Map.set").is_some() && value.is_some_and(|v| self.l.ends_quietly(v, 0))))
    }

    /// Whether evaluating `e` runs no code of the program, reads neither
    /// the map, which starts at `root`, nor the variables `hidden`, and
    /// fails at most in arithmetic, which is done first.
    fn sure(&mut self, e: ExprId, root: hir::LocalId, hidden: &[Option<hir::LocalId>]) -> bool {
        let body = self.body;
        let plain = Self::plain_type(self.ty(e));
        match &body.expr(e).kind {
            ExprKind::Lit(_) => true,
            ExprKind::Local(l) => (*l != root || plain) && !hidden.contains(&Some(*l)),
            ExprKind::Field { .. } => {
                self.path_root(e).is_some_and(|l| (l != root || plain) && !hidden.contains(&Some(l)))
            }
            ExprKind::Lift(a) => self.sure(*a, root, hidden),
            ExprKind::Unary(_, a) => plain && self.sure(*a, root, hidden),
            ExprKind::Binary(_, a, b) => {
                plain && Self::plain_type(self.ty(*a)) && self.sure(*a, root, hidden) && self.sure(*b, root, hidden)
            }
            ExprKind::Interp(parts) => parts.iter().all(|p| match p {
                hir::InterpPart::Text(_) => true,
                hir::InterpPart::Expr(a) => {
                    let read = matches!(body.expr(*a).kind, ExprKind::Local(_) | ExprKind::Field { .. });
                    read && Self::plain_type(self.ty(*a)) && self.sure(*a, root, hidden)
                }
            }),
            _ => false,
        }
    }

    /// The update `u`, by moving the value out of its entry and back.
    pub(super) fn move_update(&mut self, u: &Update) {
        let hir = self.l.hir;
        let (mt, kt) = (self.ty(u.map), self.ty(u.key));
        let ty = self.local_tys[u.local.0 as usize];
        let targs = self.l.tys.adt_of(mt).expect("a map").1.to_vec();
        let named = |name: &str| {
            let at = hir.funcs.iter().position(|d| d.name == name && d.span.file == hir.prelude_file);
            hir::FuncId(at.expect("a member of the prelude") as u32)
        };
        let member = |f: &mut Self, name: &str| Callee::Func(f.l.func_id(named(name), targs.clone()));
        let key = self.expr(u.key);
        let key = if self.l.managed(kt) { self.pin(key, kt) } else { self.snapshot(key) };
        let key_mty = self.l.mty(kt).expect("a key");
        let key = self.arg(key, key_mty);
        // Arithmetic may fail: before the value leaves the map.
        let early = self.stage_by_stage.len();
        for s in u.steps {
            let args = match s {
                HStmt::Expr(e) => match &self.body.expr(*e).kind {
                    ExprKind::Call { args, .. } => args.iter().map(|(_, a)| *a).collect(),
                    _ => Vec::new(),
                },
                HStmt::CompoundAssign { value, .. } => vec![*value],
                _ => Vec::new(),
            };
            for a in args {
                if !matches!(self.body.expr(a).kind, ExprKind::Unary(..) | ExprKind::Binary(..) | ExprKind::Lift(_)) {
                    continue;
                }
                let ty = self.ty(a);
                let v = self.expr(a);
                let v = if self.l.managed(ty) { self.pin(v, ty) } else { self.snapshot(v) };
                self.stage_by_stage.push((a, v));
            }
        }
        let map = self.place(u.map).expect("a map takes space");
        let i = self.temp(MTy::I64);
        let callee = member(self, "Map.find");
        self.push(Stmt::Call { dest: Some(i), callee, args: vec![Operand::Addr(map), key] });
        let l = self.locals[u.local.0 as usize].expect("a value takes space");
        let own = Place::local(l, self.func.locals[l.0 as usize]);
        let num = Num::Int { bits: 64, signed: true };
        let site = self.l.program.add_data(Vec::new());
        let zero = self.int(0, MTy::I64);
        let found = self.compute(MTy::I8, Rvalue::Bin(BinOp::Ge, num, Operand::Copy(i), zero, site));
        let (yes, no, join) = (self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Branch { cond: found, then: yes, els: no }, yes);
        let callee = member(self, "Map.__lift");
        self.push(Stmt::Call { dest: Some(own), callee, args: vec![Operand::Addr(map), Operand::Copy(i)] });
        self.term_to(Terminator::Goto(join), no);
        self.branch_into(Some(own), ty, |f| f.expr(u.default));
        self.term_to(Terminator::Goto(join), join);
        self.add_var(l, ty);
        for s in u.steps {
            self.stmt(s);
        }
        self.stage_by_stage.truncate(early);
        // The entry takes the reference that the variable has.
        let lower = named("Map.__lower");
        let (v, callee) = if self.l.given(lower, &targs).is_empty() {
            (at(own), Callee::Func(self.l.func_id(lower, targs)))
        } else {
            let v = self.pin(at(own), ty);
            (self.take(v, ty), Callee::Func(self.l.given_id(lower, targs)))
        };
        let value = self.arg(v, own.ty);
        self.push(Stmt::Call { dest: None, callee, args: vec![Operand::Addr(map), Operand::Copy(i), key, value] });
    }
}
