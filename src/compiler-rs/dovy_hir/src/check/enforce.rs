// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Constraints enforced where values are made (chapter 24.1): the
//! constructor checks its constrained fields once `init` has run, an
//! assignment to a constrained field checks the value before storing it,
//! and what changes such a field in place, a `mut fun` or an `inout`
//! argument, changes a copy that is checked, then stored. The checks are
//! written in Dovy, in `src/std/validation`.

use std::collections::{HashMap, HashSet};
// The editor checks on a thread of its own, which takes the facts with it.
use std::sync::Arc as Rc;

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use super::BodyCk;
use crate::annotations::WHOLE;
use crate::collect::{Cx, Item, Source, child};
use crate::{AdtId, AdtKind, Annotated, BinOp, ExprId, ExprKind, FuncId, FuncKind, Lit, Stmt, Ty};

const PACKAGE: &str = "std.validation";

/// The constrained fields known so far.
#[derive(Debug, Default)]
pub(crate) struct Constrained {
    /// How many annotations were read to find them.
    read: usize,
    fields: HashSet<(AdtId, usize)>,
    /// The type arguments with a constraint inside the type of a field, by
    /// their places, with those that lead to them.
    places: HashMap<(AdtId, usize), std::collections::BTreeSet<u32>>,
    /// What [`ruled`] found, by type.
    ruled: HashMap<AdtId, Rc<Vec<usize>>>,
}

/// The function `name` of the `validation` package, when the program has
/// it: it does as soon as a file writes a constraint.
pub(super) fn function(cx: &Cx, name: &str) -> Option<FuncId> {
    let pkg = cx.pkgs.names.iter().position(|n| n == PACKAGE)?;
    match cx.pkgs.items[pkg].get(name) {
        Some(Item::Func(f)) => Some(*f),
        _ => None,
    }
}

/// Reads the annotations written since the last call.
fn read_constrained(cx: &mut Cx) {
    let uses = &cx.hir.annotations;
    for u in &uses[cx.constrained.read.min(uses.len())..] {
        let (Annotated::Field(a, i) | Annotated::Place(a, i, _)) = u.owner else { continue };
        if !cx.hir.is_constraint(u.ann) {
            continue;
        }
        cx.constrained.fields.insert((a, i));
        if let Annotated::Place(_, _, at) = u.owner {
            let places = cx.constrained.places.entry((a, i)).or_default();
            let (mut place, layer) = crate::annotations::layer_of(at);
            if layer > 0 {
                places.insert(at);
            }
            while place > 0 {
                places.insert(place);
                place = crate::annotations::outer_place(place);
            }
        }
    }
    cx.constrained.read = uses.len();
}

/// Whether the field `index` of `adt`, or a type argument inside its type,
/// has a constraint of the prelude.
pub(crate) fn constrained(cx: &mut Cx, adt: AdtId, index: usize) -> bool {
    read_constrained(cx);
    let at = cx.hir.declaring(adt, index);
    cx.constrained.fields.contains(&(at, index))
}

/// The constrained places of the field `index` of `adt`: the field itself,
/// 0, then the type arguments inside its type.
pub(crate) fn places(cx: &mut Cx, adt: AdtId, index: usize) -> Vec<u32> {
    if !constrained(cx, adt, index) {
        return Vec::new();
    }
    let at = cx.hir.declaring(adt, index);
    let inside = cx.constrained.places.get(&(at, index)).into_iter().flatten().copied();
    std::iter::once(0).chain(inside).collect()
}

/// The fields a rule of an `init` block may read, `check(...)` (24.1): the
/// fields of `adt` named in an `init` block that calls it, and every field
/// when that block uses `self`. Empty when `adt` has no such rule.
pub(crate) fn ruled(cx: &mut Cx, adt: AdtId) -> Rc<Vec<usize>> {
    if let Some(r) = cx.constrained.ruled.get(&adt) {
        return r.clone();
    }
    // A constraint on the type reads what it wants of the value.
    let found = Rc::new(match whole_rules(&cx.hir, adt).is_empty() {
        true => find_ruled(cx, adt),
        false => (0..cx.hir.adts[adt.0 as usize].fields.len()).collect(),
    });
    cx.constrained.ruled.insert(adt, found.clone());
    found
}

/// The constraints of the type `adt` itself and of the classes it extends,
/// by their places among the uses: those written there, and those that
/// composed annotations bring.
pub(crate) fn whole_rules(hir: &crate::Hir, adt: AdtId) -> Vec<usize> {
    let of = lineage(hir, adt);
    let on = |u: &crate::AnnotationUse| match u.owner {
        Annotated::Adt(a) | Annotated::Place(a, WHOLE, _) => of.contains(&a) && hir.is_constraint(u.ann),
        _ => false,
    };
    hir.annotations.iter().enumerate().filter(|(_, u)| on(u)).map(|(k, _)| k).collect()
}

/// `adt` and the classes it extends.
fn lineage(hir: &crate::Hir, adt: AdtId) -> Vec<AdtId> {
    let mut of = vec![adt];
    while let Some((p, _)) = hir.adts[of[of.len() - 1].0 as usize].parent.and_then(|p| hir.adt_of(p)) {
        of.push(p);
    }
    of
}

/// What composed annotations bring to the type `adt` and to the classes it
/// extends, one for each: the type and the place.
pub(crate) fn whole_layers(hir: &crate::Hir, adt: AdtId) -> Vec<(AdtId, u32)> {
    let mut out = Vec::new();
    for at in whole_rules(hir, adt) {
        if let Annotated::Place(a, _, place) = hir.annotations[at].owner
            && !out.contains(&(a, place))
        {
            out.push((a, place));
        }
    }
    out
}

fn find_ruled(cx: &Cx, adt: AdtId) -> Vec<usize> {
    let def = &cx.hir.adts[adt.0 as usize];
    let mut out: Vec<usize> = match def.parent.and_then(|p| cx.hir.adt_of(p)) {
        Some((p, _)) => find_ruled(cx, p),
        None => Vec::new(),
    };
    let Some(Source::Ctor { file, node }) = cx.sources.get(def.ctor.0 as usize) else { return out };
    let Some(body) = child(node, BODY) else { return out };
    for block in body.children().filter(|n| n.kind() == INIT_BLOCK) {
        let named = |n: &SyntaxNode, name: &str| n.kind() == PATH_EXPR && n.text() == name;
        let rule = block
            .descendants()
            .any(|n| n.kind() == CALL_EXPR && n.children().next().is_some_and(|c| named(&c, "check")));
        let ours = matches!((cx.lookup(*file, "check"), cx.prelude_item("check")),
            (Some(Item::Func(a)), Some(Item::Func(b))) if a == b);
        if !rule || !ours {
            continue;
        }
        let words: HashSet<String> = block
            .descendants_with_tokens()
            .filter_map(|t| t.into_token())
            .filter(|t| !t.kind().is_trivia())
            .map(|t| t.text().to_string())
            .collect();
        for (i, f) in def.fields.iter().enumerate() {
            if (words.contains("self") || words.contains(&f.name)) && !out.contains(&i) {
                out.push(i);
            }
        }
    }
    out
}

/// Whether the constructor of `adt` runs a rule of `init` that `construct` can run
/// again on a value's fields.
pub(crate) fn has_checks(cx: &mut Cx, adt: AdtId) -> bool {
    if find_ruled(cx, adt).is_empty() {
        return false;
    }
    let def = &cx.hir.adts[adt.0 as usize];
    !cx.read_only.contains(&adt)
        && cx.hir.funcs[def.ctor.0 as usize].params.iter().all(|p| def.fields.iter().any(|f| f.name == p.name))
}

impl BodyCk<'_> {
    /// The type `base` and the field's own type, for the checks of the field
    /// `index` of a `base`: `None` when it has no constraint, or when its
    /// type is a type parameter's, known only where the program runs.
    pub(super) fn constrained_field(&mut self, base: Ty, index: usize) -> Option<(Ty, Ty)> {
        let (adt, args) = self.cx.hir.adt_of(base).map(|(a, x)| (a, x.to_vec()))?;
        if self.cx.hir.adts[adt.0 as usize].kind == AdtKind::Enum || !constrained(self.cx, adt, index) {
            return None;
        }
        let ty = self.field_ty(adt, index);
        let subst = self.cx.hir.adt_subst(base);
        let ty = self.cx.hir.subst(ty, &subst);
        if ty == Ty::Error || self.cx.hir.has_params(ty) {
            return None;
        }
        // The checks read only the field's annotations: what stands for
        // the type parameters of the type does not matter to them.
        let args: Vec<Ty> = args.iter().map(|t| if self.cx.hir.has_params(*t) { Ty::Unit } else { *t }).collect();
        let base = if args.is_empty() { base } else { self.cx.hir.app(adt, args) };
        Some((base, ty))
    }

    /// A call of the function `name` of the `validation` package for the
    /// field `index` of a `base`.
    fn field_check(
        &mut self,
        name: &str,
        (base, ty): (Ty, Ty),
        index: usize,
        args: Vec<ExprId>,
        range: TextRange,
    ) -> Option<ExprId> {
        let f = function(self.cx, name)?;
        let x = self.expand(f, &[base, ty, Ty::Size(index as u32)], range)??;
        let ret = self.cx.hir.funcs[x.0 as usize].ret;
        Some(self.plain_call(x, args, ret, range))
    }

    pub(super) fn plain_call(&mut self, func: FuncId, args: Vec<ExprId>, ret: Ty, range: TextRange) -> ExprId {
        let args = args.into_iter().enumerate().collect();
        self.alloc(ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs: Vec::new() }, ret, range)
    }

    /// The check of the constrained fields of the instance `made` that the
    /// constructor of `adt` just made: it fails with everything broken.
    pub(super) fn made_check(&mut self, adt: AdtId, made: crate::LocalId, range: TextRange) -> Option<Stmt> {
        let (none, refuse) = (function(self.cx, "__none")?, function(self.cx, "__refuse")?);
        let self_ty = self.cx.hir.self_ty(adt);
        let list = self.cx.hir.funcs[none.0 as usize].ret;
        let mut found = None;
        for index in 0..self.cx.hir.adts[adt.0 as usize].fields.len() {
            let Some(at) = self.constrained_field(self_ty, index) else { continue };
            let so_far = match found {
                Some(e) => e,
                None => self.plain_call(none, Vec::new(), list, range),
            };
            let base = self.alloc(ExprKind::Local(made), self_ty, range);
            let value = self.alloc(ExprKind::Field { base, index }, at.1, range);
            found = Some(self.field_check("__ruled", at, index, vec![value, so_far], range)?);
        }
        let name = self.cx.hir.adts[adt.0 as usize].name.clone();
        let name = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
        Some(Stmt::Expr(self.plain_call(refuse, vec![name, found?], Ty::Unit, range)))
    }

    /// What the arguments `held` of the constructor of `owner` break of the
    /// constraints of their fields, noted for a decoder.
    pub(super) fn parts_check(
        &mut self,
        owner: Ty,
        held: &[(usize, crate::LocalId, Ty)],
        range: TextRange,
    ) -> Option<Stmt> {
        let (none, refuse) = (function(self.cx, "__none")?, function(self.cx, "__refuse")?);
        let adt = self.cx.hir.adt_of(owner)?.0;
        let list = self.cx.hir.funcs[none.0 as usize].ret;
        let ctor = self.cx.hir.adts[adt.0 as usize].ctor;
        let mut found = None;
        for &(i, local, ty) in held {
            let name = &self.cx.hir.funcs[ctor.0 as usize].params[i].name;
            let Some(index) = self.cx.hir.adts[adt.0 as usize].fields.iter().position(|f| f.name == *name) else {
                continue;
            };
            let Some(at) = self.constrained_field(owner, index).filter(|at| at.1 == ty) else { continue };
            let so_far = match found {
                Some(e) => e,
                None => self.plain_call(none, Vec::new(), list, range),
            };
            let value = self.alloc(ExprKind::Local(local), ty, range);
            found = Some(self.field_check("__ruled", at, index, vec![value, so_far], range)?);
        }
        let found = found?;
        let name = self.cx.hir.adts[adt.0 as usize].name.clone();
        let name = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
        Some(Stmt::Expr(self.plain_call(refuse, vec![name, found], Ty::Unit, range)))
    }

    /// The check of the constraints written on the type `adt`, on the
    /// instance `made` that its constructor just made.
    pub(super) fn whole_check(&mut self, adt: AdtId, made: crate::LocalId, range: TextRange) -> Vec<Stmt> {
        let mut out = Vec::new();
        let Some(broken) = function(self.cx, "__broken") else { return out };
        let self_ty = self.cx.hir.self_ty(adt);
        let mut rules = whole_rules(&self.cx.hir, adt);
        // Those written there are checked before what composed ones list.
        rules.sort_by_key(|at| matches!(self.cx.hir.annotations[*at].owner, Annotated::Place(..)));
        let mut reported = Vec::new();
        for at in rules.clone() {
            let owner = self.cx.hir.annotations[at].owner;
            if reported.contains(&owner) {
                continue;
            }
            let mut cond = self.whole_broken(at, made, self_ty, range);
            if let Some(told) = self.report(owner, range) {
                // One message for all that the composed annotation lists.
                reported.push(owner);
                for other in rules.iter().filter(|o| **o != at) {
                    if self.cx.hir.annotations[*other].owner == owner {
                        let next = self.whole_broken(*other, made, self_ty, range);
                        cond = self.alloc(ExprKind::Logic(crate::Logic::Or, cond, next), Ty::Bool, range);
                    }
                }
                let then = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(told)], tail: None }, Ty::Unit, range);
                out.push(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)));
                continue;
            }
            let message = self.rule_part(at, "message", None, range);
            let field = self.rule_part(at, "field", None, range);
            let code = self.rule_part(at, "code", None, range);
            let args = self.rule_args(at, range);
            let tell = self.plain_call(broken, vec![message, field, code, args], Ty::Unit, range);
            let then = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(tell)], tail: None }, Ty::Unit, range);
            out.push(Stmt::Expr(self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range)));
        }
        out
    }

    /// Whether the instance `made` breaks the constraint used at `at` on its
    /// type.
    fn whole_broken(&mut self, at: usize, made: crate::LocalId, self_ty: Ty, range: TextRange) -> ExprId {
        let value = self.alloc(ExprKind::Local(made), self_ty, range);
        let ok = self.rule_part(at, "isValid", Some(value), range);
        let cond = self.alloc(ExprKind::Unary(crate::UnOp::Not, ok), Ty::Bool, range);
        // Of a group, it is checked where an action names the group.
        if let Some(groups) = self.rule_groups(at, range)
            && let Some(always) = function(self.cx, "__always")
        {
            let always = self.plain_call(always, vec![groups], Ty::Bool, range);
            return self.alloc(ExprKind::Logic(crate::Logic::And, always, cond), Ty::Bool, range);
        }
        cond
    }

    /// The call that tells the one message of the composed annotation that
    /// brings `owner`, when it has one.
    fn report(&mut self, owner: Annotated, range: TextRange) -> Option<ExprId> {
        let Annotated::Place(adt, index, place) = owner else { return None };
        let hir = &self.cx.hir;
        let said = |u: &&crate::AnnotationUse| {
            let def = &hir.annotation_defs[u.ann.0 as usize];
            u.owner == owner && def.builtin && def.name == "ReportAs"
        };
        let message = *hir.annotations.iter().find(said)?.args.first()?;
        let code = self.rule_code(*self.cx.layers.get(&(adt, index, place))?);
        let tell = function(self.cx, "__reported")?;
        let message = self.annotation_constant(message, range);
        let code = self.alloc(ExprKind::Lit(Lit::Str(code)), Ty::Str, range);
        Some(self.plain_call(tell, vec![message, code], Ty::Unit, range))
    }

    /// The constraints of the function's signature, and of the methods of
    /// traits it implements: its arguments are checked first, and what it
    /// returns last.
    pub(super) fn signature_checks(&mut self) {
        let mut of: Vec<FuncId> = self.cx.inherited_signatures.get(&self.func).cloned().unwrap_or_default();
        if self.cx.signatures.contains_key(&self.func) {
            of.push(self.func);
        }
        let Some(root) = self.body.root.filter(|_| !of.is_empty()) else { return };
        let range = self.range(root);
        let mut root = root;
        let mut stmts = Vec::new();
        let first = self.body.params.len() - self.cx.hir.funcs[self.func.0 as usize].params.len();
        for f in of {
            let s = self.cx.signatures[&f].clone();
            if let Some(check) = s.check {
                let mut args = Vec::new();
                for i in &s.params {
                    let l = self.body.params[first + i];
                    let ty = self.body.locals[l.0 as usize].ty;
                    args.push(self.alloc(ExprKind::Local(l), ty, range));
                }
                let list = self.cx.hir.funcs[check.0 as usize].ret;
                let found = self.plain_call(check, args, list, range);
                stmts.extend(self.refuse_arguments(f, s.refused, found, list, range));
            }
            let base = self.cx.hir.self_ty(s.adt);
            let result = s.result(self.cx);
            let Some(at) = self.constrained_field(base, result) else { continue };
            for e in self.returns.clone() {
                if let ExprKind::Return(Some(v)) = *self.kind(e)
                    && let Some(kept) = self.field_check("__kept", at, result, vec![v], range)
                {
                    self.body.exprs[e.0 as usize].kind = ExprKind::Return(Some(kept));
                }
            }
            if self.ty(root) != Ty::Never
                && let Some(kept) = self.field_check("__kept", at, result, vec![root], range)
            {
                root = kept;
            }
        }
        let ty = self.ty(root);
        self.body.root = Some(match stmts.is_empty() {
            true => root,
            false => self.alloc(ExprKind::Block { stmts, tail: Some(root) }, ty, range),
        });
    }

    /// `found`, what the arguments of `f` break, stops the program, or is
    /// the function's `Err`.
    fn refuse_arguments(
        &mut self,
        f: FuncId,
        refused: Option<FuncId>,
        found: ExprId,
        list: Ty,
        range: TextRange,
    ) -> Vec<Stmt> {
        let mine = self.cx.hir.funcs[self.func.0 as usize].ret;
        if let (Some(refused), Some(some)) = (refused, function(self.cx, "__some"))
            && self.cx.hir.funcs[refused.0 as usize].ret == mine
        {
            let local = self.temp(list);
            let read = self.alloc(ExprKind::Local(local), list, range);
            let cond = self.plain_call(some, vec![read], Ty::Bool, range);
            let read = self.alloc(ExprKind::Local(local), list, range);
            let err = self.plain_call(refused, vec![read], mine, range);
            let leave = self.alloc(ExprKind::Return(Some(err)), Ty::Never, range);
            let then = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(leave)], tail: None }, Ty::Unit, range);
            let when = self.alloc(ExprKind::If { cond, then, els: None }, Ty::Unit, range);
            return vec![Stmt::Let { local, init: Some(found) }, Stmt::Expr(when)];
        }
        let Some(refuse) = function(self.cx, "__refuse") else { return Vec::new() };
        let name = self.cx.hir.funcs[f.0 as usize].name.clone();
        let name = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
        vec![Stmt::Expr(self.plain_call(refuse, vec![name, found], Ty::Unit, range))]
    }

    /// Every assignment of the body to a constrained field stores a value
    /// that was checked, and none changes alone a field that a rule of
    /// `init` reads.
    pub(super) fn keep_constraints(&mut self) {
        if function(self.cx, "__kept").is_none() && self.cx.prelude_item("check").is_none() {
            return;
        }
        for b in 0..self.body.exprs.len() {
            let ExprKind::Block { stmts, .. } = &self.body.exprs[b].kind else { continue };
            let writes: Vec<(usize, ExprId, ExprId)> = stmts
                .iter()
                .enumerate()
                .filter_map(|(k, s)| match s {
                    Stmt::Assign { target, value } => Some((k, *target, *value)),
                    Stmt::CompoundAssign { target, value, .. } => Some((usize::MAX - k, *target, *value)),
                    _ => None,
                })
                .filter(|(_, t, _)| matches!(self.kind(*t), ExprKind::Field { .. }))
                .collect();
            for (k, target, value) in writes {
                self.refuse_ruled(target, None);
                let ExprKind::Field { base, index } = *self.kind(target) else { continue };
                let Some(at) = self.constrained_field(self.ty(base), index) else { continue };
                if k >= usize::MAX / 2 || self.ty(value) == Ty::Error {
                    continue;
                }
                let range = self.range(value);
                let Some(kept) = self.field_check("__kept", at, index, vec![value], range) else { continue };
                if let ExprKind::Block { stmts, .. } = &mut self.body.exprs[b].kind {
                    stmts[k] = Stmt::Assign { target, value: kept };
                }
            }
        }
        for (block, target) in std::mem::take(&mut self.kept_parts) {
            let ExprKind::Field { base, index } = *self.kind(target) else { continue };
            let Some(at) = self.constrained_field(self.ty(base), index) else { continue };
            let ExprKind::Block { stmts, .. } = self.kind(block) else { continue };
            let Some(&Stmt::Let { local, init: Some(value) }) = stmts.first() else { continue };
            if self.ty(value) == Ty::Error {
                continue;
            }
            let range = self.range(value);
            let Some(kept) = self.field_check("__kept", at, index, vec![value], range) else { continue };
            if let ExprKind::Block { stmts, .. } = &mut self.body.exprs[block.0 as usize].kind {
                stmts[0] = Stmt::Let { local, init: Some(kept) };
            }
        }
    }

    /// The value that `e` checks against the constraints of a field, which
    /// it gives back.
    pub(super) fn constrained(&self, e: ExprId) -> Option<ExprId> {
        let ExprKind::Call { func, receiver: None, args, .. } = self.kind(e) else { return None };
        let kept = self.cx.hir.funcs[func.0 as usize].name.starts_with("__kept");
        args.first().filter(|_| kept).map(|a| a.1)
    }

    /// Report a write to `place` that changes alone a field that a rule of
    /// `init` reads: the rule would no longer be known to hold. Looks no further than the value
    /// `until`, and gives whether it did.
    pub(super) fn refuse_ruled(&mut self, place: ExprId, until: Option<ExprId>) -> bool {
        let mut at = place;
        while Some(at) != until {
            match *self.kind(at) {
                ExprKind::Field { base, index } => {
                    let Some((adt, _)) = self.cx.hir.adt_of(self.ty(base)) else { return false };
                    if ruled(self.cx, adt).contains(&index) {
                        let def = &self.cx.hir.adts[adt.0 as usize];
                        let (field, name, class) =
                            (def.fields[index].name.clone(), def.name.clone(), def.kind == AdtKind::Class);
                        let data = self.cx.hir.has_builtin(Annotated::Adt(adt), "Data");
                        let help = if class && !data {
                            format!("make a new `{name}`, whose constructor checks the rule")
                        } else {
                            format!("make a new one, which checks the rule: `x.copy({field} = ...)`")
                        };
                        let range = self.range(place);
                        self.error_help(
                            range,
                            format!("`{field}` cannot change on its own: a rule of `{name}`'s `init` reads it"),
                            help,
                        );
                        return true;
                    }
                    if self.cx.hir.adts[adt.0 as usize].kind == AdtKind::Class {
                        return false;
                    }
                    at = base;
                }
                ExprKind::NonNull(e) => at = e,
                ExprKind::Call { receiver: Some(r), .. } if self.row_of_rows(at) => at = r,
                _ => return false,
            }
        }
        false
    }

    /// `target op= value` on a constrained field: the result is computed,
    /// then assigned, so that it is checked before it is stored. `None`
    /// when `target` has no constraint.
    pub(super) fn kept_compound(&mut self, target: ExprId, op: BinOp, value: ExprId, range: TextRange) -> Option<Stmt> {
        let ExprKind::Field { base, index } = *self.kind(target) else { return None };
        self.constrained_field(self.ty(base), index)?;
        let mut stmts = Vec::new();
        self.settle_base(target, &mut stmts);
        let read = self.reread(target)?;
        let ty = self.ty(target);
        let value = self.alloc(ExprKind::Binary(op, read, value), ty, range);
        let changed = self.assign_held(target, value);
        Some(self.after(stmts, changed, range))
    }

    /// Make the place `field` one that can be read twice: the instance it
    /// is reached through, when a call gives it, is held in a temporary.
    pub(super) fn settle_base(&mut self, field: ExprId, stmts: &mut Vec<Stmt>) {
        let mut at = field;
        while let ExprKind::Field { base, .. } = *self.kind(at) {
            at = base;
        }
        if matches!(self.kind(at), ExprKind::Local(_)) {
            return;
        }
        let (ty, range) = (self.ty(at), self.range(at));
        let held = self.temp(ty);
        let kind = self.kind(at).clone();
        let init = self.alloc(kind, ty, range);
        self.moved(at, init);
        stmts.push(Stmt::Let { local: held, init: Some(init) });
        let read = self.alloc(ExprKind::Local(held), ty, range);
        self.body.exprs[at.0 as usize].kind = self.kind(read).clone();
    }

    /// `e`, about to be changed in place by a call, is a constrained field
    /// or inside one: the call changes a copy of the field instead, which
    /// is checked and stored when the call returns (`inout_copies`).
    pub(super) fn copy_constrained(&mut self, e: ExprId) {
        if self.refuse_ruled(e, None) {
            return;
        }
        let guarded = self.guarded_around(e).map(|(field, f)| self.copy_guarded(field, f));
        if let Some((pre, after)) = guarded {
            self.inout_copies.0.extend(pre);
            self.copy_field(e);
            self.inout_copies.1.push(after);
        } else {
            self.copy_field(e);
        }
    }

    fn copy_field(&mut self, e: ExprId) {
        let mut at = e;
        let (field, base, index) = loop {
            match *self.kind(at) {
                ExprKind::Field { base, index } => {
                    if self.constrained_field(self.ty(base), index).is_some() {
                        break (at, base, index);
                    }
                    let class = self
                        .cx
                        .hir
                        .adt_of(self.ty(base))
                        .is_some_and(|(a, _)| self.cx.hir.adts[a.0 as usize].kind == AdtKind::Class);
                    if class {
                        return;
                    }
                    at = base;
                }
                ExprKind::NonNull(x) => at = x,
                ExprKind::Call { receiver: Some(r), .. } if self.row_of_rows(at) => at = r,
                _ => return,
            }
        };
        let (ty, range) = (self.ty(field), self.range(field));
        let mut pre = Vec::new();
        self.settle_base(field, &mut pre);
        let Some(base) = self.reread(base) else { return };
        let target = self.alloc(ExprKind::Field { base, index }, ty, range);
        let Some(read) = self.reread(target) else { return };
        let copy = self.temp(ty);
        self.body.locals[copy.0 as usize].mutable = true;
        pre.push(Stmt::Let { local: copy, init: Some(read) });
        let changed = self.alloc(ExprKind::Local(copy), ty, range);
        self.body.exprs[field.0 as usize].kind = self.kind(changed).clone();
        let back = self.assign_held(target, changed);
        self.inout_copies.0.extend(pre);
        self.inout_copies.1.push(back);
    }

    /// The call `check(cond, message)` of a rule, as `if cond {} else {
    /// check(false, message) }`: what the lazy message captures is
    /// allocated only for a rule that is broken.
    pub(super) fn rule_call(&mut self, f: FuncId, call: ExprId, range: TextRange) -> ExprId {
        if self.cx.prelude_item("check") != Some(Item::Func(f)) {
            return call;
        }
        let ExprKind::Call { func, args, .. } = self.kind(call) else { return call };
        let Some(at) = args.iter().position(|(p, _)| *p == 0) else { return call };
        let plain = |(p, e): &(usize, ExprId)| *p < 2 || matches!(self.kind(*e), ExprKind::Lit(_));
        if *func != f || !args.iter().all(plain) {
            return call;
        }
        let cond = args[at].1;
        let no = self.alloc(ExprKind::Lit(Lit::Bool(false)), Ty::Bool, range);
        if let ExprKind::Call { args, .. } = &mut self.body.exprs[call.0 as usize].kind {
            args[at].1 = no;
        }
        let then = self.alloc(ExprKind::Block { stmts: Vec::new(), tail: None }, Ty::Unit, range);
        self.alloc(ExprKind::If { cond, then, els: Some(call) }, Ty::Unit, range)
    }

    /// Whether a call of `f` changes its receiver in place.
    pub(super) fn changes_receiver(&self, f: FuncId) -> bool {
        matches!(self.cx.hir.funcs[f.0 as usize].kind, FuncKind::Method { mutates: true, .. })
            || self.trait_member_mutates(f)
    }

    /// `T.checked(args)`: the constructor called with `args`, computed
    /// first, and its value or everything it breaks as a `Result`. `call`
    /// is the constructor's call.
    pub(super) fn checked_call(&mut self, call: ExprId, range: TextRange) -> ExprId {
        let (mut stmts, inner) = match self.kind(call).clone() {
            ExprKind::Call { .. } => (Vec::new(), call),
            // `{ temporaries; let result = T(...); result }`.
            ExprKind::Block { mut stmts, .. } => match stmts.pop() {
                Some(Stmt::Let { init: Some(e), .. }) => (stmts, e),
                _ => return self.error_expr(range),
            },
            _ => return self.error_expr(range),
        };
        let ExprKind::Call { func, args, defaults, targs, .. } = self.kind(inner).clone() else {
            return self.error_expr(range);
        };
        let ty = self.ty(inner);
        if ty == Ty::Error {
            return self.error_expr(range);
        }
        let written: Vec<ExprId> = args.iter().map(|a| a.1).collect();
        let mut held = Vec::new();
        for (i, e) in args {
            let t = self.ty(e);
            let local = self.temp(t);
            stmts.push(Stmt::Let { local, init: Some(e) });
            held.push((i, local, t));
        }
        let start = self.body.locals.len() as u32;
        self.lambdas.push(super::LambdaFrame { start, captures: Vec::new() });
        let mut args = Vec::new();
        for &(i, l, t) in &held {
            args.push((i, self.alloc(ExprKind::Local(l), t, range)));
        }
        let tested: Vec<ExprId> = args.iter().map(|a| a.1).collect();
        let body = self.alloc(ExprKind::Call { func, receiver: None, args, defaults, targs }, ty, range);
        self.body.may_break.push(body);
        let body = match self.settle_parts(func, ty, &held, range) {
            Some(first) => {
                // What an argument breaks is in the result, a constant too.
                self.asks.retain(|a| !written.contains(&a.value));
                self.settled.extend(written);
                self.trusted.extend(tested.iter().copied());
                self.settled.extend(tested);
                self.alloc(ExprKind::Block { stmts: vec![first], tail: Some(body) }, ty, range)
            }
            None => body,
        };
        self.body.may_break.push(inner);
        let frame = self.lambdas.pop().unwrap();
        let end = self.body.locals.len() as u32;
        let fty = self.cx.hir.fn_(Vec::new(), ty);
        let make = self.alloc(
            ExprKind::Lambda { params: Vec::new(), body, captures: frame.captures, locals: (start, end) },
            fty,
            range,
        );
        let Some(f) = function(self.cx, "__checked") else { return self.error_expr(range) };
        let Some(Some(x)) = self.expand(f, &[ty], range) else { return self.error_expr(range) };
        let ret = self.cx.hir.funcs[x.0 as usize].ret;
        let result = self.plain_call(x, vec![make], ret, range);
        self.alloc(ExprKind::Block { stmts, tail: Some(result) }, ret, range)
    }

    /// Whether `T.checked(...)` exists for `adt`: it has constraints or
    /// rules, and no member of that name.
    pub(super) fn has_checked(&mut self, adt: AdtId) -> bool {
        self.cx.hir.adts[adt.0 as usize].kind != AdtKind::Enum
            && function(self.cx, "__checked").is_some()
            && ((0..self.cx.hir.adts[adt.0 as usize].fields.len()).any(|i| constrained(self.cx, adt, i))
                || self.asks_parts(self.cx.hir.adts[adt.0 as usize].ctor)
                || !ruled(self.cx, adt).is_empty())
    }
}
