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
//!
//! An index may also be a multiple of the variable, `k * step` or
//! `i * width + c` in a loop over `i`: it runs from its value in the first
//! turn to its value in the last, so testing those two is enough. So is
//! `n - 1 - j`, whose multiple is -1. A `let`
//! of the body made of the variable that way is looked through.
//!
//! In that copy, an element the loop wrote in one turn and reads back in
//! the next (`curr[j] = .. curr[j - 1] ..`, a dynamic-programming row)
//! is carried in a local from turn to turn instead of read from memory,
//! so the loop does not wait on its own store (27.4).
//!
//! `Simd.load(xs, i)` and `xs.store(i, v)` (27.5) are such accesses too, of
//! as many elements as the vector has lanes, in a loop that also goes on by
//! several at a time: `while i + 4 <= n { ..; i += 4 }`.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::rc::at;
use super::{FnLower, Val};
use crate::{BinOp, Callee, Const, MTy, Num, Operand, Place, Rvalue, Stmt, Terminator};

/// An `Int` that has one value for the whole loop and can be computed
/// before it without failing.
#[derive(Clone, PartialEq)]
enum Steady {
    Lit(i64),
    /// A variable the loop does not change, or a field (of a field, ..)
    /// of one that holds a value.
    Var(hir::LocalId, Vec<usize>),
    /// `+`, `-` or `*`.
    Bin(hir::BinOp, Box<Steady>, Box<Steady>),
}

impl Steady {
    fn size(&self) -> usize {
        match self {
            Steady::Bin(_, a, b) => 1 + a.size() + b.size(),
            _ => 1,
        }
    }
}

/// How an index follows the loop's variable `j`.
#[derive(Clone, PartialEq)]
enum Shift {
    /// `j`.
    None,
    /// `j` plus a value: `e + j`, `j - e`, `at(i, j)` with
    /// `fun at(i: Int, j: Int): Int { return i * n + j }`.
    Plus(Steady),
    /// `j` times a value, plus another if any: `j * n + e`.
    Times(Steady, Option<Steady>),
    /// The same index in every turn.
    Fixed(Steady),
}

/// How often an `Int` expression holds the loop's variable.
#[derive(Clone, PartialEq)]
enum Turns {
    No,
    Once,
    Times(Steady),
}

/// An `Int` expression as the loop's variable, a multiple of it or
/// neither, plus a steady value, or none.
#[derive(Clone)]
struct Lin {
    var: Turns,
    base: Option<Steady>,
}

/// What a helper's parameter is where the loop calls it.
#[derive(Clone)]
enum Arg {
    Int(Lin),
    /// A value, or a list, the loop does not change: a variable and the
    /// fields that lead to it.
    Value(hir::LocalId, Vec<usize>),
    /// A list the loop writes in place.
    Written(hir::LocalId),
}

/// The code an expression is read in: the loop's function, or a helper
/// the loop calls, with what its parameters are there.
#[derive(Clone, Copy)]
struct View<'v> {
    body: &'v hir::Body,
    args: Option<&'v [(hir::LocalId, Arg)]>,
}

/// A steady expression holds at most this many values and operators, and
/// helpers are read through at most this deep.
const LARGEST: usize = 16;
const DEEPEST: usize = 3;

/// `list[index]` read or written in a loop's body, with such an index.
pub(super) struct Access {
    call: ExprId,
    /// The list's variable, and where the body names it.
    list: hir::LocalId,
    receiver: ExprId,
    shift: Shift,
    /// Whether it writes the element.
    write: bool,
    /// Of `Simd.load` and `store`: how many elements from the index on.
    lanes: Option<u32>,
    /// For a list only read that is not the variable itself, `m.cells`
    /// or the list a helper reads: the fields that lead to it from
    /// `list` (none for a variable a helper is given).
    path: Option<Vec<usize>>,
    /// For `rows[e][index]`: `e`, which the loop does not change, and
    /// whether the loop writes rows of that list.
    row: Option<(ExprId, bool)>,
    /// The element is carried from turn to turn in the local of this
    /// number: the loop's one write of the list, or a read of what the
    /// write stored in the turn before.
    carry: Option<usize>,
    /// The `let`s of the body its index is made with: with the index in
    /// range, computing them cannot overflow.
    lets: Vec<hir::LocalId>,
}

/// What a loop's body is made of.
#[derive(Default)]
struct Parts {
    /// The variables it declares, and what each `let` is given.
    lets: Vec<hir::LocalId>,
    inits: Vec<(hir::LocalId, ExprId)>,
    calls: Vec<ExprId>,
    /// Where it names a variable.
    named: Vec<(hir::LocalId, ExprId)>,
    /// The variables it assigns, or passes `inout`.
    assigned: Vec<hir::LocalId>,
    /// Whether it has a `continue`.
    continues: bool,
}

/// `while j < end { ..; j += 1 }`, or `while j + width <= end { ..;
/// j += step }`, whose accesses can be proven in range before it.
pub(super) struct Counted {
    pub(super) var: hir::LocalId,
    pub(super) end: ExprId,
    /// The width and the step of the second form.
    pub(super) wide: Option<(i64, i64)>,
    pub(super) plan: Vec<Access>,
}

/// An access whose index the test before the loop has proven in range.
pub(super) struct Proven {
    call: ExprId,
    /// The list's block and its element type.
    block: Operand,
    elem: Ty,
    /// What to multiply the loop's variable by and what to add to it, if
    /// anything.
    times: Option<Operand>,
    base: Option<Operand>,
    /// The index is `base` alone.
    fixed: bool,
    /// It writes, a vector when `lanes`.
    write: bool,
    lanes: bool,
    var: Place,
    lets: Vec<hir::LocalId>,
    /// The local that carries the element from turn to turn, and whether
    /// this is the write that stores it.
    carry: Option<(Place, bool)>,
}

/// The list an access reads or writes.
#[derive(Clone, PartialEq)]
enum Source {
    /// A variable that holds it.
    List(hir::LocalId),
    /// A row found before the loop, by its place among them.
    Row(usize),
    /// A variable and the fields that lead to it, only read.
    Path(hir::LocalId, Vec<usize>),
}

/// What the test before the loop computes of a [`Shift`]: what to multiply
/// the variable by, what to add, and the indices to test, when they are not
/// the variable's own ends plus `base`.
#[derive(Default)]
struct Found {
    times: Option<Operand>,
    base: Option<Operand>,
    ends: Vec<Operand>,
}

/// At most this many accesses are tested before a loop.
const MOST: usize = 24;

impl<'a> FnLower<'_, 'a> {
    /// The accesses of the body of `for var in ..` that can be proven in
    /// range before the loop; empty when the loop is not an innermost one
    /// of plain code. `counted`: the loop is `while var < end { ..;
    /// var += 1 }` (see [`Self::counted_while`]), whose `var` is a `var`
    /// that only its last statement changes, by so much. `inclusive`: `end` is the
    /// last value of `var`, not the first past it.
    pub(super) fn affine_plan(
        &mut self,
        var: hir::LocalId,
        start: Option<ExprId>,
        end: ExprId,
        body: ExprId,
        counted: Option<i64>,
        inclusive: bool,
    ) -> Vec<Access> {
        let def = self.body.local(var);
        if (def.mutable && counted.is_none())
            || def.boxed
            || self.cells[var.0 as usize]
            || self.locals[var.0 as usize].is_none()
        {
            return Vec::new();
        }
        let mut parts = Parts::default();
        if !self.plain_body(body, &mut parts) {
            return Vec::new();
        }
        if counted.is_some() {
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
        self.loop_lets = std::mem::take(&mut parts.inits);
        self.through.clear();
        // Nor may the list whose count is the bound change.
        if counted.is_some()
            && let Some((r, "count")) = self.list_member(self.body, end)
            && !matches!(self.body.expr(r).kind, ExprKind::Local(y)
                if self.unchanged(y, var, &parts.lets) || self.steady_list(y, body))
        {
            return Vec::new();
        }
        let mut found: Vec<Access> = Vec::new();
        let mut rows: Vec<(hir::LocalId, Option<bool>)> = Vec::new();
        let here = View { body: self.body, args: None };
        for &call in &parts.calls {
            let Some((r, index, write, lanes)) = self.element_use(self.body, call) else {
                // `m.get(i, j)`, with a body that reads a list.
                let access = self.helper_access(call, var, &parts.lets);
                let lets = std::mem::take(&mut self.through);
                if let Some(a) = access {
                    found.push(Access { lets, ..a });
                }
                continue;
            };
            let shift = self.shift(here, index, var, &parts.lets, 0);
            let lets = std::mem::take(&mut self.through);
            let Some(shift) = shift else { continue };
            if let ExprKind::Local(list) = self.body.expr(r).kind {
                found.push(Access {
                    call,
                    list,
                    receiver: r,
                    shift,
                    write,
                    lanes,
                    path: None,
                    row: None,
                    carry: None,
                    lets,
                });
                continue;
            }
            // `m.cells[index]`, read.
            if !write
                && let Some((list, path, ty)) = self.value_path(here, r, var, &parts.lets)
                && self.plain_list(ty)
            {
                found.push(Access {
                    call,
                    list,
                    receiver: r,
                    shift,
                    write,
                    lanes,
                    path: Some(path),
                    row: None,
                    carry: None,
                    lets,
                });
                continue;
            }
            // `rows[e][index]`, with `e` the same in every turn.
            let Some((outer, "get")) = self.list_member(self.body, r) else { continue };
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
                found.push(Access {
                    call,
                    list,
                    receiver: outer,
                    shift,
                    write,
                    lanes,
                    path: None,
                    row: Some((e, written)),
                    carry: None,
                    lets,
                });
            }
        }
        // Each list must be one the loop can only read and write through
        // its elements, so its block and its count hold for the loop.
        let mut lists: Vec<(hir::LocalId, bool)> = Vec::new();
        for a in &found {
            if a.row.is_none() && a.path.is_none() && !lists.iter().any(|l| l.0 == a.list) {
                let ok = self.steady_list(a.list, body);
                lists.push((a.list, ok));
            }
        }
        // A list the body also uses otherwise, as a value a helper is
        // given, still holds for the loop when nothing in it changes the
        // variable: its accesses are those of a list only read.
        for a in &mut found {
            if a.row.is_none()
                && a.path.is_none()
                && lists.iter().any(|l| l.0 == a.list && !l.1)
                && !a.write
                && self.unchanged(a.list, var, &parts.lets)
                && self.plain_list(self.local_tys[a.list.0 as usize])
            {
                a.path = Some(Vec::new());
            }
        }
        found.retain(|a| a.row.is_some() || a.path.is_some() || lists.iter().any(|l| l.0 == a.list && l.1));
        // `for j in 0..<xs.count { xs[j] }` needs no test: the optimizer
        // sees that range itself.
        let whole = match &self.body.expr(end).kind {
            ExprKind::Call { func, receiver: Some(r), .. }
                if !inclusive
                    && self.l.hir.func(*func).name.rsplit('.').next() == Some("count")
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
        // And one that is the same in every turn is tested in the first.
        if found.iter().all(|a| {
            matches!(a.shift, Shift::Fixed(_))
                || (a.row.is_none() && a.path.is_none() && a.shift == Shift::None && Some(a.list) == whole)
        }) {
            return Vec::new();
        }
        if found.len() > MOST {
            return Vec::new();
        }
        if !parts.continues && counted.is_none_or(|by| by == 1) {
            self.carry_plan(body, &mut found);
        }
        found
    }

    /// Marks the accesses whose element can be carried from turn to turn
    /// (see the module's comment): for a list variable that the body
    /// writes once, in a statement of its own that every turn runs, the
    /// reads of the element one before the one written (`curr[j - 1]`
    /// against `curr[j]`) that come before that statement or in it. In a
    /// turn such a read gives what the write stored in the turn before;
    /// the first turn reads the list. The body has no `continue`.
    fn carry_plan(&self, body: ExprId, found: &mut [Access]) {
        let ExprKind::Block { ref stmts, .. } = self.body.expr(body).kind else { return };
        let mut groups = 0;
        for w in 0..found.len() {
            let a = &found[w];
            if !a.write || a.lanes.is_some() || a.row.is_some() || a.path.is_some() {
                continue;
            }
            let list = a.list;
            if found.iter().filter(|b| b.list == list && b.write).count() != 1 {
                continue;
            }
            let Some(want) = offset(&a.shift).and_then(|at| at.checked_sub(1)) else { continue };
            let Some(k) = stmts.iter().position(|st| matches!(st, hir::Stmt::Expr(x) if *x == a.call)) else {
                continue;
            };
            let before: Vec<ExprId> = stmts[..=k]
                .iter()
                .flat_map(|st| match st {
                    hir::Stmt::Let { init, .. } => init.iter().copied().collect::<Vec<_>>(),
                    hir::Stmt::Expr(x) => vec![*x],
                    hir::Stmt::Assign { target, value } | hir::Stmt::CompoundAssign { target, value, .. } => {
                        vec![*target, *value]
                    }
                    hir::Stmt::Use { .. } => Vec::new(),
                })
                .collect();
            let same = |b: &Access| {
                b.list == list
                    && !b.write
                    && b.lanes.is_none()
                    && b.row.is_none()
                    && b.path.is_none()
                    && offset(&b.shift) == Some(want)
            };
            let reads: Vec<usize> = (0..found.len())
                .filter(|&r| {
                    let b = &found[r];
                    same(b) && b.receiver != b.call && before.iter().any(|&x| self.within(x, b.call))
                })
                .collect();
            // Every read of that element must be one of them: a read
            // after the write would want the element of the turn before.
            let all = found.iter().filter(|b| same(b)).count();
            if reads.is_empty() || reads.len() != all {
                continue;
            }
            found[w].carry = Some(groups);
            for r in reads {
                found[r].carry = Some(groups);
            }
            groups += 1;
        }
    }

    /// Whether `e` is `root` or under it.
    fn within(&self, root: ExprId, e: ExprId) -> bool {
        root == e || hir::expr_children(self.body, root).into_iter().any(|c| self.within(c, e))
    }

    /// The receiver and the name of the member `call` calls, when that is
    /// a member of `List` whose body the compiler provides.
    fn list_member(&self, body: &hir::Body, call: ExprId) -> Option<(ExprId, &'static str)> {
        let ExprKind::Call { func, receiver: Some(r), .. } = &body.expr(call).kind else { return None };
        let f = self.l.hir.func(*func);
        let on_list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
        if !on_list || !intrinsic(f) {
            return None;
        }
        let name = match f.name.rsplit('.').next().unwrap_or("") {
            "get" => "get",
            "set" => "set",
            "count" => "count",
            "store" => "store",
            _ => return None,
        };
        Some((*r, name))
    }

    /// The list and the index of an element that `call` reads or writes,
    /// whether it writes it, and for a vector how many it takes from there.
    fn element_use(&mut self, body: &hir::Body, call: ExprId) -> Option<(ExprId, ExprId, bool, Option<u32>)> {
        let ExprKind::Call { func, receiver, args, .. } = &body.expr(call).kind else { return None };
        let given = |at: usize| args.iter().find(|a| a.0 == at).map(|a| a.1);
        if let Some((r, name)) = self.list_member(body, call) {
            return match name {
                "count" => None,
                "store" => {
                    let ty = body.expr(given(1)?).ty;
                    let ty = self.l.tys.subst(ty, &self.subst);
                    Some((r, given(0)?, true, Some(self.l.array_of(ty)?.1)))
                }
                _ => Some((r, given(0)?, name == "set", None)),
            };
        }
        let f = self.l.hir.func(*func);
        if receiver.is_some() || f.name != "Simd.load" || !intrinsic(f) {
            return None;
        }
        let ty = self.l.tys.subst(body.expr(call).ty, &self.subst);
        Some((given(0)?, given(1)?, false, Some(self.l.array_of(ty)?.1)))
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
                let Some((r, "get")) = self.list_member(self.body, g) else { return false };
                let ExprKind::Call { args, .. } = &self.body.expr(g).kind else { return false };
                matches!(self.body.expr(r).kind, ExprKind::Local(l) if l == y)
                    && args.first().is_some_and(|a| self.steady(a.1, var, &parts.lets))
            })
            .collect();
        let used = |g: ExprId| parts.calls.iter().any(|&c| self.list_member(self.body, c).is_some_and(|(r, _)| r == g));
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
    /// `count`, and its block is known when it writes it. `y` may be
    /// passed `inout`: no other code reaches it while this function runs.
    fn steady_list(&mut self, y: hir::LocalId, body: ExprId) -> bool {
        let i = y.0 as usize;
        let def = self.body.local(y);
        let Some(elem) = self.l.list_elem(self.local_tys[i]) else { return false };
        if self.l.managed(elem)
            || self.l.mty(elem).is_none()
            || def.boxed
            || def.is_self
            || self.cells[i]
            || self.locals[i].is_none()
        {
            return false;
        }
        let wrote = std::cell::Cell::new(false);
        let ok = |f: &hir::FuncDef, _: &[(usize, ExprId)]| {
            let list = matches!(f.kind, FuncKind::Method { adt, .. } if Some(adt) == self.l.hir.list);
            let name = f.name.rsplit('.').next().unwrap_or("");
            if name == "set" || name == "store" {
                wrote.set(true);
            }
            (list && matches!(name, "get" | "set" | "count" | "store") || f.name == "Simd.load") && intrinsic(f)
        };
        if !hir::uses::only(self.l.hir, self.body, body, y, false, &ok) {
            return false;
        }
        // A list written here was made its block's only user before the
        // loop (14.5), or is once a counted `while` is found to be worth
        // writing twice (`counted_loop`); one only read is whatever it is
        // when the loop starts.
        let counted = self.skip_last == Some(body);
        !wrote.get()
            || (self.in_place_block(y).is_some() && self.list_counts.contains_key(&y))
            || (counted && (def.mutable || def.inout))
    }

    /// Whether `e` is code a loop can hold twice: no loop, no lambda and
    /// no task inside. Collects the variables it declares and its calls.
    fn plain_body(&self, e: ExprId, parts: &mut Parts) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Local(l) => {
                parts.named.push((*l, e));
                true
            }
            ExprKind::Lit(_) | ExprKind::Break(0) => true,
            // Out of a loop further out: not code a loop can hold twice.
            ExprKind::Break(_) | ExprKind::Continue(1..) => false,
            ExprKind::Continue(_) => {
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
            // A list too: `v.shuffle([1, 0, 3, 2])` is written with one.
            ExprKind::Builtin(_, args) | ExprKind::New { fields: args, .. } | ExprKind::ListLit(args) => {
                args.iter().all(|a| self.plain_body(*a, parts))
            }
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
                // And the variable a `mut fun` is called on; a trait's
                // member may be one.
                if matches!(
                    self.l.hir.func(*func).kind,
                    FuncKind::Method { mutates: true, .. } | FuncKind::Trait { .. }
                ) && let Some(l) = receiver.and_then(|r| self.root_local(r))
                {
                    parts.assigned.push(l);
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
                        parts.inits.extend(init.map(|x| (*local, x)));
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
    /// [`Self::affine_plan`] can prove in range, or `while j + 4 <= end
    /// { ..; j += 4 }`, where `end` may also be a list's `count`, or
    /// `while j <= end`, whatever the step.
    /// `j` is an `Int` variable that only the last statement changes and
    /// `end` a literal or a variable the body does not change, so the
    /// loop is `for j in j..<end` on the variable itself: after it, and
    /// at a `break`, `j` holds what the loop as written leaves in it.
    pub(super) fn counted_while(&mut self, cond: ExprId, body: ExprId) -> Option<Counted> {
        if self.wrap {
            return None;
        }
        const WIDEST: i128 = 1 << 20;
        let some = |x: i128| (1..=WIDEST).contains(&x).then_some(x as i64);
        let (a, end, mut width) = match self.body.expr(cond).kind {
            ExprKind::Binary(hir::BinOp::Lt, a, end) => (a, end, None),
            ExprKind::Binary(hir::BinOp::Le, sum, end) => match self.body.expr(sum).kind {
                ExprKind::Binary(hir::BinOp::Add, a, n) => {
                    let ExprKind::Lit(hir::Lit::Int(n)) = self.body.expr(n).kind else { return None };
                    (a, end, Some(some(n)?))
                }
                _ => (sum, end, Some(0)),
            },
            _ => return None,
        };
        let ExprKind::Local(j) = self.body.expr(a).kind else { return None };
        if self.ty(a) != Ty::INT || !self.plain_local(j) {
            return None;
        }
        match self.body.expr(end).kind {
            ExprKind::Lit(hir::Lit::Int(_)) => {}
            ExprKind::Local(n) if n != j && self.ty(end) == Ty::INT && self.plain_local(n) => {}
            _ if width.is_some() && matches!(self.list_member(self.body, end), Some((_, "count"))) => {}
            _ => return None,
        }
        let ExprKind::Block { ref stmts, tail: None } = self.body.expr(body).kind else { return None };
        let step = match stmts.last()? {
            hir::Stmt::CompoundAssign { target, op: hir::BinOp::Add, value } if matches!(self.body.expr(*target).kind, ExprKind::Local(l) if l == j) =>
            {
                let ExprKind::Lit(hir::Lit::Int(by)) = self.body.expr(*value).kind else { return None };
                some(by)?
            }
            _ => return None,
        };
        // `j < end` by several at a time is `j + 1 <= end`.
        if width.is_none() && step != 1 {
            width = Some(1);
        }
        self.skip_last = Some(body);
        let plan = self.affine_plan(j, None, end, body, Some(step), false);
        self.skip_last = None;
        (!plan.is_empty()).then_some(Counted { var: j, end, wide: width.map(|w| (w, step)), plan })
    }

    /// How the index `e` follows the loop's variable `var`, if it does.
    fn shift(&mut self, v: View, e: ExprId, var: hir::LocalId, lets: &[hir::LocalId], depth: usize) -> Option<Shift> {
        match self.lin(v, e, var, lets, depth)? {
            Lin { var: Turns::No, base } => base.map(Shift::Fixed),
            Lin { var: Turns::Once, base: None } => Some(Shift::None),
            Lin { var: Turns::Once, base: Some(b) } => Some(Shift::Plus(b)),
            Lin { var: Turns::Times(n), base } => Some(Shift::Times(n, base)),
        }
    }

    /// The `Int` expression `e` as the loop's variable, once, some steady
    /// number of times or not at all, plus a steady value: sums and
    /// differences of the variable, literals, variables and fields the
    /// loop does not change and their products, written there, in a `let`
    /// of the body or in a helper `e` calls. When every
    /// steady part is below 2^52 either way (see [`Self::exact`]) and
    /// the sum is a list's index, nothing `e` computes on the way
    /// overflows: its parts are those values, and at most [`LARGEST`] of
    /// them are added to the variable.
    fn lin(&mut self, v: View, e: ExprId, var: hir::LocalId, lets: &[hir::LocalId], depth: usize) -> Option<Lin> {
        let ty = if v.args.is_some() { v.body.expr(e).ty } else { self.ty(e) };
        if ty != Ty::INT {
            return None;
        }
        let steady = |s: Steady| Some(Lin { var: Turns::No, base: Some(s) });
        let lin = match v.body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Int(x)) => steady(Steady::Lit(i64::try_from(x).ok()?)),
            ExprKind::Local(l) => match v.args {
                Some(args) => match args.iter().find(|a| a.0 == l) {
                    Some((_, Arg::Int(lin))) => Some(lin.clone()),
                    _ => None,
                },
                None if l == var => Some(Lin { var: Turns::Once, base: None }),
                None if self.unchanged(l, var, lets) => steady(Steady::Var(l, Vec::new())),
                None => {
                    let def = self.body.local(l);
                    let init = self.loop_lets.iter().find(|x| x.0 == l).map(|x| x.1);
                    if def.mutable || def.boxed || self.cells[l.0 as usize] {
                        return None;
                    }
                    let lin = self.lin(v, init?, var, lets, depth);
                    if !self.through.contains(&l) {
                        self.through.push(l);
                    }
                    lin
                }
            },
            ExprKind::Field { .. } => {
                let (root, path, _) = self.value_path(v, e, var, lets)?;
                steady(Steady::Var(root, path))
            }
            ExprKind::Binary(op @ (hir::BinOp::Add | hir::BinOp::Sub | hir::BinOp::Mul), a, b) => {
                let x = self.lin(v, a, var, lets, depth)?;
                let y = self.lin(v, b, var, lets, depth)?;
                let both = |x: Steady, y: Steady| Steady::Bin(op, Box::new(x), Box::new(y));
                if op == hir::BinOp::Mul {
                    // `(j + b) * n` is `j * n + b * n`. Not a multiple of
                    // `j` times `n`: it may leave `Int` on the way to a
                    // product that does not, `j * n * 0`.
                    let (of, n) = match (&x.var, &y.var) {
                        (_, Turns::No) => (x, y.base?),
                        (Turns::No, _) => (y, x.base?),
                        _ => return None,
                    };
                    let var = match of.var {
                        Turns::No => Turns::No,
                        Turns::Once => Turns::Times(n.clone()),
                        Turns::Times(_) => return None,
                    };
                    Some(Lin { var, base: of.base.map(|b| both(b, n)) })
                } else {
                    let var = match (x.var, y.var) {
                        (t, Turns::No) => t,
                        (Turns::No, t) if op == hir::BinOp::Add => t,
                        // `e - j` is `j` times -1, plus `e`.
                        (Turns::No, Turns::Once) => Turns::Times(Steady::Lit(-1)),
                        (Turns::No, Turns::Times(n)) => Turns::Times(both(Steady::Lit(0), n)),
                        _ => return None,
                    };
                    let base = match (x.base, y.base) {
                        (Some(x), Some(y)) => Some(both(x, y)),
                        (None, Some(y)) if op == hir::BinOp::Sub => Some(both(Steady::Lit(0), y)),
                        (x, None) | (None, x) => x,
                    };
                    Some(Lin { var, base })
                }
            }
            ExprKind::Call { .. } if depth < DEEPEST => {
                let (body, args) = self.helper(v, e, var, lets, depth)?;
                let inner = body.single()?;
                self.lin(View { body, args: Some(&args) }, inner, var, lets, depth + 1)
            }
            _ => None,
        }?;
        let times = match &lin.var {
            Turns::Times(n) => n.size(),
            _ => 0,
        };
        (times + lin.base.as_ref().map_or(0, Steady::size) <= LARGEST).then_some(lin)
    }

    /// Whether nothing changes the variable `l` while the loop over `var`
    /// runs: the body, which declares and assigns `lets`, does not, and
    /// no other code can reach it.
    fn unchanged(&self, l: hir::LocalId, var: hir::LocalId, lets: &[hir::LocalId]) -> bool {
        let def = self.body.local(l);
        let i = l.0 as usize;
        l != var
            && !lets.contains(&l)
            && !(def.boxed || def.inout || (def.is_self && self.self_by_ref))
            && !self.cells[i]
            && self.locals[i].is_some()
    }

    /// The expression `e`, which names a variable of the loop's function
    /// that the loop does not change or a field (of a field, ..) of one
    /// that holds a value: the variable, the fields and the type. In a
    /// helper, a parameter is what the loop gave for it.
    fn value_path(
        &mut self,
        v: View,
        e: ExprId,
        var: hir::LocalId,
        lets: &[hir::LocalId],
    ) -> Option<(hir::LocalId, Vec<usize>, Ty)> {
        match v.body.expr(e).kind {
            ExprKind::Local(l) => match v.args {
                Some(args) => match args.iter().find(|a| a.0 == l) {
                    Some((_, Arg::Value(root, path))) => {
                        let ty = self.path_ty(*root, path);
                        Some((*root, path.clone(), ty))
                    }
                    _ => None,
                },
                None => self.unchanged(l, var, lets).then(|| (l, Vec::new(), self.local_tys[l.0 as usize])),
            },
            ExprKind::Field { base, index } => {
                let (root, mut path, ty) = self.value_path(v, base, var, lets)?;
                let (adt, _) = self.l.tys.adt_of(ty)?;
                if !matches!(self.l.hir.adt(adt).kind, hir::AdtKind::Value) || self.l.field(ty, index).is_none() {
                    return None;
                }
                path.push(index);
                Some((root, path, self.l.field_ty(ty, index)))
            }
            _ => None,
        }
    }

    /// The type of the field `path` leads to from the variable `root`.
    fn path_ty(&mut self, root: hir::LocalId, path: &[usize]) -> Ty {
        path.iter().fold(self.local_tys[root.0 as usize], |ty, &index| self.l.field_ty(ty, index))
    }

    /// Where the field `path` leads to from the variable `root` is.
    fn path_place(&mut self, root: hir::LocalId, path: &[usize]) -> Place {
        let mut place = self.var_place(root).expect("checked: a variable with storage");
        let mut ty = self.local_tys[root.0 as usize];
        for &index in path {
            let (off, mty) = self.l.field(ty, index).expect("checked: a field with storage");
            place = place.field(off, mty);
            ty = self.l.field_ty(ty, index);
        }
        place
    }

    /// Whether `ty` is a list of elements without references.
    fn plain_list(&mut self, ty: Ty) -> bool {
        self.l.list_elem(ty).is_some_and(|elem| !self.l.managed(elem) && self.l.mty(elem).is_some())
    }

    /// For the call `call` read in `v`, to a function or to a method of a
    /// value whose body is one expression: that body, and what each
    /// parameter is. Every argument is the loop's variable plus a steady
    /// value, or a value the loop does not change, so the call does
    /// nothing but compute its result.
    fn helper(
        &mut self,
        v: View,
        call: ExprId,
        var: hir::LocalId,
        lets: &[hir::LocalId],
        depth: usize,
    ) -> Option<(&'a hir::Body, Vec<(hir::LocalId, Arg)>)> {
        let hir = self.l.hir;
        let ExprKind::Call { func, receiver, ref args, ref defaults, .. } = v.body.expr(call).kind else { return None };
        let f = hir.func(func);
        let method = match f.kind {
            FuncKind::Free => false,
            FuncKind::Method { adt, mutates: false } if matches!(hir.adt(adt).kind, hir::AdtKind::Value) => true,
            _ => return None,
        };
        let body = f.body.as_ref()?;
        if !defaults.is_empty()
            || !f.generics.is_empty()
            || intrinsic(f)
            || args.len() != f.params.len()
            || f.params.iter().any(|p| p.inout || p.lazy || p.variadic)
            || method != receiver.is_some()
            || body.params.len() != f.params.len() + usize::from(method)
        {
            return None;
        }
        let mut given = Vec::new();
        let written = receiver.map(|r| (0, r)).into_iter().chain(args.iter().map(|a| (a.0 + usize::from(method), a.1)));
        for (at, a) in written {
            let ty = if v.args.is_some() { v.body.expr(a).ty } else { self.ty(a) };
            let arg = if ty == Ty::INT {
                Arg::Int(self.lin(v, a, var, lets, depth)?)
            } else {
                match (self.value_path(v, a, var, lets), &v.body.expr(a).kind) {
                    (Some((root, path, _)), _) => Arg::Value(root, path),
                    (None, ExprKind::Local(l)) if v.args.is_none() && self.in_place_block(*l).is_some() => {
                        Arg::Written(*l)
                    }
                    _ => return None,
                }
            };
            given.push((*body.params.get(at)?, arg));
        }
        Some((body, given))
    }

    /// For `call` to a helper whose body is `list[index]`, read, with
    /// `list` one the loop does not change and such an index: the access.
    fn helper_access(&mut self, call: ExprId, var: hir::LocalId, lets: &[hir::LocalId]) -> Option<Access> {
        let here = View { body: self.body, args: None };
        let (body, args) = self.helper(here, call, var, lets, 0)?;
        let inner = View { body, args: Some(&args) };
        let get = body.single()?;
        let (r, index, false, lanes) = self.element_use(body, get)? else { return None };
        let shift = self.shift(inner, index, var, lets, 1)?;
        let written = match body.expr(r).kind {
            ExprKind::Local(p) if lanes.is_some() => args.iter().find_map(|a| match a.1 {
                Arg::Written(l) if a.0 == p => Some(l),
                _ => None,
            }),
            _ => None,
        };
        let (list, path, ty) = match written {
            Some(l) => (l, None, self.local_tys[l.0 as usize]),
            None => {
                let (list, path, ty) = self.value_path(inner, r, var, lets)?;
                (list, Some(path), ty)
            }
        };
        self.plain_list(ty).then_some(Access {
            call,
            list,
            receiver: call,
            shift,
            write: false,
            lanes,
            path,
            row: None,
            carry: None,
            lets: Vec::new(),
        })
    }

    /// The steady expression `e` of the loop's function (see
    /// [`Self::steady`]) as a [`Steady`].
    fn tree(&self, e: ExprId) -> Steady {
        match self.body.expr(e).kind {
            ExprKind::Lit(hir::Lit::Int(x)) => Steady::Lit(x as i64),
            ExprKind::Local(l) => Steady::Var(l, Vec::new()),
            ExprKind::Binary(op, a, b) => Steady::Bin(op, Box::new(self.tree(a)), Box::new(self.tree(b))),
            _ => unreachable!("checked: a steady expression"),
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
    pub(super) fn affine_begin(
        &mut self,
        plan: &[Access],
        var: Place,
        hi: Place,
        inclusive: bool,
    ) -> (Operand, Vec<Proven>) {
        let int = Num::Int { bits: 64, signed: true };
        let (below, within) = if inclusive { (BinOp::Le, BinOp::Lt) } else { (BinOp::Lt, BinOp::Le) };
        let byte = Num::Int { bits: 8, signed: false };
        let float = Num::Float { bits: 64 };
        let site = self.l.program.add_data(Vec::new());
        let mut ok = self.int(1, MTy::I8);
        // Each list's block and count, each shift's value: computed once.
        let mut lists: Vec<(Source, Operand, Operand)> = Vec::new();
        let mut shifts: Vec<(Shift, Found)> = Vec::new();
        // The variable in the first turn and in the last, once.
        let mut turns: Option<[(Operand, Operand); 2]> = None;
        let mut tested: Vec<(usize, usize, Option<u32>)> = Vec::new();
        let mut proven = Vec::new();
        let mut carries: Vec<Place> = Vec::new();
        // Rows first: each `rows[e]` is found once, before the loop. Its
        // index is tested without failing; only when every one is in
        // range, and the loop has a turn to run, are the rows read, and
        // those of a list the loop writes made their blocks' only users,
        // as its first write would.
        let mut rows: Vec<(hir::LocalId, ExprId, Operand, Operand)> = Vec::new();
        let mut staged = None;
        if plan.iter().any(|a| a.row.is_some()) {
            let runs = self.compute(MTy::I8, Rvalue::Bin(below, int, Operand::Copy(var), Operand::Copy(hi), site));
            ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, runs, site));
            let mut sources: Vec<(hir::LocalId, ExprId, ExprId, bool, Operand)> = Vec::new();
            for a in plan {
                let Some((e, written)) = a.row else { continue };
                if sources.iter().any(|s| s.0 == a.list && self.alike(s.1, e)) {
                    continue;
                }
                let index = self.tree(e);
                let index = self.exact(&index, &mut ok).0;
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
            lists.push((Source::Row(i), r.2, r.3));
        }
        for a in plan {
            let source = match (&a.row, &a.path) {
                (Some((e, _)), _) => {
                    Source::Row(rows.iter().position(|r| r.0 == a.list && self.alike(r.1, *e)).expect("found above"))
                }
                (None, Some(path)) => Source::Path(a.list, path.clone()),
                (None, None) => Source::List(a.list),
            };
            let at_list = match lists.iter().position(|l| l.0 == source) {
                Some(i) => i,
                None => {
                    let known = match a.path {
                        Some(_) => (None, None),
                        None => (self.in_place_block(a.list), self.list_counts.get(&a.list).cloned()),
                    };
                    let (block, count) = match known {
                        (Some(block), Some(count)) => (block, count),
                        _ if a.path.is_some() => {
                            // Read where it is: the loop does not change it.
                            let at = self.path_place(a.list, a.path.as_deref().unwrap_or(&[]));
                            let block = self.compute(MTy::Ptr, Rvalue::Use(Operand::Copy(at)));
                            let n = self.list_len(block);
                            (block, self.compute(MTy::I64, Rvalue::Use(n)))
                        }
                        _ => {
                            let v = self.expr(a.receiver);
                            let p = self.op(v, MTy::Ptr);
                            let block = self.compute(MTy::Ptr, Rvalue::Use(p));
                            let n = self.list_len(block);
                            (block, self.compute(MTy::I64, Rvalue::Use(n)))
                        }
                    };
                    lists.push((source, block, count));
                    lists.len() - 1
                }
            };
            let at_shift = match shifts.iter().position(|s| s.0 == a.shift) {
                Some(i) => i,
                None => {
                    let index = match &a.shift {
                        Shift::None => Found::default(),
                        Shift::Plus(e) => Found { base: Some(self.exact(e, &mut ok).0), ..Found::default() },
                        Shift::Fixed(e) => {
                            let at = self.exact(e, &mut ok).0;
                            Found { times: None, base: Some(at), ends: vec![at] }
                        }
                        Shift::Times(n, e) => {
                            let (n, by) = self.exact(n, &mut ok);
                            let base = e.as_ref().map(|e| self.exact(e, &mut ok).0);
                            let ends = match turns {
                                Some(t) => t,
                                None => {
                                    let first = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(var)));
                                    let last = if inclusive {
                                        Rvalue::Use(Operand::Copy(hi))
                                    } else {
                                        let one = self.int(1, MTy::I64);
                                        Rvalue::Bin(BinOp::SubWrap, int, Operand::Copy(hi), one, site)
                                    };
                                    let last = self.compute(MTy::I64, last);
                                    let t = [self.small(first, &mut ok), self.small(last, &mut ok)];
                                    turns = Some(t);
                                    t
                                }
                            };
                            let ends = ends.map(|(at, f)| {
                                let of = self.compute(MTy::I64, Rvalue::Bin(BinOp::MulWrap, int, n, at, site));
                                let f = self.compute(MTy::F64, Rvalue::Bin(BinOp::Mul, float, by, f, site));
                                self.below(f, &mut ok);
                                match base {
                                    Some(b) => self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, b, of, site)),
                                    None => of,
                                }
                            });
                            Found { times: Some(n), base, ends: ends.to_vec() }
                        }
                    };
                    shifts.push((a.shift.clone(), index));
                    shifts.len() - 1
                }
            };
            let (_, block, count) = lists[at_list];
            let Found { times, base, ref ends } = shifts[at_shift].1;
            let test = (at_list, at_shift, a.lanes);
            // A vector's first element is as far from the end as it is long.
            let count = match a.lanes {
                Some(n) if !tested.contains(&test) => {
                    let more = self.int(i64::from(n) - 1, MTy::I64);
                    self.compute(MTy::I64, Rvalue::Bin(BinOp::SubWrap, int, count, more, site))
                }
                _ => count,
            };
            if !tested.contains(&test) && !ends.is_empty() {
                // Every index is between the first and the last, a sum of
                // two values below 2^52 either way.
                let zero = self.int(0, MTy::I64);
                for at in ends.clone() {
                    for test in
                        [Rvalue::Bin(BinOp::Ge, int, at, zero, site), Rvalue::Bin(BinOp::Lt, int, at, count, site)]
                    {
                        let holds = self.compute(MTy::I8, test);
                        ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, holds, site));
                    }
                }
                tested.push(test);
            } else if !tested.contains(&test) {
                tested.push(test);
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
                    Rvalue::Bin(within, int, Operand::Copy(hi), most, site),
                ] {
                    let holds = self.compute(MTy::I8, test);
                    ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, holds, site));
                }
            }
            let list = match &a.path {
                Some(path) => self.path_ty(a.list, path),
                None => self.local_tys[a.list.0 as usize],
            };
            let elem = self.l.list_elem(list).expect("checked: a list");
            let elem = if a.row.is_some() { self.l.list_elem(elem).expect("checked: a list of lists") } else { elem };
            let carry = a.carry.map(|g| {
                while carries.len() <= g {
                    let t = self.l.mty(elem).expect("checked: a list of plain elements");
                    let place = self.temp(t);
                    carries.push(place);
                }
                (carries[g], a.write)
            });
            let fixed = matches!(a.shift, Shift::Fixed(_));
            proven.push(Proven {
                call: a.call,
                block,
                elem,
                times,
                base,
                fixed,
                write: a.write,
                lanes: a.lanes.is_some(),
                var,
                lets: a.lets.clone(),
                carry,
            });
        }
        // A carried element is read before the first turn, which must
        // then run for that read to be in range.
        if !carries.is_empty() {
            let runs = self.compute(MTy::I8, Rvalue::Bin(below, int, Operand::Copy(var), Operand::Copy(hi), site));
            ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, ok, runs, site));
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
    fn exact(&mut self, e: &Steady, ok: &mut Operand) -> (Operand, Operand) {
        let int = Num::Int { bits: 64, signed: true };
        let float = Num::Float { bits: 64 };
        let site = self.l.program.add_data(Vec::new());
        let (v, f) = match e {
            Steady::Bin(op, a, b) => {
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
            Steady::Lit(x) => (self.int(*x, MTy::I64), Operand::Const(Const::F64(*x as f64))),
            Steady::Var(root, path) => {
                let at = self.path_place(*root, path);
                let v = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(at)));
                (v, self.compute(MTy::F64, Rvalue::Cast { from: int, to: float, value: v, site }))
            }
        };
        self.below(f, ok);
        (v, f)
    }

    /// `v` as an `Int` and as an `f64`, `ok` cleared unless it is below
    /// 2^52 either way.
    pub(super) fn small(&mut self, v: Operand, ok: &mut Operand) -> (Operand, Operand) {
        let site = self.l.program.add_data(Vec::new());
        let (from, to) = (Num::Int { bits: 64, signed: true }, Num::Float { bits: 64 });
        let f = self.compute(MTy::F64, Rvalue::Cast { from, to, value: v, site });
        self.below(f, ok);
        (v, f)
    }

    /// Clears `ok` unless `f` is below 2^52 either way.
    fn below(&mut self, f: Operand, ok: &mut Operand) {
        const LIMIT: f64 = 4_503_599_627_370_496.0;
        let float = Num::Float { bits: 64 };
        let byte = Num::Int { bits: 8, signed: false };
        let site = self.l.program.add_data(Vec::new());
        for test in [
            Rvalue::Bin(BinOp::Lt, float, f, Operand::Const(Const::F64(LIMIT)), site),
            Rvalue::Bin(BinOp::Gt, float, f, Operand::Const(Const::F64(-LIMIT)), site),
        ] {
            let holds = self.compute(MTy::I8, test);
            *ok = self.compute(MTy::I8, Rvalue::Bin(BinOp::And, byte, *ok, holds, site));
        }
    }

    /// Whether `l` is a `let` that an index proven in range is made with:
    /// computing it cannot overflow.
    pub(super) fn proven_let(&self, l: hir::LocalId) -> bool {
        self.proven.iter().any(|p| p.lets.contains(&l))
    }

    /// `list[index]` or `list[index] = value` at `e`, when its index was
    /// proven in range before the loop: no check, and no overflow either.
    pub(super) fn proven_access(&mut self, e: ExprId) -> Option<Val> {
        let p = self.proven.iter().find(|p| p.call == e)?;
        let (block, elem, var, carry) = (p.block, p.elem, p.var, p.carry);
        let (times, base, fixed) = (p.times, p.base, p.fixed);
        let (write, lanes) = (p.write, p.lanes);
        if let Some((c, false)) = carry {
            // What the write stored in the turn before.
            let t = self.temp(c.ty);
            self.store(t, at(c));
            return Some(at(t));
        }
        let ExprKind::Call { ref args, .. } = self.body.expr(e).kind else { return None };
        let value = args.iter().find(|a| a.0 == 1 && write).map(|a| a.1);
        // The value first, as `set` takes its arguments.
        let vector = lanes.then(|| self.ty(value.unwrap_or(e)));
        let value = value.map(|v| self.expr(v));
        let int = Num::Int { bits: 64, signed: true };
        let site = self.l.program.add_data(Vec::new());
        let of = match times {
            Some(n) => self.compute(MTy::I64, Rvalue::Bin(BinOp::MulWrap, int, n, Operand::Copy(var), site)),
            None => Operand::Copy(var),
        };
        let index = match base {
            Some(b) if fixed => b,
            Some(b) => self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, b, of, site)),
            None => of,
        };
        let place = self.elem_place(block, index, elem)?;
        if let Some(ty) = vector {
            return Some(self.whole_vector(place, ty, value));
        }
        match value {
            Some(v) => {
                if let Some((c, _)) = carry {
                    let v = self.op(v, c.ty);
                    self.assign(place, Rvalue::Use(v));
                    self.assign(c, Rvalue::Use(v));
                } else {
                    self.store(place, v);
                }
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

impl FnLower<'_, '_> {
    /// `min(min(a, b), c)` (or `max`) on integers where one of them is made
    /// of an element carried from the turn before: the same number, with
    /// that one compared last. The loop then waits, from turn to turn, for
    /// one comparison and not for all of them. Each is computed where the
    /// program says, so a failure is the same one.
    pub(super) fn carried_least(&mut self, e: ExprId, ty: Ty) -> Option<Val> {
        let carried: Vec<ExprId> =
            self.proven.iter().filter(|p| matches!(p.carry, Some((_, false)))).map(|p| p.call).collect();
        if carried.is_empty() || !matches!(ty, Ty::Int(_)) {
            return None;
        }
        let (func, _) = self.least_of(e)?;
        let mut parts = Vec::new();
        self.least_parts(e, func, &mut parts);
        let late: Vec<bool> = parts.iter().map(|&x| carried.iter().any(|&c| self.within(x, c))).collect();
        if parts.len() < 3 || !late.contains(&true) {
            return None;
        }
        let mty = self.l.mty(ty)?;
        let values: Vec<Operand> = parts
            .iter()
            .map(|&x| {
                let v = self.expr(x);
                let v = self.op(v, mty);
                self.compute(mty, Rvalue::Use(v))
            })
            .collect();
        let order = (0..parts.len()).filter(|&i| !late[i]).chain((0..parts.len()).filter(|&i| late[i]));
        let id = self.l.func_id(func, vec![ty]);
        let least = order.map(|i| values[i]).reduce(|a, b| {
            let out = self.temp(mty);
            self.push(Stmt::Call { dest: Some(out), callee: Callee::Func(id), args: vec![a, b] });
            Operand::Copy(out)
        })?;
        Some(Val::Op(least))
    }

    /// The function and the two arguments of a call of the prelude's `min`
    /// or `max` of two values.
    fn least_of(&self, e: ExprId) -> Option<(hir::FuncId, [ExprId; 2])> {
        let ExprKind::Call { func, receiver: None, ref args, .. } = self.body.expr(e).kind else { return None };
        let f = self.l.hir.func(func);
        if !matches!(f.name.as_str(), "min" | "max") || f.span.file != self.l.hir.prelude_file {
            return None;
        }
        // Written `min(b = y, a = x)`, `y` is computed first.
        let [(0, a), (1, b)] = args.as_slice() else { return None };
        Some((func, [*a, *b]))
    }

    fn least_parts(&self, e: ExprId, func: hir::FuncId, parts: &mut Vec<ExprId>) {
        match self.least_of(e) {
            Some((f, [a, b])) if f == func => {
                self.least_parts(a, func, parts);
                self.least_parts(b, func, parts);
            }
            _ => parts.push(e),
        }
    }

    /// At the start of the loop without checks: each carried element as
    /// the first turn reads it.
    pub(super) fn carry_start(&mut self) {
        let int = Num::Int { bits: 64, signed: true };
        let mut done: Vec<Place> = Vec::new();
        let reads: Vec<(Place, Operand, Ty, Option<Operand>, Place)> = self
            .proven
            .iter()
            .filter_map(|p| match p.carry {
                Some((c, false)) => Some((c, p.block, p.elem, p.base, p.var)),
                _ => None,
            })
            .collect();
        for (c, block, elem, base, var) in reads {
            if done.contains(&c) {
                continue;
            }
            done.push(c);
            let site = self.l.program.add_data(Vec::new());
            let index = match base {
                Some(b) => self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, int, b, Operand::Copy(var), site)),
                None => Operand::Copy(var),
            };
            if let Some(place) = self.elem_place(block, index, elem) {
                self.store(c, at(place));
            }
        }
    }
}

/// The literal value of a shift, when it is made of literals only.
fn offset(shift: &Shift) -> Option<i64> {
    fn value(s: &Steady) -> Option<i64> {
        match s {
            Steady::Lit(x) => Some(*x),
            Steady::Var(..) => None,
            Steady::Bin(op, a, b) => {
                let (x, y) = (value(a)?, value(b)?);
                match op {
                    hir::BinOp::Add => x.checked_add(y),
                    hir::BinOp::Sub => x.checked_sub(y),
                    _ => x.checked_mul(y),
                }
            }
        }
    }
    match shift {
        Shift::None => Some(0),
        Shift::Plus(s) => value(s),
        Shift::Times(..) | Shift::Fixed(_) => None,
    }
}

/// A prelude member whose body the compiler provides.
fn intrinsic(f: &hir::FuncDef) -> bool {
    f.body.as_ref().is_some_and(|b| b.root.is_some_and(|root| super::is_intrinsic(b, root)))
}
