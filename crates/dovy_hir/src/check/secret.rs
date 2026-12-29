// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The values a failed check never prints (chapter 32.13): those of a
//! `@Hidden` field or parameter, before they are given to it and after they
//! are read from it. Where a body does not show whether a value is one, but
//! a `@Hidden` field has the same type, its message leaves the value out
//! too.

use std::collections::{HashMap, HashSet};

use super::BodyCk;
use crate::collect::Cx;
use crate::effects::children;
use crate::within::Within;
use crate::{
    AdtId, AdtKind, Annotated, ExprId, ExprKind, FuncId, FuncKind, Hir, Lit, LocalId, PatId, PatKind, Stmt, Ty,
};

/// What `@Hidden` is written on in the program.
#[derive(Default)]
pub(crate) struct Hidden {
    fields: HashSet<String>,
    params: HashSet<(FuncId, usize)>,
    /// The conditions of their types, and of what is inside them.
    conds: HashSet<u32>,
    /// Those of the fields of the values and the objects inside them.
    inside: HashSet<u32>,
}

impl Hidden {
    fn of(hir: &Hir) -> Hidden {
        let mut out = Hidden::default();
        let (mut todo, mut seen) = (Vec::new(), HashSet::new());
        for u in hir.annotations.iter().filter(|u| hir.builtin_name(u.ann) == Some("Hidden")) {
            match u.owner {
                Annotated::Field(adt, i) => {
                    let Some(f) = hir.adts[adt.0 as usize].fields.get(i) else { continue };
                    out.fields.insert(f.name.clone());
                    asks(&f.whole(), &mut out.conds);
                    todo.push(f.ty);
                }
                Annotated::Param(func, i) => {
                    out.params.insert((func, i));
                    asks(&hir.param_whole(func, i), &mut out.conds);
                    todo.extend(hir.funcs[func.0 as usize].params.get(i).map(|p| p.ty));
                }
                _ => {}
            }
        }
        while let Some(ty) = todo.pop() {
            if let Some(inner) = hir.inner(ty) {
                todo.push(inner);
                continue;
            }
            let Some((adt, args)) = hir.adt_of(ty) else { continue };
            todo.extend(args);
            if seen.insert(adt) {
                let def = &hir.adts[adt.0 as usize];
                for f in def.fields.iter().chain(def.variants.iter().flat_map(|v| &v.fields)) {
                    asks(&f.whole(), &mut out.inside);
                    todo.push(f.ty);
                }
            }
        }
        out.conds.extend(&out.inside);
        out
    }

    fn is_empty(&self) -> bool {
        self.fields.is_empty() && self.params.is_empty()
    }
}

fn asks(w: &Within, out: &mut HashSet<u32>) {
    out.extend(w.own);
    w.parts.iter().for_each(|p| asks(p, out));
}

/// The names under which the command line of a recorded run may give a
/// secret (33.4), for the runtime, which leaves those values out: after `=`,
/// a key that is one or holds only them, or whose value is a list, a map or
/// the like that may hold one, wherever it is in the option's path; after
/// `~`, a group of settings that may hold one, given whole. `*` is any
/// option, for a key that no literal gives.
///
/// An option that the configuration refuses may be a secret under a wrong
/// name. After `@` comes the root of each configuration type that holds a
/// secret, and after `+` each key of its settings: under such a root, a
/// path with another key names no setting.
pub fn hidden_options(hir: &Hir) -> Vec<String> {
    let fields = || {
        hir.adts.iter().enumerate().flat_map(|(a, def)| {
            let own = def.fields.iter().enumerate().map(move |(i, f)| (a, Some(i), f));
            own.chain(def.variants.iter().flat_map(|v| &v.fields).map(move |f| (a, None, f)))
        })
    };
    // A field's keys besides its name, and whether it is a secret: one
    // that is only read (`@Skip` in one direction) is one too.
    let mut keys: HashMap<(usize, usize), Vec<String>> = HashMap::new();
    let mut secret: HashSet<(usize, usize)> = HashSet::new();
    for u in &hir.annotations {
        let Annotated::Field(adt, i) = u.owner else { continue };
        let at = (adt.0 as usize, i);
        match hir.builtin_name(u.ann) {
            Some("Hidden" | "Skip") => drop(secret.insert(at)),
            Some("Name" | "Renamed") => {
                let key = u.args.first().and_then(|f| literal(hir, *f));
                keys.entry(at).or_default().push(key.unwrap_or_else(|| "*".to_string()));
            }
            _ => {}
        }
    }
    // The types that hold a secret at any depth.
    let mut holds: HashSet<usize> = secret.iter().map(|at| at.0).collect();
    loop {
        let before = holds.len();
        for (a, _, f) in fields() {
            if !holds.contains(&a) && reaches(hir, f.ty, &holds) {
                holds.insert(a);
            }
        }
        if holds.len() == before {
            break;
        }
    }
    let mut out = Vec::new();
    for (a, i, f) in fields() {
        let at = i.map(|i| (a, i));
        let mark = if at.is_some_and(|at| secret.contains(&at)) {
            '='
        } else if reaches(hir, f.ty, &holds) {
            if group(hir, f.ty) { '~' } else { '=' }
        } else {
            continue;
        };
        let others = at.and_then(|at| keys.get(&at)).into_iter().flatten();
        for key in std::iter::once(&f.name).chain(others) {
            let last = key.rsplit('.').next().unwrap_or(key);
            out.push(if key == "*" { key.clone() } else { format!("{mark}{last}") });
        }
    }
    // The configuration types, and all that is inside them.
    let (mut todo, mut inside) = (Vec::new(), HashSet::new());
    for (adt, _) in hir.derive_formats.iter().filter(|(a, f)| f == "Config" && holds.contains(&(a.0 as usize))) {
        let root = hir.builtin_on(Annotated::Adt(*adt), "ConfigRoot");
        let root = root.and_then(|u| u.args.first()).and_then(|f| literal(hir, *f));
        out.push(format!("@{}", root.unwrap_or_default()));
        todo.push(Ty::Adt(*adt));
    }
    if !todo.is_empty() {
        out.extend(["+config", "+configExplain", "+profile"].map(str::to_string));
    }
    while let Some(ty) = todo.pop() {
        if let Some(inner) = hir.inner(ty) {
            todo.push(inner);
            continue;
        }
        let Some((adt, args)) = hir.adt_of(ty) else { continue };
        todo.extend(args);
        if inside.insert(adt) {
            for (i, f) in hir.adts[adt.0 as usize].fields.iter().enumerate() {
                let others = keys.get(&(adt.0 as usize, i)).into_iter().flatten();
                let all = std::iter::once(&f.name).chain(others).flat_map(|key| key.split('.'));
                out.extend(all.map(|key| format!("+{key}")));
                todo.push(f.ty);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The text a function of an annotation's argument gives, when a literal
/// does.
fn literal(hir: &Hir, f: FuncId) -> Option<String> {
    let body = hir.funcs[f.0 as usize].body.as_ref()?;
    match &body.exprs[body.root?.0 as usize].kind {
        ExprKind::Lit(Lit::Str(s)) => Some(s.clone()),
        _ => None,
    }
}

/// Whether the settings in a value of type `ty` have options of their own:
/// a value or an object, and no list, map or enum.
fn group(hir: &Hir, ty: Ty) -> bool {
    let of = hir.adt_of(hir.inner(ty).unwrap_or(ty));
    of.is_some_and(|(a, args)| {
        args.is_empty() && matches!(hir.adts[a.0 as usize].kind, AdtKind::Value | AdtKind::Class)
    })
}

/// Whether a value of type `ty` may hold one of the types `holds`.
fn reaches(hir: &Hir, ty: Ty, holds: &HashSet<usize>) -> bool {
    if let Some(inner) = hir.inner(ty) {
        return reaches(hir, inner, holds);
    }
    hir.adt_of(ty)
        .is_some_and(|(adt, args)| holds.contains(&(adt.0 as usize)) || args.iter().any(|t| reaches(hir, *t, holds)))
}

/// The variables and the values of a body that are secrets, each with the
/// name of its field or parameter; no name for one that only may be.
#[derive(Default)]
pub(super) struct Secrets {
    locals: HashMap<LocalId, String>,
    values: HashMap<ExprId, String>,
    /// The values given to a field that is not `@Hidden`, nor inside one.
    open: HashSet<ExprId>,
}

impl Secrets {
    /// Whether the local is noted now: a name is worth more than none.
    fn note(&mut self, l: LocalId, name: &str) -> bool {
        let new = self.locals.get(&l).is_none_or(|had| had.is_empty() && !name.is_empty());
        if new {
            self.locals.insert(l, name.to_string());
        }
        new
    }
}

/// A variable that a pattern gives: the whole matched value or an element
/// or a payload of it, or what a value's field holds.
struct Bound {
    local: LocalId,
    of_field: bool,
    /// The secret that this field is.
    secret: Option<String>,
}

/// The variables that a pattern gives.
fn bound(ck: &BodyCk, p: PatId, at: (bool, Option<&str>), out: &mut Vec<Bound>) {
    let one = |l: LocalId| Bound { local: l, of_field: at.0, secret: at.1.map(str::to_string) };
    match &ck.body.pat(p).kind {
        PatKind::Bind(l) => out.push(one(*l)),
        PatKind::Type { bind, .. } => out.extend(bind.map(one)),
        PatKind::List { before, after, whole, .. } => {
            out.extend(whole.map(one));
            before.iter().chain(after).for_each(|p| bound(ck, *p, at, out));
        }
        PatKind::Variant { fields, .. } => fields.iter().for_each(|f| bound(ck, f.1, at, out)),
        PatKind::Fields { adt, fields } => {
            for (i, p) in fields {
                let own = ck.secret_field(*adt, *i);
                let own = own.as_deref().filter(|n| !n.is_empty()).or(at.1).or(own.as_deref());
                bound(ck, *p, (true, own), out);
            }
        }
        PatKind::Or(all) => all.iter().for_each(|p| bound(ck, *p, at, out)),
        PatKind::Some(p) => bound(ck, *p, at, out),
        PatKind::Wild | PatKind::Lit(_) | PatKind::Range { .. } | PatKind::Null => {}
    }
}

fn hidden(cx: &mut Cx) -> &Hidden {
    if cx.hidden.is_none() {
        cx.hidden = Some(Hidden::of(&cx.hir));
    }
    cx.hidden.get_or_insert_default()
}

/// Whether a field with the condition `c` may be in a value or an object
/// that a `@Hidden` field holds.
pub(super) fn may_be_inside(cx: &mut Cx, c: u32) -> bool {
    hidden(cx).inside.contains(&c)
}

impl BodyCk<'_> {
    fn hides_cond(&self, c: Option<u32>) -> Option<String> {
        let known = self.cx.hidden.as_ref()?;
        c.filter(|c| known.conds.contains(c)).map(|_| String::new())
    }

    fn secret_field(&self, adt: AdtId, i: usize) -> Option<String> {
        let f = self.cx.hir.adts[adt.0 as usize].fields.get(i)?;
        let named = self.cx.hidden.as_ref()?.fields.contains(&f.name);
        if named && crate::derive::is_hidden(self.cx, adt, i) {
            return Some(f.name.clone());
        }
        let inside = &self.cx.hidden.as_ref()?.inside;
        f.cond.filter(|c| inside.contains(c)).map(|_| String::new())
    }

    fn field_named(&self, adt: AdtId, name: &str) -> Option<(AdtId, usize)> {
        let i = self.cx.hir.adts[adt.0 as usize].fields.iter().position(|f| f.name == name)?;
        Some((adt, i))
    }

    /// The field that `func` reads or sets, where it does.
    fn member_field(&self, func: FuncId) -> Option<(AdtId, usize)> {
        let def = &self.cx.hir.funcs[func.0 as usize];
        let adt = match def.kind {
            FuncKind::Method { adt, .. } => adt,
            FuncKind::Trait { trait_, .. } => self.cx.hir.trait_inits.get(&trait_)?.1,
            _ => return None,
        };
        self.field_named(adt, &self.short_name(func))
    }

    /// The field that the parameter `i` of `func` is for: that of a
    /// constructor or of a setter.
    fn param_field(&self, func: FuncId, i: usize) -> Option<(AdtId, usize)> {
        match self.made_by(func) {
            Some(adt) => self.field_named(adt, &self.cx.hir.funcs[func.0 as usize].params.get(i)?.name),
            None => self.member_field(func),
        }
    }

    fn secret_param(&self, func: FuncId, i: usize) -> Option<String> {
        let p = self.cx.hir.funcs[func.0 as usize].params.get(i)?;
        if self.cx.hidden.as_ref()?.params.contains(&(func, i)) {
            return Some(p.name.clone());
        }
        let (adt, i) = self.param_field(func, i)?;
        self.secret_field(adt, i)
    }

    fn local_secret(&self, l: LocalId, known: &Secrets) -> Option<String> {
        let met = || self.met.iter().filter(|m| m.0 == l).find_map(|m| self.hides_cond(Some(m.1)));
        known.locals.get(&l).cloned().or_else(met)
    }

    /// The secret that the value `e` is, or is computed from.
    fn carried(&self, e: ExprId, known: &Secrets) -> Option<String> {
        let first = |all: &[ExprId]| {
            let mut found = None;
            for &x in all {
                match self.carried(x, known) {
                    Some(name) if !name.is_empty() => return Some(name),
                    other => found = found.or(other),
                }
            }
            found
        };
        match self.kind(e) {
            ExprKind::Local(l) => self.local_secret(*l, known),
            ExprKind::Field { base, index } => {
                let own = self.cx.hir.adt_of(self.ty(*base)).and_then(|(adt, _)| self.secret_field(adt, *index));
                own.clone().filter(|n| !n.is_empty()).or_else(|| self.carried(*base, known)).or(own)
            }
            // An object is no secret for a secret that it holds.
            ExprKind::Call { func, args, .. } if self.made_by(*func).is_some() => {
                first(&args.iter().filter(|a| self.secret_param(*func, a.0).is_none()).map(|a| a.1).collect::<Vec<_>>())
            }
            ExprKind::New { adt, fields } => first(
                &fields
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.secret_field(*adt, *i).is_none())
                    .map(|(_, x)| *x)
                    .collect::<Vec<_>>(),
            ),
            ExprKind::Call { func, .. } => self
                .member_field(*func)
                .and_then(|(adt, i)| self.secret_field(adt, i))
                .or_else(|| first(&children(&self.body, e)))
                .or_else(|| self.hides_cond(self.cx.hir.ret_conds.get(func).copied())),
            ExprKind::Block { tail, .. } => self.carried((*tail)?, known),
            ExprKind::If { then, els, .. } => first(&[Some(*then), *els].into_iter().flatten().collect::<Vec<_>>()),
            ExprKind::Match { arms, .. } => first(&arms.iter().map(|a| a.body).collect::<Vec<_>>()),
            ExprKind::Lambda { body, .. } => self.carried(*body, known),
            _ => first(&children(&self.body, e)),
        }
    }

    /// What `e` gives, or is made of: the branches of an `if`, the elements
    /// of a list, the arguments of a constructor.
    fn made_of(&self, e: ExprId) -> Vec<ExprId> {
        match self.kind(e) {
            ExprKind::Lift(x) | ExprKind::NonNull(x) | ExprKind::Upcast(x) => vec![*x],
            ExprKind::Block { tail, .. } => tail.iter().copied().collect(),
            ExprKind::If { then, els, .. } => [Some(*then), *els].into_iter().flatten().collect(),
            ExprKind::Match { arms, .. } => arms.iter().map(|a| a.body).collect(),
            ExprKind::ListLit(all) | ExprKind::New { fields: all, .. } => all.clone(),
            ExprKind::Call { func, args, .. } if self.made_by(*func).is_some() => args.iter().map(|a| a.1).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether `e` is a list, a map or a set of the prelude.
    fn is_collection(&self, e: ExprId) -> bool {
        let hir = &self.cx.hir;
        hir.adt_of(self.ty(e)).is_some_and(|(a, _)| [hir.list, hir.map, hir.set].contains(&Some(a)))
    }

    /// Finds the secrets of the body, the first time a message asks. False
    /// where the program has none.
    fn finds_secrets(&mut self) -> bool {
        if hidden(self.cx).is_empty() {
            return false;
        }
        if self.secrets.is_some() {
            return true;
        }
        // What each variable is given, what is given to a secret, and what
        // is given to a place that may be one.
        let (mut links, mut sinks, mut places) = (Vec::new(), Vec::new(), Vec::new());
        let (mut open, mut matched) = (Vec::new(), Vec::new());
        for i in 0..self.body.exprs.len() {
            let e = ExprId(i as u32);
            match self.kind(e) {
                ExprKind::Block { stmts, .. } => {
                    for s in stmts {
                        match *s {
                            Stmt::Let { local, init: Some(x) } | Stmt::Use { local, init: x, .. } => {
                                links.push((local, x));
                            }
                            Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. } => {
                                match *self.kind(target) {
                                    ExprKind::Local(l) => links.push((l, value)),
                                    _ => places.push((target, value)),
                                }
                            }
                            _ => {}
                        }
                    }
                }
                ExprKind::Call { func, receiver, args, .. } => {
                    // What is added to a list, a map or a set.
                    let into = receiver.filter(|r| self.is_collection(*r));
                    for &(i, a) in args {
                        places.extend(into.map(|r| (r, a)));
                        match self.secret_param(*func, i) {
                            Some(name) => sinks.push((a, name)),
                            None => open.extend(self.param_field(*func, i).map(|_| a)),
                        }
                        if let (Some(r), ExprKind::Lambda { params, .. }) = (receiver, self.kind(a)) {
                            links.extend(params.iter().map(|p| (*p, *r)));
                        }
                    }
                }
                ExprKind::New { adt, fields } => {
                    for (i, a) in fields.iter().enumerate() {
                        match self.secret_field(*adt, i) {
                            Some(name) => sinks.push((*a, name)),
                            None => open.push(*a),
                        }
                    }
                }
                ExprKind::ForEach { var, list, .. } => links.push((*var, *list)),
                ExprKind::SafeAccess { base, tmp, .. } => links.push((*tmp, *base)),
                ExprKind::Matches { value, pat } => {
                    let mut all = Vec::new();
                    bound(self, *pat, (false, None), &mut all);
                    matched.extend(all.into_iter().map(|b| (b, *value)));
                }
                ExprKind::Match { scrutinee: Some(value), arms } => {
                    let mut all = Vec::new();
                    arms.iter().filter_map(|a| a.pat).for_each(|p| bound(self, p, (false, None), &mut all));
                    matched.extend(all.into_iter().map(|b| (b, *value)));
                }
                _ => {}
            }
        }
        let mut known = Secrets::default();
        for (i, l) in self.own_params().into_iter().enumerate() {
            if let Some(name) = self.secret_param(self.func, i) {
                known.note(l, &name);
            }
        }
        for (b, value) in &matched {
            if let Some(name) = &b.secret {
                known.note(b.local, name);
            }
            if !b.of_field {
                links.push((b.local, *value));
            }
        }
        matched.retain(|m| m.0.of_field);
        let mut changed = true;
        while changed {
            changed = false;
            // A field given to a secret does not make its whole object one.
            for (b, value) in &matched {
                if let Some(name) = self.carried(*value, &known) {
                    changed |= known.note(b.local, &name);
                }
            }
            for &(target, value) in &places {
                if let Some(name) = self.carried(target, &known) {
                    changed |= self.goes_to(value, &name, &mut known);
                }
            }
            for (value, name) in &sinks {
                changed |= self.goes_to(*value, name, &mut known);
            }
            for &(l, init) in &links {
                if let Some(name) = self.carried(init, &known) {
                    changed |= known.note(l, &name);
                }
                if let Some(name) = known.locals.get(&l).cloned() {
                    changed |= self.goes_to(init, &name, &mut known);
                }
            }
        }
        for (target, value) in places {
            if matches!(self.kind(target), ExprKind::Field { .. }) && self.carried(target, &known).is_none() {
                open.push(value);
            }
        }
        while let Some(e) = open.pop() {
            if known.open.insert(e) {
                open.extend(self.made_of(e));
            }
        }
        self.secrets = Some(known);
        true
    }

    /// `value` is given to the secret `name`: whether that is news.
    fn goes_to(&self, value: ExprId, name: &str, known: &mut Secrets) -> bool {
        let mut new = known.values.get(&value).is_none_or(|had| had.is_empty() && !name.is_empty());
        if new {
            known.values.insert(value, name.to_string());
        }
        if let ExprKind::Local(l) = self.kind(value) {
            new |= known.note(*l, name);
        }
        for x in self.made_of(value) {
            new |= self.goes_to(x, name, known);
        }
        new
    }

    /// The secret that `e` is or goes to; no name where it only may be one.
    pub(super) fn secret(&mut self, e: ExprId) -> Option<String> {
        if !self.finds_secrets() {
            return None;
        }
        let known = self.secrets.as_ref()?;
        let given = known.values.get(&e).cloned();
        given.clone().filter(|n| !n.is_empty()).or_else(|| self.carried(e, known)).or(given)
    }

    /// `local`, made for a check, holds the `secret`, if there is one.
    pub(super) fn keep_secret(&mut self, local: LocalId, secret: Option<String>) {
        if let (Some(name), Some(known)) = (secret, &mut self.secrets) {
            known.note(local, &name);
        }
    }

    /// The secret that `local`, or its field that `path` leads to, is.
    pub(super) fn secret_part(&mut self, local: LocalId, path: &[usize]) -> Option<String> {
        if !self.finds_secrets() {
            return None;
        }
        let whole = self.body.locals[local.0 as usize].ty;
        let own = self.local_secret(local, self.secrets.as_ref()?);
        own.clone().filter(|n| !n.is_empty()).or_else(|| self.secret_path(whole, path)).or(own)
    }

    /// The first secret among the fields that `path` goes through from a
    /// value of the type `ty`.
    pub(super) fn secret_path(&mut self, ty: Ty, path: &[usize]) -> Option<String> {
        if !self.finds_secrets() {
            return None;
        }
        let mut ty = ty;
        for &i in path {
            let own = match self.cx.hir.adt_of(ty).map(|(adt, _)| adt) {
                Some(adt) => self.secret_field(adt, i),
                // A field in the header of a trait.
                None => crate::contracts::state::fields_of(&self.cx.hir, ty)
                    .and_then(|(all, _)| all.get(i).map(|f| f.name.clone()))
                    .filter(|n| self.cx.hidden.as_ref().is_some_and(|h| h.fields.contains(n))),
            };
            if own.is_some() {
                return own;
            }
            ty = self.part_ty(ty, &[i]);
        }
        None
    }

    /// What a message says in place of the value `e`, which does not meet
    /// the condition `c`, when it cannot be shown.
    pub(super) fn not_shown(&mut self, e: ExprId, c: u32) -> Option<String> {
        match self.secret(e) {
            Some(name) if !name.is_empty() => Some(format!("`{name}` is `@Hidden`")),
            None if !hidden(self.cx).conds.contains(&c) => None,
            None if self.secrets.as_ref().is_some_and(|s| s.open.contains(&e)) => None,
            _ => Some("its value is not shown, as it may be `@Hidden`".to_string()),
        }
    }
}
