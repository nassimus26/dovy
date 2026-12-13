// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loops whose list indices run with the loop's variable (chapter 27.4).
//!
//! In `for j in 0..<n { c[i * n + j] = c[i * n + j] + x * b[k * n + j] }`
//! each index is the loop's variable plus a value that does not change in
//! the loop, so the indices of the whole loop are in range exactly when
//! those of its first and last turn are. That is tested once, before the
//! loop, and the loop is written twice: one copy without those index
//! checks, which the optimizer can then vectorize, and the loop as written
//! for when the test does not hold, which fails where the program says.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::rc::at;
use super::{FnLower, Val};
use crate::{BinOp, Const, MTy, Num, Operand, Place, Rvalue, Terminator};

/// How an index follows the loop's variable `j`.
#[derive(Clone, Copy, PartialEq)]
enum Shift {
    /// `j`.
    None,
    /// `e + j` or `j + e`.
    Plus(ExprId),
    /// `j - e`.
    Minus(ExprId),
}

/// `list[index]` read or written in a loop's body, with such an index.
pub(super) struct Access {
    call: ExprId,
    /// The list's variable, and where the body names it.
    list: hir::LocalId,
    receiver: ExprId,
    shift: Shift,
    /// For `rows[e][index]`: `e`, which the loop does not change, and
    /// whether the loop writes rows of that list.
    row: Option<(ExprId, bool)>,
}

/// What a loop's body is made of.
#[derive(Default)]
struct Parts {
    /// The variables it declares.
    lets: Vec<hir::LocalId>,
    calls: Vec<ExprId>,
    /// Where it names a variable.
    named: Vec<(hir::LocalId, ExprId)>,
    /// The variables it assigns, or passes `inout`.
    assigned: Vec<hir::LocalId>,
    /// Whether it has a `continue`.
    continues: bool,
}

/// An access whose index the test before the loop has proven in range.
pub(super) struct Proven {
    call: ExprId,
    /// The list's block and its element type.
    block: Operand,
    elem: Ty,
    /// What to add to the loop's variable, if anything.
    base: Option<Operand>,
    var: Place,
}

/// At most this many accesses are tested before a loop.
const MOST: usize = 12;

impl FnLower<'_, '_> {
    /// The accesses of the body of `for var in ..` that can be proven in
    /// range before the loop; empty when the loop is not an innermost one
    /// of plain code. `counted`: the loop is `while var < end { ..;
    /// var += 1 }` (see [`Self::counted_while`]), whose `var` is a `var`
    /// that only its last statement changes.
    pub(super) fn affine_plan(
        &mut self,
        var: hir::LocalId,
        start: Option<ExprId>,
        end: ExprId,
        body: ExprId,
        counted: bool,
    ) -> Vec<Access> {
        let def = self.body.local(var);
        if (def.mutable && !counted) || def.boxed || self.cells[var.0 as usize] || self.locals[var.0 as usize].is_none()
        {
            return Vec::new();
        }
        let mut parts = Parts::default();
        if !self.plain_body(body, &mut parts) {
            return Vec::new();
        }
        if counted {
            // A `continue` would skip the step, and the bound is read once.
            let bound = match self.body.expr(end).kind {
                ExprKind::Local(n) => Some(n),
                _ => None,
            };
            if parts.continues || parts.assigned.contains(&var) || bound.is_some_and(|n| parts.assigned.contains(&n)) {
                return Vec::new();
            }
        }
        // What the body assigns changes from turn to turn, as what it
        // declares does.
        let assigned = std::mem::take(&mut parts.assigned);
        parts.lets.extend(assigned);
        let mut found: Vec<Access> = Vec::new();
        let mut rows: Vec<(hir::LocalId, Option<bool>)> = Vec::new();
        for &call in &parts.calls {
            let Some((r, name)) = self.list_member(call) else { continue };
            if !matches!(name, "get" | "set") {
                continue;
            }
            let ExprKind::Call { args, .. } = &self.body.expr(call).kind else { continue };
            let Some(index) = args.iter().find(|a| a.0 == 0).map(|a| a.1) else { continue };
            let Some(shift) = self.shift(index, var, &parts.lets) else { continue };
            if let ExprKind::Local(list) = self.body.expr(r).kind {
                found.push(Access { call, list, receiver: r, shift, row: None });
                continue;
            }
            // `rows[e][index]`, with `e` the same in every turn.
            let Some((outer, "get")) = self.list_member(r) else { continue };
            let ExprKind::Local(list) = self.body.expr(outer).kind else { continue };
            let ExprKind::Call { args, .. } = &self.body.expr(r).kind else { continue };
            let Some(e) = args.first().map(|a| a.1) else { continue };
            if !self.steady(e, var, &parts.lets) {
                continue;
            }
            let written = match rows.iter().find(|x| x.0 == list) {
                Some(x) => x.1,
                None => {
                    let w = self.steady_rows(list, var, body, &parts);
                    rows.push((list, w));
                    w
                }
            };
            if let Some(written) = written {
                found.push(Access { call, list, receiver: outer, shift, row: Some((e, written)) });
            }
        }
        // Each list must be one the loop can only read and write through
        // its elements, so its block and its count hold for the loop.
        let mut lists: Vec<(hir::LocalId, bool)> = Vec::new();
        for a in &found {
            if a.row.is_none() && !lists.iter().any(|l| l.0 == a.list) {
                let ok = self.steady_list(a.list, body);
                lists.push((a.list, ok));
            }
        }
        found.retain(|a| a.row.is_some() || lists.iter().any(|l| l.0 == a.list && l.1));
        // `for j in 0..<xs.count { xs[j] }` needs no test: the optimizer
        // sees that range itself.
        let counted = match &self.body.expr(end).kind {
            ExprKind::Call { func, receiver: Some(r), .. }
                if self.l.hir.func(*func).name.rsplit('.').next() == Some("count")
                    && start.is_some_and(
                        |s| matches!(self.body.expr(s).kind, ExprKind::Lit(hir::Lit::Int(from)) if from >= 0),
                    ) =>
            {
                match self.body.expr(*r).kind {
                    ExprKind::Local(y) => Some(y),
                    _ => None,
                }
            }
            _ => None,
        };
        if found.iter().all(|a| a.row.is_none() && a.shift == Shift::None && Some(a.list) == counted) {
            return Vec::new();
        }
        if found.len() > MOST {
            return Vec::new();
        }
        found
    }

    /// The receiver and the name of the member `call` calls, when that is
    /// a member of `List` whose body the compiler provides.
    fn list_member(&self, call: ExprId) -> Option<(ExprId, &'static str)> {
        let ExprKind::Call { func, receiver: Some(r), .. } = &self.body.expr(call).kind else { return None };
        let f = self.l.hir.func(*func);
        let on_list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
        if !on_list || !intrinsic(f) {
            return None;
        }
        let name = match f.name.rsplit('.').next().unwrap_or("") {
            "get" => "get",
            "set" => "set",
            "count" => "count",
            _ => return None,
        };
        Some((*r, name))
    }

    /// Whether the rows of the list of lists `y` hold for the loop whose
    /// body is `body`: `Some(false)` when the body only reads `y`, so its
    /// rows are what they are when the loop starts; `Some(true)` when it
    /// names `y` only as `y[e][..]`, read or written, with `e` the same
    /// in every turn, so the rows it writes can be made their blocks'
    /// only users before the loop and no other list comes to share them.
    fn steady_rows(&mut self, y: hir::LocalId, var: hir::LocalId, body: ExprId, parts: &Parts) -> Option<bool> {
        let i = y.0 as usize;
        let def = self.body.local(y);
        let row = self.l.list_elem(self.local_tys[i])?;
        let elem = self.l.list_elem(row)?;
        if self.l.managed(elem)
            || self.l.mty(elem).is_none()
            || def.boxed
            || def.is_self
            || def.inout
            || self.cells[i]
            || self.locals[i].is_none()
        {
            return None;
        }
        let ok = |f: &hir::FuncDef, _: &[(usize, ExprId)]| {
            let list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
            list && matches!(f.name.rsplit('.').next().unwrap_or(""), "get" | "count") && intrinsic(f)
        };
        if hir::uses::only(self.l.hir, self.body, body, y, false, &ok) {
            return Some(false);
        }
        if !def.mutable {
            return None;
        }
        let slot = self.var_place(y)?;
        if !matches!(slot.base, crate::Base::Local(_)) || slot.ty != MTy::Ptr {
            return None;
        }
        // Every naming of `y` is the `y` of a `y[e][..]`.
        let rows: Vec<ExprId> = parts
            .calls
            .iter()
            .copied()
            .filter(|&g| {
                let Some((r, "get")) = self.list_member(g) else { return false };
                let ExprKind::Call { args, .. } = &self.body.expr(g).kind else { return false };
                matches!(self.body.expr(r).kind, ExprKind::Local(l) if l == y)
                    && args.first().is_some_and(|a| self.steady(a.1, var, &parts.lets))
            })
            .collect();
        let used = |g: ExprId| parts.calls.iter().any(|&c| self.list_member(c).is_some_and(|(r, _)| r == g));
        let named = parts.named.iter().filter(|n| n.0 == y).count();
        (named == rows.len() && rows.iter().all(|&g| used(g))).then_some(true)
    }

    /// Whether the steady expressions `a` and `b` are written alike.
    fn alike(&self, a: ExprId, b: ExprId) -> bool {
        match (&self.body.expr(a).kind, &self.body.expr(b).kind) {
            (ExprKind::Lit(hir::Lit::Int(x)), ExprKind::Lit(hir::Lit::Int(y))) => x == y,
            (ExprKind::Local(x), ExprKind::Local(y)) => x == y,
            (ExprKind::Binary(p, a1, a2), ExprKind::Binary(q, b1, b2)) => {
                p == q && self.alike(*a1, *b1) && self.alike(*a2, *b2)
            }
            _ => false,
        }
    }

    /// Whether the loop body `body` uses the list variable `y`, of
    /// elements without references, only through `get`, `set` and
    /// `count`, and its block is known when it writes it.
    fn steady_list(&mut self, y: hir::LocalId, body: ExprId) -> bool {
        let i = y.0 as usize;
        let def = self.body.local(y);
        let Some(elem) = self.l.list_elem(self.local_tys[i]) else { return false };
        if self.l.managed(elem)
            || self.l.mty(elem).is_none()
            || def.boxed
            || def.is_self
            || def.inout
            || self.cells[i]
            || self.locals[i].is_none()
        {
            return false;
        }
        let wrote = std::cell::Cell::new(false);
        let ok = |f: &hir::FuncDef, _: &[(usize, ExprId)]| {
            let list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
            let name = f.name.rsplit('.').next().unwrap_or("");
            if name == "set" {
                wrote.set(true);
            }
            list && matches!(name, "get" | "set" | "count") && intrinsic(f)
        };
        if !hir::uses::only(self.l.hir, self.body, body, y, false, &ok) {
            return false;
        }
        // A list written here was made its block's only user before the
        // loop (14.5); one only read is whatever it is when the loop starts.
        !wrote.get() || (self.in_place_block(y).is_some() && self.list_counts.contains_key(&y))
    }

    /// Whether `e` is code a loop can hold twice: no loop, no lambda and
    /// no task inside. Collects the variables it declares and its calls.
    fn plain_body(&self, e: ExprId, parts: &mut Parts) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Local(l) => {
                parts.named.push((*l, e));
                true
            }
            ExprKind::Lit(_) | ExprKind::Break => true,
            ExprKind::Continue => {
                parts.continues = true;
                true
            }
            ExprKind::Unary(_, a) | ExprKind::Lift(a) | ExprKind::NonNull(a) => self.plain_body(*a, parts),
            ExprKind::Cast { value, .. } | ExprKind::IsNull { value, .. } => self.plain_body(*value, parts),
            ExprKind::Field { base, .. } => self.plain_body(*base, parts),
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => {
                self.plain_body(*a, parts) && self.plain_body(*b, parts)
            }
            ExprKind::Elvis { value, default } => self.plain_body(*value, parts) && self.plain_body(*default, parts),
            ExprKind::If { cond, then, els } => {
                self.plain_body(*cond, parts)
                    && self.plain_body(*then, parts)
                    && els.is_none_or(|x| self.plain_body(x, parts))
            }
            ExprKind::Builtin(_, args) => args.iter().all(|a| self.plain_body(*a, parts)),
            ExprKind::Call { func, receiver, args, defaults, .. } => {
                parts.calls.push(e);
                // A variable passed `inout` is one the call may assign.
                let params = &self.l.hir.func(*func).params;
                for (at, a) in args {
                    if params.get(*at).is_some_and(|p| p.inout)
                        && let Some(l) = self.root_local(*a)
                    {
                        parts.assigned.push(l);
                    }
                }
                defaults.is_empty()
                    && receiver.is_none_or(|r| self.plain_body(r, parts))
                    && args.iter().all(|(_, a)| self.plain_body(*a, parts))
            }
            ExprKind::Return(v) => v.is_none_or(|v| self.plain_body(v, parts)),
            ExprKind::Block { stmts, tail } => {
                // The step of a counted `while` is not part of its body.
                let stmts = if self.skip_last == Some(e) { &stmts[..stmts.len() - 1] } else { &stmts[..] };
                stmts.iter().all(|s| match s {
                    hir::Stmt::Let { local, init } => {
                        parts.lets.push(*local);
                        init.is_none_or(|x| self.plain_body(x, parts))
                    }
                    hir::Stmt::Expr(x) => self.plain_body(*x, parts),
                    hir::Stmt::Assign { target, value } | hir::Stmt::CompoundAssign { target, value, .. } => {
                        if let Some(l) = self.root_local(*target) {
                            parts.assigned.push(l);
                        }
                        self.plain_body(*target, parts) && self.plain_body(*value, parts)
                    }
                    hir::Stmt::Use { .. } => false,
                }) && tail.is_none_or(|t| self.plain_body(t, parts))
            }
            _ => false,
        }
    }

    /// The variable a place expression is in: `p` for `p.x.y`.
    fn root_local(&self, e: ExprId) -> Option<hir::LocalId> {
        match self.body.expr(e).kind {
            ExprKind::Local(l) => Some(l),
            ExprKind::Field { base, .. } => self.root_local(base),
            _ => None,
        }
    }

    /// For `while j < end { ..; j += 1 }` with accesses that
    /// [`Self::affine_plan`] can prove in range: `j`, `end` and the plan.
    /// `j` is an `Int` variable that only the last statement changes and
    /// `end` a literal or a variable the body does not change, so the
    /// loop is `for j in j..<end` on the variable itself: after it, and
    /// at a `break`, `j` holds what the loop as written leaves in it.
    pub(super) fn counted_while(&mut self, cond: ExprId, body: ExprId) -> Option<(hir::LocalId, ExprId, Vec<Access>)> {
        if self.wrap {
            return None;
        }
        let ExprKind::Binary(hir::BinOp::Lt, a, end) = self.body.expr(cond).kind else { return None };
        let ExprKind::Local(j) = self.body.expr(a).kind else { return None };
        if self.ty(a) != Ty::INT || !self.plain_local(j) {
            return None;
        }
        match self.body.expr(end).kind {
            ExprKind::Lit(hir::Lit::Int(_)) => {}
            ExprKind::Local(n) if n != j && self.ty(end) == Ty::INT && self.plain_local(n) => {}
            _ => return None,
        }
        let ExprKind::Block { ref stmts, tail: None } = self.body.expr(body).kind else { return None };
        match stmts.last()? {
            hir::Stmt::CompoundAssign { target, op: hir::BinOp::Add, value }
                if matches!(self.body.expr(*target).kind, ExprKind::Local(l) if l == j)
                    && matches!(self.body.expr(*value).kind, ExprKind::Lit(hir::Lit::Int(1))) => {}
            _ => return None,
        }
        self.skip_last = Some(body);
        let plan = self.affine_plan(j, None, end, body, true);
        self.skip_last = None;
        (!plan.is_empty()).then_some((j, end, plan))
    }

    /// How the index `e` follows the loop's variable `var`, if it does.
    fn shift(&self, e: ExprId, var: hir::LocalId, lets: &[hir::LocalId]) -> Option<Shift> {
        if self.ty(e) != Ty::INT {
            return None;
        }
        let is_var = |x: ExprId| matches!(self.body.expr(x).kind, ExprKind::Local(l) if l == var);
        match self.body.expr(e).kind {
            ExprKind::Local(l) if l == var => Some(Shift::None),
            ExprKind::Binary(hir::BinOp::Add, a, b) if is_var(a) && self.steady(b, var, lets) => Some(Shift::Plus(b)),
            ExprKind::Binary(hir::BinOp::Add, a, b) if is_var(b) && self.steady(a, var, lets) => Some(Shift::Plus(a)),
            ExprKind::Binary(hir::BinOp::Sub, a, b) if is_var(a) && self.steady(b, var, lets) => Some(Shift::Minus(b)),
            _ => None,
        }
    }

    /// Whether the `Int` expression `e` has one value for the whole loop
    /// and can be computed before it: literals and variables that are
    /// never assigned, declared outside the loop, with `+`, `-` and `*`.
    fn steady(&self, e: ExprId, var: hir::LocalId, lets: &[hir::LocalId]) -> bool {
        if self.ty(e) != Ty::INT {
            return false;
        }
        match self.body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Int(_)) => true,
            ExprKind::Local(l) => {
                let def = self.body.local(l);
                let i = l.0 as usize;
                // A `var` too, when the loop does not assign it: `lets`
                // holds what the body declares and what it assigns.
                l != var
                    && !lets.contains(&l)
                    && !(def.boxed || def.inout || def.is_self)
                    && !self.cells[i]
                    && self.locals[i].is_some()
            }
            ExprKind::Binary(hir::BinOp::Add | hir::BinOp::Sub | hir::BinOp::Mul, a, b) => {
                self.steady(a, var, lets) && self.steady(b, var, lets)
            }
            _ => false,
        }
    }

    /// Before the loop over `lo..<hi` (`var` holds `lo`): whether every
    /// access of `plan` is in range in every turn, and what the loop
    /// without their checks reads them with.
    pub(super) fn affine_begin(&mut self, plan: &[Access], var: Place, hi: Place) -> (Operand, Vec<Proven>) {
        let int = Num::Int { bits: 64, signed: true };
        let byte = Num::Int { bits: 8, signed: false };
        let site = self.l.program.add_data(Vec::new());
        let mut ok = self.int(1, MTy::I8);
        // Each list's block and count, each shift's value: computed once.
        let mut lists: Vec<(hir::LocalId, Operand, Operand)> = Vec::new();
        let mut shifts: Vec<(Shift, Option<Operand>)> = Vec::new();
        let mut tested: Vec<(hir::LocalId, usize)> = Vec::new();
        let mut proven = Vec::new();
        // Rows first: each `rows[e]` is found once, before the loop. Its
        // index is tested without failing; only when every one is in
        // range, and the loop has a turn to run, are the rows read, and
        // those of a list the loop writes made their blocks' only users,
        // as its first write would.
        let mut rows: Vec<(hir::LocalId, ExprId, Operand, Operand)> = Vec::new();
        let mut staged = None;
        if plan.iter().any(|a| a.row.is_some()) {
            let runs = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, int, Operand::Copy(var), Operand::Copy(hi), site));
            ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, runs, site));
            let mut sources: Vec<(hir::LocalId, ExprId, ExprId, bool, Operand)> = Vec::new();
            for a in plan {
                let Some((e, written)) = a.row else { continue };
                if sources.iter().any(|s| s.0 == a.list && self.alike(s.1, e)) {
                    continue;
                }
                let index = self.exact(e, &mut ok).0;
                let outer = self.expr(a.receiver);
                let outer = self.op(outer, MTy::Ptr);
                let n = self.list_len(outer);
                let zero = self.int(0, MTy::I64);
                for test in
                    [Rvalue::Bin(BinOp::Ge, int, index, zero, site), Rvalue::Bin(BinOp::Lt, int, index, n, site)]
                {
                    let holds = self.compute(MTy::I8, test);
                    ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, holds, site));
                }
                sources.push((a.list, e, a.receiver, written, index));
            }
            let result = self.temp(MTy::I8);
            let no = self.int(0, MTy::I8);
            self.assign(result, Rvalue::Use(no));
            let (ready, join) = (self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: ok, then: ready, els: join }, ready);
            ok = self.int(1, MTy::I8);
            let mut unique: Vec<hir::LocalId> = Vec::new();
            for &(y, _, _, written, index) in &sources {
                if !written {
                    continue;
                }
                let lt = self.local_tys[y.0 as usize];
                let row = self.l.list_elem(lt).expect("checked: a list of lists");
                let slot = self.var_place(y).expect("checked: a variable with storage");
                if !unique.contains(&y) {
                    unique.push(y);
                    self.reserve(Operand::Addr(slot), lt, 0);
                }
                if let Some(at) = self.elem_place(Operand::Copy(slot), index, row) {
                    self.reserve(Operand::Addr(at), row, 0);
                }
            }
            for &(y, e, receiver, _, index) in &sources {
                let lt = self.local_tys[y.0 as usize];
                let row = self.l.list_elem(lt).expect("checked: a list of lists");
                let outer = self.expr(receiver);
                let outer = self.op(outer, MTy::Ptr);
                let block = match self.elem_place(outer, index, row) {
                    Some(at) => self.compute(MTy::Ptr, Rvalue::Use(Operand::Copy(at))),
                    None => self.int(0, MTy::Ptr),
                };
                let n = self.list_len(block);
                let count = self.compute(MTy::I64, Rvalue::Use(n));
                rows.push((y, e, block, count));
            }
            staged = Some((result, join));
        }
        for (i, r) in rows.iter().enumerate() {
            lists.push((hir::LocalId(u32::MAX - i as u32), r.2, r.3));
        }
        for a in plan {
            let source = match a.row {
                Some((e, _)) => {
                    let at = rows.iter().position(|r| r.0 == a.list && self.alike(r.1, e)).expect("found above");
                    hir::LocalId(u32::MAX - at as u32)
                }
                None => a.list,
            };
            let at_list = match lists.iter().position(|l| l.0 == source) {
                Some(i) => i,
                None => {
                    let (block, count) = match (self.in_place_block(a.list), self.list_counts.get(&a.list).cloned()) {
                        (Some(block), Some(count)) => (block, count),
                        _ => {
                            let v = self.expr(a.receiver);
                            let p = self.op(v, MTy::Ptr);
                            let block = self.compute(MTy::Ptr, Rvalue::Use(p));
                            let n = self.list_len(block);
                            (block, self.compute(MTy::I64, Rvalue::Use(n)))
                        }
                    };
                    lists.push((a.list, block, count));
                    lists.len() - 1
                }
            };
            let at_shift = match shifts.iter().position(|s| s.0 == a.shift) {
                Some(i) => i,
                None => {
                    let base = match a.shift {
                        Shift::None => None,
                        Shift::Plus(e) => Some(self.exact(e, &mut ok).0),
                        Shift::Minus(e) => {
                            let v = self.exact(e, &mut ok).0;
                            let zero = self.int(0, MTy::I64);
                            Some(self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, zero, v, site)))
                        }
                    };
                    shifts.push((a.shift, base));
                    shifts.len() - 1
                }
            };
            let (_, block, count) = lists[at_list];
            let base = shifts[at_shift].1;
            if !tested.contains(&(source, at_shift)) {
                tested.push((source, at_shift));
                // `base + lo >= 0` and `base + hi <= count`, written so
                // that nothing can overflow: `base` is below 2^52 either
                // way and the count is a list's.
                let zero = self.int(0, MTy::I64);
                let (least, most) = match base {
                    Some(b) => (
                        self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, zero, b, site)),
                        self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, count, b, site)),
                    ),
                    None => (zero, count),
                };
                for test in [
                    Rvalue::Bin(BinOp::Ge, int, Operand::Copy(var), least, site),
                    Rvalue::Bin(BinOp::Le, int, Operand::Copy(hi), most, site),
                ] {
                    let holds = self.compute(MTy::I8, test);
                    ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, holds, site));
                }
            }
            let elem = self.l.list_elem(self.local_tys[a.list.0 as usize]).expect("checked: a list");
            let elem = if a.row.is_some() { self.l.list_elem(elem).expect("checked: a list of lists") } else { elem };
            proven.push(Proven { call: a.call, block, elem, base, var });
        }
        if let Some((result, join)) = staged {
            self.assign(result, Rvalue::Use(ok));
            self.term_to(Terminator::Goto(join), join);
            ok = Operand::Copy(result);
        }
        (ok, proven)
    }

    /// The value of the steady expression `e`, computed without failing,
    /// as an `Int` and as an `f64`; `ok` is cleared unless the value and
    /// everything it was computed from are below 2^52 either way. Below
    /// that every `f64` here is exact, so the test is exact too, and the
    /// `Int` computed with wrapping operators did not wrap.
    fn exact(&mut self, e: ExprId, ok: &mut Operand) -> (Operand, Operand) {
        let int = Num::Int { bits: 64, signed: true };
        let float = Num::Float { bits: 64 };
        let byte = Num::Int { bits: 8, signed: false };
        let site = self.l.program.add_data(Vec::new());
        let (v, f) = match self.body.expr(e).kind {
            ExprKind::Binary(op, a, b) => {
                let (x, fx) = self.exact(a, ok);
                let (y, fy) = self.exact(b, ok);
                let (wrapping, plain) = match op {
                    hir::BinOp::Add => (BinOp::AddWrap, BinOp::Add),
                    hir::BinOp::Sub => (BinOp::SubWrap, BinOp::Sub),
                    _ => (BinOp::MulWrap, BinOp::Mul),
                };
                (
                    self.compute(MTy::I64, Rvalue::Bin(wrapping, int, x, y, site)),
                    self.compute(MTy::F64, Rvalue::Bin(plain, float, fx, fy, site)),
                )
            }
            _ => {
                let v = self.expr(e);
                let v = self.op(v, MTy::I64);
                let v = self.compute(MTy::I64, Rvalue::Use(v));
                (v, self.compute(MTy::F64, Rvalue::Cast { from: int, to: float, value: v, site }))
            }
        };
        const LIMIT: f64 = 4_503_599_627_370_496.0;
        for test in [
            Rvalue::Bin(BinOp::Lt, float, f, Operand::Const(Const::F64(LIMIT)), site),
            Rvalue::Bin(BinOp::Gt, float, f, Operand::Const(Const::F64(-LIMIT)), site),
        ] {
            let holds = self.compute(MTy::I8, test);
            *ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, *ok, holds, site));
        }
        (v, f)
    }

    /// `list[index]` or `list[index] = value` at `e`, when its index was
    /// proven in range before the loop: no check, and no overflow either.
    pub(super) fn proven_access(&mut self, e: ExprId) -> Option<Val> {
        let p = self.proven.iter().find(|p| p.call == e)?;
        let (block, elem, base, var) = (p.block, p.elem, p.base, p.var);
        let ExprKind::Call { ref args, .. } = self.body.expr(e).kind else { return None };
        let value = args.iter().find(|a| a.0 == 1).map(|a| a.1);
        // The value first, as `set` takes its arguments.
        let value = value.map(|v| self.expr(v));
        let int = Num::Int { bits: 64, signed: true };
        let site = self.l.program.add_data(Vec::new());
        let index = match base {
            Some(b) => self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, b, Operand::Copy(var), site)),
            None => Operand::Copy(var),
        };
        let place = self.elem_place(block, index, elem)?;
        match value {
            Some(v) => {
                self.store(place, v);
                Some(Val::None)
            }
            None => {
                // Read now: a later write to the same element must not
                // change what this expression gave.
                let t = self.temp(place.ty);
                self.store(t, at(place));
                Some(at(t))
            }
        }
    }
}

/// A prelude member whose body the compiler provides.
fn intrinsic(f: &hir::FuncDef) -> bool {
    f.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| super::is_intrinsic(b, root)))
}
