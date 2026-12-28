// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The values inside a value, tested one by one (chapter 32.2): a decoder
//! that reads a `List<Port>` tests each port it read before it makes the
//! value with that field, and tells which one breaks its condition.

use super::enforce::function;
use super::unmet::Part;
use super::*;
use crate::within::{self, parts_of, with};

/// What is done with a value that does not meet its condition.
#[derive(Clone)]
enum Act {
    /// The local becomes `false`.
    Clears(LocalId),
    /// A decoder is told, of this place.
    Notes(Vec<Step>, bool),
}

#[derive(Clone)]
enum Step {
    Text(String),
    /// The value of a local, between brackets.
    At(LocalId),
}

impl Act {
    fn then(&self, step: Step) -> Act {
        match self {
            Act::Notes(path, hidden) => {
                let mut path = path.clone();
                path.push(step);
                Act::Notes(path, *hidden)
            }
            act => act.clone(),
        }
    }
}

impl BodyCk<'_> {
    /// `{ var met = true; for x in v { ... met = false }; met }`, which
    /// fails where no decoder is told.
    pub(super) fn each_meets(&mut self, v: LocalId, ty: Ty, w: &Within, range: TextRange) -> Option<ExprId> {
        let met = self.temp(Ty::Bool);
        self.body.locals[met.0 as usize].mutable = true;
        let yes = self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range);
        let mut stmts = vec![Stmt::Let { local: met, init: Some(yes) }];
        stmts.extend(self.each(v, ty, w, &Act::Clears(met), range));
        let read = self.alloc(ExprKind::Local(met), Ty::Bool, range);
        let told = self.plain_call(function(self.cx, "__collects")?, Vec::new(), Ty::Bool, range);
        let fine = self.alloc(ExprKind::Logic(Logic::Or, read, told), Ty::Bool, range);
        let (shown, cond) = (within::show(self.cx, ty, w), w.any_cond()?);
        let text =
            format!("this is not a `{shown}`: a value in it does not meet `{}`", self.cx.hir.conds[cond as usize].text);
        let text = self.alloc(ExprKind::Lit(Lit::Str(text)), Ty::Str, range);
        stmts.push(Stmt::Expr(self.alloc(ExprKind::Builtin(Builtin::Require, vec![fine, text]), Ty::Unit, range)));
        let tail = self.alloc(ExprKind::Local(met), Ty::Bool, range);
        Some(self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, Ty::Bool, range))
    }

    /// Tells a decoder of each value inside `v`, the field `part`, that
    /// breaks its condition.
    pub(super) fn each_noted(&mut self, part: &Part, v: LocalId, ty: Ty, w: &Within, range: TextRange) -> Vec<Stmt> {
        let act = Act::Notes(vec![Step::Text(part.name.clone())], part.hidden);
        self.each(v, ty, w, &act, range)
    }

    fn each(&mut self, v: LocalId, ty: Ty, w: &Within, act: &Act, range: TextRange) -> Vec<Stmt> {
        let mut out = Vec::new();
        if let Some(c) = w.own {
            out.extend(self.tested_once(v, ty, c, act, range));
        }
        if w.parts.is_empty() {
            return out;
        }
        let read = self.alloc(ExprKind::Local(v), ty, range);
        if let Some(inner) = self.cx.hir.inner(ty) {
            let some = self.alloc(ExprKind::IsNull { value: read, negated: true }, Ty::Bool, range);
            let read = self.alloc(ExprKind::Local(v), ty, range);
            let (held, local) = (self.alloc(ExprKind::NonNull(read), inner, range), self.temp(inner));
            let mut stmts = vec![Stmt::Let { local, init: Some(held) }];
            stmts.extend(self.each(local, inner, &w.part(0), act, range));
            let then = self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range);
            out.push(Stmt::Expr(self.alloc(ExprKind::If { cond: some, then, els: None }, Ty::Unit, range)));
            return out;
        }
        let adt = self.cx.hir.adt_of(ty).map(|(a, _)| a);
        let parts = parts_of(&self.cx.hir, ty);
        match adt {
            Some(a) if Some(a) == self.cx.hir.list => {
                out.extend(self.each_element(v, ty, (parts[0], &w.part(0)), None, act, range));
            }
            Some(a) if Some(a) == self.cx.hir.map => {
                let keys = self.member_of(read, "keys", range, range);
                let (keys_ty, all) = (self.ty(keys), self.temp(self.ty(keys)));
                out.push(Stmt::Let { local: all, init: Some(keys) });
                out.extend(self.each_element(all, keys_ty, (parts[0], &w.part(0)), None, act, range));
                if !w.part(1).is_none() {
                    let read = self.alloc(ExprKind::Local(v), ty, range);
                    let values = self.member_of(read, "values", range, range);
                    let (values_ty, held) = (self.ty(values), self.temp(self.ty(values)));
                    out.push(Stmt::Let { local: held, init: Some(values) });
                    let keys = Some((all, keys_ty, parts[0]));
                    out.extend(self.each_element(held, values_ty, (parts[1], &w.part(1)), keys, act, range));
                }
            }
            Some(a) if self.cx.hir.adts[a.0 as usize].kind == AdtKind::Value => {
                let bound = within::bindings(&self.cx.hir, ty, w);
                let subst = self.cx.hir.adt_subst(ty);
                for (index, f) in self.cx.hir.adts[a.0 as usize].fields.clone().into_iter().enumerate() {
                    // What the field asks for itself holds since it was made.
                    let asked = with(&self.cx.hir, f.ty, &Within::default(), &bound);
                    if asked.is_none() {
                        continue;
                    }
                    let (t, base) = (self.cx.hir.subst(f.ty, &subst), self.alloc(ExprKind::Local(v), ty, range));
                    let (field, local) = (self.alloc(ExprKind::Field { base, index }, t, range), self.temp(t));
                    out.push(Stmt::Let { local, init: Some(field) });
                    let at = act.then(Step::Text(format!(".{}", f.name)));
                    out.extend(self.each(local, t, &asked, &at, range));
                }
            }
            // Said once, where the value is tested.
            _ if matches!(act, Act::Notes(..)) => {}
            _ => {
                let shown = within::show(self.cx, ty, w);
                self.error_help(
                    range,
                    format!("a decoder cannot test what is inside a `{shown}`"),
                    "it tests what is in a list, a map, a tuple, a value or a nullable type: write the base type here",
                );
            }
        }
        out
    }

    /// The elements of the list `v`, of the type `elem` with its
    /// conditions; `keys` are those of the map it is the values of.
    fn each_element(
        &mut self,
        v: LocalId,
        ty: Ty,
        (elem, w): (Ty, &Within),
        keys: Option<(LocalId, Ty, Ty)>,
        act: &Act,
        range: TextRange,
    ) -> Vec<Stmt> {
        if w.is_none() {
            return Vec::new();
        }
        let (var, at) = (self.temp(elem), self.temp(Ty::INT));
        self.body.locals[at.0 as usize].mutable = true;
        let (mut stmts, mut place) = (Vec::new(), at);
        if let Some((all, all_ty, key)) = keys
            && matches!(act, Act::Notes(..))
            && let Some(Member::Method(get)) =
                self.cx.members[self.cx.hir.list.map_or(0, |l| l.0 as usize)].get("get").copied()
        {
            let recv = self.alloc(ExprKind::Local(all), all_ty, range);
            let index = self.alloc(ExprKind::Local(at), Ty::INT, range);
            let call = ExprKind::Call {
                func: get,
                receiver: Some(recv),
                args: vec![(0, index)],
                defaults: Vec::new(),
                targs: vec![key],
            };
            let read = self.alloc(call, key, range);
            place = self.temp(key);
            stmts.push(Stmt::Let { local: place, init: Some(read) });
        }
        stmts.extend(self.each(var, elem, w, &act.then(Step::At(place)), range));
        let (one, target) =
            (self.alloc(ExprKind::Lit(Lit::Int(1)), Ty::INT, range), self.alloc(ExprKind::Local(at), Ty::INT, range));
        stmts.push(Stmt::CompoundAssign { target, op: BinOp::Add, value: one });
        let body = self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range);
        let (zero, list) =
            (self.alloc(ExprKind::Lit(Lit::Int(0)), Ty::INT, range), self.alloc(ExprKind::Local(v), ty, range));
        let each = self.alloc(ExprKind::ForEach { var, list, body }, Ty::Unit, range);
        vec![Stmt::Let { local: at, init: Some(zero) }, Stmt::Expr(each)]
    }

    fn tested_once(&mut self, v: LocalId, ty: Ty, c: u32, act: &Act, range: TextRange) -> Option<Stmt> {
        let cond = self.cx.hir.conds[c as usize].clone();
        let test = self.test_of(v, ty, &cond, range);
        match act {
            Act::Clears(met) => {
                let (no, target) = (
                    self.alloc(ExprKind::Lit(Lit::Bool(false)), Ty::Bool, range),
                    self.alloc(ExprKind::Local(*met), Ty::Bool, range),
                );
                let broken = self.alloc(ExprKind::Unary(UnOp::Not, test), Ty::Bool, range);
                let stmts = vec![Stmt::Assign { target, value: no }];
                let then = self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range);
                Some(Stmt::Expr(self.alloc(ExprKind::If { cond: broken, then, els: None }, Ty::Unit, range)))
            }
            Act::Notes(path, hidden) => {
                let mut parts = Vec::new();
                for step in path {
                    match step {
                        Step::Text(t) => parts.push(InterpPart::Text(t.clone())),
                        Step::At(l) => {
                            let read = self.alloc(ExprKind::Local(*l), self.body.locals[l.0 as usize].ty, range);
                            parts.extend([
                                InterpPart::Text("[".into()),
                                InterpPart::Expr(read),
                                InterpPart::Text("]".into()),
                            ]);
                        }
                    }
                }
                let name = self.alloc(ExprKind::Interp(parts), Ty::Str, range);
                self.note_unmet_at((name, *hidden), (v, ty), test, &cond, range)
            }
        }
    }
}
