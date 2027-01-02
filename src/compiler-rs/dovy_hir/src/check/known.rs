// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Where a value takes a type with a condition (chapter 32.8). While a
//! body is checked each such place is noted; once it is whole, `flow.rs`
//! settles them: proved, refused, or checked as `require` would by the
//! code made here. The sums of places both work with are here too.

use dovy_syntax::TextRange;
use smallvec::smallvec;

use super::BodyCk;
use super::opaque::CALLED;
use super::prove::{Exact, Form, Ineq, Terms};
use crate::conds::{Bounds, Cond, LEAST, MOST, Set, Subject};
use crate::{AdtKind, BinOp, Builtin, Expr, ExprId, ExprKind, FuncId, InterpPart, Lit, LocalId, Logic, Stmt, Ty};

/// A sum of places, each with its coefficient, and a constant: the places
/// in order, no coefficient zero.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Linear {
    pub terms: Terms,
    pub k: i128,
}

impl Linear {
    pub(crate) fn constant(k: i128) -> Linear {
        Linear { terms: Terms::new(), k }
    }

    pub(crate) fn place(p: usize) -> Linear {
        Linear { terms: smallvec![(p, 1)], k: 0 }
    }

    /// `None` when a number passes what the procedure holds.
    pub(crate) fn times(&self, n: i128) -> Option<Linear> {
        if n == 0 {
            return Some(Linear::default());
        }
        let small = i64::try_from(n).ok()?;
        let terms = self.terms.iter().map(|&(p, c)| Some((p, c.checked_mul(small)?))).collect::<Option<_>>()?;
        Some(Linear { terms, k: self.k.checked_mul(n)? })
    }

    pub(crate) fn plus(&self, o: &Linear) -> Option<Linear> {
        let mut terms = self.terms.clone();
        for &(p, c) in &o.terms {
            match terms.binary_search_by_key(&p, |t| t.0) {
                Ok(i) => terms[i].1 = terms[i].1.checked_add(c)?,
                Err(i) => terms.insert(i, (p, c)),
            }
        }
        terms.retain(|t| t.1 != 0);
        Some(Linear { terms, k: self.k.checked_add(o.k)? })
    }

    pub(crate) fn minus(&self, o: &Linear) -> Option<Linear> {
        self.plus(&o.times(-1)?)
    }

    /// `self <= 0`.
    fn at_most_zero(self) -> Form {
        Form::One(Ineq { terms: self.terms, k: Exact::new(-self.k) })
    }

    /// `self <= o + n`.
    pub(super) fn at_most(&self, o: &Linear, n: i128) -> Option<Form> {
        Some(self.minus(o)?.plus(&Linear::constant(-n))?.at_most_zero())
    }

    /// `self <= o` and then `self >= o`.
    pub(crate) fn equals(&self, o: &Linear) -> Option<Form> {
        Some(Form::All(vec![self.at_most(o, 0)?, o.at_most(self, 0)?]))
    }
}

/// What `a op b` says.
pub(crate) fn compared(op: BinOp, a: &Linear, b: &Linear) -> Option<Form> {
    match op {
        BinOp::Lt => a.at_most(b, -1),
        BinOp::Le => a.at_most(b, 0),
        BinOp::Gt => b.at_most(a, -1),
        BinOp::Ge => b.at_most(a, 0),
        BinOp::Eq => a.equals(b),
        BinOp::Ne => Some(Form::Any(vec![a.at_most(b, -1)?, b.at_most(a, -1)?])),
        _ => None,
    }
}

/// `form`, a condition over place 0, said of `it`.
pub(super) fn said_of(form: &Form, it: &Linear) -> Option<Form> {
    said_with(form, std::slice::from_ref(it))
}

/// `form`, a condition over the places 0, 1 and on, said of `each`.
pub(super) fn said_with(form: &Form, each: &[Linear]) -> Option<Form> {
    said_with_calls(form, each, &[])
}

/// The same, and its calls of predicates said of `calls`. `None` when one
/// of them is not among those: nothing is known of it then.
pub(super) fn said_with_calls(form: &Form, each: &[Linear], calls: &[usize]) -> Option<Form> {
    let all = |parts: &[Form]| parts.iter().map(|p| said_with_calls(p, each, calls)).collect::<Option<Vec<_>>>();
    Some(match form {
        Form::One(i) => {
            let mut sum = Linear::default();
            for &(p, c) in &i.terms {
                let part = match p.checked_sub(CALLED) {
                    Some(k) => Linear::place(*calls.get(k)?),
                    None => each[p].clone(),
                };
                sum = sum.plus(&part.times(c.into())?)?;
            }
            sum.at_most(&Linear::constant(i.k.number()?), 0)?
        }
        Form::All(parts) => Form::All(all(parts)?),
        Form::Any(parts) => Form::Any(all(parts)?),
    })
}

/// The numbers a fact about `place` alone leaves it.
pub(super) fn span(f: &Form, place: usize) -> Option<Set> {
    match f {
        Form::One(i) => match (i.terms.as_slice(), i.k.number()?) {
            (&[(p, 1)], k) if p == place => Some(Set::between(LEAST, k)),
            (&[(p, -1)], k) if p == place => Some(Set::between(-k, MOST)),
            _ => None,
        },
        Form::All(parts) => parts.iter().try_fold(Set::all(), |s, p| Some(s.intersect(&span(p, place)?))),
        Form::Any(parts) => parts.iter().try_fold(Set::default(), |s, p| Some(s.union(&span(p, place)?))),
    }
}

/// A value that must meet a condition where it is computed.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ask {
    pub value: ExprId,
    pub cond: u32,
    /// The temporary its check uses, made with the locals of the lambda
    /// the value is in.
    pub tmp: LocalId,
    /// The program wrote the test: `Sorted(xs)`, `xs as Sorted`.
    pub written: bool,
}

impl BodyCk<'_> {
    /// `local` meets the condition `c` for as long as it is in scope.
    pub(super) fn meets(&mut self, local: LocalId, c: u32) {
        self.met.push((local, c));
    }

    /// `value` must meet the condition `c`.
    pub(super) fn hold(&mut self, value: ExprId, c: u32) {
        self.ask(value, c, false);
    }

    /// The same where the program wrote the test itself, `Sorted(xs)`: a
    /// predicate runs there (32.7).
    pub(super) fn hold_written(&mut self, value: ExprId, c: u32) {
        self.ask(value, c, true);
    }

    fn ask(&mut self, value: ExprId, cond: u32, written: bool) {
        let ty = self.ty(value);
        let asked = self.asks.iter().any(|a| a.value == value && a.cond == cond);
        if !asked && !matches!(ty, Ty::Error | Ty::Never) {
            let tmp = self.temp(ty);
            self.asks.push(Ask { value, cond, tmp, written });
        }
    }

    /// The condition the place `target` meets at every moment: a variable
    /// that can change, or a field.
    pub(super) fn assigned_cond(&self, target: ExprId) -> Option<u32> {
        match *self.kind(target) {
            ExprKind::Local(l) => self.kept_cond(l),
            ExprKind::Field { base, index } if self.cx.hir.field_conds => {
                let (adt, _) = self.cx.hir.adt_of(self.ty(base))?;
                self.cx.hir.adts[adt.0 as usize].fields.get(index)?.cond
            }
            _ => None,
        }
    }

    /// The same, or that of an element of a `List<Few>`, of `b.v` of a
    /// `Box<Few>`, which their types say.
    pub(super) fn held_cond(&self, place: ExprId) -> Option<u32> {
        // What a call without an argument gives is a value of its own.
        let own = matches!(self.kind(place), ExprKind::Call { args, .. } if args.is_empty());
        self.assigned_cond(place).or_else(|| self.known_of.get(&place).copied().filter(|_| !own))
    }

    /// Whether `value` meets the condition `c` by how it is written: a
    /// variable or a field of this type, a call that ensures it.
    pub(super) fn meets_already(&self, value: ExprId, c: u32) -> bool {
        match self.kind(value) {
            _ if self.known_of.get(&value) == Some(&c) => true,
            ExprKind::Local(l) => self.met.contains(&(*l, c)),
            ExprKind::Call { func, .. } => self.cx.hir.ret_conds.get(func) == Some(&c),
            _ => self.assigned_cond(value) == Some(c),
        }
    }

    /// The parts of a value made here that have a condition, with it: the
    /// arguments of a call, and the fields of a new instance.
    pub(super) fn asked_parts(&self, kind: &ExprKind) -> Vec<(ExprId, u32)> {
        let hir = &self.cx.hir;
        // What a `@Builder` holds was given to its methods, which ask.
        if self.cx.builds(self.self_adt) && matches!(kind, ExprKind::Call { receiver: None, .. }) {
            return Vec::new();
        }
        let parts: Vec<(ExprId, u32)> = match kind {
            ExprKind::Call { func, receiver, args, .. } if !hir.param_conds.is_empty() => {
                let on = receiver.map(|r| (crate::conds::RECEIVER, r));
                on.into_iter()
                    .chain(args.iter().copied())
                    .filter(|(i, _)| !hir.funcs[func.0 as usize].params.get(*i).is_some_and(|p| p.inout))
                    .filter_map(|(i, a)| Some((a, *hir.param_conds.get(&(*func, i))?)))
                    .collect()
            }
            ExprKind::New { adt, fields } if hir.field_conds => {
                let of = &hir.adts[adt.0 as usize].fields;
                of.iter().zip(fields).filter_map(|(f, &e)| Some((e, f.cond?))).collect()
            }
            ExprKind::Variant { adt, variant, fields } if hir.field_conds => {
                let of = &hir.adts[adt.0 as usize].variants[*variant].fields;
                fields.iter().filter_map(|&(i, e)| Some((e, of[i].cond?))).collect()
            }
            _ => return Vec::new(),
        };
        parts.into_iter().filter(|&(e, c)| !self.settled.contains(&e) && !self.meets_already(e, c)).collect()
    }

    /// `e` is made by the compiler: its parts meet their conditions.
    pub(super) fn hold_parts(&mut self, e: ExprId) {
        self.ask_parts(e, false);
    }

    /// The same for `T.construct`, which a decoder makes a value with: a
    /// predicate runs there (32.2).
    pub(super) fn hold_constructed(&mut self, e: ExprId) {
        self.ask_parts(e, true);
    }

    fn ask_parts(&mut self, e: ExprId, written: bool) {
        let asked = self.asked_parts(self.kind(e));
        if !asked.is_empty() {
            self.name_parts(e);
        }
        for (part, c) in asked {
            self.ask(part, c, written);
        }
    }

    /// The place `e` as a message names it: nothing for a copy the compiler
    /// made.
    fn place_name(&self, e: ExprId) -> String {
        match *self.kind(e) {
            ExprKind::Local(l) => {
                let name = &self.body.locals[l.0 as usize].name;
                if name.starts_with('<') { String::new() } else { name.clone() }
            }
            ExprKind::Field { base, index } => {
                let adt = self.cx.hir.adt_of(self.ty(base)).map(|(a, _)| a);
                let field = adt.and_then(|a| self.cx.hir.adts[a.0 as usize].fields.get(index));
                let nth = index.to_string();
                let of_tuple = self.cx.hir.tuple_arity(self.ty(base)).is_some();
                let name = if of_tuple { nth.as_str() } else { field.map_or("", |f| f.name.as_str()) };
                let of = self.place_name(base);
                if of.is_empty() { name.to_string() } else { format!("{of}.{name}") }
            }
            // An element, `rows[0]`.
            ExprKind::Call { receiver: Some(list), ref args, .. } if args.len() == 1 => {
                let of = self.place_name(list);
                let at = match *self.kind(args[0].1) {
                    ExprKind::Lit(Lit::Int(n)) => n.to_string(),
                    _ => self.place_name(args[0].1),
                };
                if of.is_empty() || at.is_empty() { String::new() } else { format!("{of}[{at}]") }
            }
            _ => String::new(),
        }
    }

    /// The condition a variable that can change meets at every moment.
    pub(super) fn kept_cond(&self, l: LocalId) -> Option<u32> {
        let mutable = self.body.locals[l.0 as usize].mutable;
        self.met.iter().find(|m| mutable && m.0 == l).map(|m| m.1)
    }

    /// The value that `target` is a part of whose type has a condition on
    /// its fields, the nearest one.
    pub(super) fn whole_held(&self, target: ExprId) -> Option<(ExprId, u32)> {
        let mut at = target;
        while let ExprKind::Field { base, .. } = *self.kind(at) {
            let (adt, _) = self.cx.hir.adt_of(self.ty(base))?;
            if self.cx.hir.adt(adt).kind != AdtKind::Value {
                return None;
            }
            let has = |c: &u32| self.cx.hir.conds[*c as usize].subject == Subject::Fields;
            if let Some(c) = self.assigned_cond(base).filter(has) {
                return Some((base, c));
            }
            at = base;
        }
        None
    }

    /// `target = value`. In a value whose type has a condition on its
    /// fields, `s.lo = 9` is `s = Span(9, s.hi)`, which is proved or checked
    /// before the write (32.2).
    pub(super) fn assign_held(&mut self, target: ExprId, value: ExprId) -> Stmt {
        self.hold_assigned(target, value);
        let Some((base, c)) = self.whole_held(target) else { return Stmt::Assign { target, value } };
        // The new value is made without `init`, whose rules are not read.
        if self.refuse_ruled(target, Some(base)) {
            return Stmt::Expr(value);
        }
        let mut stmts = Vec::new();
        if !self.settle_instance(target, &mut stmts) {
            return Stmt::Assign { target, value };
        }
        let whole = self.with_part(target, value, base);
        self.hold(whole, c);
        // The part is checked against its constraints first.
        if let ExprKind::Field { base, index } = *self.kind(target)
            && self.constrained_field(self.ty(base), index).is_some()
        {
            self.kept_parts.push((whole, target));
        }
        let changed = self.assign_held(base, whole);
        self.after(stmts, changed, self.range(target))
    }

    /// Makes the place `field` one that can be read twice, with what
    /// `stmts` then does before; false where it is in a copy.
    pub(super) fn settle_instance(&mut self, field: ExprId, stmts: &mut Vec<Stmt>) -> bool {
        if self.reread(field).is_some() {
            return true;
        }
        let mut at = field;
        while let ExprKind::Field { base, .. } = *self.kind(at) {
            at = base;
        }
        let adt = self.cx.hir.adt_of(self.ty(at)).map(|(a, _)| a);
        if adt.is_none_or(|a| self.cx.hir.adt(a).kind != AdtKind::Class) {
            return false;
        }
        self.settle_base(field, stmts);
        true
    }

    /// `stmts`, then `last`.
    pub(super) fn after(&mut self, mut stmts: Vec<Stmt>, last: Stmt, range: TextRange) -> Stmt {
        if stmts.is_empty() {
            return last;
        }
        stmts.push(last);
        Stmt::Expr(self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range))
    }

    /// The value of `base` where its part `target` is `value`.
    pub(super) fn with_part(&mut self, target: ExprId, value: ExprId, base: ExprId) -> ExprId {
        let (ty, range) = (self.ty(value), self.range(target).cover(self.range(value)));
        // It is computed before what stays as it is.
        let local = self.temp(ty);
        let mut made = self.alloc(ExprKind::Local(local), ty, range);
        let mut at = target;
        while at != base {
            let ExprKind::Field { base: of, index } = *self.kind(at) else { break };
            let ty = self.ty(of);
            let Some((adt, _)) = self.cx.hir.adt_of(ty) else { break };
            let mut fields = Vec::new();
            for i in 0..self.cx.hir.adt(adt).fields.len() {
                let kept = if i == index { None } else { self.reread(of) };
                let nowhere = TextRange::empty(range.start());
                fields.push(match kept {
                    Some(read) => {
                        let t = self.part_ty(ty, &[i]);
                        self.alloc(ExprKind::Field { base: read, index: i }, t, nowhere)
                    }
                    None => made,
                });
            }
            made = self.alloc(ExprKind::New { adt, fields }, ty, range);
            at = of;
        }
        let stmts = vec![Stmt::Let { local, init: Some(value) }];
        self.alloc(ExprKind::Block { stmts, tail: Some(made) }, self.ty(base), range)
    }

    /// `value` is about to be assigned to `target`.
    pub(super) fn hold_assigned(&mut self, target: ExprId, value: ExprId) {
        if let Some(c) = self.assigned_cond(target) {
            self.hold(value, c);
        }
    }

    /// A change of `place` in place could break its condition `c` (32.2).
    /// `tested`: a test before it could prove that it does not.
    pub(super) fn may_break(&mut self, call: ExprId, func: FuncId, place: ExprId, c: u32, tested: bool) {
        let cond = self.cx.hir.conds[c as usize].clone();
        let name = self.cx.hir.funcs[func.0 as usize].name.clone();
        let (by, of) = (name.rsplit('.').next().unwrap_or(&name), self.place_name(place));
        let of = if of.is_empty() { of } else { format!(" in `{of}`") };
        let a = article(&cond.name);
        self.error_help(
            self.range(call),
            format!("`{by}` could leave{of} what is not {a} `{}`", cond.name),
            format!(
                "{a} `{}` meets `{}`: {}change a copy and assign it back",
                cond.name,
                cond.text,
                if tested { "test first that it still will, or " } else { "" }
            ),
        );
    }

    /// The call `e` of `def` makes a value of the type `ty`, written
    /// with the conditions `w`, in a body that knows the type without
    /// them: `json.decode<Port>(text)`.
    pub(super) fn makes_unchecked(&mut self, e: ExprId, def: &crate::FuncDef, ty: Ty, w: &crate::within::Within) {
        let (one, plain) = (crate::within::show(self.cx, ty, w), self.show(ty));
        let name = &def.name;
        self.error_help(
            self.range(e),
            format!("`{name}` makes {} `{plain}`, and does not test that it is {} `{one}`", article(&plain), article(&one)),
            format!("write `{plain}` and test what it gives, or make a type with a field that is {} `{one}`, which is tested", article(&one)),
        );
    }

    /// The type arguments at `at` name a condition that the call cannot
    /// check.
    pub(super) fn targs_not_checked(&mut self, at: TextRange) {
        let what = "a type argument with a condition is not checked at this call yet";
        self.error_help(at, what, crate::conds::UNCHECKED);
    }

    /// The variable `a` is passed to an `inout` parameter with the
    /// condition `c`, which it does not have.
    pub(super) fn not_declared(&mut self, a: ExprId, c: u32) {
        let name = self.cx.hir.conds[c as usize].name.clone();
        let art = article(&name);
        self.error_help(
            self.range(a),
            format!("the parameter is an `inout` of {art} `{name}`, and this is not declared {art} `{name}`"),
            format!("declare the variable with the type `{name}`, so that it meets the condition before and after"),
        );
    }

    /// `target` is changed by code that does not check the condition `c`.
    pub(super) fn not_checked(&mut self, target: ExprId, c: u32) {
        let name = self.cx.hir.conds[c as usize].name.clone();
        self.error_help(
            self.range(target),
            format!("this change of {} `{name}` is not checked yet", article(&name)),
            "assign the whole value with `=`",
        );
    }

    /// `value is Port`: whether it meets the condition.
    pub(super) fn meets_test(&mut self, value: ExprId, c: u32, range: TextRange) -> ExprId {
        let (tmp, test) = self.kept_test(value, c, range);
        let stmts = vec![Stmt::Let { local: tmp, init: Some(value) }];
        self.alloc(ExprKind::Block { stmts, tail: Some(test) }, Ty::Bool, range)
    }

    /// `value as? Port`: the value where it meets the condition, or null.
    pub(super) fn met_or_null(&mut self, value: ExprId, c: u32, range: TextRange) -> ExprId {
        let ty = self.ty(value);
        let (tmp, test) = self.kept_test(value, c, range);
        let held = self.cx.hir.nullable(ty);
        let read = self.alloc(ExprKind::Local(tmp), ty, range);
        let then = self.alloc(ExprKind::Lift(read), held, range);
        let none = self.alloc(ExprKind::Lit(Lit::Null), held, range);
        let whole = self.alloc(ExprKind::If { cond: test, then, els: Some(none) }, held, range);
        let stmts = vec![Stmt::Let { local: tmp, init: Some(value) }];
        self.alloc(ExprKind::Block { stmts, tail: Some(whole) }, held, range)
    }

    /// A temporary for `value`, and the test that it meets the condition.
    fn kept_test(&mut self, value: ExprId, c: u32, range: TextRange) -> (LocalId, ExprId) {
        let ty = self.ty(value);
        let tmp = self.temp(ty);
        let cond = self.cx.hir.conds[c as usize].clone();
        (tmp, self.test_of(tmp, ty, &cond, range))
    }

    /// Whether a value of the type `from` can be tested for the condition
    /// `c` of a type `to`: it has the base type itself. Reports why not.
    pub(super) fn condition_fits(&mut self, from: Ty, to: Ty, c: u32, range: TextRange) -> bool {
        if from == Ty::Error || to == Ty::Error {
            return false;
        }
        if from != to {
            let name = self.cx.hir.conds[c as usize].name.clone();
            let (from, to) = (self.show(from), self.show(to));
            self.error_help(
                range,
                format!("`{name}` is a condition on `{to}`, and this is {} `{from}`", article(&from)),
                format!("test a value of the type `{to}`"),
            );
        }
        from == to
    }

    /// `value` cannot meet the condition: `why` says what is known.
    pub(super) fn never_meets(&mut self, value: ExprId, c: u32, why: &str) {
        if self.repeats_default() {
            return;
        }
        let cond = self.cx.hir.conds[c as usize].clone();
        let a = article(&cond.name);
        self.error_help(
            self.range(value),
            format!("this is never {a} `{}`: {why}", cond.name),
            format!("{a} `{}` meets `{}`", cond.name, cond.text),
        );
    }

    /// Whether this is the default value of a field written again in what a
    /// `@Builder` declared: the field itself says what is wrong with it.
    pub(super) fn repeats_default(&self) -> bool {
        self.cx.synthetic.contains_key(&self.func)
            && matches!(self.cx.sources[self.func.0 as usize], crate::collect::Source::Default { .. })
    }

    /// Whether what is proved and what is not is listed, or what is not is
    /// reported (32.8), or kept for an editor.
    pub(super) fn reports(&self) -> bool {
        self.cx.unproved_lint.is_some() || crate::facts_report::asked() || self.keeps_conditions()
    }

    /// Whether the conditions of this body are kept for an editor.
    pub(super) fn keeps_conditions(&self) -> bool {
        crate::facts_report::keeps_known() && !self.cx.hir.std_files.contains(&self.file)
    }

    /// Adds `entry` to the listing, to what is not proved, and to the body.
    pub(super) fn tell(&mut self, entry: crate::facts_report::Entry) -> crate::facts_report::Listed {
        let mut at = crate::facts_report::Listed::default();
        if self.cx.unproved_lint.is_some() && !entry.proved {
            at.unproved = Some(self.cx.unproved.len());
            self.cx.unproved.push((self.func, entry.clone()));
        }
        if self.keeps_conditions() && entry.file == self.file {
            at.body = Some(self.body.conditions.0.len());
            self.body.conditions.0.push(entry.clone());
        }
        at.report = crate::facts_report::record(entry);
        at
    }

    /// A line of the listing of `dovy check --facts`: the code at `range`,
    /// with the type `name` it must be, if it is one. `kind` is that of
    /// [`crate::facts_report::Entry`].
    pub(super) fn entry(
        &self,
        kind: &'static str,
        range: TextRange,
        name: &str,
        needs: String,
        proved: bool,
        facts: Vec<(String, u32)>,
    ) -> crate::facts_report::Entry {
        let func = self.cx.hir.funcs[self.func.0 as usize].name.clone();
        // Code the compiler writes has no line of its own to show.
        let written = !matches!(self.cx.sources[self.func.0 as usize], crate::collect::Source::Generated { .. })
            && !self.self_adt.is_some_and(|a| self.cx.lambda_classes.contains(&a));
        crate::facts_report::Entry {
            file: if written { self.file } else { usize::MAX },
            func,
            kind,
            range,
            name: name.into(),
            label: String::new(),
            needs,
            proved,
            limit: "",
            facts,
            given: None,
            held: Default::default(),
        }
    }

    /// Checks the condition where the value is computed, keeping its id:
    /// `let tmp = value; require(test, "..."); tmp`.
    pub(super) fn check_here(&mut self, ask: Ask) {
        let Ask { value, cond: c, tmp, .. } = ask;
        let (ty, range) = (self.ty(value), self.range(value));
        let cond = self.cx.hir.conds[c as usize].clone();
        // A decoder that makes the value is told, then nothing is made.
        let noted = self.parts.remove(&value).and_then(|field| {
            let test = self.test_of(tmp, ty, &cond, range);
            let test = self.told_only(test, &cond, range)?;
            self.note_unmet(&field, (tmp, ty), test, c, range)
        });
        let test = self.test_of(tmp, ty, &cond, range);
        let what = match cond.subject {
            Subject::It | Subject::Float | Subject::Fields => "it",
            Subject::Count => "its count",
            Subject::Bytes => "its byteCount",
        };
        let text = format!("this is not {} `{}`, which meets `{}`", article(&cond.name), cond.name, cond.text);
        let shows = cond.subject == Subject::Fields || cond.numeric();
        let parts = if let Some(why) = self.not_shown(value, c).filter(|_| shows) {
            vec![InterpPart::Text(format!("{text}: {why}"))]
        } else if cond.subject == Subject::Fields {
            self.shown_parts(text, tmp, &cond.sums, range)
        } else if cond.numeric() {
            let read = self.read_subject(tmp, ty, cond.subject, range);
            vec![InterpPart::Text(format!("{text}: {what} is ")), InterpPart::Expr(read)]
        } else {
            vec![InterpPart::Text(text)]
        };
        let message = self.alloc(ExprKind::Interp(parts), Ty::Str, range);
        let check = self.alloc(ExprKind::Builtin(Builtin::Require, vec![test, message]), Ty::Unit, range);
        let tail = self.alloc(ExprKind::Local(tmp), ty, range);
        let moved = ExprId(self.body.exprs.len() as u32);
        let mut stmts = vec![Stmt::Let { local: tmp, init: Some(moved) }];
        stmts.extend(noted);
        stmts.push(Stmt::Expr(check));
        let whole = Expr { kind: ExprKind::Block { stmts, tail: Some(tail) }, ty, span: self.body.expr(value).span };
        let old = std::mem::replace(&mut self.body.exprs[value.0 as usize], whole);
        self.body.exprs.push(old);
        self.moved(value, moved);
    }

    /// `tmp`, or its count.
    fn read_subject(&mut self, tmp: LocalId, ty: Ty, subject: Subject, range: TextRange) -> ExprId {
        let read = self.alloc(ExprKind::Local(tmp), ty, range);
        match subject {
            Subject::It | Subject::Float | Subject::Fields => read,
            Subject::Count => self.member_of(read, "count", range, range),
            Subject::Bytes => self.member_of(read, "byteCount", range, range),
        }
    }

    /// Whether `tmp` meets `cond`: its numbers first, then its predicates.
    pub(super) fn test_of(&mut self, tmp: LocalId, ty: Ty, cond: &Cond, range: TextRange) -> ExprId {
        let is_set = cond.has_set() || cond.sums.is_empty() && cond.opaque.is_empty();
        let mut test = is_set.then(|| self.numbers_test(tmp, ty, cond, range));
        for c in cond.sums.iter().chain(&cond.opaque) {
            let reads: Vec<_> = c.named.iter().map(|_| (tmp, false)).collect();
            let Some(one) = self.clause_test(c, &reads, &|_| Some(tmp), range) else { continue };
            test = Some(match test {
                Some(t) => self.alloc(ExprKind::Logic(Logic::And, t, one), Ty::Bool, range),
                None => one,
            });
        }
        test.unwrap_or_else(|| self.error_expr(range))
    }

    /// Whether `tmp` meets what `cond` says of numbers: an `or` of the intervals of its
    /// numbers, each written with the ends its type does not already give.
    fn numbers_test(&mut self, tmp: LocalId, ty: Ty, cond: &Cond, range: TextRange) -> ExprId {
        if let Some(bounds) = &cond.bounds {
            return self.bounds_test(tmp, ty, bounds, range);
        }
        let (set, subject) = (&cond.set, cond.subject);
        let (least, most, number) = match (subject, ty) {
            (Subject::It, Ty::Int(t)) => (t.min().max(LEAST), t.max().min(MOST), ty),
            _ => (0, MOST, Ty::INT),
        };
        let mut test: Option<ExprId> = None;
        for &(lo, hi) in &set.0 {
            let mut part: Option<ExprId> = None;
            let ends: &[(BinOp, i128)] = match () {
                _ if lo == hi => &[(BinOp::Eq, lo)],
                _ if lo <= least && hi >= most => &[],
                _ if lo <= least => &[(BinOp::Le, hi)],
                _ if hi >= most => &[(BinOp::Ge, lo)],
                _ => &[(BinOp::Ge, lo), (BinOp::Le, hi)],
            };
            for &(op, n) in ends {
                let read = self.read_subject(tmp, ty, subject, range);
                let lit = self.alloc(ExprKind::Lit(Lit::Int(n)), number, range);
                let one = self.alloc(ExprKind::Binary(op, read, lit), Ty::Bool, range);
                part = Some(match part {
                    Some(p) => self.alloc(ExprKind::Logic(Logic::And, p, one), Ty::Bool, range),
                    None => one,
                });
            }
            let part = part.unwrap_or_else(|| self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range));
            test = Some(match test {
                Some(t) => self.alloc(ExprKind::Logic(Logic::Or, t, part), Ty::Bool, range),
                None => part,
            });
        }
        test.unwrap_or_else(|| self.alloc(ExprKind::Lit(Lit::Bool(false)), Ty::Bool, range))
    }

    /// Whether the float `tmp` is within `bounds`, as they are written.
    fn bounds_test(&mut self, tmp: LocalId, ty: Ty, bounds: &Bounds, range: TextRange) -> ExprId {
        let (parts, logic) = match bounds {
            Bounds::One(op, x) => {
                let read = self.alloc(ExprKind::Local(tmp), ty, range);
                let lit = self.alloc(ExprKind::Lit(Lit::Float(*x)), ty, range);
                return self.alloc(ExprKind::Binary(*op, read, lit), Ty::Bool, range);
            }
            Bounds::All(parts) => (parts, Logic::And),
            Bounds::Any(parts) => (parts, Logic::Or),
        };
        let a = self.bounds_test(tmp, ty, &parts[0], range);
        let b = self.bounds_test(tmp, ty, &parts[1], range);
        self.alloc(ExprKind::Logic(logic, a, b), Ty::Bool, range)
    }

    /// The arguments written in a call of `func` meet the conditions of
    /// its parameters. `on`: what a method is called on, where there is one.
    pub(super) fn hold_arguments(&mut self, func: FuncId, on: Option<ExprId>, written: &[(usize, ExprId)]) {
        // What a `@Builder` holds was given to its methods, which ask
        // (`asked_parts`).
        if self.cx.hir.param_conds.is_empty() || on.is_none() && self.cx.builds(self.self_adt) {
            return;
        }
        for &(i, arg) in written {
            // A variable passed `inout` keeps its own condition.
            // A C function takes more than it lists (`printf`).
            let Some(inout) = self.cx.hir.funcs[func.0 as usize].params.get(i).map(|p| p.inout) else { continue };
            if let Some(&c) = self.cx.hir.param_conds.get(&(func, i)).filter(|_| !inout) {
                self.part_of_call(func, i, arg);
                self.hold(arg, c);
            }
        }
    }

    /// What `func`, an extension, is called on meets the condition of the
    /// type that it extends.
    pub(super) fn hold_object(&mut self, func: FuncId, receiver: Option<ExprId>) {
        if let Some(r) = receiver
            && let Some(&c) = self.cx.hir.param_conds.get(&(func, crate::conds::RECEIVER))
        {
            self.hold(r, c);
        }
    }

    /// What the function gives meets the condition of its result type:
    /// each branch of an `if` and the last value of a block on their own,
    /// so a constant is proved where another branch is checked.
    pub(super) fn hold_result(&mut self, e: ExprId) {
        let c = self.cx.hir.ret_conds.get(&self.func).copied();
        let ensures = self.has_clause(self.func, true);
        let infers = self.infers_word(self.ty(e));
        if c.is_none() && !ensures && !infers {
            return;
        }
        match *self.kind(e) {
            // A function that gives nothing keeps its word where it ends.
            _ if self.ty(e) == Ty::Unit => {
                self.ends.insert(e, None);
            }
            ExprKind::If { then, els: Some(els), .. } => {
                self.hold_result(then);
                self.hold_result(els);
            }
            ExprKind::Block { tail: Some(tail), .. } => self.hold_result(tail),
            _ => {
                if let Some(c) = c {
                    self.hold(e, c);
                }
                let ty = self.ty(e);
                if infers {
                    self.gives.insert(e);
                }
                if ensures && !matches!(ty, Ty::Error | Ty::Never) {
                    let tmp = self.temp(ty);
                    self.ends.insert(e, Some(tmp));
                }
            }
        }
    }
}

/// `a` or `an`, before the name of a type.
pub(crate) fn article(name: &str) -> &'static str {
    if name.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" }
}

/// `5`, `from 1 to 9`, `at most 9`, `at least 1`.
pub(super) fn span_text(lo: i128, hi: i128) -> String {
    match (lo <= LEAST, hi >= MOST) {
        _ if lo == hi => lo.to_string(),
        (true, true) => "any number".to_string(),
        (true, false) => format!("at most {hi}"),
        (false, true) => format!("at least {lo}"),
        (false, false) => format!("from {lo} to {hi}"),
    }
}
