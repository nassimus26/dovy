// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Fused collection pipelines (chapter 28.5).
//!
//! `xs.map { .. }.filter { .. }.fold(init) { .. }` runs as one loop over
//! `xs`, with the lambdas' bodies written into it, and builds no list in
//! between. A chain is fused when every lambda is written in place and
//! only computes: names, literals, operators, `if` and `let`, so that no
//! stage can see in what order the others ran. Its elements and its
//! accumulator hold no reference, so nothing in the loop is counted.
//!
//! A failure is the one thing a stage shows of its order: stage by stage,
//! the first stage that fails on any element fails the chain, where one
//! loop meets the first element that fails any stage. With at most one
//! part that can fail the two agree. With more, the loop sends its
//! failures to a block that drops the failure and runs the chain again
//! stage by stage, from the source already computed, which fails as
//! written; the loop itself is unchanged. Before a `forEach`, whose
//! action is seen, stages that can fail are not fused with it.

use dovy_hir as hir;
use dovy_hir::{ExprId, ExprKind, FuncKind, Ty};

use super::{FnLower, Val};
use crate::{BinOp, MTy, Num, Operand, Place, Rvalue, Terminator};

/// How a fused chain ends.
#[derive(Clone, Copy)]
enum End {
    Fold(ExprId, ExprId),
    /// `sum()` of a list of numbers.
    Sum,
    SumOf(ExprId),
    Count(ExprId),
    /// `forEach(action)`: the action is called, not written in, so it may
    /// do anything; the stages before it only compute.
    ForEach(ExprId),
    /// The chain ends in `map` or `filter`: one list, built as it goes.
    Collect,
    /// `.count` of what the stages leave.
    Len,
}

#[derive(Clone, Copy)]
enum Stage {
    Map(ExprId),
    Filter(ExprId),
}

impl FnLower<'_, '_> {
    /// The call `e` as one loop, when it ends a chain that can be fused.
    pub(super) fn fused(&mut self, e: ExprId) -> Option<Val> {
        if !self.stage_by_stage.is_empty() {
            return None;
        }
        let (name, recv, args) = self.list_call(e)?;
        let end = match (name, args.as_slice()) {
            ("fold", [init, op]) => End::Fold(*init, *op),
            ("sum", []) => End::Sum,
            ("sumOf", [f]) => End::SumOf(*f),
            ("countWhere", [f]) => End::Count(*f),
            ("forEach", [f]) => End::ForEach(*f),
            ("map" | "filter", [_]) => End::Collect,
            ("count", []) => End::Len,
            _ => return None,
        };
        let mut stages = Vec::new();
        if let End::Collect = end {
            // Collected, the outermost stage is a stage like the others.
            let ExprKind::Call { receiver: Some(_), .. } = &self.body.expr(e).kind else { return None };
            stages.push(match name {
                "map" => Stage::Map(args[0]),
                _ => Stage::Filter(args[0]),
            });
        }
        let mut source = recv;
        while let Some((name, r, a)) = self.list_call(source) {
            match (name, a.as_slice()) {
                ("map", [f]) => stages.push(Stage::Map(*f)),
                ("filter", [f]) => stages.push(Stage::Filter(*f)),
                _ => break,
            }
            source = r;
        }
        // A sum of terms without a filter is computed by blocks (27.4).
        if matches!(end, End::Sum | End::SumOf(_)) && stages.iter().all(|s| matches!(s, Stage::Map(_))) {
            let mut lambdas: Vec<ExprId> = stages
                .iter()
                .rev()
                .map(|s| match s {
                    Stage::Map(f) | Stage::Filter(f) => *f,
                })
                .collect();
            if let End::SumOf(f) = end {
                lambdas.push(f);
            }
            if let Some(v) = self.sum_chain(e, source, &lambdas) {
                return Some(v);
            }
        }
        // Counting what the stages leave builds no list, whatever the
        // elements are.
        if matches!(end, End::Len | End::Count(_)) {
            let inner_first: Vec<Stage> = stages.iter().rev().copied().collect();
            if let Some(v) = self.counted(e, source, &inner_first, end) {
                return Some(v);
            }
        }
        if matches!(end, End::Len) {
            return None;
        }
        // One stage is one loop already, but a count written here needs no
        // overflow check, which the library's own loop has.
        if (stages.is_empty() && !matches!(end, End::Count(_))) || (matches!(end, End::Collect) && stages.len() < 2) {
            return None;
        }
        stages.reverse();
        let lambdas: Vec<ExprId> = stages
            .iter()
            .map(|s| match s {
                Stage::Map(f) | Stage::Filter(f) => *f,
            })
            .chain(match end {
                End::Fold(_, f) | End::SumOf(f) | End::Count(f) => Some(f),
                End::Sum | End::ForEach(_) | End::Collect | End::Len => None,
            })
            .collect();
        if !lambdas.iter().all(|&f| self.pure_lambda(f)) {
            // Lambdas that call the quiet methods of `String` (see
            // `counted`) still build their list in one loop.
            return match end {
                End::Len | End::Count(_) => None,
                _ => self.counted(e, source, &stages, end),
            };
        }
        // An action can change a variable: a stage that reads one must see
        // what it holds after every action before, as stage by stage.
        if let End::ForEach(_) = end
            && stages.iter().any(|s| match s {
                Stage::Map(f) | Stage::Filter(f) => self.reads_variable(self.lambda_body(*f)),
            })
        {
            return None;
        }
        // The parts that can fail: with two or more, which failure ends
        // the chain depends on the order.
        let mut failing = lambdas.iter().filter(|&&f| self.fails(self.lambda_body(f))).count();
        match end {
            End::ForEach(_) if failing > 0 => return None,
            End::Sum | End::SumOf(_) if self.ty(e) == Ty::INT => failing += 1,
            _ => {}
        }
        let again = failing > 1;
        let plain = |f: &mut Self, t: Ty| !f.l.managed(t) && f.l.mty(t).is_some();
        let elem = self.l.list_elem(self.ty(source))?;
        let mut tys = vec![elem];
        let mut stage_ty = elem;
        for s in &stages {
            if let Stage::Map(f) = s {
                stage_ty = self.ty(self.lambda_body(*f));
            }
        }
        match end {
            End::Fold(init, _) => tys.extend([self.ty(init), self.ty(e)]),
            End::Sum | End::SumOf(_) | End::Count(_) => tys.push(self.ty(e)),
            // The action takes the last stage's element.
            End::ForEach(_) | End::Collect | End::Len => {}
        }
        for &f in &lambdas {
            let ExprKind::Lambda { params, body, .. } = &self.body.expr(f).kind else { return None };
            tys.extend(params.iter().map(|p| self.local_tys[p.0 as usize]));
            tys.push(self.ty(*body));
        }
        if !tys.into_iter().all(|t| plain(self, t)) {
            // A list of strings or other references is built in one loop
            // too, each element kept only if it goes into the list.
            return match end {
                End::Len | End::Count(_) => None,
                _ => self.counted(e, source, &stages, end),
            };
        }
        for &f in &lambdas {
            self.give_lambda_locals(f);
        }

        let list = self.expr(source);
        let list = self.op(list, MTy::Ptr);
        let block = self.ptr_local(list);
        let n = self.list_len(Operand::Copy(Place::local(block, MTy::Ptr)));
        // The action of `forEach`, a closure made once.
        let action = match end {
            End::ForEach(f) => {
                let v = self.expr(f);
                Some(self.pin(v, self.ty(f)))
            }
            _ => None,
        };
        let acc_ty = match end {
            End::ForEach(_) | End::Collect | End::Len => Ty::INT,
            _ => self.ty(e),
        };
        let acc_m = self.l.mty(acc_ty)?;
        let acc = self.temp(acc_m);
        let first = match end {
            End::Fold(init, _) => {
                let v = self.expr(init);
                self.op(v, acc_m)
            }
            _ if acc_m == MTy::F64 => Operand::Const(crate::Const::F64(0.0)),
            _ => self.int(0, acc_m),
        };
        self.assign(acc, Rvalue::Use(first));
        // What the loop's failures go to, and what the chain run again
        // does not compute twice: the source and the first accumulator.
        let again = again.then(|| {
            let init = self.temp(acc_m);
            self.assign(init, Rvalue::Use(Operand::Copy(acc)));
            let mut known = vec![(source, Val::Op(Operand::Copy(Place::local(block, MTy::Ptr))))];
            if let End::Fold(i, _) = end {
                known.push((i, Val::Op(Operand::Copy(init))));
            }
            (self.new_block(), known)
        });
        // The list a collecting chain builds, with room for every element:
        // nothing else holds it, so adding never reallocates.
        let out = match end {
            End::Collect => {
                let slot = self.temp(MTy::Ptr);
                let empty = self.empty_list();
                self.assign(slot, Rvalue::Use(empty));
                self.reserve_op(Operand::Addr(slot), self.ty(e), n);
                // Owned from here, so that a failing stage releases it.
                self.own(Val::Op(Operand::Copy(slot)), self.ty(e));
                Some(slot)
            }
            _ => None,
        };
        let i = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(i, Rvalue::Use(zero));
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: true };
        let (head, body, next, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), n, site));
        self.term_to(Terminator::Branch { cond: more, then: body, els: exit }, body);
        // A cancellation is not a stage's failure: it leaves as it is.
        self.poll();
        let outer = self.forced_unwind;
        if let Some((b, _)) = &again {
            self.forced_unwind = Some(*b);
        }
        let elem_m = self.l.mty(elem)?;
        let place = self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), Operand::Copy(i), elem)?;
        self.state_elem_range(source, place);
        let mut current = self.temp(elem_m);
        self.assign(current, Rvalue::Use(Operand::Copy(place)));
        for stage in stages {
            match stage {
                Stage::Map(f) => {
                    let out = self.apply(f, &[current]);
                    let m = self.l.mty(self.ty(self.lambda_body(f)))?;
                    let t = self.temp(m);
                    let out = self.op(out, m);
                    self.assign(t, Rvalue::Use(out));
                    current = t;
                }
                Stage::Filter(f) => {
                    let keep = self.apply(f, &[current]);
                    let keep = self.op(keep, MTy::I8);
                    let go = self.new_block();
                    self.term_to(Terminator::Branch { cond: keep, then: go, els: next }, go);
                }
            }
        }
        let value = match end {
            End::Fold(_, op) => Some(self.apply(op, &[acc, current])),
            End::Sum => Some(self.add_to(acc, acc_ty, Val::Op(Operand::Copy(current)))),
            End::SumOf(f) => {
                let v = self.apply(f, &[current]);
                Some(self.add_to(acc, acc_ty, v))
            }
            End::Count(f) => {
                let keep = self.apply(f, &[current]);
                let keep = self.op(keep, MTy::I8);
                let go = self.new_block();
                self.term_to(Terminator::Branch { cond: keep, then: go, els: next }, go);
                // At most the list's length: it cannot leave `Int`.
                let one = self.int(1, MTy::I64);
                let num = Num::Int { bits: 64, signed: true };
                let site = self.l.program.add_data(Vec::new());
                let more = self.compute(MTy::I64, Rvalue::Bin(BinOp::AddWrap, num, Operand::Copy(acc), one, site));
                Some(Val::Op(more))
            }
            End::ForEach(f) => {
                let action = action.expect("made above");
                self.call_closure(action, self.ty(f), Val::Op(Operand::Copy(current)), stage_ty);
                None
            }
            End::Len => unreachable!("counted above"),
            End::Collect => {
                let slot = out.expect("made above");
                let block = self.ptr_local(Operand::Copy(slot));
                let len = Place { base: crate::Base::Deref(block), offset: crate::LIST_LEN, ty: MTy::I64 };
                let at = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)));
                if let Some(place) = self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), at, stage_ty) {
                    self.assign(place, Rvalue::Use(Operand::Copy(current)));
                }
                self.bump_len(len, at, 1);
                None
            }
        };
        if let Some(v) = value {
            let v = self.op(v, acc_m);
            self.assign(acc, Rvalue::Use(v));
        }
        self.term_to(Terminator::Goto(next), next);
        let one = self.int(1, MTy::I64);
        self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
        self.term_to(Terminator::Goto(head), exit);
        self.forced_unwind = outer;
        if let Some((failed, known)) = again {
            let after = self.new_block();
            self.term_to(Terminator::Goto(after), failed);
            let exn = self.exn_local();
            let f = Operand::Copy(Place::local(exn, MTy::Ptr));
            self.push(crate::Stmt::Call {
                dest: None,
                callee: crate::Callee::Runtime(crate::RuntimeFn::Release),
                args: vec![f],
            });
            self.stage_by_stage = known;
            self.open_temps();
            let v = self.expr_inner(e);
            self.stage_by_stage.clear();
            match out {
                Some(slot) => {
                    let ty = self.ty(e);
                    let v = self.take(v, ty);
                    self.release(Val::Op(Operand::Copy(slot)), ty);
                    self.store(slot, v);
                }
                None => {
                    let v = self.op(v, acc_m);
                    if let Operand::Copy(Place { base: crate::Base::Local(l), .. }) = v {
                        self.computed_again.push(l);
                    }
                    self.assign(acc, Rvalue::Use(v));
                }
            }
            self.close_temps();
            self.term_to(Terminator::Goto(after), after);
        }
        Some(match end {
            End::ForEach(_) => Val::None,
            End::Collect => Val::Op(Operand::Copy(out.expect("made above"))),
            _ => Val::Op(Operand::Copy(acc)),
        })
    }

    /// `source.map { .. }.filter { .. }.count`, or the same ending in
    /// `countWhere`, as one loop that builds no list, for elements of any
    /// type: strings and other references included (chapter 28.5).
    ///
    /// `stages` are innermost first. Each lambda only computes or calls
    /// the string methods that neither change anything nor fail, and at
    /// most one part can fail, so one loop does what the stages do one
    /// after the other. What a `map` gives is held until its element is
    /// done, then released: each holder is zero outside an element's turn,
    /// so a failure in the loop releases exactly what is held.
    ///
    /// A chain that ends in `map` or `filter` builds its list the same
    /// way: what the last `map` gave moves into the list, and an element
    /// that only passed filters gets a reference of the list's own.
    fn counted(&mut self, e: ExprId, source: ExprId, stages: &[Stage], end: End) -> Option<Val> {
        let last = match end {
            End::Count(f) => Some(f),
            _ => None,
        };
        if stages.is_empty() {
            return None;
        }
        let lambdas: Vec<ExprId> = stages
            .iter()
            .map(|s| match s {
                Stage::Map(f) | Stage::Filter(f) => *f,
            })
            .chain(last)
            .collect();
        // What the end computes with: the term of `sumOf`, the step of
        // `fold`, which takes the result so far as well.
        let (term, step) = match end {
            End::SumOf(f) => (Some(f), None),
            End::Fold(_, op) => (None, Some(op)),
            _ => (None, None),
        };
        let mut failing = 0;
        for &f in lambdas.iter().chain(&term).chain(&step) {
            let ExprKind::Lambda { params, body, .. } = &self.body.expr(f).kind else { return None };
            if params.len() != if Some(f) == step { 2 } else { 1 } || !self.computes(*body) {
                return None;
            }
            if params.iter().any(|p| self.l.mty(self.local_tys[p.0 as usize]).is_none())
                || self.l.mty(self.ty(*body)).is_none()
            {
                return None;
            }
            failing += usize::from(self.fails(*body));
        }
        // What the loop accumulates holds no reference: a number.
        let acc_ty = match end {
            End::Sum | End::SumOf(_) | End::Fold(..) => self.ty(e),
            _ => Ty::INT,
        };
        if self.l.managed(acc_ty) {
            return None;
        }
        let acc_m = self.l.mty(acc_ty)?;
        match end {
            // A sum of `Int` fails when it leaves `Int`.
            End::Sum | End::SumOf(_) if acc_ty == Ty::INT => failing += 1,
            // An action may do anything: no stage may fail after it ran
            // for an element before, nor read a variable it can change.
            End::ForEach(_) if failing > 0 || lambdas.iter().any(|f| self.reads_variable(self.lambda_body(*f))) => {
                return None;
            }
            _ => {}
        }
        if failing > 1 {
            return None;
        }
        let elem = self.l.list_elem(self.ty(source))?;
        self.l.mty(elem)?;
        for &f in lambdas.iter().chain(&term).chain(&step) {
            self.give_lambda_locals(f);
        }
        let list = self.expr(source);
        let list = self.op(list, MTy::Ptr);
        let block = self.ptr_local(list);
        let n = self.list_len(Operand::Copy(Place::local(block, MTy::Ptr)));
        // The action of `forEach`, a closure made once.
        let action = match end {
            End::ForEach(f) => {
                let v = self.expr(f);
                Some(self.pin(v, self.ty(f)))
            }
            _ => None,
        };
        // What each `map` gives, innermost first.
        let mut holders: Vec<(Place, Ty)> = Vec::new();
        for s in stages {
            if let Stage::Map(f) = s {
                let ty = self.ty(self.lambda_body(*f));
                let m = self.l.mty(ty)?;
                let t = self.temp(m);
                self.zero(t);
                self.own(super::rc::at(t), ty);
                holders.push((t, ty));
            }
        }
        let acc = self.temp(acc_m);
        let first = match end {
            End::Fold(init, _) => {
                let v = self.expr(init);
                self.op(v, acc_m)
            }
            _ if acc_m == MTy::F64 => Operand::Const(crate::Const::F64(0.0)),
            _ => self.int(0, acc_m),
        };
        self.assign(acc, Rvalue::Use(first));
        // The list a collecting chain builds, with room for every element.
        let out = match end {
            End::Collect => {
                let slot = self.temp(MTy::Ptr);
                let empty = self.empty_list();
                self.assign(slot, Rvalue::Use(empty));
                self.reserve_op(Operand::Addr(slot), self.ty(e), n);
                self.own(Val::Op(Operand::Copy(slot)), self.ty(e));
                Some(slot)
            }
            _ => None,
        };
        let i = self.temp(MTy::I64);
        let zero = self.int(0, MTy::I64);
        self.assign(i, Rvalue::Use(zero));
        let site = self.l.program.add_data(Vec::new());
        let num = Num::Int { bits: 64, signed: true };
        let (head, body, next, exit) = (self.new_block(), self.new_block(), self.new_block(), self.new_block());
        self.term_to(Terminator::Goto(head), head);
        let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), n, site));
        self.term_to(Terminator::Branch { cond: more, then: body, els: exit }, body);
        self.poll();
        let mut current = self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), Operand::Copy(i), elem)?;
        let mut held = holders.iter();
        // The type of `current`, and whether a holder owns it.
        let (mut current_ty, mut owned) = (elem, false);
        let tests = stages.iter().copied().chain(last.map(Stage::Filter));
        for stage in tests {
            self.open_temps();
            match stage {
                Stage::Map(f) => {
                    let v = self.lend(f, current);
                    let (t, ty) = *held.next().expect("a holder for each map");
                    let v = self.take(v, ty);
                    self.store(t, v);
                    self.close_temps();
                    current = t;
                    (current_ty, owned) = (ty, true);
                }
                Stage::Filter(f) => {
                    let keep = self.lend(f, current);
                    let keep = self.op(keep, MTy::I8);
                    let k = self.temp(MTy::I8);
                    self.assign(k, Rvalue::Use(keep));
                    self.close_temps();
                    let go = self.new_block();
                    self.term_to(Terminator::Branch { cond: Operand::Copy(k), then: go, els: next }, go);
                }
            }
        }
        match out {
            Some(slot) => {
                let block = self.ptr_local(Operand::Copy(slot));
                let len = Place { base: crate::Base::Deref(block), offset: crate::LIST_LEN, ty: MTy::I64 };
                let at = self.compute(MTy::I64, Rvalue::Use(Operand::Copy(len)));
                if let Some(place) = self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), at, current_ty) {
                    if owned {
                        // Moved: the holder has nothing left to release.
                        self.store(place, super::rc::at(current));
                        self.zero(current);
                    } else {
                        // Read once, so that the reference counted is the
                        // one stored.
                        let t = self.temp(current.ty);
                        self.store(t, super::rc::at(current));
                        self.retain(super::rc::at(t), current_ty);
                        self.store(place, super::rc::at(t));
                    }
                }
                self.bump_len(len, at, 1);
            }
            None => match end {
                End::Sum | End::SumOf(_) => {
                    let v = match term {
                        Some(f) => {
                            self.open_temps();
                            let v = self.lend(f, current);
                            let m = self.l.mty(self.ty(self.lambda_body(f)))?;
                            let v = self.op(v, m);
                            let t = self.temp(m);
                            self.assign(t, Rvalue::Use(v));
                            self.close_temps();
                            t
                        }
                        None => current,
                    };
                    let v = self.add_to(acc, acc_ty, Val::Op(Operand::Copy(v)));
                    let v = self.op(v, acc_m);
                    self.assign(acc, Rvalue::Use(v));
                }
                End::Fold(_, op) => {
                    let ExprKind::Lambda { params, body, .. } = &self.body.expr(op).kind else {
                        unreachable!("checked: a lambda")
                    };
                    let (so_far, item, body) = (params[0], params[1], *body);
                    self.open_temps();
                    for (p, value) in [(so_far, acc), (item, current)] {
                        if let Some(l) = self.locals[p.0 as usize] {
                            let m = self.func.locals[l.0 as usize];
                            self.store(Place::local(l, m), super::rc::at(value));
                        }
                    }
                    let v = self.expr(body);
                    let v = self.op(v, acc_m);
                    let t = self.temp(acc_m);
                    self.assign(t, Rvalue::Use(v));
                    self.close_temps();
                    self.assign(acc, Rvalue::Use(Operand::Copy(t)));
                }
                End::ForEach(f) => {
                    let action = action.expect("made above");
                    self.call_closure(action, self.ty(f), super::rc::at(current), current_ty);
                }
                _ => {
                    // At most the list's length: it cannot leave `Int`.
                    let one = self.int(1, MTy::I64);
                    self.assign(acc, Rvalue::Bin(BinOp::AddWrap, num, Operand::Copy(acc), one, site));
                }
            },
        }
        self.term_to(Terminator::Goto(next), next);
        for (t, ty) in holders {
            if self.l.managed(ty) {
                self.release(super::rc::at(t), ty);
                self.zero(t);
            }
        }
        let one = self.int(1, MTy::I64);
        self.assign(i, Rvalue::Bin(BinOp::Add, num, Operand::Copy(i), one, site));
        self.term_to(Terminator::Goto(head), exit);
        Some(match end {
            End::ForEach(_) => Val::None,
            _ => Val::Op(Operand::Copy(out.unwrap_or(acc))),
        })
    }

    /// Whether `e`, which only computes, reads a variable that code run
    /// between two elements could change: a `var`, an `inout` parameter
    /// or `self`.
    fn reads_variable(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Lit(_) => false,
            ExprKind::Local(l) => {
                let def = self.body.local(*l);
                def.mutable || def.boxed || def.inout || def.is_self
            }
            ExprKind::Unary(_, a) | ExprKind::Lift(a) => self.reads_variable(*a),
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => self.reads_variable(*a) || self.reads_variable(*b),
            ExprKind::If { cond, then, els } => {
                self.reads_variable(*cond) || self.reads_variable(*then) || els.is_some_and(|x| self.reads_variable(x))
            }
            ExprKind::Block { stmts, tail } => {
                stmts.iter().any(|s| match s {
                    hir::Stmt::Let { init: Some(i), .. } => self.reads_variable(*i),
                    hir::Stmt::Expr(x) => self.reads_variable(*x),
                    _ => true,
                }) || tail.is_some_and(|t| self.reads_variable(t))
            }
            ExprKind::Builtin(_, args) => args.iter().any(|a| self.reads_variable(*a)),
            ExprKind::Call { .. } => self
                .quiet_call(e)
                .is_none_or(|(r, args)| self.reads_variable(r) || args.iter().any(|a| self.reads_variable(*a))),
            _ => true,
        }
    }

    /// The body of the lambda `f` written here, its one parameter reading
    /// `value` where it is: lent, with no reference of its own.
    fn lend(&mut self, f: ExprId, value: Place) -> Val {
        let ExprKind::Lambda { params, body, .. } = &self.body.expr(f).kind else { unreachable!("a lambda") };
        let (p, body) = (params[0], *body);
        if let Some(l) = self.locals[p.0 as usize] {
            let m = self.func.locals[l.0 as usize];
            self.store(Place::local(l, m), super::rc::at(value));
        }
        self.expr(body)
    }

    /// Whether `e` only computes, as [`Self::pure`] says, or also calls
    /// methods of `String` that change nothing, show nothing and do not
    /// fail.
    fn computes(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => true,
            ExprKind::Unary(_, a) | ExprKind::Lift(a) => self.computes(*a),
            ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => self.computes(*a) && self.computes(*b),
            ExprKind::If { cond, then, els } => {
                self.computes(*cond) && self.computes(*then) && els.is_none_or(|x| self.computes(x))
            }
            ExprKind::Block { stmts, tail } => stmts.is_empty() && tail.is_some_and(|t| self.computes(t)),
            ExprKind::Call { .. } => {
                self.quiet_call(e).is_some_and(|(r, args)| self.computes(r) && args.iter().all(|a| self.computes(*a)))
            }
            // `text.byteCount` reads a length.
            ExprKind::Builtin(hir::Builtin::ByteCount, args) => args.iter().all(|a| self.computes(*a)),
            _ => false,
        }
    }

    /// The receiver and arguments of a call of a `String` method that
    /// only reads its text and cannot fail.
    fn quiet_call(&self, e: ExprId) -> Option<(ExprId, Vec<ExprId>)> {
        let ExprKind::Call { func, receiver: Some(r), args, defaults, .. } = &self.body.expr(e).kind else {
            return None;
        };
        if self.ty(*r) != Ty::Str || !defaults.is_empty() {
            return None;
        }
        let def = self.l.hir.func(*func);
        let short = def.name.rsplit('.').next().unwrap_or(&def.name);
        const QUIET: [&str; 9] =
            ["upper", "lower", "trim", "startsWith", "endsWith", "contains", "byteCount", "isEmpty", "isBlank"];
        if !QUIET.contains(&short) || args.iter().any(|(_, a)| self.ty(*a) != Ty::Str) {
            return None;
        }
        Some((*r, args.iter().map(|(_, a)| *a).collect()))
    }

    /// A call of the closure `f`, of type `fty`, with the one argument `v`
    /// of type `ty`; what it returns is dropped.
    fn call_closure(&mut self, f: Val, fty: Ty, v: Val, ty: Ty) {
        let ret = self.l.tys.fn_of(fty).expect("a function type").1;
        self.open_temps();
        let layout = self.l.fn_layout();
        let fat = self.mem(f, MTy::Agg(layout));
        let p = self.l.program.ptr_bytes;
        let mut operands = vec![Operand::Copy(fat.field(p, MTy::Ptr))];
        if let Some(m) = self.l.mty(ty) {
            operands.push(self.arg(v, m));
        }
        let dest = self.l.mty(ret).map(|t| self.temp(t));
        self.know_value(fat, fty);
        self.push(crate::Stmt::Call { dest, callee: crate::Callee::Indirect(fat.field(0, MTy::Ptr)), args: operands });
        let r = self.result_of(dest);
        self.own(r, ret);
        self.close_temps();
    }

    /// `acc + v`, checked as `+` is.
    fn add_to(&mut self, acc: Place, ty: Ty, v: Val) -> Val {
        let site = self.l.program.add_data(Vec::new());
        self.binary(site, hir::BinOp::Add, ty, Val::Op(Operand::Copy(acc)), v)
    }

    /// `recv.name(args)` for a member of the prelude's `List`, with every
    /// argument written and in order.
    fn list_call(&self, e: ExprId) -> Option<(&'static str, ExprId, Vec<ExprId>)> {
        let ExprKind::Call { func, receiver: Some(r), args, defaults, .. } = &self.body.expr(e).kind else {
            return None;
        };
        let def = self.l.hir.func(*func);
        let on_list = match def.kind {
            FuncKind::Method { adt, .. } => Some(adt) == self.l.hir.list,
            // `sum()`, on lists of numbers.
            FuncKind::Extension { recv, .. } => {
                matches!(self.l.tys.adt_of(recv), Some((a, _)) if Some(a) == self.l.hir.list)
                    && self.l.list_elem(recv).is_some_and(|t| matches!(t, Ty::INT | Ty::FLOAT))
            }
            _ => false,
        };
        if !on_list || !defaults.is_empty() {
            return None;
        }
        let short = def.name.rsplit('.').next().unwrap_or(&def.name);
        let name = ["map", "filter", "fold", "sum", "sumOf", "countWhere", "forEach", "count"]
            .into_iter()
            .find(|n| short == *n)?;
        let mut args = args.clone();
        args.sort_by_key(|(i, _)| *i);
        Some((name, *r, args.into_iter().map(|(_, a)| a).collect()))
    }

    fn lambda_body(&self, f: ExprId) -> ExprId {
        match &self.body.expr(f).kind {
            ExprKind::Lambda { body, .. } => *body,
            _ => unreachable!("checked: a lambda"),
        }
    }

    /// A lambda written in place whose body only computes.
    fn pure_lambda(&self, f: ExprId) -> bool {
        matches!(&self.body.expr(f).kind, ExprKind::Lambda { body, .. } if self.pure(*body))
    }

    /// Whether the computation `e`, which is `pure`, can fail: integer
    /// arithmetic that can overflow or divide by zero.
    fn fails(&self, e: ExprId) -> bool {
        let int = |x: ExprId| matches!(self.ty(x), Ty::Int(_));
        match &self.body.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => false,
            ExprKind::Builtin(hir::Builtin::ByteCount, args) => args.iter().any(|a| self.fails(*a)),
            ExprKind::Call { .. } if self.quiet_call(e).is_some() => {
                let (r, args) = self.quiet_call(e).expect("checked");
                self.fails(r) || args.iter().any(|a| self.fails(*a))
            }
            ExprKind::Unary(op, a) => (*op == hir::UnOp::Neg && int(*a)) || self.fails(*a),
            ExprKind::Lift(a) => self.fails(*a),
            ExprKind::Binary(op, a, b) => {
                use hir::BinOp as B;
                let here = int(*a)
                    && match op {
                        B::Add | B::Sub | B::Mul | B::Pow | B::MatMul => true,
                        // A constant divisor other than 0 and -1 divides
                        // every number; a constant count below the width
                        // shifts every number.
                        B::Div | B::Rem => {
                            !matches!(self.body.expr(*b).kind, ExprKind::Lit(hir::Lit::Int(d)) if d != 0 && d != -1)
                        }
                        B::Shl | B::Shr => {
                            !matches!(self.body.expr(*b).kind, ExprKind::Lit(hir::Lit::Int(d)) if (0..8).contains(&d))
                        }
                        _ => false,
                    };
                here || self.fails(*a) || self.fails(*b)
            }
            ExprKind::Logic(_, a, b) => self.fails(*a) || self.fails(*b),
            ExprKind::If { cond, then, els } => {
                self.fails(*cond) || self.fails(*then) || els.is_some_and(|x| self.fails(x))
            }
            ExprKind::Block { stmts, tail } => {
                stmts.iter().any(|s| match s {
                    hir::Stmt::Let { init: Some(i), .. } => self.fails(*i),
                    hir::Stmt::Expr(x) => self.fails(*x),
                    _ => true,
                }) || tail.is_some_and(|t| self.fails(t))
            }
            _ => true,
        }
    }

    fn pure(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => true,
            ExprKind::Unary(_, a) | ExprKind::Lift(a) => self.pure(*a),
            // These can fail: see `fails`.
            ExprKind::Binary(_, a, b) => self.pure(*a) && self.pure(*b),
            ExprKind::Logic(_, a, b) => self.pure(*a) && self.pure(*b),
            ExprKind::If { cond, then, els } => {
                self.pure(*cond) && self.pure(*then) && els.is_none_or(|x| self.pure(x))
            }
            ExprKind::Block { stmts, tail } => {
                stmts.iter().all(|s| match s {
                    hir::Stmt::Let { init: Some(i), .. } => self.pure(*i),
                    hir::Stmt::Expr(x) => self.pure(*x),
                    _ => false,
                }) && tail.is_none_or(|t| self.pure(t))
            }
            _ => false,
        }
    }

    /// Locals for the lambda's own variables, which its body, written into
    /// this function, uses.
    pub(super) fn give_lambda_locals(&mut self, f: ExprId) {
        let ExprKind::Lambda { locals: (start, end), .. } = self.body.expr(f).kind else { return };
        // Those of its lambdas too, which are written here with it.
        let late: Vec<usize> = self.body.late_locals.iter().map(|(l, _)| l.0 as usize).collect();
        for i in (start as usize..end as usize).chain(late) {
            if self.locals[i].is_none()
                && let Some(m) = self.l.mty(self.local_tys[i])
            {
                self.locals[i] = Some(self.new_local(m));
            }
        }
    }

    /// The body of the lambda `f`, written here with its parameters set to
    /// `values`.
    pub(super) fn apply(&mut self, f: ExprId, values: &[Place]) -> Val {
        let ExprKind::Lambda { params, body, .. } = &self.body.expr(f).kind else { unreachable!("a lambda") };
        let (params, body) = (params.clone(), *body);
        for (p, v) in params.iter().zip(values) {
            if let Some(l) = self.locals[p.0 as usize] {
                let m = self.func.locals[l.0 as usize];
                self.assign(Place::local(l, m), Rvalue::Use(Operand::Copy(*v)));
            }
        }
        self.expr(body)
    }

    /// A read of a `const` whose value is a literal: a call of a function
    /// with no parameters whose body is that literal.
    fn literal_const(&self, e: ExprId) -> bool {
        let ExprKind::Call { func, receiver: None, args, .. } = &self.body.expr(e).kind else { return false };
        let def = self.l.hir.func(*func);
        if !args.is_empty() || !def.params.is_empty() || !def.generics.is_empty() || def.kind != FuncKind::Free {
            return false;
        }
        let Some(body) = &def.body else { return false };
        body.root.is_some_and(|r| matches!(body.expr(r).kind, ExprKind::Lit(_)))
    }

    /// `recv.name(args)` for a member of the prelude's `Seq` that a fused
    /// sequence is made of, with every argument written and in order:
    /// `map`, `filter` and `take`; the ends `fold`, `forEach` and
    /// `countAll` of a sequence that cannot fail; and the sources
    /// `Seq.iterate`, `Seq.of` and `List.lazy`. The receiver of a static
    /// member is `None`.
    fn seq_call(&self, e: ExprId) -> Option<(&'static str, Option<ExprId>, Vec<ExprId>)> {
        let ExprKind::Call { func, receiver, args, defaults, .. } = &self.body.expr(e).kind else {
            return None;
        };
        let hir = self.l.hir;
        let def = hir.func(*func);
        if def.span.file != hir.prelude_file || !defaults.is_empty() {
            return None;
        }
        let is_seq = |a: hir::AdtId| hir.adts[a.0 as usize].name == "Seq";
        let short = def.name.rsplit('.').next().unwrap_or(&def.name);
        let names: &[&'static str] = match def.kind {
            FuncKind::Method { adt, .. } if is_seq(adt) && receiver.is_some() => &["map", "filter", "take"],
            FuncKind::Static { adt } if is_seq(adt) && receiver.is_none() => &["iterate", "of"],
            FuncKind::Extension { recv, .. } if receiver.is_some() => match self.l.tys.adt_of(recv) {
                // The ends of a sequence whose error type is `Never`.
                Some((a, targs)) if is_seq(a) && targs.get(1) == Some(&Ty::Never) => &["fold", "forEach", "countAll"],
                Some((a, _)) if Some(a) == hir.list => &["lazy"],
                _ => &[],
            },
            _ => &[],
        };
        let name = names.iter().copied().find(|n| short == *n)?;
        let mut args = args.clone();
        args.sort_by_key(|(i, _)| *i);
        Some((name, *receiver, args.into_iter().map(|(_, a)| a).collect()))
    }

    /// A chain over a `Seq` that cannot fail, made and run in the same
    /// expression, as one loop (chapter 28.5): `Seq.iterate(seed) { .. }`,
    /// `Seq.of(list)` or `list.lazy()`, then `map`, `filter` and `take` in
    /// any order, ending in `fold`, `forEach` or `countAll`. A sequence
    /// runs element by element already, so the loop does what the chain
    /// does in the same order, failures included: each `take` is asked
    /// before anything upstream of it is pulled, `iterate`'s step runs
    /// only for an element that is pulled, and the arguments are computed
    /// in the order the chain is made. The lambdas are written in place
    /// and only compute, and every element and result is a number, a
    /// `Bool` or a `Char`, so nothing in the loop is counted.
    pub(super) fn seq_fused(&mut self, e: ExprId) -> Option<Val> {
        #[derive(Clone, Copy)]
        enum SeqStage {
            Map(ExprId),
            Filter(ExprId),
            Take(ExprId),
        }
        if !self.stage_by_stage.is_empty() {
            return None;
        }
        let (name, recv, args) = self.seq_call(e)?;
        let end = match (name, args.as_slice()) {
            ("fold", [init, op]) => End::Fold(*init, *op),
            ("forEach", [f]) => End::ForEach(*f),
            ("countAll", []) => End::Len,
            _ => return None,
        };
        let mut stages = Vec::new();
        let mut source = recv?;
        // The source: `Seq.iterate(seed, step)`, or a list read in order.
        let (seed, step, list) = loop {
            let (name, r, a) = self.seq_call(source)?;
            match (name, r, a.as_slice()) {
                ("map", Some(_), [f]) => stages.push(SeqStage::Map(*f)),
                ("filter", Some(_), [f]) => stages.push(SeqStage::Filter(*f)),
                ("take", Some(_), [n]) => stages.push(SeqStage::Take(*n)),
                ("iterate", None, [seed, step]) => break (Some(*seed), Some(*step), None),
                ("of", None, [list]) => break (None, None, Some(*list)),
                ("lazy", Some(r), []) => break (None, None, Some(r)),
                _ => return None,
            }
            source = r.expect("a member");
        };
        stages.reverse();
        let lambdas: Vec<ExprId> = stages
            .iter()
            .filter_map(|s| match s {
                SeqStage::Map(f) | SeqStage::Filter(f) => Some(*f),
                SeqStage::Take(_) => None,
            })
            .chain(step)
            .chain(match end {
                End::Fold(_, f) => Some(f),
                _ => None,
            })
            .collect();
        if !lambdas.iter().all(|&f| self.pure_lambda(f)) {
            return None;
        }
        // What is computed before the loop only computes too, so the
        // order it runs in beside the lambdas cannot be seen.
        let counts: Vec<ExprId> = stages
            .iter()
            .filter_map(|s| match s {
                SeqStage::Take(n) => Some(*n),
                _ => None,
            })
            .collect();
        let init = match end {
            End::Fold(i, _) => Some(i),
            _ => None,
        };
        if !seed.iter().chain(&counts).chain(&init).all(|&x| self.pure(x) || self.literal_const(x)) {
            return None;
        }
        // An action can change a variable a stage reads.
        if let End::ForEach(_) = end
            && lambdas.iter().any(|&f| self.reads_variable(self.lambda_body(f)))
        {
            return None;
        }
        let (_, targs) = self.l.tys.adt_of(self.ty(recv?))?;
        let elem = *targs.first()?;
        let simple = |t: Ty| matches!(t, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char);
        let mut tys = vec![elem];
        if let Some(list) = list {
            tys.push(self.l.list_elem(self.ty(list))?);
        }
        if let Some(i) = init {
            tys.extend([self.ty(i), self.ty(e)]);
        }
        for &f in &lambdas {
            let ExprKind::Lambda { params, body, .. } = &self.body.expr(f).kind else { return None };
            tys.extend(params.iter().map(|p| self.local_tys[p.0 as usize]));
            tys.push(self.ty(*body));
        }
        for &n in &counts {
            tys.push(self.ty(n));
        }
        if !tys.iter().all(|&t| simple(t) && self.l.mty(t).is_some()) {
            return None;
        }
        for &f in &lambdas {
            self.give_lambda_locals(f);
        }
        let elem_m = self.l.mty(elem)?;
        let num = Num::Int { bits: 64, signed: true };
        let site = self.l.program.add_data(Vec::new());
        // The source's state, in the order the chain is made: the seed or
        // the list, then each `take`'s count, then what the end starts
        // with.
        let cur = self.temp(elem_m);
        let started = self.temp(MTy::I8);
        let mut walk = None;
        if let Some(seed) = seed {
            let v = self.expr(seed);
            let v = self.op(v, elem_m);
            self.assign(cur, Rvalue::Use(v));
            let no = self.int(0, MTy::I8);
            self.assign(started, Rvalue::Use(no));
        }
        if let Some(list) = list {
            let v = self.expr(list);
            let v = self.op(v, MTy::Ptr);
            let block = self.ptr_local(v);
            let n = self.list_len(Operand::Copy(Place::local(block, MTy::Ptr)));
            let at = self.temp(MTy::I64);
            let zero = self.int(0, MTy::I64);
            self.assign(at, Rvalue::Use(zero));
            walk = Some((block, n, at));
        }
        let mut lefts = Vec::new();
        for &n in &counts {
            let v = self.expr(n);
            let v = self.op(v, MTy::I64);
            let left = self.temp(MTy::I64);
            self.assign(left, Rvalue::Use(v));
            lefts.push(left);
        }
        let action = match end {
            End::ForEach(f) => {
                let v = self.expr(f);
                Some(self.pin(v, self.ty(f)))
            }
            _ => None,
        };
        let acc_ty = match end {
            End::Fold(..) => self.ty(e),
            _ => Ty::INT,
        };
        let acc_m = self.l.mty(acc_ty)?;
        let acc = self.temp(acc_m);
        let first = match end {
            End::Fold(i, _) => {
                let v = self.expr(i);
                self.op(v, acc_m)
            }
            _ => self.int(0, acc_m),
        };
        self.assign(acc, Rvalue::Use(first));

        let (head, exit) = (self.new_block(), self.new_block());
        let pull = self.new_block();
        self.term_to(Terminator::Goto(head), head);
        // Every `take` is asked before anything is pulled.
        for &left in &lefts {
            let zero = self.int(0, MTy::I64);
            let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Gt, num, Operand::Copy(left), zero, site));
            let go = self.new_block();
            self.term_to(Terminator::Branch { cond: more, then: go, els: exit }, go);
        }
        self.term_to(Terminator::Goto(pull), pull);
        let mut current = self.temp(elem_m);
        if let Some((block, n, at)) = walk {
            let more = self.compute(MTy::I8, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(at), n, site));
            let body = self.new_block();
            self.term_to(Terminator::Branch { cond: more, then: body, els: exit }, body);
            let place = self.elem_place(Operand::Copy(Place::local(block, MTy::Ptr)), Operand::Copy(at), elem)?;
            self.assign(current, Rvalue::Use(Operand::Copy(place)));
            let one = self.int(1, MTy::I64);
            self.assign(at, Rvalue::Bin(BinOp::Add, num, Operand::Copy(at), one, site));
        } else {
            // `iterate`: the seed first, then the step of the element
            // before, run only when the next element is pulled.
            let (again, once, join) = (self.new_block(), self.new_block(), self.new_block());
            self.term_to(Terminator::Branch { cond: Operand::Copy(started), then: again, els: once }, again);
            let made = self.apply(step.expect("iterate"), &[cur]);
            let made = self.op(made, elem_m);
            self.assign(cur, Rvalue::Use(made));
            self.term_to(Terminator::Goto(join), once);
            let yes = self.int(1, MTy::I8);
            self.assign(started, Rvalue::Use(yes));
            self.term_to(Terminator::Goto(join), join);
            self.assign(current, Rvalue::Use(Operand::Copy(cur)));
        }
        // A cancellation leaves as it is.
        self.poll();
        let mut lefts = lefts.into_iter();
        let mut stage_ty = elem;
        for stage in stages {
            match stage {
                SeqStage::Map(f) => {
                    let out = self.apply(f, &[current]);
                    let m = self.l.mty(self.ty(self.lambda_body(f)))?;
                    let t = self.temp(m);
                    let out = self.op(out, m);
                    self.assign(t, Rvalue::Use(out));
                    current = t;
                    stage_ty = self.ty(self.lambda_body(f));
                }
                SeqStage::Filter(f) => {
                    let keep = self.apply(f, &[current]);
                    let keep = self.op(keep, MTy::I8);
                    let go = self.new_block();
                    self.term_to(Terminator::Branch { cond: keep, then: go, els: head }, go);
                }
                SeqStage::Take(_) => {
                    // Above zero, asked at the head: one less cannot fail.
                    let left = lefts.next().expect("one per take");
                    let one = self.int(1, MTy::I64);
                    self.assign(left, Rvalue::Bin(BinOp::SubWrap, num, Operand::Copy(left), one, site));
                }
            }
        }
        match end {
            End::Fold(_, op) => {
                let v = self.apply(op, &[acc, current]);
                let v = self.op(v, acc_m);
                self.assign(acc, Rvalue::Use(v));
            }
            End::ForEach(f) => {
                let action = action.expect("made above");
                self.call_closure(action, self.ty(f), Val::Op(Operand::Copy(current)), stage_ty);
            }
            _ => {
                let one = self.int(1, MTy::I64);
                self.assign(acc, Rvalue::Bin(BinOp::Add, num, Operand::Copy(acc), one, site));
            }
        }
        self.term_to(Terminator::Goto(head), exit);
        Some(match end {
            End::ForEach(_) => Val::None,
            _ => Val::Op(Operand::Copy(acc)),
        })
    }
}
