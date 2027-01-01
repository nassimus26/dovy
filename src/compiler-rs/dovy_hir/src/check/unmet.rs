// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A value made for a decoder or for `T.checked` with a field that breaks
//! the condition of its type (chapter 32.2). The value is not built: what
//! it breaks is noted, the constructor's call ends as a failure does, and
//! `src/std/validation` gives what was noted.

use super::enforce::function;
use super::*;
use crate::conds::{Cond, LEAST, MOST, Subject};
use crate::within::Within;

/// What a decoder says of a value that does not meet `cond`, in the words
/// of the constraints of 24.1.
fn must(cond: &Cond) -> String {
    if !cond.opaque.is_empty() || !cond.sums.is_empty() {
        return format!("must meet `{}`", cond.text);
    }
    let what = match cond.subject {
        Subject::It => "",
        Subject::Count => "count ",
        Subject::Bytes => "byteCount ",
        Subject::Float | Subject::Fields => return format!("must meet `{}`", cond.text),
    };
    match cond.set.0[..] {
        [(1, hi)] if !what.is_empty() && hi >= MOST => "must not be empty".to_string(),
        [(lo, hi)] if lo == hi => format!("{what}must be {lo}"),
        [(lo, hi)] if lo > LEAST && hi < MOST && (what.is_empty() || lo > 0) => {
            format!("{what}must be between {lo} and {hi}")
        }
        [(lo, hi)] if hi >= MOST && lo > LEAST => format!("{what}must be at least {lo}"),
        [(_, hi)] if hi < MOST => format!("{what}must be at most {hi}"),
        _ => format!("must meet `{}`", cond.text),
    }
}

/// The field a value is for: its name, and whether it is `@Hidden`, whose
/// value is told to nobody; `owner` is the type it is a field of.
#[derive(Debug, Clone)]
pub(super) struct Part {
    pub owner: String,
    pub name: String,
    pub hidden: bool,
}

/// A value held in a local, for the field `part`, which asks `cond`.
pub(super) struct HeldPart {
    pub part: Part,
    /// The condition of its type, and those of its parts.
    pub whole: Within,
    pub local: LocalId,
    pub ty: Ty,
}

impl BodyCk<'_> {
    /// The field `name` of the type `adt`.
    pub(super) fn part(&self, adt: AdtId, name: &str) -> Part {
        let index = self.cx.hir.adts[adt.0 as usize].fields.iter().position(|f| f.name == name);
        let hidden = index.is_some_and(|i| crate::derive::is_hidden(self.cx, adt, i));
        Part { hidden, ..self.variant_part(adt, name.to_string()) }
    }

    /// The field `name` of a variant of `adt`.
    pub(super) fn variant_part(&self, adt: AdtId, name: String) -> Part {
        Part { owner: self.cx.hir.adts[adt.0 as usize].name.clone(), name, hidden: false }
    }

    /// The type whose fields the parameters of `func` are: the one it is
    /// the constructor of, or the fields a trait gives.
    pub(super) fn made_by(&self, func: FuncId) -> Option<AdtId> {
        match self.cx.hir.funcs[func.0 as usize].kind {
            FuncKind::Ctor { adt } => Some(adt),
            _ => self.cx.hir.trait_inits.values().find(|t| t.0 == func).map(|t| t.1),
        }
    }

    /// The argument `i` of a call of `func`, when it makes fields, is for
    /// one of them.
    pub(super) fn part_of_call(&mut self, func: FuncId, i: usize, arg: ExprId) {
        if let Some(adt) = self.made_by(func) {
            let name = self.cx.hir.funcs[func.0 as usize].params[i].name.clone();
            self.part_of(arg, adt, &name);
        }
    }

    /// The field that `value`, an argument of a constructor or a part of a
    /// new instance, is for: its check tells a decoder.
    pub(super) fn part_of(&mut self, value: ExprId, adt: AdtId, field: &str) {
        let part = self.part(adt, field);
        self.name_part(value, part);
    }

    fn name_part(&mut self, value: ExprId, part: Part) {
        if function(self.cx, "__unmet").is_some() {
            self.parts.insert(value, part);
        }
    }

    /// The names of the parts of `e`, a constructor's call or a new
    /// instance.
    pub(super) fn name_parts(&mut self, e: ExprId) {
        match self.kind(e).clone() {
            ExprKind::Call { func, args, .. } => {
                for (i, a) in args {
                    self.part_of_call(func, i, a);
                }
            }
            ExprKind::New { adt, fields } => {
                let of = self.cx.hir.adts[adt.0 as usize].fields.clone();
                for (f, a) in of.iter().zip(fields) {
                    self.part_of(a, adt, &f.name);
                }
            }
            ExprKind::Variant { adt, variant, fields } => {
                let of = self.cx.hir.adts[adt.0 as usize].variants[variant].fields.clone();
                for (i, a) in fields {
                    let part = self.variant_part(adt, of[i].name.clone());
                    self.name_part(a, part);
                }
            }
            _ => {}
        }
    }

    /// `if test {} else { __unmet(field, "must be ...", "Port", "$v", true, "Server") }`,
    /// `v` being the value refused, which is told when it is a number or a
    /// string of a field that is not `@Hidden`.
    pub(super) fn note_unmet(
        &mut self,
        field: &Part,
        (v, ty): (LocalId, Ty),
        test: ExprId,
        c: u32,
        range: TextRange,
    ) -> Option<Stmt> {
        let name = self.alloc(ExprKind::Lit(Lit::Str(field.name.clone())), Ty::Str, range);
        self.note_unmet_at((name, field), (v, ty), test, c, range)
    }

    /// The same for the place `name`, computed: `ports[$i]`.
    pub(super) fn note_unmet_at(
        &mut self,
        (name, field): (ExprId, &Part),
        (v, ty): (LocalId, Ty),
        test: ExprId,
        c: u32,
        range: TextRange,
    ) -> Option<Stmt> {
        let f = function(self.cx, "__unmet")?;
        let cond = self.cx.hir.conds[c as usize].clone();
        let mut args = vec![name];
        args.extend([must(&cond), cond.name.clone()].map(|w| self.alloc(ExprKind::Lit(Lit::Str(w)), Ty::Str, range)));
        let secret = field.hidden || super::secret::may_be_inside(self.cx, c);
        let tells = !secret && matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Str);
        let refused = if tells {
            let v = self.alloc(ExprKind::Local(v), ty, range);
            ExprKind::Interp(vec![InterpPart::Expr(v)])
        } else {
            ExprKind::Lit(Lit::Str(String::new()))
        };
        args.push(self.alloc(refused, Ty::Str, range));
        args.push(self.alloc(ExprKind::Lit(Lit::Bool(tells)), Ty::Bool, range));
        args.push(self.alloc(ExprKind::Lit(Lit::Str(field.owner.clone())), Ty::Str, range));
        let told = self.plain_call(f, args, Ty::Unit, range);
        let then = self.alloc(ExprKind::Block { stmts: Vec::new(), tail: None }, Ty::Unit, range);
        let els = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(told)], tail: None }, Ty::Unit, range);
        Some(Stmt::Expr(self.alloc(ExprKind::If { cond: test, then, els: Some(els) }, Ty::Unit, range)))
    }

    /// `test`, run only where a decoder is told when it calls a predicate,
    /// whose work is not a fixed number of comparisons (32.8).
    pub(super) fn told_only(&mut self, test: ExprId, cond: &Cond, range: TextRange) -> Option<ExprId> {
        if cond.opaque.is_empty() {
            return Some(test);
        }
        let told = self.plain_call(function(self.cx, "__collects")?, Vec::new(), Ty::Bool, range);
        let alone = self.alloc(ExprKind::Unary(UnOp::Not, told), Ty::Bool, range);
        Some(self.alloc(ExprKind::Logic(Logic::Or, alone, test), Ty::Bool, range))
    }

    /// `e` is what a lambda without parameters gives, as in `form {
    /// Server(host, port) }`. When that is a constructor's call, whoever
    /// runs the lambda and is told is told everything it breaks, as by
    /// `T.checked`: the arguments are computed first, in temporaries.
    pub(super) fn tell_all(&mut self, e: ExprId) {
        if let ExprKind::Block { stmts, tail: Some(t) } = self.kind(e).clone() {
            // `{ temporaries; let result = T(...); result }`.
            let made = match (self.kind(t), stmts.last()) {
                (ExprKind::Local(l), Some(&Stmt::Let { local, init: Some(x) })) if *l == local => x,
                _ => t,
            };
            self.place_lets(e, stmts, made);
            return self.tell_all(made);
        }
        if self.tells(e) && function(self.cx, "__unmet").is_some() {
            let call = self.told_call(e, false);
            self.body.exprs[e.0 as usize].kind = call;
        }
    }

    /// What the variables of the block `e`, before the constructor's call
    /// `made`, are given breaks is told under the field each is for, or
    /// under the name of its type.
    fn place_lets(&mut self, e: ExprId, stmts: Vec<Stmt>, made: ExprId) {
        let ExprKind::Call { func, receiver: None, args, .. } = self.kind(made).clone() else { return };
        let Some(owner) = self.made_by(func) else { return };
        if !self.cx.hir.field_conds || function(self.cx, "__enter").is_none() {
            return;
        }
        let mut placed = Vec::new();
        for s in stmts {
            let Stmt::Let { local, init: Some(a) } = s else {
                placed.push(s);
                continue;
            };
            if a == made || !self.holds_made(a) {
                placed.push(s);
                continue;
            }
            let (ty, at) = (self.ty(a), self.range(a));
            let given =
                args.iter().find(|(_, x)| matches!(self.kind(self.unlifted(*x)), ExprKind::Local(l) if *l == local));
            // One that goes to no field: what it breaks has no path from
            // the `owner`.
            let (name, of) = match given {
                Some(&(i, _)) => (self.cx.hir.funcs[func.0 as usize].params[i].name.clone(), self.own_type(a)),
                None => (self.show(ty), String::new()),
            };
            self.tell_all(a);
            placed.extend(self.enter(&name, of, owner, at));
            placed.push(s);
            placed.extend(self.leave(at));
        }
        if let ExprKind::Block { stmts, .. } = &mut self.body.exprs[e.0 as usize].kind {
            *stmts = placed;
        }
    }

    /// `x`, given where an `X?` is expected, without the change of type.
    fn unlifted(&self, e: ExprId) -> ExprId {
        if let ExprKind::Lift(x) = *self.kind(e) { x } else { e }
    }

    /// Whether a value with fields may be made while `e` is computed, to be
    /// a part of what it gives.
    fn holds_made(&self, e: ExprId) -> bool {
        let scalar = matches!(self.ty(e), Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str | Ty::Unit);
        !scalar
            && !matches!(self.kind(self.unlifted(e)), ExprKind::Lit(_) | ExprKind::Local(_) | ExprKind::Field { .. })
    }

    /// Whether `e` is a constructor's call that asks the condition of a
    /// field, or of what is in a list, a map or a tuple of one, of its own
    /// or of a value made in its arguments.
    fn tells(&self, e: ExprId) -> bool {
        match self.kind(self.unlifted(e)) {
            ExprKind::Call { func, receiver: None, args, .. } if self.made_by(*func).is_some() => {
                self.asks_elements(*func)
                    || args.iter().any(|a| {
                        self.asks.iter().any(|k| k.value == a.1)
                            || self.tells(a.1)
                            || self.cx.hir.field_conds && self.holds_made(a.1) && self.asks_inside(self.ty(a.1))
                    })
            }
            _ => false,
        }
    }

    /// Whether a parameter of `func` asks something of what its value
    /// holds, and each that does can be tested value by value.
    fn asks_elements(&self, func: FuncId) -> bool {
        fn tested(hir: &crate::Hir, ty: Ty, w: &Within) -> bool {
            let holds = hir.inner(ty).is_some()
                || hir.tuple_arity(ty).is_some()
                || hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == hir.list || Some(a) == hir.map);
            let of = crate::within::parts_of(hir, ty);
            w.parts.is_empty() || holds && of.into_iter().enumerate().all(|(i, t)| tested(hir, t, &w.part(i)))
        }
        let hir = &self.cx.hir;
        let params = hir.funcs[func.0 as usize].params.iter().enumerate();
        let asked: Vec<_> = params
            .filter_map(|(i, p)| Some((p.ty, hir.param_parts.get(&(func, i))?)))
            .filter(|(_, w)| !w.parts.is_empty())
            .collect();
        !asked.is_empty() && asked.into_iter().all(|(ty, w)| tested(hir, ty, w))
    }

    /// Whether `e` calls a function that gives a value of a type with a
    /// condition on a field: what it breaks is told from the field `e` is
    /// for.
    fn returns_parts(&self, e: ExprId) -> bool {
        let e = self.unlifted(e);
        let ty = self.ty(e);
        matches!(self.kind(e), ExprKind::Call { .. })
            && self.cx.hir.adt_of(ty).is_some_and(|(adt, _)| {
                let adt = &self.cx.hir.adts[adt.0 as usize];
                matches!(adt.kind, AdtKind::Value | AdtKind::Class) && self.asks_parts(adt.ctor)
            })
    }

    /// The constructor's call `e`, its arguments computed first. With
    /// `maybe`, it is null when a condition is broken and someone is told,
    /// for the call around it to tell what its other arguments break.
    fn told_call(&mut self, e: ExprId, maybe: bool) -> ExprKind {
        let mut call = self.body.exprs[e.0 as usize].clone();
        let ExprKind::Call { func, args, .. } = call.kind.clone() else { return call.kind };
        let Some(adt) = self.made_by(func) else { return call.kind };
        let (owner, range) = (self.ty(e), self.range(e));
        let (mut stmts, mut held, mut given) = (Vec::new(), Vec::new(), Vec::new());
        // Those that may not be made.
        let mut inner = Vec::new();
        for &(i, a) in &args {
            let (ty, at) = (self.ty(a), self.range(a));
            let name = self.cx.hir.funcs[func.0 as usize].params[i].name.clone();
            let local = self.temp(ty);
            held.push((i, local, ty));
            if let ExprKind::Lit(l) = self.kind(a).clone() {
                // The call keeps the constant, which is checked while compiling.
                let copy = self.alloc(ExprKind::Lit(l), ty, at);
                stmts.push(Stmt::Let { local, init: Some(copy) });
                self.trusted.insert(a);
                given.push((i, a));
                continue;
            }
            if self.tells(a) {
                let of = self.own_type(a);
                let a = self.unlifted(a);
                let kind = self.told_call(a, true);
                let some = self.nullable_of(a);
                let made = self.alloc(kind, some, at);
                let tried = self.temp(some);
                stmts.extend(self.enter(&name, of, adt, at));
                stmts.push(Stmt::Let { local: tried, init: Some(made) });
                stmts.extend(self.leave(at));
                let read = self.alloc(ExprKind::Local(tried), some, at);
                self.body.exprs[a.0 as usize].kind = ExprKind::NonNull(read);
                inner.push((i, local, tried, a));
            } else {
                let call = self.kind(self.unlifted(a));
                let makes = matches!(call, ExprKind::Call { func, .. } if self.made_by(*func).is_some())
                    || self.returns_parts(a);
                let holds = makes || self.holds_made(a);
                let of = if holds { self.own_type(a) } else { String::new() };
                stmts.extend(if holds { self.enter(&name, of, adt, at) } else { None });
                stmts.push(Stmt::Let { local, init: Some(a) });
                stmts.extend(if holds { self.leave(at) } else { None });
                if !makes {
                    stmts.extend(self.mark(&name, local, ty, at));
                }
            }
            let read = self.alloc(ExprKind::Local(local), ty, at);
            for k in self.asks.iter_mut().filter(|k| k.value == a) {
                k.value = read;
            }
            self.trusted.insert(read);
            given.push((i, read));
        }
        for (_, a) in &args {
            self.parts.remove(a);
        }
        if let ExprKind::Call { args, .. } = &mut call.kind {
            *args = given;
        }
        let moved = ExprId(self.body.exprs.len() as u32);
        self.body.exprs.push(call);
        self.moved(e, moved);

        let value = |i: usize| args.iter().find(|a| a.0 == i).map(|a| a.1);
        let made: Vec<_> = inner.iter().map(|&(i, local, ..)| Stmt::Let { local, init: value(i) }).collect();
        let settled = self.settling(func, owner, &held, range);
        let mut last = moved;
        let result = if maybe { self.cx.hir.nullable(owner) } else { owner };
        if maybe {
            last = self.alloc(ExprKind::Lift(moved), result, range);
        }
        let mut then = made;
        if let Some((cond, notes)) = settled {
            last = self.given_up(cond, notes, (owner, result), &mut then, last, range);
        }
        // Without the values that are not made, what the others break.
        let mut missing: Option<ExprId> = None;
        for &(_, _, tried, a) in &inner {
            let some = self.nullable_of(a);
            let read = self.alloc(ExprKind::Local(tried), some, range);
            let none = self.alloc(ExprKind::IsNull { value: read, negated: false }, Ty::Bool, range);
            missing = Some(match missing {
                Some(m) => self.alloc(ExprKind::Logic(Logic::Or, m, none), Ty::Bool, range),
                None => none,
            });
        }
        if let Some(missing) = missing {
            held.retain(|h| !inner.iter().any(|x| x.0 == h.0));
            let notes = match self.settling(func, owner, &held, range) {
                Some((_, notes)) => notes,
                None => self.parts_check(owner, &held, range).into_iter().collect(),
            };
            last = if then.is_empty() {
                last
            } else {
                self.alloc(ExprKind::Block { stmts: then, tail: Some(last) }, result, range)
            };
            then = Vec::new();
            last = self.given_up(missing, notes, (owner, result), &mut then, last, range);
        }
        stmts.extend(then);
        ExprKind::Block { stmts, tail: Some(last) }
    }

    fn nullable_of(&mut self, e: ExprId) -> Ty {
        let ty = self.ty(e);
        self.cx.hir.nullable(ty)
    }

    /// `last`, unless `cond`: then `notes` run and the value is given up,
    /// by null when the call gives a nullable value, or by a failure.
    fn given_up(
        &mut self,
        cond: ExprId,
        mut notes: Vec<Stmt>,
        (owner, result): (Ty, Ty),
        stmts: &mut Vec<Stmt>,
        last: ExprId,
        range: TextRange,
    ) -> ExprId {
        if owner != result {
            let null = self.alloc(ExprKind::Lit(Lit::Null), result, range);
            let then = self.alloc(ExprKind::Block { stmts: notes, tail: Some(null) }, result, range);
            return self.alloc(ExprKind::If { cond, then, els: Some(last) }, result, range);
        }
        notes.extend(self.unmade(owner, range));
        let then = self.alloc(ExprKind::Block { stmts: notes, tail: None }, Ty::Unit, range);
        stmts.push(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)));
        last
    }

    /// `__unmade("Port")`, which ends the call.
    fn unmade(&mut self, owner: Ty, range: TextRange) -> Option<Stmt> {
        let f = function(self.cx, "__unmade")?;
        let name = self.show(owner);
        let name = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
        Some(Stmt::Expr(self.plain_call(f, vec![name], Ty::Never, range)))
    }

    /// The type whose values, made while `e` is computed, are `e` itself or
    /// an element of it: what one breaks is then told under the field `e`
    /// is for. Empty when one of them may as well be a part of `e`.
    fn own_type(&self, e: ExprId) -> String {
        let e = self.unlifted(e);
        let mut ty = self.ty(e);
        while let Some(inner) = self.cx.hir.inner(ty) {
            ty = inner;
        }
        let Some((adt, args)) = self.cx.hir.adt_of(ty) else { return String::new() };
        let name = |a: AdtId| self.cx.hir.adts[a.0 as usize].name.clone();
        // The compiler sees what a constructor is given.
        if matches!(self.kind(e), ExprKind::Call { func, receiver: None, .. } if self.made_by(*func) == Some(adt)) {
            return name(adt);
        }
        let mut own = adt;
        if self.cx.adt_pkg[adt.0 as usize] == self.cx.pkgs.prelude && ["List", "Set", "Map"].contains(&&*name(adt)) {
            let Some((element, _)) = args.last().and_then(|a| self.cx.hir.adt_of(*a)) else { return String::new() };
            own = element;
        }
        if self.may_hold_itself(own) { String::new() } else { name(own) }
    }

    /// Whether a value of `adt` may be a part of another one.
    fn may_hold_itself(&self, adt: AdtId) -> bool {
        let hir = &self.cx.hir;
        let own = self.fields_of(adt).map(|f| f.ty).collect();
        self.any_part(own, |part| part.is_none_or(|a| a == adt || hir.adts[a.0 as usize].open))
    }

    /// Whether a type with a condition on a field is part of `ty`.
    fn asks_inside(&self, ty: Ty) -> bool {
        self.any_part(vec![ty], |part| part.is_some_and(|a| self.fields_of(a).any(|f| !f.whole().is_none())))
    }

    fn fields_of(&self, adt: AdtId) -> impl Iterator<Item = &crate::FieldDef> {
        let def = &self.cx.hir.adts[adt.0 as usize];
        def.fields.iter().chain(def.variants.iter().flat_map(|v| &v.fields))
    }

    /// Whether `is` holds for one of the types that values of the types
    /// `todo` are made of; it is asked of `None` for a trait's.
    fn any_part(&self, mut todo: Vec<Ty>, is: impl Fn(Option<AdtId>) -> bool) -> bool {
        let mut seen = Vec::new();
        while let Some(ty) = todo.pop() {
            if let Some(inner) = self.cx.hir.inner(ty) {
                todo.push(inner);
            } else if matches!(ty, Ty::Dyn(_)) {
                if is(None) {
                    return true;
                }
            } else if let Some((a, args)) = self.cx.hir.adt_of(ty) {
                todo.extend(args);
                if !seen.contains(&a) {
                    if is(Some(a)) {
                        return true;
                    }
                    seen.push(a);
                    todo.extend(self.fields_of(a).map(|f| f.ty));
                }
            }
        }
        false
    }

    /// `__enter("name", "Address", "Link")`: the field `name` of an `owner`
    /// is made of an `of`.
    fn enter(&mut self, name: &str, of: String, owner: AdtId, range: TextRange) -> Option<Stmt> {
        let f = function(self.cx, "__enter")?;
        let owner = self.cx.hir.adts[owner.0 as usize].name.clone();
        let args = [name.to_string(), of, owner].map(|n| self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range));
        Some(Stmt::Expr(self.plain_call(f, args.into(), Ty::Unit, range)))
    }

    /// `__leave()`.
    fn leave(&mut self, range: TextRange) -> Option<Stmt> {
        let f = function(self.cx, "__leave")?;
        Some(Stmt::Expr(self.plain_call(f, Vec::new(), Ty::Unit, range)))
    }

    /// `__mark("name", v)`, for a form to know when the argument changes.
    fn mark(&mut self, name: &str, v: LocalId, ty: Ty, range: TextRange) -> Option<Stmt> {
        let f = function(self.cx, "__mark")?;
        let x = self.expand(f, &[ty], range)??;
        let name = self.alloc(ExprKind::Lit(Lit::Str(name.to_string())), Ty::Str, range);
        let v = self.alloc(ExprKind::Local(v), ty, range);
        Some(Stmt::Expr(self.plain_call(x, vec![name, v], Ty::Unit, range)))
    }

    /// Whether a constructor asks a condition of one of its arguments.
    pub(super) fn asks_parts(&self, ctor: FuncId) -> bool {
        let n = self.cx.hir.funcs[ctor.0 as usize].params.len();
        let hir = &self.cx.hir;
        (0..n).any(|i| hir.param_conds.contains_key(&(ctor, i)) || hir.param_parts.contains_key(&(ctor, i)))
    }

    /// Before the constructor of `owner` is called with `held`, for a
    /// decoder: when one of them breaks the condition of its field, all
    /// they break is noted, and the value is not made.
    pub(super) fn settle_parts(
        &mut self,
        ctor: FuncId,
        owner: Ty,
        held: &[(usize, LocalId, Ty)],
        range: TextRange,
    ) -> Option<Stmt> {
        let (cond, mut notes) = self.settling(ctor, owner, held, range)?;
        notes.push(self.unmade(owner, range)?);
        let then = self.alloc(ExprKind::Block { stmts: notes, tail: None }, Ty::Unit, range);
        Some(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)))
    }

    /// Whether someone is told and one of `held` breaks the condition of
    /// its field, and what tells all they break.
    fn settling(
        &mut self,
        ctor: FuncId,
        owner: Ty,
        held: &[(usize, LocalId, Ty)],
        range: TextRange,
    ) -> Option<(ExprId, Vec<Stmt>)> {
        let (hir, adt) = (&self.cx.hir, self.made_by(ctor)?);
        let parts: Vec<HeldPart> = held
            .iter()
            .filter_map(|&(i, local, ty)| {
                let whole = hir.param_whole(ctor, i);
                let part = self.part(adt, &hir.funcs[ctor.0 as usize].params[i].name);
                (!whole.is_none()).then_some(HeldPart { part, whole, local, ty })
            })
            .collect();
        if parts.is_empty() {
            return None;
        }
        self.asked_all(parts, owner, held, range)
    }

    /// The same before a variant is made of `parts`, the values of those of
    /// its fields that ask a condition; `held` are the arguments of a
    /// constructor, whose constraints are noted too.
    pub(super) fn settle(
        &mut self,
        parts: Vec<HeldPart>,
        owner: Ty,
        held: &[(usize, LocalId, Ty)],
        range: TextRange,
    ) -> Option<Stmt> {
        let (cond, mut notes) = self.asked_all(parts, owner, held, range)?;
        notes.push(self.unmade(owner, range)?);
        let then = self.alloc(ExprKind::Block { stmts: notes, tail: None }, Ty::Unit, range);
        Some(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)))
    }

    /// Whether someone is told and one of `parts` is broken, and what tells
    /// all they break.
    fn asked_all(
        &mut self,
        parts: Vec<HeldPart>,
        owner: Ty,
        held: &[(usize, LocalId, Ty)],
        range: TextRange,
    ) -> Option<(ExprId, Vec<Stmt>)> {
        let collects = function(self.cx, "__collects")?;
        let mut whole: Option<ExprId> = None;
        let mut runs = false;
        let mut notes = Vec::new();
        let mut inside = false;
        for HeldPart { part, whole: asked, local, ty } in parts {
            if ty == Ty::Error {
                return None;
            }
            let mut tests = Vec::new();
            if let Some(c) = asked.own {
                let cond = self.cx.hir.conds[c as usize].clone();
                runs |= !cond.opaque.is_empty();
                tests.push(self.test_of(local, ty, &cond, range));
                let again = self.test_of(local, ty, &cond, range);
                notes.push(self.note_unmet(&part, (local, ty), again, c, range)?);
            }
            if !asked.parts.is_empty() {
                inside = true;
                let asked = asked.without_own();
                tests.push(self.each_meets(local, ty, &asked, range)?);
                notes.extend(self.each_noted(&part, local, ty, &asked, range));
            }
            for test in tests {
                whole = Some(match whole {
                    Some(w) => self.alloc(ExprKind::Logic(Logic::And, w, test), Ty::Bool, range),
                    None => test,
                });
            }
        }
        let whole = whole?;
        notes.extend(self.parts_check(owner, held, range));
        let broken = self.alloc(ExprKind::Unary(UnOp::Not, whole), Ty::Bool, range);
        let told = self.plain_call(collects, Vec::new(), Ty::Bool, range);
        // A predicate runs only where a decoder is told; what is inside a
        // value is tested here alone, told or not.
        let (first, then) = if runs && !inside { (told, broken) } else { (broken, told) };
        Some((self.alloc(ExprKind::Logic(Logic::And, first, then), Ty::Bool, range), notes))
    }
}
