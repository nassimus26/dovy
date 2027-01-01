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
    Notes(Vec<Step>, Part),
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
            Act::Notes(path, part) => {
                let mut path = path.clone();
                path.push(step);
                Act::Notes(path, part.clone())
            }
            act => act.clone(),
        }
    }
}

impl BodyCk<'_> {
    /// `{ var met = true; for x in v { ... met = false }; met }`, which
    /// fails where no decoder is told.
    pub(super) fn each_meets(&mut self, v: LocalId, ty: Ty, w: &Within, range: TextRange) -> Option<ExprId> {
        if let Some((shown, help)) = self.untested(ty, w, &mut Vec::new()) {
            self.error_help(range, format!("a decoder cannot test what is inside a `{shown}`"), help);
            return None;
        }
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

    /// `e`, an argument or a field given by a name found while the program
    /// runs, once each value inside it was tested: `{ let v = e; test; v }`.
    /// What cannot be tested fails there, as no one else reads the name.
    pub(super) fn parts_tested(&mut self, e: ExprId, w: &Within) -> ExprId {
        let (ty, range) = (self.ty(e), self.range(e));
        if w.parts.is_empty() || matches!(ty, Ty::Error | Ty::Never) {
            return e;
        }
        let w = w.without_own();
        let Some(cond) = w.any_cond() else { return e };
        let v = self.temp(ty);
        let mut stmts = vec![Stmt::Let { local: v, init: Some(e) }];
        let (fine, text) = if let Some((shown, _)) = self.untested(ty, &w, &mut Vec::new()) {
            let no = self.alloc(ExprKind::Lit(Lit::Bool(false)), Ty::Bool, range);
            (
                no,
                format!(
                    "what is inside a `{shown}` cannot be tested, so it is not given by name while the program runs"
                ),
            )
        } else {
            let met = self.temp(Ty::Bool);
            self.body.locals[met.0 as usize].mutable = true;
            let yes = self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range);
            stmts.push(Stmt::Let { local: met, init: Some(yes) });
            stmts.extend(self.each(v, ty, &w, &Act::Clears(met), range));
            let (shown, of) = (within::show(self.cx, ty, &w), &self.cx.hir.conds[cond as usize].text);
            let text = format!("this is not a `{shown}`: a value in it does not meet `{of}`");
            (self.alloc(ExprKind::Local(met), Ty::Bool, range), text)
        };
        let text = self.alloc(ExprKind::Lit(Lit::Str(text)), Ty::Str, range);
        stmts.push(Stmt::Expr(self.alloc(ExprKind::Builtin(Builtin::Require, vec![fine, text]), Ty::Unit, range)));
        let tail = self.alloc(ExprKind::Local(v), ty, range);
        self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, ty, range)
    }

    /// Tells a decoder of each value inside `v`, the field `part`, that
    /// breaks its condition.
    pub(super) fn each_noted(&mut self, part: &Part, v: LocalId, ty: Ty, w: &Within, range: TextRange) -> Vec<Stmt> {
        // Said where the value is made.
        if self.untested(ty, w, &mut Vec::new()).is_some() {
            return Vec::new();
        }
        let act = Act::Notes(vec![Step::Text(part.name.clone())], part.clone());
        self.each(v, ty, w, &act, range)
    }

    /// What is inside `ty` that no decoder can test, as it is shown, and
    /// what to write instead; `around` are the types it is inside of.
    fn untested(&mut self, ty: Ty, w: &Within, around: &mut Vec<Ty>) -> Option<(String, String)> {
        if w.parts.is_empty() {
            return None;
        }
        let hir = &self.cx.hir;
        if let Some(inner) = hir.inner(ty) {
            return self.untested(inner, &w.part(0), around);
        }
        let shown = within::show(self.cx, ty, &w.without_own());
        let other = "it tests what is in a list, a map, a tuple, a value, a class or a nullable type: write the base \
                     type here";
        let Some((adt, _)) = hir.adt_of(ty) else { return Some((shown, other.into())) };
        if Some(adt) == hir.list || Some(adt) == hir.map {
            let parts = parts_of(hir, ty);
            return parts.iter().enumerate().find_map(|(i, t)| self.untested(*t, &w.part(i), around));
        }
        let def = hir.adts[adt.0 as usize].clone();
        let class = def.kind == AdtKind::Class;
        let known = match def.kind {
            AdtKind::Value => true,
            AdtKind::Class => !hir.std_files.contains(&hir.funcs[def.ctor.0 as usize].span.file),
            AdtKind::Enum => false,
        };
        if !known {
            return Some((shown, other.into()));
        }
        if class && def.open {
            let help = format!(
                "`{}` is an `open class`, and a class that extends it may hold more: write the base type here",
                def.name
            );
            return Some((shown, help));
        }
        // One that holds a longer type of itself has no end either.
        if around.contains(&ty) || around.len() > 32 {
            return Some((shown, format!("a `{}` holds others like it: write the base type here", def.name)));
        }
        around.push(ty);
        let (bound, subst) = (within::bindings(hir, ty, w), hir.adt_subst(ty));
        let found = def.fields.iter().find_map(|f| {
            let asked = with(&self.cx.hir, f.ty, &Within::default(), &bound);
            if asked.is_none() {
                return None;
            }
            // Another variable may hold the same object as one of the base
            // type, and change the field after the test.
            if class && f.mutable {
                let help = format!(
                    "its field `{}` can change after the test: make it a `let`, or write the base type here",
                    f.name
                );
                return Some((shown.clone(), help));
            }
            let t = self.cx.hir.subst(f.ty, &subst);
            self.untested(t, &asked, around)
        });
        around.pop();
        found
    }

    fn each(&mut self, v: LocalId, ty: Ty, w: &Within, act: &Act, range: TextRange) -> Vec<Stmt> {
        let mut out = Vec::new();
        if let Some(c) = w.own {
            out.extend(self.tested_once(v, ty, c, act, range));
        }
        if w.parts.is_empty() {
            return out;
        }
        if let Some(inner) = self.cx.hir.inner(ty) {
            let read = self.alloc(ExprKind::Local(v), ty, range);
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
                let read = self.alloc(ExprKind::Local(v), ty, range);
                let keys = self.member_of(read, "keys", range, range);
                let (keys_ty, all) = (self.ty(keys), self.temp(self.ty(keys)));
                // A key that no message shows is told by its place (32.13).
                let own = w.part(0).own;
                let shown = !matches!(act, Act::Notes(_, part) if part.hidden)
                    && !own.is_some_and(|c| super::secret::may_be_inside(self.cx, c));
                let by_key = shown.then_some((all, keys_ty, parts[0]));
                out.push(Stmt::Let { local: all, init: Some(keys) });
                let named = act.then(Step::Text(".keys".into()));
                out.extend(self.each_element(all, keys_ty, (parts[0], &w.part(0)), by_key, &named, range));
                if !w.part(1).is_none() {
                    let read = self.alloc(ExprKind::Local(v), ty, range);
                    let values = self.member_of(read, "values", range, range);
                    let (values_ty, held) = (self.ty(values), self.temp(self.ty(values)));
                    out.push(Stmt::Let { local: held, init: Some(values) });
                    out.extend(self.each_element(held, values_ty, (parts[1], &w.part(1)), by_key, act, range));
                }
            }
            Some(a) if Some(a) == self.cx.hir.set => {
                let read = self.alloc(ExprKind::Local(v), ty, range);
                let held = self.member_of(read, "map", range, range);
                let elems = self.member_of(held, "keys", range, range);
                let (elems_ty, all) = (self.ty(elems), self.temp(self.ty(elems)));
                out.push(Stmt::Let { local: all, init: Some(elems) });
                out.extend(self.each_element(all, elems_ty, (parts[0], &w.part(0)), None, act, range));
            }
            // What is left is a value or a class: `untested` refused the rest.
            Some(a) => {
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
            None => {}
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
            Act::Notes(path, part) => {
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
                self.note_unmet_at((name, part), (v, ty), test, c, range)
            }
        }
    }
}
