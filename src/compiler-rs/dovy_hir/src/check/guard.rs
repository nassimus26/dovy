// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The guard of a stored field, `set age(v) { ... }`, runs on every write
//! (chapter 4.4): a change of a part of the field, `c.t.0 = 9` or
//! `c.list.add(1)`, is made in a copy of its value, which the setter is then
//! given whole. A guard that fails leaves the field as it was.

use super::*;

impl BodyCk<'_> {
    /// The guarded field of a class that `place` is or is a part of, and its
    /// setter.
    pub(super) fn guarded_around(&self, place: ExprId) -> Option<(ExprId, FuncId)> {
        let mut at = place;
        loop {
            match *self.kind(at) {
                ExprKind::Field { base, .. } => {
                    let (adt, _) = self.cx.hir.adt_of(self.ty(base))?;
                    if self.cx.hir.adts[adt.0 as usize].kind == AdtKind::Class {
                        return self.setter_of(at).map(|f| (at, f));
                    }
                    at = base;
                }
                ExprKind::NonNull(e) => at = e,
                ExprKind::Call { receiver: Some(r), .. } if self.row_of_rows(at) => at = r,
                _ => return None,
            }
        }
    }

    /// Makes the guarded `field` a variable with a copy of its value: what
    /// goes before a change of it, and the call of its setter `f` after.
    pub(super) fn copy_guarded(&mut self, field: ExprId, f: FuncId) -> (Vec<Stmt>, Stmt) {
        let ExprKind::Field { base, index } = *self.kind(field) else { unreachable!() };
        let (bt, ty, range) = (self.ty(base), self.ty(field), self.range(field));
        let mut pre = Vec::new();
        let held = match *self.kind(base) {
            ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable => l,
            // A `var` too: what is computed before the change may give it
            // another object.
            _ => {
                let held = self.temp(bt);
                pre.push(Stmt::Let { local: held, init: Some(base) });
                held
            }
        };
        let from = self.alloc(ExprKind::Local(held), bt, range);
        let read = self.alloc(ExprKind::Field { base: from, index }, ty, range);
        let copy = self.temp(ty);
        self.body.locals[copy.0 as usize].mutable = true;
        if let Some(c) = self.assigned_cond(field) {
            self.meets(copy, c);
        }
        pre.push(Stmt::Let { local: copy, init: Some(read) });
        self.body.exprs[field.0 as usize].kind = ExprKind::Local(copy);
        let recv = self.alloc(ExprKind::Local(held), bt, range);
        let value = self.alloc(ExprKind::Local(copy), ty, range);
        (pre, Stmt::Expr(self.setter_call(f, recv, value, range)))
    }

    /// `target op rhs`, where `target` is a part of the guarded `field`.
    pub(super) fn assign_part(
        &mut self,
        target: ExprId,
        (field, f): (ExprId, FuncId),
        op: &SyntaxToken,
        rhs: Option<SyntaxNode>,
    ) -> Option<Stmt> {
        if !self.check_assignable(target) {
            self.expr(&rhs?, Expect::Infer);
            return None;
        }
        let range = self.range(target);
        let (mut stmts, after) = self.copy_guarded(field, f);
        let Some(&Stmt::Let { local: copy, init: Some(first) }) = stmts.last() else { unreachable!() };
        let plain = op.text() == "=";
        let mut write = self.assign_to(target, op, rhs)?;
        if let Stmt::CompoundAssign { target: to, op, value } = write
            && !self.steady(value)
            && let Some(read) = self.read_again(to)
        {
            // What the part had is read first, as for any `+=`.
            let sum = self.range(to).cover(self.range(value));
            let value = self.alloc(ExprKind::Binary(op, read, value), self.ty(to), sum);
            write = Stmt::Assign { target: to, value };
        }
        let write = match write {
            // The value first: computing it may change the field.
            Stmt::Assign { target: to, value } if plain || !self.steady(value) => {
                // The one written, in what `assign_held` made around it.
                let (mut written, mut around, mut part) = (value, None, target);
                while let Some((base, _)) = self.whole_held(part)
                    && let ExprKind::Block { stmts, .. } = self.kind(written)
                    && let Some(&Stmt::Let { init: Some(init), .. }) = stmts.first()
                {
                    (written, around, part) = (init, Some(written), base);
                }
                let ty = self.ty(written);
                let local = self.temp(ty);
                let first_value = Stmt::Let { local, init: Some(written) };
                if plain {
                    let at = stmts.len() - 1;
                    stmts.insert(at, first_value);
                } else {
                    // It reads the copy, which is then taken again.
                    let again = self.copy_again(copy, first);
                    stmts.extend([first_value, again]);
                }
                let read = self.alloc(ExprKind::Local(local), ty, range);
                match around {
                    None => Stmt::Assign { target: to, value: read },
                    Some(block) => {
                        if let ExprKind::Block { stmts, .. } = &mut self.body.exprs[block.0 as usize].kind
                            && let Some(Stmt::Let { init, .. }) = stmts.first_mut()
                        {
                            *init = Some(read);
                        }
                        Stmt::Assign { target: to, value }
                    }
                }
            }
            // `??=`: the value is computed only where the part is null.
            Stmt::Expr(test) => {
                if let ExprKind::If { then, .. } = *self.kind(test)
                    && let ExprKind::Block { stmts: inside, .. } = self.kind(then)
                    && let [Stmt::Assign { target: to, value }] = inside[..]
                    && !self.steady(value)
                {
                    let ty = self.ty(value);
                    let local = self.temp(ty);
                    let again = self.copy_again(copy, first);
                    let read = self.alloc(ExprKind::Local(local), ty, range);
                    let value = Stmt::Let { local, init: Some(value) };
                    let inside = vec![value, again, Stmt::Assign { target: to, value: read }];
                    self.body.exprs[then.0 as usize].kind = ExprKind::Block { stmts: inside, tail: None };
                }
                Stmt::Expr(test)
            }
            write => write,
        };
        stmts.extend([write, after]);
        Some(Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range)))
    }

    /// `copy = field`, where `first` is how the field was read before.
    fn copy_again(&mut self, copy: LocalId, first: ExprId) -> Stmt {
        let (ty, range) = (self.ty(first), self.range(first));
        let target = self.alloc(ExprKind::Local(copy), ty, range);
        let value = self.read_again(first).unwrap_or(first);
        Stmt::Assign { target, value }
    }

    /// `reread`, of a part of what may be null too.
    fn read_again(&mut self, e: ExprId) -> Option<ExprId> {
        let (ty, range) = (self.ty(e), self.range(e));
        let kind = match *self.kind(e) {
            ExprKind::Local(l) => ExprKind::Local(l),
            ExprKind::Field { base, index } => ExprKind::Field { base: self.read_again(base)?, index },
            ExprKind::NonNull(x) => ExprKind::NonNull(self.read_again(x)?),
            _ => return None,
        };
        Some(self.alloc(kind, ty, range))
    }

    /// Whether computing `e` runs no function, which could change a field.
    fn steady(&self, e: ExprId) -> bool {
        match self.kind(e) {
            ExprKind::Lit(_) | ExprKind::Local(_) | ExprKind::Lambda { .. } | ExprKind::Error => true,
            ExprKind::Field { base: a, .. }
            | ExprKind::Unary(_, a)
            | ExprKind::Lift(a)
            | ExprKind::NonNull(a)
            | ExprKind::Upcast(a)
            | ExprKind::IsNull { value: a, .. } => self.steady(*a),
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => self.steady(*a) && self.steady(*b),
            ExprKind::Variant { fields, .. } => fields.iter().all(|(_, e)| self.steady(*e)),
            ExprKind::ListLit(items) => items.iter().all(|e| self.steady(*e)),
            _ => false,
        }
    }

    /// Whether `e` gives the same value wherever it is computed.
    pub(super) fn fixed(&self, e: ExprId) -> bool {
        match *self.kind(e) {
            ExprKind::Lit(_) | ExprKind::Lambda { .. } | ExprKind::Error => true,
            ExprKind::Local(l) => !self.body.locals[l.0 as usize].mutable,
            _ => self.ty(e) == Ty::Never,
        }
    }

    /// `call` changes copies of fields that `receiver` is in, taken by the
    /// first `copies` statements before it. Where an index or an argument
    /// may change a field, all are computed first, in order, and the copies
    /// taken after them.
    pub(super) fn copy_last(&mut self, receiver: ExprId, func: FuncId, call: ExprId, copies: usize) {
        let ExprKind::Call { args, .. } = self.kind(call) else { return };
        let args = args.clone();
        let params = &self.cx.hir.funcs[func.0 as usize].params;
        let own: Vec<usize> =
            (0..args.len()).filter(|&i| params.get(args[i].0).is_some_and(|p| !p.inout && !p.lazy)).collect();
        // The calls that give a row of a list of lists, the first one first.
        let (mut rows, mut at) = (Vec::new(), receiver);
        loop {
            match self.kind(at) {
                ExprKind::Field { base, .. } => at = *base,
                ExprKind::NonNull(x) => at = *x,
                ExprKind::Call { receiver: Some(r), .. } if self.row_of_rows(at) => {
                    rows.insert(0, at);
                    at = *r;
                }
                _ => break,
            }
        }
        let index = |ck: &Self, row: ExprId| match ck.kind(row) {
            ExprKind::Call { args, .. } => args[0].1,
            _ => row,
        };
        let mut given: Vec<ExprId> = rows.iter().map(|r| index(self, *r)).collect();
        given.extend(own.iter().map(|&i| args[i].1));
        let count = given.iter().rposition(|e| !self.steady(*e)).map_or(0, |i| i + 1);
        if count == 0 && self.inout_copies.0.len() == copies {
            return;
        }
        let mut rest = self.inout_copies.0.split_off(copies);
        let is_copy =
            |ck: &Self, s: &Stmt| matches!(s, Stmt::Let { local, .. } if ck.body.locals[local.0 as usize].mutable);
        let from = self.inout_copies.0.iter().position(|s| is_copy(self, s)).unwrap_or(copies);
        let taken = self.inout_copies.0.split_off(from);
        // What the function requires is tested on the copy.
        let asks = rest.iter().position(|s| matches!(s, Stmt::Expr(at) if self.pledges.contains_key(at)));
        let asks = rest.split_off(asks.unwrap_or(rest.len()));
        for (n, e) in given.into_iter().enumerate() {
            if n == rows.len() {
                self.inout_copies.0.append(&mut rest);
            }
            if n >= count || self.fixed(e) {
                continue;
            }
            let (ty, range) = (self.ty(e), self.range(e));
            let local = self.temp(ty);
            self.inout_copies.0.push(Stmt::Let { local, init: Some(e) });
            let read = self.alloc(ExprKind::Local(local), ty, range);
            let (of, i) = if n < rows.len() { (rows[n], 0) } else { (call, own[n - rows.len()]) };
            if let ExprKind::Call { args, .. } = &mut self.body.exprs[of.0 as usize].kind {
                args[i].1 = read;
            }
        }
        self.inout_copies.0.append(&mut rest);
        self.inout_copies.0.extend(taken);
        self.inout_copies.0.extend(asks);
    }

    /// `target = value` of an assignment that takes a tuple apart.
    pub(super) fn assign_taken(&mut self, target: ExprId, value: ExprId, out: &mut Vec<Stmt>) {
        let Some((field, f)) = self.guarded_around(target) else {
            out.push(Stmt::Assign { target, value });
            return;
        };
        if let ExprKind::Field { base, .. } = *self.kind(target)
            && field == target
        {
            let range = self.range(target);
            let call = self.setter_call(f, base, value, range);
            out.push(Stmt::Expr(call));
            return;
        }
        let (pre, after) = self.copy_guarded(field, f);
        out.extend(pre);
        out.extend([Stmt::Assign { target, value }, after]);
    }
}
