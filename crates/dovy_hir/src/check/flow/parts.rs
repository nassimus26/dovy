// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The fields a clause names (chapter 32.6): `s.lo`, `table.rows.count`,
//! `result.lo`. A field of a variable is a place (32.1). What a constructor
//! is given, and what a callee ensures of the fields of its result, is known
//! of the value they make, and of the variable it is stored in.

use std::collections::HashMap;

use dovy_syntax::SyntaxKind::{BODY, INIT_BLOCK};
use dovy_syntax::SyntaxNode;

use super::{Flow, Key, Linear, Stamps, Unnamed, is_temp};
use crate::check::BodyCk;
use crate::collect::Source;
use crate::contracts::kinds::enum_of;
use crate::contracts::{Asks, Named};
use crate::facts_report;
use crate::{AdtKind, BinOp, ExprId, ExprKind, FuncId, FuncKind, Lit, LocalId, Ty};

/// A part of a value, a number, a count, or a yes or a no, that is known.
#[derive(Clone)]
pub(super) struct Known {
    path: Vec<usize>,
    asks: Asks,
    value: Linear,
    stamps: Stamps,
}

/// A part a clause or the body reads.
#[derive(Clone, PartialEq)]
struct Asked {
    path: Vec<usize>,
    asks: Asks,
    ty: Ty,
}

#[derive(Default)]
pub(super) struct Parts {
    /// What is known of the values some expressions gave.
    pub made: HashMap<ExprId, Vec<Known>>,
    /// What each of the compiler's temporaries holds.
    temps: HashMap<LocalId, ExprId>,
    asked: HashMap<LocalId, Vec<Asked>>,
}

impl Parts {
    /// The parts of its variables that the body, or a clause, reads.
    pub fn of(ck: &BodyCk, flags: bool) -> Parts {
        let mut out = Parts::default();
        let mut ask = |l: LocalId, a: Asked| {
            let all = out.asked.entry(l).or_default();
            if (!a.path.is_empty() || a.asks.of_kind()) && !all.contains(&a) {
                all.push(a);
            }
        };
        for at in 0..ck.body.exprs.len() {
            let e = ExprId(at as u32);
            if flags {
                for (of, asks, ty) in kinds_asked(ck, e) {
                    if let Some((l, path)) = path_of(ck, of) {
                        ask(l, Asked { path, asks, ty });
                    }
                }
            }
            if flags && let Some((of, asks, _)) = question(ck, e) {
                if let Some((l, path)) = path_of(ck, of) {
                    ask(l, Asked { path, asks, ty: Ty::Bool });
                }
                if !matches!(ck.kind(e), ExprKind::Call { .. }) {
                    continue;
                }
            }
            match ck.kind(e) {
                ExprKind::Field { .. } => {
                    let ty = ck.ty(e);
                    let count = !matches!(ty, Ty::Int(_) | Ty::Float(_));
                    if let Some((l, path)) = path_of(ck, e) {
                        let asks = if count { Asks::Count } else { Asks::Itself };
                        ask(l, Asked { path, asks, ty: if count { Ty::INT } else { ty } });
                    }
                }
                ExprKind::Call { func, receiver, args, .. } => {
                    let on = ck.cx.hir.funcs[func.0 as usize].params.len();
                    let all: Vec<_> =
                        receiver.iter().map(|r| (on, ck.object_of(*r))).chain(args.iter().copied()).collect();
                    for n in ck.cx.hir.contracts.get(func).into_iter().flatten().flat_map(|c| &c.named) {
                        let Some(a) = all.iter().find(|a| Some(a.0) == n.param) else { continue };
                        if let Some((l, path)) = path_of(ck, seen_as(ck, a.1, n.asks)) {
                            ask(l, below(&path, n));
                        }
                    }
                }
                _ => {}
            }
        }
        for p in ck.pledges.values() {
            for n in ck.cx.hir.contracts.get(&p.func).into_iter().flatten().flat_map(|c| &c.named) {
                let Some((l, value)) = n.param.and_then(|i| p.args[i]) else { continue };
                ask(l, below(&[], n));
                if let Some((l, path)) = path_of(ck, seen_as(ck, value, n.asks)) {
                    ask(l, below(&path, n));
                }
            }
        }
        // The fields that the condition of a type names.
        let conds = &ck.cx.hir.conds;
        for (l, c) in &ck.met {
            conds[*c as usize].sums.iter().flat_map(|c| &c.named).for_each(|n| ask(*l, below(&[], n)));
        }
        for a in &ck.asks {
            let Some((l, path)) = path_of(ck, a.value) else { continue };
            conds[a.cond as usize].sums.iter().flat_map(|c| &c.named).for_each(|n| ask(l, below(&path, n)));
        }
        let own = ck.clauses(ck.func, true);
        for n in own.iter().flat_map(|c| &c.named) {
            if let Some(i) = n.param {
                ask(ck.named_params()[i], below(&[], n));
            }
        }
        for e in ck.ends.keys() {
            let Some((l, path)) = path_of(ck, *e) else { continue };
            for n in own.iter().flat_map(|c| &c.named).filter(|n| n.param.is_none()) {
                ask(l, below(&path, n));
            }
        }
        out
    }
}

/// What `n` reads of a parameter given the part at `path` of a variable.
fn below(path: &[usize], n: &Named) -> Asked {
    Asked { path: [path, n.path.as_slice()].concat(), asks: n.asks, ty: n.ty }
}

/// The value that `e`, a yes or a no, asks about, what it asks, and whether
/// it asks for the contrary: a `Bool` that is read, or a null test.
pub(super) fn question(ck: &BodyCk, e: ExprId) -> Option<(ExprId, Asks, bool)> {
    match *ck.kind(e) {
        ExprKind::IsNull { value, negated } => Some((value, Asks::Null, negated)),
        ExprKind::TypeTest { value, target, negated } => Some((value, Asks::Is(target), negated)),
        ExprKind::Local(_) | ExprKind::Field { .. } | ExprKind::Call { .. } if ck.ty(e) == Ty::Bool => {
            Some((e, Asks::Flag, false))
        }
        _ => None,
    }
}

/// The values whose kind the test or the `match` `e` asks for, and what it
/// asks, with the type of the answer.
fn kinds_asked(ck: &BodyCk, e: ExprId) -> Vec<(ExprId, Asks, Ty)> {
    let of = |x: ExprId| {
        let ty = ck.ty(x);
        match ty {
            Ty::Bool => Some((x, Asks::Flag, ty)),
            Ty::Nullable(_) => Some((x, Asks::Null, Ty::Bool)),
            _ => enum_of(&ck.cx.hir, ty).map(|_| (x, Asks::Variant, ty)),
        }
    };
    match *ck.kind(e) {
        ExprKind::Binary(BinOp::Eq | BinOp::Ne, a, b) => [a, b].into_iter().filter_map(of).collect(),
        ExprKind::Match { scrutinee: Some(x), .. } | ExprKind::Matches { value: x, .. } => of(x).into_iter().collect(),
        _ => Vec::new(),
    }
}

/// What `e` is before it is seen as another type, where that changes
/// nothing to what `asks` asks of it.
fn seen_as(ck: &BodyCk, e: ExprId, asks: Asks) -> ExprId {
    let mut at = e;
    loop {
        at = match (ck.kind(at), asks) {
            (ExprKind::NonNull(x), Asks::Flag | Asks::Variant | Asks::Is(_)) => *x,
            (ExprKind::Lift(x) | ExprKind::Upcast(x) | ExprKind::Downcast(x), Asks::Is(_)) => *x,
            _ => return at,
        };
    }
}

/// The variable `e` is, or is a field of, where each field on the way is a
/// place: any field of a value, a `let` field of a class.
fn path_of(ck: &BodyCk, e: ExprId) -> Option<(LocalId, Vec<usize>)> {
    let mut path = Vec::new();
    let mut at = e;
    loop {
        match *ck.kind(at) {
            ExprKind::Local(l) => {
                path.reverse();
                return Some((l, path));
            }
            ExprKind::Field { base, index } => {
                let (adt, _) = ck.cx.hir.adt_of(ck.ty(base))?;
                let def = ck.cx.hir.adt(adt);
                if def.kind != AdtKind::Value && def.fields.get(index).is_none_or(|f| f.mutable) {
                    return None;
                }
                path.push(index);
                at = base;
            }
            _ => return None,
        }
    }
}

impl Flow<'_, '_> {
    /// The part of the variable `l` that `n` names of what is at `path`.
    pub(super) fn part(&mut self, l: LocalId, path: &[usize], n: &Named) -> Option<Linear> {
        if path.is_empty() && n.path.is_empty() && !n.asks.of_kind() {
            return self.read(l, self.ck.body.locals[l.0 as usize].ty);
        }
        let a = below(path, n);
        if let Some(&from) = self.parts.temps.get(&l) {
            return Some(self.known(from, &a.path, a.asks).unwrap_or_else(|| self.new_part(from, &a.path, n)));
        }
        self.field_place(l, &a)
    }

    fn field_place(&mut self, l: LocalId, a: &Asked) -> Option<Linear> {
        if !self.is_place(l) || is_temp(self.ck, l) {
            return None;
        }
        let cond = self.cond_at(self.ck.body.locals[l.0 as usize].ty, &a.path);
        let path = a.path.clone();
        let p = match a.asks {
            Asks::Itself => self.place_held(Key::Field(l, path), a.ty, cond),
            Asks::Count => self.place_held(Key::FieldCount(l, path), Ty::Unit, cond),
            Asks::Flag => self.place(Key::Flag(l, path), 0, 1),
            Asks::Null => self.place(Key::Null(l, path), 0, 1),
            Asks::Variant => self.place_held(Key::Variant(l, path), a.ty, None),
            Asks::Is(t) => self.place(Key::Is(l, path, t), 0, 1),
        };
        if self.places[p].seen.is_none() && self.places[p].named.is_empty() {
            let local = &self.ck.body.locals[l.0 as usize];
            self.places[p].named = self.part_text(local.name.to_string(), local.ty, &a.path, a.asks);
        }
        Some(Linear::place(p))
    }

    /// The part of the value of `e` that `n` names.
    pub(super) fn part_in(&mut self, e: ExprId, n: &Named) -> Option<Linear> {
        let e = if n.path.is_empty() { seen_as(self.ck, e, n.asks) } else { e };
        if let Some((l, path)) = path_of(self.ck, e) {
            return self.part(l, &path, n);
        }
        if n.asks.yes_or_no() && n.path.is_empty() {
            let sure = |yes: bool| Some(Linear::constant(yes.into()));
            match *self.ck.kind(e) {
                ExprKind::Lit(Lit::Bool(b)) => return sure(b),
                // Null is of no type.
                ExprKind::Lit(Lit::Null) => return sure(n.asks == Asks::Null),
                ExprKind::Lift(_) if n.asks == Asks::Null => return sure(false),
                _ => {}
            }
        }
        match *self.ck.kind(e) {
            ExprKind::Block { tail: Some(tail), .. } => self.part_in(tail, n),
            // `s.at.lo = 9` keeps the fields that it does not name.
            ExprKind::New { ref fields, .. } if !n.path.is_empty() => {
                let field = fields.get(n.path[0]).copied();
                let inside = Named { path: n.path[1..].to_vec(), ..n.clone() };
                self.known(e, &n.path, n.asks).or_else(|| self.part_in(field?, &inside))
            }
            _ => self.known(e, &n.path, n.asks),
        }
    }

    /// A place for whether `e` is true.
    pub(super) fn new_flag(&mut self, e: ExprId) -> Linear {
        self.new_part(e, &[], &whole(Asks::Flag))
    }

    /// What `asks` says of the value of `e`.
    pub(super) fn asked_part(&mut self, e: ExprId, asks: Asks) -> Option<Linear> {
        self.part_in(e, &self.whole_of(e, asks))
    }

    /// The same, or a place of its own when nothing is known of it.
    pub(super) fn asked_or_new(&mut self, e: ExprId, asks: Asks) -> Linear {
        self.part_or_new(e, &self.whole_of(e, asks))
    }

    fn whole_of(&self, e: ExprId, asks: Asks) -> Named {
        if asks == Asks::Variant {
            return named(&Asked { path: Vec::new(), asks, ty: self.ck.ty(e) });
        }
        whole(asks)
    }

    /// The value of `e`, just computed: whether it is true, or null, is
    /// kept, whatever changes after.
    pub(super) fn note_asked(&mut self, e: ExprId) {
        self.note_kind(e);
        let asks = match self.ck.ty(e) {
            Ty::Bool => Asks::Flag,
            Ty::Nullable(_) => Asks::Null,
            _ => return,
        };
        let v = match *self.ck.kind(e) {
            ExprKind::IsNull { value, negated } => match self.asked_part(value, Asks::Null) {
                Some(v) if negated => Linear::constant(1).minus(&v),
                v => v,
            },
            _ => self.asked_part(e, asks),
        };
        if let Some(v) = v {
            self.learn_part(e, Vec::new(), asks, v);
        }
    }

    /// The same, or a place of its own when nothing is known of it.
    pub(super) fn part_or_new(&mut self, e: ExprId, n: &Named) -> Linear {
        self.part_in(e, n).unwrap_or_else(|| match self.known(e, &n.path, n.asks) {
            Some(v) => v,
            None => self.new_part(e, &n.path, n),
        })
    }

    fn known(&self, e: ExprId, path: &[usize], asks: Asks) -> Option<Linear> {
        let all = self.parts.made.get(&e)?;
        let k = all.iter().find(|k| k.path == path && k.asks == asks)?;
        self.still(&k.value, &k.stamps).then(|| k.value.clone())
    }

    /// The part `n` names of the value of `e`, at `path`, as a place no
    /// other names.
    fn new_part(&mut self, e: ExprId, path: &[usize], n: &Named) -> Linear {
        let cond = self.cond_at(self.ck.ty(e), path);
        let p = self.place_held(Key::Value(Unnamed::At(e)), held_type(n), cond);
        self.places[p].asks = n.asks;
        if !path.is_empty() || n.asks == Asks::Count {
            let text = facts_report::text_at(self.ck.range(e));
            self.places[p].named = self.part_text(text, self.ck.ty(e), path, n.asks);
        }
        let value = Linear::place(p);
        self.learn_part(e, path.to_vec(), n.asks, value.clone());
        value
    }

    /// The part at `path` of the value of `e` is `value`.
    pub(super) fn learn_part(&mut self, e: ExprId, path: Vec<usize>, asks: Asks, value: Linear) {
        let stamps = self.stamps_of(&value);
        let all = self.parts.made.entry(e).or_default();
        all.retain(|k| k.path != path || k.asks != asks);
        all.push(Known { path, asks, value, stamps });
    }

    /// The condition of the field at `path` of a value of the type `ty`.
    fn cond_at(&mut self, ty: Ty, path: &[usize]) -> Option<u32> {
        let hir = &mut self.ck.cx.hir;
        let (mut ty, mut cond) = (ty, None);
        if !hir.field_conds {
            return None;
        }
        for &i in path {
            let (adt, args) = hir.adt_of(ty)?;
            let args = args.to_vec();
            let def = hir.adt(adt);
            let f = def.fields.get(i)?;
            let known: Vec<_> = def.generics.iter().copied().zip(args).collect();
            (cond, ty) = (f.cond, f.ty);
            ty = hir.subst(ty, &known);
        }
        cond
    }

    /// `base`, of the type `ty`, then the fields of `path`, or its count.
    fn part_text(&self, base: String, ty: Ty, path: &[usize], asks: Asks) -> String {
        let (mut out, mut ty) = (base, ty);
        for &i in path {
            let Some((adt, _)) = self.ck.cx.hir.adt_of(ty) else { break };
            let Some(f) = self.ck.cx.hir.adt(adt).fields.get(i) else { break };
            out = format!("{out}.{}", f.name);
            ty = f.ty;
        }
        if asks == Asks::Count { format!("{out}.{}", self.count_name(ty)) } else { out }
    }

    /// `l` begins with the value of `init`, just computed.
    pub(super) fn began(&mut self, l: LocalId, init: ExprId) {
        if !is_temp(self.ck, l) {
            return self.keep_parts(l, &[], init);
        }
        if self.shared.contains(&l) {
            return;
        }
        self.parts.temps.insert(l, init);
        for a in self.parts.asked.get(&l).cloned().unwrap_or_default() {
            let n = named(&a);
            let v = self.part_or_new(init, &n);
            self.learn_part(init, a.path, a.asks, v);
        }
    }

    /// The part at `path` of `l` now holds the value of `e`: what is known
    /// of the fields that are read somewhere is known of them there.
    pub(super) fn keep_parts(&mut self, l: LocalId, path: &[usize], e: ExprId) {
        let mut e = e;
        while let ExprKind::Block { tail: Some(tail), .. } = *self.ck.kind(e) {
            e = tail;
        }
        let Some(all) = self.parts.asked.get(&l).cloned() else { return };
        // `let t = s`: the fields of `t` are those of `s`. In `n = n.next`,
        // what `n` was is gone.
        if let Some((from, base)) = path_of(self.ck, e) {
            let gone = from == l && (base.starts_with(path) || path.starts_with(&base));
            for a in all.iter().filter(|a| !gone && a.path.starts_with(path)) {
                let n = named(&Asked { path: a.path[path.len()..].to_vec(), ..a.clone() });
                let whole = below(&base, &n);
                let v = match self.parts.temps.get(&from) {
                    Some(&held) => self.part_held(held, &whole),
                    None => self.field_place(from, &whole),
                };
                if let Some(v) = v {
                    self.keep_part(l, a, &v);
                }
            }
            return;
        }
        for k in self.parts.made.get(&e).cloned().unwrap_or_default() {
            let full = [path, k.path.as_slice()].concat();
            let Some(a) = all.iter().find(|a| a.path == full && a.asks == k.asks) else { continue };
            if self.still(&k.value, &k.stamps) {
                self.keep_part(l, a, &k.value);
            }
        }
    }

    /// What is known of the part `a` of what a temporary holds, the value
    /// of `e`.
    fn part_held(&self, e: ExprId, a: &Asked) -> Option<Linear> {
        match *self.ck.kind(e) {
            ExprKind::Block { tail: Some(tail), .. } => self.part_held(tail, a),
            _ => self.known(e, &a.path, a.asks),
        }
    }

    /// The part `a` of `l` is `value`.
    fn keep_part(&mut self, l: LocalId, a: &Asked, value: &Linear) {
        let Some(at) = self.field_place(l, a) else { return };
        let float = self.float(a.ty).is_some();
        let low = float.then(|| Self::low(&at).equals(&Self::low(value))).flatten();
        for f in at.equals(value).into_iter().chain(low) {
            self.st.facts.add(&f);
        }
    }

    /// The call `e` made a value of its arguments, whose numbers are `v`.
    pub(super) fn constructed(&mut self, e: ExprId, func: FuncId, args: &[(usize, ExprId)], v: &[Option<Linear>]) {
        self.parts.made.remove(&e);
        let hir = &self.ck.cx.hir;
        let def = &hir.funcs[func.0 as usize];
        let FuncKind::Ctor { adt } = def.kind else { return };
        let adt = hir.adt(adt);
        let inits = self.inits(func);
        let field = |i: usize| {
            let at = adt.fields.iter().position(|f| f.name == def.params[i].name)?;
            let kept = adt.kind == AdtKind::Value || !adt.fields[at].mutable;
            let set = || inits.iter().any(|init| sets(init, &adt.fields[at].name));
            (at >= adt.inherited && kept && !set()).then_some(at)
        };
        let fields = args.iter().zip(v).filter_map(|(a, v)| Some((field(a.0)?, a.1, v.clone())));
        let fields: Vec<_> = fields.collect();
        self.fields_are(e, &fields);
    }

    /// The value `e` was made of `fields`: the field of each, what was
    /// written there, and its number.
    pub(super) fn fields_are(&mut self, e: ExprId, fields: &[(usize, ExprId, Option<Linear>)]) {
        for &(at, a, ref v) in fields {
            if let Some(v) = v {
                let asks = if self.has_count(self.ck.ty(a)) { Asks::Count } else { Asks::Itself };
                self.learn_part(e, vec![at], asks, v.clone());
                continue;
            }
            for k in self.parts.made.get(&a).cloned().unwrap_or_default() {
                if self.still(&k.value, &k.stamps) {
                    self.learn_part(e, [&[at], k.path.as_slice()].concat(), k.asks, k.value);
                }
            }
        }
    }

    /// The words of each `init` of the constructor `func`.
    fn inits(&self, func: FuncId) -> Vec<Vec<String>> {
        let Some(Source::Ctor { node, .. }) = self.ck.cx.sources.get(func.0 as usize) else { return Vec::new() };
        let body = node.children().find(|n| n.kind() == BODY);
        let inits = body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == INIT_BLOCK);
        let words = |n: SyntaxNode| {
            let tokens = n.descendants_with_tokens().filter_map(|t| t.into_token());
            tokens.filter(|t| !t.kind().is_trivia()).map(|t| t.text().to_string()).collect()
        };
        inits.map(words).collect()
    }

    /// Before the arguments of a call of `func` are computed: the fields of
    /// them that its `ensures` name, as they are now.
    pub(super) fn fields_given(&mut self, func: FuncId, args: &[(usize, ExprId)]) -> Vec<(Named, Linear, Stamps)> {
        let mut out: Vec<(Named, Linear, Stamps)> = Vec::new();
        for n in self.ck.clauses(func, true).into_iter().flat_map(|c| c.named) {
            let Some(i) = n.param.filter(|_| !n.path.is_empty() || n.asks.of_kind()) else { continue };
            let Some(&(_, a)) = args.iter().find(|a| a.0 == i) else { continue };
            if self.ck.takes_inout(func, i) || out.iter().any(|o| o.0.same(&n)) {
                continue;
            }
            if path_of(self.ck, seen_as(self.ck, a, n.asks)).is_some()
                && let Some(v) = self.part_in(a, &n)
            {
                let stamps = self.stamps_of(&v);
                out.push((n, v, stamps));
            }
        }
        out
    }

    /// The part `n` names of the argument `a`, after the call; `given` is
    /// what `fields_given` found.
    pub(super) fn field_after(
        &mut self,
        a: ExprId,
        n: &Named,
        inout: bool,
        given: &[(Named, Linear, Stamps)],
    ) -> Option<Linear> {
        if path_of(self.ck, seen_as(self.ck, a, n.asks)).is_none() {
            return if inout {
                None
            } else if n.asks.of_kind() {
                self.part_in(a, n)
            } else {
                self.known(a, &n.path, n.asks)
            };
        }
        if inout {
            return self.part_in(a, n);
        }
        let (_, v, stamps) = given.iter().find(|g| g.0.same(n))?;
        self.still(v, stamps).then(|| v.clone())
    }

    /// The variable the place `e` is, or is a part of, and the fields that
    /// lead to it.
    pub(super) fn path_at(&self, e: ExprId) -> Option<(LocalId, Vec<usize>)> {
        path_of(self.ck, e)
    }
}

/// Whether an `init` of these words may change the field `name`: it
/// assigns it or a part of it, gives it with `&`, or calls a method on it.
fn sets(words: &[String], name: &str) -> bool {
    let at = |i: usize| words.get(i).map_or("", |w| w.as_str());
    let assigns = |w: &str| w.ends_with('=') && !matches!(w, "==" | "!=" | "<=" | ">=");
    (0..words.len()).any(|i| {
        if at(i) == ")" && assigns(at(i + 1)) {
            return true;
        }
        if at(i) != name {
            return false;
        }
        let mut next = i + 1;
        while at(next) == "." {
            next += 2;
        }
        i > 0 && at(i - 1) == "&" || at(next) == "(" || assigns(at(next))
    })
}

/// The type that says what the place of `n` can hold: a count is an `Int`.
pub(super) fn held_type(n: &Named) -> Ty {
    if n.asks == Asks::Count { Ty::Unit } else { n.ty }
}

/// What `asks` says of a whole value.
pub(super) fn whole(asks: Asks) -> Named {
    named(&Asked { path: Vec::new(), asks, ty: if asks.yes_or_no() { Ty::Bool } else { Ty::INT } })
}

fn named(a: &Asked) -> Named {
    Named { param: None, path: a.path.clone(), asks: a.asks, old: false, part: None, ty: a.ty, name: String::new() }
}
