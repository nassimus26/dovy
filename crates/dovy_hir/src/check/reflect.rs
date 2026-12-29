// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Compile-time reflection in a body (chapter 13.5): `T.name`, `T.kind`,
//! `T.fields`, `comptime for`, `comptime if`, `x.get(field)`, and the
//! expansion of a reflective function for the types of a call.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange, ast};

use super::{BodyCk, Expect, Loop, child, ensure_body, late};
use crate::collect::{Cx, Item, RetState, Vis};
use crate::comptime::{Interp, V};
use crate::formats::last_name;
use crate::reflect::{EXPANSION_LIMIT, Expansion, NESTING_LIMIT, Site};
use crate::within::Within;
use crate::{AdtId, AdtKind, ExprId, ExprKind, FuncDef, FuncId, Lit, PatKind, Stmt, TraitRef, Ty};

/// Something that exists only while the compiler checks the program.
#[derive(Debug, Clone, Copy)]
pub(super) enum Meta {
    /// A type, bound to a type parameter: `T`.
    Type(Ty),
    /// A field of `owner`, from `T.fields`.
    Field { owner: Ty, adt: AdtId, index: usize },
    /// A constrained place of a field of `owner`, from `T.places`: the
    /// field itself, or a type argument inside its type (24.1).
    Place { owner: Ty, adt: AdtId, index: usize, place: u32 },
    /// A use of one of the program's own constraints, from `p.constraints`:
    /// its place among the annotations.
    Rule { at: usize },
    /// A variant of the enum `owner`, from `T.variants`.
    Variant { owner: Ty, adt: AdtId, index: usize },
    /// A field of the variant `variant` of the enum `owner`, from
    /// `variant.fields`.
    VariantField { owner: Ty, adt: AdtId, variant: usize, index: usize },
    /// A trait `owner` implements, from `T.traits`.
    Trait { tr: crate::TraitId },
    /// A method of `owner`, from `T.methods`.
    Method { owner: Ty, func: FuncId },
    /// A parameter of `func`, from `T.constructor` or `method.params`.
    Param { owner: Ty, func: FuncId, index: usize },
    /// A constant of `@OneOf`, computed by `func`, from
    /// `field.annotation<OneOf>()?.values`.
    Constant { func: FuncId },
    /// An annotation written on a declaration, from `field.annotations`:
    /// its place among the annotations.
    Annotation { at: usize },
    /// The body of `func`, from `method.body` (13.9).
    Body { func: FuncId },
    /// A statement or an expression of a body.
    Code(super::code::Code),
    /// The package a declaration is in, from `target.package`.
    Package { pkg: usize },
}

/// The names of the variants of the prelude's enum `name`.
fn variants(cx: &crate::collect::Cx, name: &str) -> Vec<String> {
    match cx.prelude_item(name) {
        Some(Item::Adt(a)) => cx.hir.adts[a.0 as usize].variants.iter().map(|v| v.name.clone()).collect(),
        _ => Vec::new(),
    }
}

/// What `x.call(method, ...)` gives the method: arguments, or a block and
/// the name it has for each parameter.
#[derive(Clone, Copy)]
enum Given<'a> {
    Args(&'a [ast::Arg]),
    Block(&'a SyntaxNode, &'a str),
}

impl BodyCk<'_> {
    /// Where this body is, for what reflection may see.
    fn site_here(&self) -> Site {
        Site { pkg: self.cx.pkgs.pkg_of(self.file), adt: self.self_adt, test: self.cx.test_access(self.file) }
    }

    /// What reflection sees: the members visible where the expansion was
    /// asked for.
    fn reflect_site(&self) -> Site {
        match self.cx.reflect.expansions.get(&self.func) {
            Some(x) => x.site,
            None => self.site_here(),
        }
    }

    /// The meta-object `node` names: a type parameter of an expansion, a
    /// variable of `comptime for`, or a member of one.
    pub(super) fn meta_of(&mut self, node: &SyntaxNode) -> Option<Meta> {
        if self.metas.is_empty() && self.cx.reflect.bindings.is_empty() {
            return None;
        }
        match node.kind() {
            PATH_EXPR => {
                let name = node.text().to_string();
                if let Some((_, m)) = self.metas.iter().rev().find(|(n, _)| *n == name) {
                    return Some(*m);
                }
                if self.lookup_local(&name).is_some() {
                    return None;
                }
                let p = self.cx.scope.iter().rev().find(|p| self.cx.hir.params[p.0 as usize].name == name)?;
                let t = self.cx.reflect.bindings.iter().find(|(q, _)| q == p).map(|(_, t)| *t)?;
                // A size parameter is a number, read as one.
                if let Ty::Size(n) = t {
                    return self.checked_function(n);
                }
                Some(Meta::Type(t))
            }
            FIELD_EXPR => {
                // Only these members give meta-objects; checking the name
                // first keeps a long chain `a.b.c...` linear.
                let name = child(node, NAME_REF)?.text().to_string();
                if !matches!(
                    name.as_str(),
                    "inner"
                        | "type"
                        | "supertype"
                        | "returnType"
                        | "body"
                        | "function"
                        | "receiver"
                        | "declaringType"
                        | "package"
                ) {
                    return None;
                }
                let base = node.children().next()?;
                match (self.meta_of(&base)?, name.as_str()) {
                    (Meta::Type(t), "inner") => self.inner_type(t).map(Meta::Type),
                    (Meta::Type(t), "supertype") => self.supertype_of(t).map(Meta::Type),
                    (Meta::Method { owner, func }, "returnType") => {
                        let ret = self.cx.hir.funcs[func.0 as usize].ret;
                        Some(Meta::Type(self.in_method(owner, func, ret)))
                    }
                    (Meta::Param { owner, func, index }, "type") => Some(Meta::Type(self.param_ty(owner, func, index))),
                    (Meta::Field { owner, adt, index }, "type") => {
                        Some(Meta::Type(self.reflected_field_ty(owner, adt, index)))
                    }
                    (Meta::Place { owner, adt, index, place }, "type") => {
                        Some(Meta::Type(self.place_ty(owner, adt, index, place)))
                    }
                    (Meta::VariantField { owner, adt, variant, index }, "type") => {
                        Some(Meta::Type(self.variant_field_ty(owner, adt, variant, index)))
                    }
                    (base, name) => self.code_part(base, name),
                }
            }
            PAREN_EXPR => self.meta_of(&node.children().next()?),
            _ => None,
        }
    }

    fn inner_type(&mut self, t: Ty) -> Option<Ty> {
        if let Some(i) = self.cx.hir.inner(t) {
            return Some(i);
        }
        let (adt, args) = self.cx.hir.adt_of(t)?;
        (Some(adt) == self.cx.hir.list).then(|| args.first().copied()).flatten()
    }

    /// The superclass of `t`, with `t`'s type arguments put in.
    fn supertype_of(&mut self, t: Ty) -> Option<Ty> {
        let (adt, _) = self.cx.hir.adt_of(t)?;
        let parent = self.cx.hir.adts[adt.0 as usize].parent?;
        let s = self.cx.hir.adt_subst(t);
        Some(self.cx.hir.subst(parent, &s))
    }

    fn param_ty(&mut self, owner: Ty, func: FuncId, index: usize) -> Ty {
        let ty = self.cx.hir.funcs[func.0 as usize].params[index].ty;
        self.in_method(owner, func, ty)
    }

    /// The type `ty`, written in the method `func` that `owner` has, with
    /// the type arguments of `owner`, or of its superclass that declares it.
    fn in_method(&mut self, owner: Ty, func: FuncId, ty: Ty) -> Ty {
        let on = match self.cx.hir.funcs[func.0 as usize].kind {
            crate::FuncKind::Method { adt, .. } => self.cx.hir.ancestor(owner, adt).unwrap_or(owner),
            _ => owner,
        };
        let s = self.cx.hir.adt_subst(on);
        self.cx.hir.subst(ty, &s)
    }

    /// Whether this is one of the prelude's functions that reflect while
    /// the program runs (13.5), which see what the type's author chose.
    fn at_run_time(&self) -> bool {
        let Some(x) = self.cx.reflect.expansions.get(&self.func) else { return false };
        self.cx.pkgs.pkg_of(self.file) == self.cx.pkgs.prelude
            && self.cx.hir.funcs[x.template.0 as usize].name.starts_with("__reflect")
    }

    /// Whether the function being checked works for `test.reflect(x)`: it is
    /// that method, or was asked by it for every member.
    fn for_test_reflect(&self) -> bool {
        let Some(x) = self.cx.reflect.expansions.get(&self.func) else { return false };
        self.cx.pkgs.pkg_of(self.file) == self.cx.pkgs.prelude
            && (self.cx.hir.funcs[x.template.0 as usize].name == "TestKit.reflect"
                || self.at_run_time() && self.asks_every())
    }

    fn asks_every(&self) -> bool {
        self.cx.reflect.bindings.iter().any(|(_, t)| {
            self.cx.hir.adt_of(*t).is_some_and(|(a, _)| {
                self.cx.hir.adts[a.0 as usize].name == "__ReflectEvery"
                    && self.cx.adt_pkg[a.0 as usize] == self.cx.pkgs.prelude
            })
        })
    }

    /// What run-time reflection reaches of `adt`: what `@Derive(Reflect)` on
    /// it says, and everything for `test.reflect` on a type of the project
    /// under test. `None` for a type it does not describe.
    fn reach_of(&self, adt: AdtId) -> Option<crate::Reach> {
        let site = self.reflect_site();
        let every = site.test
            && self.at_run_time()
            && self.cx.pkgs.one_project(site.pkg, self.cx.adt_pkg[adt.0 as usize])
            && self.asks_every();
        if every {
            return Some(crate::Reach::All);
        }
        self.cx.hir.reflected.iter().find(|(a, _)| *a == adt).map(|(_, r)| *r)
    }

    /// The parameters of `func` that a caller writes: not the hidden
    /// ones the compiler fills (a call's site, a component's own).
    fn reflected_params(&self, owner: Ty, func: FuncId) -> Vec<Meta> {
        let def = &self.cx.hir.funcs[func.0 as usize];
        (0..def.params.len())
            .filter(|&i| {
                let p = &def.params[i];
                p.name != crate::wrap::SITE_PARAM && !crate::wrap::is_view_param(self.cx, p)
            })
            .map(|index| Meta::Param { owner, func, index })
            .collect()
    }

    /// The methods and static functions written in the body of `t`'s
    /// type, in the order they are written, that reflection sees: not
    /// those the compiler generates, such as `show`. One that an
    /// annotation wraps, or that runs in a transaction, is the method
    /// its callers call, with what is around its body.
    fn reflected_methods(&mut self, t: Ty) -> Vec<Meta> {
        let Some((adt, _)) = self.cx.hir.adt_of(t) else { return Vec::new() };
        let site = self.reflect_site();
        // A value met while the program runs has those of its superclasses.
        let inherited = self.at_run_time();
        let mut found: Vec<(FuncId, String)> = self.cx.members[adt.0 as usize]
            .iter()
            .filter_map(|(name, m)| match m {
                crate::collect::Member::Method(f) | crate::collect::Member::Static(f) => Some((*f, name.clone())),
                _ => None,
            })
            .filter(|(f, name)| {
                !name.starts_with("__")
                    && (matches!(self.cx.sources[self.cx.reflect.written(*f).0 as usize], crate::collect::Source::Fun { .. })
                        || self.cx.wrap_bodies.contains(&self.cx.reflect.written(*f)))
                    && matches!(
                        self.cx.hir.funcs[f.0 as usize].kind,
                        crate::FuncKind::Method { adt: a, .. } | crate::FuncKind::Static { adt: a } if a == adt || inherited
                    )
            })
            .collect();
        found.sort_by_key(|(f, _)| self.cx.reflect.written(*f).0);
        found.retain(|(_, name)| self.reflection_sees(site, adt, name));
        found.into_iter().map(|(func, _)| Meta::Method { owner: t, func }).collect()
    }

    /// A method's own name, without its type's.
    fn method_name(&self, func: FuncId) -> String {
        let n = &self.cx.hir.funcs[func.0 as usize].name;
        n.rsplit('.').next().unwrap_or(n).to_string()
    }

    fn variant_field_ty(&mut self, owner: Ty, adt: AdtId, variant: usize, index: usize) -> Ty {
        let ty = self.cx.hir.adts[adt.0 as usize].variants[variant].fields[index].ty;
        let s = self.cx.hir.adt_subst(owner);
        self.cx.hir.subst(ty, &s)
    }

    fn reflected_field_ty(&mut self, owner: Ty, adt: AdtId, index: usize) -> Ty {
        let ty = self.field_ty(adt, index);
        let s = self.cx.hir.adt_subst(owner);
        self.cx.hir.subst(ty, &s)
    }

    fn place_owner(&self, m: Meta) -> Option<crate::Annotated> {
        let Meta::Place { adt, index, place, .. } = m else { return None };
        let adt = self.cx.hir.declaring(adt, index);
        Some(if place == 0 { crate::Annotated::Field(adt, index) } else { crate::Annotated::Place(adt, index, place) })
    }

    /// `c.isValid(value)`, `c.message()` and `c.field()` of a constraint
    /// from `p.constraints`: its function, given the arguments of the use.
    fn own_rule(&mut self, at: usize, name: &SyntaxNode, args: &[ast::Arg], range: TextRange) -> ExprId {
        let member = name.text().to_string();
        match member.as_str() {
            "isValid" if args.len() == 1 => {
                let Some(e) = args[0].expr() else { return self.error_expr(range) };
                let v = self.expr(&e, Expect::Infer);
                self.rule_part(at, "isValid", Some(v), range)
            }
            "args" if args.is_empty() => self.rule_args(at, range),
            "groups" if args.is_empty() => match self.rule_groups(at, range) {
                Some(e) => e,
                None => match super::enforce::function(self.cx, "__noGroups") {
                    Some(f) => {
                        let ty = self.cx.hir.funcs[f.0 as usize].ret;
                        self.plain_call(f, Vec::new(), ty, range)
                    }
                    None => self.error_expr(range),
                },
            },
            "message" | "field" | "code" if args.is_empty() => self.rule_part(at, &member, None, range),
            _ => {
                self.error(
                    name.text_range(),
                    "a constraint gives `isValid(value)`, `message()`, `field()`, `code()`, `args()` and `groups()`",
                );
                self.error_expr(range)
            }
        }
    }

    /// What programs know the annotation `ann` by in a violation:
    /// `multipleOf` for `MultipleOf`.
    pub(super) fn rule_code(&self, ann: crate::AnnId) -> String {
        let name = &self.cx.hir.annotation_defs[ann.0 as usize].name;
        name[..1].to_ascii_lowercase() + &name[1..]
    }

    /// The `groups` the constraint used at `at` is given, when its
    /// annotation has such a parameter.
    pub(super) fn rule_groups(&mut self, at: usize, range: TextRange) -> Option<ExprId> {
        let of = super::enforce::function(self.cx, "__noGroups")?;
        let ty = self.cx.hir.funcs[of.0 as usize].ret;
        let u = &self.cx.hir.annotations[at];
        let params = &self.cx.hir.annotation_defs[u.ann.0 as usize].params;
        let k = params.iter().position(|p| p.name == "groups" && p.ty == ty)?;
        let f = *u.args.get(k)?;
        Some(self.annotation_constant(f, range))
    }

    /// The arguments of the constraint used at `at`, by name, as text, but
    /// for its groups.
    pub(super) fn rule_args(&mut self, at: usize, range: TextRange) -> ExprId {
        let u = self.cx.hir.annotations[at].clone();
        let names: Vec<String> =
            self.cx.hir.annotation_defs[u.ann.0 as usize].params.iter().map(|p| p.name.clone()).collect();
        let (none, with) =
            (super::enforce::function(self.cx, "__noArgs"), super::enforce::function(self.cx, "__withArg"));
        let (Some(none), Some(with)) = (none, with) else { return self.error_expr(range) };
        let ty = self.cx.hir.funcs[none.0 as usize].ret;
        let mut out = self.plain_call(none, Vec::new(), ty, range);
        for (name, f) in names.into_iter().zip(&u.args).filter(|(name, _)| name != "groups") {
            let name = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
            let value = self.annotation_constant(*f, range);
            let text = self.alloc(ExprKind::Interp(vec![crate::InterpPart::Expr(value)]), Ty::Str, range);
            out = self.plain_call(with, vec![out, name, text], ty, range);
        }
        out
    }

    /// `isValid` of `value`, `message`, `field` or `code` of the constraint used
    /// at `at`.
    pub(super) fn rule_part(&mut self, at: usize, member: &str, value: Option<ExprId>, range: TextRange) -> ExprId {
        let u = self.cx.hir.annotations[at].clone();
        if member == "code" {
            let code = self.rule_code(u.ann);
            return self.alloc(ExprKind::Lit(Lit::Str(code)), Ty::Str, range);
        }
        let def = &self.cx.hir.annotation_defs[u.ann.0 as usize];
        let mut targs = Vec::new();
        let func = if let Some(v) = value {
            let ty = self.ty(v);
            let Some(rule) = self.cx.hir.rule_of(u.ann, ty).cloned() else { return self.error_expr(range) };
            if rule.trait_.is_some() {
                targs.push(ty);
            } else {
                self.coerce(v, rule.ty);
            }
            rule.is_valid
        } else {
            let (own, default) = if member == "message" { (def.message, "is not valid") } else { (def.field, "") };
            let Some(f) = own else {
                return self.alloc(ExprKind::Lit(Lit::Str(default.into())), Ty::Str, range);
            };
            f
        };
        let mut given: Vec<ExprId> = u.args.iter().map(|f| self.annotation_constant(*f, range)).collect();
        given.extend(value);
        let ret = if value.is_some() { Ty::Bool } else { Ty::Str };
        let args = given.into_iter().enumerate().collect();
        self.alloc(ExprKind::Call { func, receiver: None, args, defaults: Vec::new(), targs }, ret, range)
    }

    fn place_ty(&mut self, owner: Ty, adt: AdtId, index: usize, place: u32) -> Ty {
        if index == crate::annotations::WHOLE {
            return owner;
        }
        let ty = self.reflected_field_ty(owner, adt, index);
        crate::constraints::place_ty(&self.cx.hir, ty, place).unwrap_or(Ty::Error)
    }

    /// The fields of `t` that reflection sees from `site`.
    fn reflected_fields(&mut self, t: Ty) -> Vec<Meta> {
        let Some((adt, _)) = self.cx.hir.adt_of(t) else { return Vec::new() };
        let def = &self.cx.hir.adts[adt.0 as usize];
        if def.kind == AdtKind::Enum {
            return Vec::new();
        }
        let site = self.reflect_site();
        // The hidden field of a `lazy let` is no field of the program's.
        let hidden = self.at_run_time();
        let names: Vec<String> = def.fields.iter().map(|f| f.name.clone()).collect();
        names
            .iter()
            .enumerate()
            .filter(|(_, name)| !(hidden && name.contains('$')) && self.reflection_sees(site, adt, name))
            .map(|(index, _)| Meta::Field { owner: t, adt, index })
            .collect()
    }

    fn reflection_sees(&self, site: Site, adt: AdtId, name: &str) -> bool {
        // While the program runs, what the author of the type that declares
        // the member chose, whoever asks.
        if self.at_run_time() {
            let owner = self.cx.member_owner[adt.0 as usize].get(name).copied().unwrap_or(adt);
            let reach = self.reach_of(owner).unwrap_or(crate::Reach::Pub);
            return match self.cx.member_vis[adt.0 as usize].get(name) {
                None | Some(Vis::Pub) | Some(Vis::PubRead) => true,
                Some(Vis::Internal) => reach >= crate::Reach::Internal,
                Some(_) => reach == crate::Reach::All,
            };
        }
        // A type that derives a format asked for every field to be read
        // (chapter 13.5).
        if site.adt == Some(adt)
            || self.in_check()
            || self.cx.hir.derive_formats.iter().any(|(a, _)| *a == adt)
            || (site.test && self.cx.pkgs.same_project(self.file, self.cx.adt_pkg[adt.0 as usize]))
        {
            return true;
        }
        // Validation checks the constraints of private fields too (24.1).
        if self.cx.pkgs.names[self.cx.pkgs.pkg_of(self.file)] == "std.validation"
            && let Some(index) = self.cx.hir.adts[adt.0 as usize].fields.iter().position(|f| f.name == name)
            && self.cx.hir.annotations.iter().any(|u| {
                let at = self.cx.hir.declaring(adt, index);
                matches!(u.owner, crate::Annotated::Field(a, i) | crate::Annotated::Place(a, i, _) if a == at && i == index)
                    && self.cx.hir.is_constraint(u.ann)
            })
        {
            return true;
        }
        match self.cx.member_vis[adt.0 as usize].get(name) {
            None | Some(Vis::Pub) | Some(Vis::PubRead) => true,
            Some(Vis::Internal) => self.cx.adt_pkg[adt.0 as usize] == site.pkg,
            Some(_) => false,
        }
    }

    /// The default of a field, from the constructor's parameter of its
    /// name: the function computing it and its type arguments.
    fn field_default(&mut self, owner: Ty, adt: AdtId, index: usize) -> Option<(FuncId, Vec<Ty>)> {
        let def = &self.cx.hir.adts[adt.0 as usize];
        let name = &def.fields[index].name;
        let ctor = &self.cx.hir.funcs[def.ctor.0 as usize];
        let thunk = ctor.params.iter().find(|p| &p.name == name)?.default?;
        let n = self.cx.hir.funcs[thunk.0 as usize].generics.len();
        let args: Vec<Ty> = self.cx.hir.adt_of(owner).map(|(_, a)| a.to_vec()).unwrap_or_default();
        Some((thunk, (0..n).map(|i| args.get(i).copied().unwrap_or(Ty::Unit)).collect()))
    }

    /// The declaration a meta-object stands for, whose annotations it has.
    fn annotated(&self, meta: Meta) -> Option<crate::Annotated> {
        Some(match meta {
            Meta::Type(t) => crate::Annotated::Adt(self.cx.hir.adt_of(t)?.0),
            Meta::Field { adt, index, .. } => crate::Annotated::Field(self.cx.hir.declaring(adt, index), index),
            Meta::Place { .. } => self.place_owner(meta)?,
            Meta::Variant { adt, index, .. } => crate::Annotated::Variant(adt, index),
            Meta::Method { func, .. } => crate::Annotated::Func(self.cx.reflect.written(func)),
            Meta::Param { func, index, .. } => crate::Annotated::Param(self.cx.reflect.written(func), index),
            Meta::Trait { tr } => crate::Annotated::Trait(tr),
            Meta::VariantField { .. }
            | Meta::Constant { .. }
            | Meta::Rule { .. }
            | Meta::Annotation { .. }
            | Meta::Body { .. }
            | Meta::Code(_)
            | Meta::Package { .. } => {
                return None;
            }
        })
    }

    /// What `x.annotation<A>()` reads: the declaration it is on, and the
    /// annotation's id; `None` when `call` is not such a call.
    fn annotation_call(&mut self, call: &SyntaxNode) -> Option<(crate::Annotated, crate::AnnId, TextRange)> {
        if call.kind() != CALL_EXPR {
            return None;
        }
        let callee = call.children().next()?;
        if callee.kind() != FIELD_EXPR || child(&callee, NAME_REF)?.text() != "annotation" {
            return None;
        }
        let meta = self.meta_of(&callee.children().next()?)?;
        let owner = self.annotated(meta)?;
        let range = call.text_range();
        let name = child(call, TYPE_ARGS)
            .and_then(|ta| ta.children().find(|n| n.kind() == PATH_TYPE))
            .map(|n| n.text().to_string());
        let Some(name) = name else {
            self.error_help(
                range,
                "`annotation` needs the annotation",
                "write it as a type argument: `field.annotation<Name>()`",
            );
            return Some((owner, crate::AnnId(u32::MAX), range));
        };
        match self.cx.lookup(self.file, &format!("@{name}")) {
            Some(Item::Annotation(id)) => Some((owner, id, range)),
            _ => {
                self.error(range, format!("`{name}` is not an annotation"));
                Some((owner, crate::AnnId(u32::MAX), range))
            }
        }
    }

    /// `x.annotation<A>()?.param` and `x.annotation<A>().param`: the
    /// argument the annotation was given, or its default, as a nullable;
    /// null when the declaration does not have it. `None` when `node` is
    /// not such an access.
    pub(super) fn reflect_annotation_member(&mut self, node: &SyntaxNode) -> Option<ExprId> {
        let base = node.children().next()?;
        let (owner, ann, _) = self.annotation_call(&base)?;
        let range = node.text_range();
        if ann.0 == u32::MAX {
            return Some(self.error_expr(range));
        }
        let name_node = child(node, NAME_REF)?;
        let pname = name_node.text().to_string();
        let def = self.cx.hir.annotation_defs[ann.0 as usize].clone();
        let Some(k) = def.params.iter().position(|p| p.name == pname) else {
            self.error(name_node.text_range(), format!("the annotation `{}` has no `{pname}`", def.name));
            return Some(self.error_expr(range));
        };
        // The bounds of `@Range` and the constants of `@OneOf` have the type
        // of the field they are written on (24.1).
        let given = self.cx.hir.annotations.iter().any(|u| u.owner == owner && u.ann == ann);
        let ty = match def.builtin && given {
            true => crate::constraints::arg_ty(self.cx, &def.name, &pname, owner),
            false => None,
        }
        .unwrap_or(def.params[k].ty);
        if k == 0
            && let Some(constants) = self.listed_constants(owner, ann)
        {
            let ids = constants.into_iter().map(|f| self.annotation_constant(f, range)).collect();
            let list = self.alloc(ExprKind::ListLit(ids), ty, range);
            let nullable = self.cx.hir.nullable(ty);
            return Some(self.alloc(ExprKind::Lift(list), nullable, range));
        }
        // A nullable parameter stays as it is: `T?`, not `T??`.
        let already = matches!(ty, Ty::Nullable(_));
        let nullable = if already { ty } else { self.cx.hir.nullable(ty) };
        let skip = self.cx.hir.builtin_name_of(ann) == Some("Skip");
        let found = self
            .cx
            .hir
            .annotations
            .iter()
            .find(|u| u.owner == owner && u.ann == ann)
            .map(|u| if skip { u.args.last().copied() } else { u.args.get(k).copied() });
        // A bound left out is null, in the type of the other.
        let found = found.filter(|c| !already || c.is_none_or(|c| self.cx.hir.funcs[c.0 as usize].ret == ty));
        Some(match found {
            Some(Some(c)) => {
                let v = self.alloc(
                    ExprKind::Call { func: c, receiver: None, args: vec![], defaults: vec![], targs: vec![] },
                    ty,
                    range,
                );
                if already { v } else { self.alloc(ExprKind::Lift(v), nullable, range) }
            }
            _ => self.alloc(ExprKind::Lit(Lit::Null), nullable, range),
        })
    }

    /// The constants of the `@OneOf` written on `owner`, or the formats of
    /// its `@Skip`, which take any number of them; `None` for another
    /// annotation.
    fn listed_constants(&self, owner: crate::Annotated, ann: crate::AnnId) -> Option<Vec<FuncId>> {
        let skip = self.cx.hir.builtin_name_of(ann) == Some("Skip");
        if !skip && self.cx.hir.builtin_name_of(ann) != Some("OneOf") {
            return None;
        }
        let found = self.cx.hir.annotations.iter().find(|u| u.owner == owner && u.ann == ann)?;
        // The direction of a `@Skip` comes after its formats.
        Some(found.args[..found.args.len() - usize::from(skip)].to_vec())
    }

    /// `field.skips(Format.Json, Direction.Encode)` (24.2): whether the
    /// field's `@Skip` leaves it out there. The format is also a size
    /// parameter, the format's place in `Format`, for code written once for
    /// several formats, or that place itself: one past the last is a form of no format, which
    /// only a `@Skip` without formats reaches, and two past it every field
    /// that any form may hold, whatever its direction. The format is left
    /// out for a form of no format.
    fn reflect_skips(&mut self, adt: AdtId, index: usize, args: &[ast::Arg], range: TextRange) -> ExprId {
        let formats = variants(self.cx, "Format");
        let given: Vec<SyntaxNode> = args.iter().filter(|a| a.name().is_none()).filter_map(|a| a.expr()).collect();
        let format = match given.as_slice() {
            [_] => Some(formats.len()),
            [f, _] => self.format_place(&f.text().to_string(), &formats),
            _ => None,
        };
        let direction = given
            .last()
            .map(|d| last_name(&d.text().to_string()))
            .filter(|d| variants(self.cx, "Direction").contains(d));
        let (Some(format), Some(direction)) = (format.filter(|_| given.len() == args.len()), direction) else {
            self.error_help(
                range,
                "`skips` takes a format and a direction the compiler knows",
                "write `field.skips(Format.Json, Direction.Encode)`",
            );
            return self.error_expr(range);
        };
        let yes = crate::formats::skip_on(self.cx, adt, index).is_some_and(|mut listed| {
            let on = listed.pop().unwrap_or_default();
            let there = listed.is_empty() || formats.get(format).is_some_and(|f| listed.contains(f));
            there && (on == "null" || format <= formats.len() && on == direction)
        });
        if yes || format >= formats.len() {
            return self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range);
        }
        // The program's own rule of the field, which the compiler runs.
        let owner = crate::Annotated::Field(self.cx.hir.declaring(adt, index), index);
        let rule = self
            .cx
            .hir
            .annotations_on(owner)
            .find_map(|u| Some((self.cx.hir.annotation_defs[u.ann.0 as usize].include?, u.args.clone())));
        let Some((include, own)) = rule else {
            return self.alloc(ExprKind::Lit(Lit::Bool(false)), Ty::Bool, range);
        };
        let mut given: Vec<ExprId> = own.iter().map(|f| self.annotation_constant(*f, range)).collect();
        for (of, name) in [("Format", formats[format].as_str()), ("Direction", direction.as_str())] {
            let Some(Item::Adt(adt)) = self.cx.prelude_item(of) else { return self.error_expr(range) };
            let place = variants(self.cx, of).iter().position(|v| v == name).unwrap_or(0);
            let made = ExprKind::Variant { adt, variant: place, fields: Vec::new() };
            given.push(self.alloc(made, Ty::Adt(adt), range));
        }
        let written = self.plain_call(include, given, Ty::Bool, range);
        self.alloc(ExprKind::Unary(crate::UnOp::Not, written), Ty::Bool, range)
    }

    /// The place in `Format` that the argument `text` names: a variant, a
    /// number, or a size parameter.
    fn format_place(&self, text: &str, formats: &[String]) -> Option<usize> {
        let bound = self.cx.reflect.bindings.iter().rev().find_map(|(p, t)| match t {
            Ty::Size(n) if self.cx.hir.params[p.0 as usize].name == text => usize::try_from(*n).ok(),
            _ => None,
        });
        bound.or_else(|| text.parse().ok()).or_else(|| formats.iter().position(|v| *v == last_name(text)))
    }

    /// `m.hasCodec(F)`: whether the type or the field has a codec in the
    /// format at the place `F`, and the calls of it: `m.writeWith(F, x,
    /// out)`, `m.readWith(F, input)` and `m.codecShape(F)` (24.2).
    fn reflect_codec(&mut self, m: Meta, name: &str, args: &[ast::Arg], range: TextRange) -> ExprId {
        let formats = variants(self.cx, "Format");
        let given: Vec<SyntaxNode> = args.iter().filter(|a| a.name().is_none()).filter_map(|a| a.expr()).collect();
        let place = given.first().and_then(|f| self.format_place(&f.text().to_string(), &formats));
        let count = match name {
            "writeWith" => 3,
            "readWith" => 2,
            _ => 1,
        };
        let Some(place) = place.filter(|_| given.len() == count && args.len() == count) else {
            self.error_help(
                range,
                format!("`{name}` takes a format the compiler knows, and what the codec writes or reads"),
                "write `T.hasCodec(Format.Json)`, `T.writeWith(Format.Json, x, out)` or `T.readWith(Format.Json, input)`",
            );
            return self.error_expr(range);
        };
        let owner = match m {
            Meta::Type(t) => self.cx.hir.adt_of(t).map(|(a, _)| crate::Annotated::Adt(a)),
            Meta::Field { adt, index, .. } => Some(crate::Annotated::Field(self.cx.hir.declaring(adt, index), index)),
            _ => None,
        };
        let format = crate::codecs::format_at(place, &formats);
        let found = owner.and_then(|o| crate::codecs::of(self.cx, o, format).cloned());
        if name == "hasCodec" {
            return self.alloc(ExprKind::Lit(Lit::Bool(found.is_some())), Ty::Bool, range);
        }
        let Some(u) = found else {
            self.error_help(range, format!("`{name}` is for what has a codec there"), "ask first with `hasCodec`");
            return self.error_expr(range);
        };
        let func = match name {
            "writeWith" => u.write,
            "readWith" => u.read,
            _ => u.shape,
        };
        let def = &self.cx.hir.funcs[func.0 as usize];
        let (types, ret): (Vec<Ty>, Ty) = (def.params.iter().map(|p| p.ty).collect(), def.ret);
        let mut out = Vec::new();
        for (e, ty) in given[1..].iter().zip(types) {
            let e = self.expr(e, Expect::Ty(ty));
            self.coerce(e, ty);
            out.push(e);
        }
        self.plain_call(func, out, ret, range)
    }

    /// `T.derives(Format.Avro)`: whether the type names it in `@Derive`.
    fn reflect_derives(&mut self, t: Ty, args: &[ast::Arg], range: TextRange) -> ExprId {
        let formats = variants(self.cx, "Format");
        let place = match args {
            [a] if a.name().is_none() => {
                a.expr().and_then(|e| self.format_place(&e.text().to_string(), &formats)).filter(|k| *k < formats.len())
            }
            _ => None,
        };
        let Some(place) = place else {
            self.error_help(
                range,
                "`derives` takes a format the compiler knows",
                "write `T.derives(Format.Json)`; for a trait, `T.implements<Trait>()`",
            );
            return self.error_expr(range);
        };
        let adt = self.cx.hir.adt_of(t).map(|(a, _)| a);
        let yes = self.cx.hir.derive_formats.iter().any(|(a, n)| Some(*a) == adt && *n == formats[place]);
        self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
    }

    /// What reads a `t` from the text `@EncodedAs(String)` writes (24.2).
    fn text_form(&self, t: Ty) -> Option<FuncId> {
        let (adt, _) = self.cx.hir.adt_of(t)?;
        self.cx.hir.text_forms.get(&adt).copied()
    }

    /// `T.fromText(text)`: a `Result<T, String>`.
    fn read_text(&mut self, t: Ty, args: &[ast::Arg], range: TextRange) -> ExprId {
        let text = match args {
            [a] if a.name().is_none() => a.expr(),
            _ => None,
        };
        let (Some(f), Some(text)) = (self.text_form(t), text) else {
            self.error_help(
                range,
                "`fromText` takes the text of a type that is `@EncodedAs(String)`",
                "ask first with `comptime if T.asText`",
            );
            return self.error_expr(range);
        };
        let text = self.expr(&text, Expect::Hint(Ty::Str));
        if !matches!(self.ty(text), Ty::Str | Ty::Error) {
            self.error(self.range(text), "`fromText` takes a `String`");
            return self.error_expr(range);
        }
        let ret = self.cx.hir.funcs[f.0 as usize].ret;
        self.plain_call(f, vec![text], ret, range)
    }

    /// The value `func` computed for an annotation.
    pub(super) fn annotation_constant(&mut self, func: FuncId, range: TextRange) -> ExprId {
        let ty = self.cx.hir.funcs[func.0 as usize].ret;
        self.alloc(ExprKind::Call { func, receiver: None, args: vec![], defaults: vec![], targs: vec![] }, ty, range)
    }

    /// `x.annotation<A>()` alone: a `Unit?`, null when the declaration
    /// does not have it, so `!= null` asks whether it does.
    fn reflect_annotation(&mut self, call: &SyntaxNode) -> Option<ExprId> {
        let (owner, ann, range) = self.annotation_call(call)?;
        if ann.0 == u32::MAX {
            return Some(self.error_expr(range));
        }
        let nullable = self.cx.hir.nullable(Ty::Unit);
        let present = self.cx.hir.annotations.iter().any(|u| u.owner == owner && u.ann == ann);
        Some(if present {
            let unit = self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range);
            self.alloc(ExprKind::Lift(unit), nullable, range)
        } else {
            self.alloc(ExprKind::Lit(Lit::Null), nullable, range)
        })
    }

    /// `T.fields` and the like, which `comptime for` goes over.
    pub(super) fn meta_list(&mut self, node: &SyntaxNode) -> Option<Vec<Meta>> {
        if node.kind() != FIELD_EXPR {
            return None;
        }
        let base = node.children().next()?;
        let name = child(node, NAME_REF)?.text().to_string();
        // The constants of `@OneOf`: none where it is not written.
        if name == "values"
            && base.kind() == CALL_EXPR
            && let Some((owner, ann, _)) = self.annotation_call(&base)
        {
            if self.cx.hir.builtin_name_of(ann) != Some("OneOf") {
                return None;
            }
            let constants = self.listed_constants(owner, ann).unwrap_or_default();
            return Some(constants.into_iter().map(|func| Meta::Constant { func }).collect());
        }
        // `T.constructor.params`, the same as `T.constructor`.
        if name == "params"
            && base.kind() == FIELD_EXPR
            && child(&base, NAME_REF).is_some_and(|n| n.text() == "constructor")
        {
            return self.meta_list(&base);
        }
        let meta = self.meta_of(&base)?;
        // Every annotation written on it, in order; a type without a
        // declaration has none.
        if name == "annotations"
            && matches!(
                meta,
                Meta::Type(_)
                    | Meta::Field { .. }
                    | Meta::Variant { .. }
                    | Meta::Method { .. }
                    | Meta::Param { .. }
                    | Meta::Trait { .. }
            )
        {
            let Some(owner) = self.annotated(meta) else { return Some(Vec::new()) };
            let on = self.cx.hir.annotations.iter().enumerate().filter(|(_, u)| u.owner == owner);
            return Some(on.map(|(at, _)| Meta::Annotation { at }).collect());
        }
        if let (Meta::Method { owner, func }, "params") = (meta, name.as_str()) {
            return Some(self.reflected_params(owner, func));
        }
        if let (Meta::Variant { owner, adt, index }, "fields") = (meta, name.as_str()) {
            let n = self.cx.hir.adts[adt.0 as usize].variants[index].fields.len();
            return Some((0..n).map(|i| Meta::VariantField { owner, adt, variant: index, index: i }).collect());
        }
        // The constrained places right inside this one.
        if let (Meta::Place { owner, adt, index, place }, "inside") = (meta, name.as_str()) {
            let all = super::enforce::places(self.cx, adt, index);
            let inside = all.into_iter().filter(|p| {
                let (at, layer) = crate::annotations::layer_of(*p);
                at > 0 && layer == 0 && crate::annotations::outer_place(at) == place
            });
            return Some(inside.map(|place| Meta::Place { owner, adt, index, place }).collect());
        }
        // What composed annotations bring to this place, one for each.
        if let (Meta::Place { owner, adt, index, place }, "layers") = (meta, name.as_str()) {
            let all = super::enforce::places(self.cx, adt, index);
            let layers = all.into_iter().filter(|p| {
                let (at, layer) = crate::annotations::layer_of(*p);
                layer > 0 && at == place
            });
            return Some(layers.map(|place| Meta::Place { owner, adt, index, place }).collect());
        }
        // The program's own constraints written there.
        if name == "constraints"
            && let Meta::Place { .. } | Meta::Type(_) = meta
        {
            if let Meta::Type(t) = meta {
                let adt = self.cx.hir.adt_of(t)?.0;
                let rules = super::enforce::whole_rules(&self.cx.hir, adt).into_iter();
                let here = |at: &usize| matches!(self.cx.hir.annotations[*at].owner, crate::Annotated::Adt(_));
                return Some(rules.filter(here).map(|at| Meta::Rule { at }).collect());
            }
            let owner = self.place_owner(meta)?;
            let own = |u: &crate::AnnotationUse| {
                u.owner == owner && !self.cx.hir.annotation_defs[u.ann.0 as usize].rules.is_empty()
            };
            let uses = self.cx.hir.annotations.iter().enumerate().filter(|(_, u)| own(u));
            return Some(uses.map(|(at, _)| Meta::Rule { at }).collect());
        }
        if let Some(list) = self.code_list(meta, &name) {
            return Some(list);
        }
        let Meta::Type(t) = meta else { return None };
        match name.as_str() {
            // The types written inside its body, not those inside them.
            "nestedTypes" => {
                self.reads_beside();
                let Some((adt, _)) = self.cx.hir.adt_of(t) else { return Some(Vec::new()) };
                let outer = format!("{}.", self.cx.hir.adts[adt.0 as usize].name);
                let found: Vec<AdtId> = (0..self.cx.hir.adts.len() as u32)
                    .map(AdtId)
                    .filter(|a| {
                        self.cx.adt_pkg[a.0 as usize] == self.cx.adt_pkg[adt.0 as usize]
                            && self.cx.adt_nodes.contains_key(a)
                            && self.cx.hir.adts[a.0 as usize]
                                .name
                                .strip_prefix(&outer)
                                .is_some_and(|rest| !rest.contains('.'))
                    })
                    .collect();
                Some(found.into_iter().map(|a| Meta::Type(self.cx.hir.self_ty(a))).collect())
            }
            "fields" => Some(self.reflected_fields(t)),
            "places" => {
                let mut out = Vec::new();
                for m in self.reflected_fields(t) {
                    let Meta::Field { owner, adt, index } = m else { continue };
                    let all = super::enforce::places(self.cx, adt, index);
                    out.extend(all.into_iter().map(|place| Meta::Place { owner, adt, index, place }));
                }
                Some(out)
            }
            // What composed annotations bring to the type itself.
            "layers" => {
                let adt = self.cx.hir.adt_of(t)?.0;
                let layers = super::enforce::whole_layers(&self.cx.hir, adt).into_iter();
                let index = crate::annotations::WHOLE;
                Some(layers.map(|(adt, place)| Meta::Place { owner: t, adt, index, place }).collect())
            }
            "methods" => Some(self.reflected_methods(t)),
            "constructor" => {
                let Some((adt, _)) = self.cx.hir.adt_of(t) else { return Some(Vec::new()) };
                let def = &self.cx.hir.adts[adt.0 as usize];
                if def.kind == AdtKind::Enum || self.cx.hir.tuple_arity(t).is_some() {
                    return Some(Vec::new());
                }
                let ctor = def.ctor;
                Some(self.reflected_params(t, ctor))
            }
            "traits" => {
                let Some((adt, _)) = self.cx.hir.adt_of(t) else { return Some(Vec::new()) };
                let mut seen = Vec::new();
                for i in &self.cx.hir.adts[adt.0 as usize].impls {
                    if !seen.contains(&i.trait_ref.trait_) {
                        seen.push(i.trait_ref.trait_);
                    }
                }
                Some(seen.into_iter().map(|tr| Meta::Trait { tr }).collect())
            }
            "variants" => {
                let Some((adt, _)) = self.cx.hir.adt_of(t) else { return Some(Vec::new()) };
                let def = &self.cx.hir.adts[adt.0 as usize];
                if def.kind != AdtKind::Enum {
                    return Some(Vec::new());
                }
                Some((0..def.variants.len()).map(|index| Meta::Variant { owner: t, adt, index }).collect())
            }
            // The types without parameters of their own that implement
            // the trait of `any Trait`, in the order they are declared
            // (13.5): `x as? impl` finds which one a value is.
            "implementations" => {
                let Some(tr) = self.cx.hir.dyn_of(t).map(|r| r.trait_) else { return Some(Vec::new()) };
                let hir = &self.cx.hir;
                let found: Vec<Meta> = (0..hir.adts.len())
                    .filter(|&i| {
                        let def = &hir.adts[i];
                        def.generics.is_empty() && def.impls.iter().any(|m| m.trait_ref.trait_ == tr)
                    })
                    .map(|i| Meta::Type(Ty::Adt(crate::AdtId(i as u32))))
                    .collect();
                Some(found)
            }
            "typeArgs" => Some(
                self.cx
                    .hir
                    .adt_of(t)
                    .map(|(_, a)| a.to_vec())
                    .unwrap_or_default()
                    .into_iter()
                    .map(Meta::Type)
                    .collect(),
            ),
            _ => None,
        }
    }

    /// `T.name`, `field.isVar` and the other members that are data.
    /// `None` when `node`'s base is not a meta-object.
    pub(super) fn reflect_member(&mut self, node: &SyntaxNode) -> Option<ExprId> {
        let range = node.text_range();
        let base = node.children().next()?;
        let name_node = child(node, NAME_REF)?;
        let name = name_node.text().to_string();
        // `T.fields.count` and the like: how many there are.
        if name == "count"
            && let Some(list) = self.meta_list(&base)
        {
            return Some(self.alloc(ExprKind::Lit(Lit::Int(list.len() as i128)), Ty::INT, range));
        }
        let meta = self.meta_of(&base)?;
        if self.meta_of(node).is_some() || self.meta_list(node).is_some() {
            return Some(self.meta_as_value(node, range));
        }
        let e = match (meta, name.as_str()) {
            // A value like any other.
            (Meta::Constant { .. }, _) => return None,
            (Meta::Type(t), "name") => {
                let n = self.type_name(t, false);
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Type(t), "qualifiedName") => {
                let n = self.type_name(t, true);
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Type(t), "kind") => self.type_kind(t, range),
            (Meta::Type(t), "isNullable") => {
                let yes = matches!(t, Ty::Nullable(_) | Ty::Null);
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Type(t), "isResult") => {
                let yes = self.cx.hir.result_of(t).is_some();
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Type(t), "hasChecks") => {
                let adt = self.cx.hir.adt_of(t).map(|(a, _)| a);
                let has = adt.is_some_and(|a| super::enforce::has_checks(self.cx, a));
                self.alloc(ExprKind::Lit(Lit::Bool(has)), Ty::Bool, range)
            }
            // Whether making one may break the condition of a field, of its
            // own or of what its constructor makes (32.2): a type of the
            // program has such a field.
            (Meta::Type(_), "hasConditions") => {
                let has = self.cx.hir.field_conds;
                self.alloc(ExprKind::Lit(Lit::Bool(has)), Ty::Bool, range)
            }
            (Meta::Type(t), "asText") => {
                let yes = self.text_form(t).is_some();
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Type(t), "isReflected") => {
                let adt = self.cx.hir.adt_of(t).map(|(a, _)| a);
                let yes = adt.is_some_and(|a| self.reach_of(a).is_some());
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Type(t), "__constructible") => {
                let yes = self.run_time_constructible(t);
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Field { adt, index, .. }, "__settable") => {
                let yes = self.run_time_settable(adt, index);
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Method { owner, func }, "__callable") => {
                let yes = !self.has_own_types(owner, func)
                    && !self.cx.hir.unsafe_funcs.contains(&func)
                    && !self.cx.hir.funcs[func.0 as usize].params.iter().any(|p| p.inout || p.lazy || p.variadic);
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Method { owner, func }, "isGeneric") => {
                let yes = self.has_own_types(owner, func);
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Method { owner, func }, "visibility") => {
                let n = self.method_name(func);
                let vis =
                    self.cx.hir.adt_of(owner).and_then(|(a, _)| self.cx.member_vis[a.0 as usize].get(&n).copied());
                self.shown_visibility(vis, range)
            }
            (Meta::Type(t), "hasSupertype") => {
                let has = self.supertype_of(t).is_some();
                self.alloc(ExprKind::Lit(Lit::Bool(has)), Ty::Bool, range)
            }
            (Meta::Type(t), "supertype") => {
                let shown = self.show(t);
                self.error_help(
                    name_node.text_range(),
                    format!("`{shown}` has no superclass"),
                    "ask first with `comptime if T.hasSupertype`",
                );
                self.error_expr(range)
            }
            (Meta::Trait { tr }, "name") => {
                let n = self.cx.hir.trait_def(tr).name.clone();
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Method { func, .. }, "name") => {
                let n = self.method_name(func);
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Method { func, .. }, "qualifiedName") => {
                let f = self.as_written(func);
                let def = &self.cx.hir.funcs[f.0 as usize];
                let own = def.name.split('$').next().unwrap_or(&def.name).to_string();
                let pkg = &self.cx.pkgs.names[self.cx.pkgs.pkg_of(def.span.file)];
                let n = if pkg.is_empty() { own } else { format!("{pkg}.{own}") };
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Body { .. } | Meta::Code(_) | Meta::Package { .. }, _) => self.code_member(meta, &name_node, range),
            (Meta::Method { func, .. }, "isMut" | "isStatic") => {
                let kind = self.cx.hir.funcs[func.0 as usize].kind;
                let yes = match name.as_str() {
                    "isMut" => matches!(kind, crate::FuncKind::Method { mutates: true, .. }),
                    _ => matches!(kind, crate::FuncKind::Static { .. }),
                };
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Param { func, index, .. }, "name") => {
                let n = self.cx.hir.funcs[func.0 as usize].params[index].name.clone();
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Param { func, index, .. }, "hasDefault" | "isInout" | "isLazy" | "isVariadic") => {
                let p = &self.cx.hir.funcs[func.0 as usize].params[index];
                let yes = match name.as_str() {
                    "hasDefault" => p.default.is_some(),
                    "isInout" => p.inout,
                    "isLazy" => p.lazy,
                    _ => p.variadic,
                };
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Trait { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a trait has no `{name}` at compile time"),
                    "a trait gives `name`, and `annotation<A>()`",
                );
                self.error_expr(range)
            }
            (Meta::Method { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a method has no `{name}` at compile time"),
                    "a method gives `name`, `qualifiedName`, `params`, `returnType`, `visibility`, `isMut`, `isStatic`, `isGeneric`, `body` and `package`; call it with `x.call(method, args...)`",
                );
                self.error_expr(range)
            }
            (Meta::Param { index, .. }, "index") => self.alloc(ExprKind::Lit(Lit::Int(index as i128)), Ty::INT, range),
            (Meta::Param { owner, func, index }, "default")
                if self.at_run_time() && self.cx.hir.funcs[func.0 as usize].params[index].default.is_some() =>
            {
                let thunk = self.cx.hir.funcs[func.0 as usize].params[index].default.expect("just asked");
                let n = self.cx.hir.funcs[thunk.0 as usize].generics.len();
                let given: Vec<Ty> = self.cx.hir.adt_of(owner).map(|(_, a)| a.to_vec()).unwrap_or_default();
                let targs = (0..n).map(|i| given.get(i).copied().unwrap_or(Ty::Unit)).collect();
                let ty = self.param_ty(owner, func, index);
                self.alloc(
                    ExprKind::Call { func: thunk, receiver: None, args: vec![], defaults: vec![], targs },
                    ty,
                    range,
                )
            }
            (Meta::Param { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a parameter has no `{name}` at compile time"),
                    "a parameter gives `name`, `type`, `index`, `hasDefault`, `isInout`, `isLazy` and `isVariadic`",
                );
                self.error_expr(range)
            }
            (Meta::Field { adt, index, .. }, "name") => {
                let n = self.cx.hir.adts[adt.0 as usize].fields[index].name.clone();
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Field { adt, index, .. }, "visibility") => self.visibility(adt, index, range),
            // Its place among the fields of the type.
            (Meta::Field { index, .. }, "index") => self.alloc(ExprKind::Lit(Lit::Int(index as i128)), Ty::INT, range),
            // Whether it has a constraint of validation (24.1).
            (Meta::Field { adt, index, .. }, "hasConstraint") => {
                let has = super::enforce::constrained(self.cx, adt, index);
                self.alloc(ExprKind::Lit(Lit::Bool(has)), Ty::Bool, range)
            }
            // A place of `T.places`: its field, itself, and which type
            // argument of the place that holds it.
            // The composed annotation that brings a layer of a place.
            (Meta::Place { adt, index, place, .. }, "code") => {
                let at = (self.cx.hir.declaring(adt, index), index, place);
                let code = self.cx.layers.get(&at).map(|a| self.rule_code(*a)).unwrap_or_default();
                self.alloc(ExprKind::Lit(Lit::Str(code)), Ty::Str, range)
            }
            (Meta::Place { index, place, .. }, "index" | "place" | "position") => {
                let n = match name.as_str() {
                    "index" => index,
                    "place" => place as usize,
                    _ => crate::annotations::place_path(place).last().copied().unwrap_or(0),
                };
                self.alloc(ExprKind::Lit(Lit::Int(n as i128)), Ty::INT, range)
            }
            (Meta::Place { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a constrained place has no `{name}` at compile time"),
                    "a place gives `type`, `index`, `place`, `position` and `inside`, and its annotations",
                );
                self.error_expr(range)
            }
            (Meta::Field { adt, index, .. }, "isVar") => {
                let def = &self.cx.hir.adts[adt.0 as usize];
                let var = def.kind == AdtKind::Class && def.fields[index].mutable;
                self.alloc(ExprKind::Lit(Lit::Bool(var)), Ty::Bool, range)
            }
            (Meta::Field { owner, adt, index }, "hasDefault") => {
                let has = self.field_default(owner, adt, index).is_some();
                self.alloc(ExprKind::Lit(Lit::Bool(has)), Ty::Bool, range)
            }
            (Meta::Field { owner, adt, index }, "default") => match self.field_default(owner, adt, index) {
                Some((thunk, targs)) => {
                    let ty = self.reflected_field_ty(owner, adt, index);
                    let call = ExprKind::Call { func: thunk, receiver: None, args: vec![], defaults: vec![], targs };
                    self.alloc(call, ty, range)
                }
                None => {
                    let n = self.cx.hir.adts[adt.0 as usize].fields[index].name.clone();
                    self.error_help(
                        range,
                        format!("the field `{n}` has no default"),
                        "ask first with `comptime if field.hasDefault`",
                    );
                    self.error_expr(range)
                }
            },
            (Meta::Variant { adt, index, .. }, "name") => {
                let n = self.cx.hir.adts[adt.0 as usize].variants[index].name.clone();
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Variant { adt, index, .. }, "hasFields") => {
                let has = !self.cx.hir.adts[adt.0 as usize].variants[index].fields.is_empty();
                self.alloc(ExprKind::Lit(Lit::Bool(has)), Ty::Bool, range)
            }
            (Meta::Variant { owner, adt, index }, "value") => {
                if !self.cx.hir.adts[adt.0 as usize].variants[index].fields.is_empty() {
                    let n = self.cx.hir.adts[adt.0 as usize].variants[index].name.clone();
                    self.error_help(
                        range,
                        format!("the variant `{n}` has fields, so it has no value until each is given one"),
                        "build it with `variant.construct { field -> value }`, and ask first with `comptime if variant.hasFields`",
                    );
                    return Some(self.error_expr(range));
                }
                self.alloc(ExprKind::Variant { adt, variant: index, fields: Vec::new() }, owner, range)
            }
            (Meta::VariantField { adt, variant, index, .. }, "name") => {
                let n = self.cx.hir.adts[adt.0 as usize].variants[variant].fields[index].name.clone();
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Rule { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a constraint has no `{name}` at compile time"),
                    "a constraint gives `isValid(value)`, `message()`, `field()`, `code()`, `args()` and `groups()`",
                );
                self.error_expr(range)
            }
            (Meta::Variant { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a variant has no `{name}` at compile time"),
                    "a variant gives `name`, `hasFields`, `fields` and, without fields, `value`",
                );
                self.error_expr(range)
            }
            (Meta::VariantField { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a field of a variant has no `{name}` at compile time"),
                    "a field of a variant gives `name` and `type`",
                );
                self.error_expr(range)
            }
            (Meta::Annotation { at }, "name") => {
                let ann = self.cx.hir.annotations[at].ann;
                let n = self.cx.hir.annotation_defs[ann.0 as usize].name.clone();
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Annotation { at }, "isRuntime") => {
                let ann = self.cx.hir.annotations[at].ann;
                let yes = self.cx.hir.annotation_defs[ann.0 as usize].runtime;
                self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
            }
            (Meta::Annotation { at }, "arguments") => self.annotation_arguments(at, range),
            (Meta::Annotation { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("an annotation has no `{name}` at compile time"),
                    "an annotation of a list gives `name`, `isRuntime` and `arguments`, a `Map<String, dyn>`; read an argument with `field.annotation<Name>()?.argument`",
                );
                self.error_expr(range)
            }
            (Meta::Type(t), _) => {
                let shown = self.show(t);
                self.error_help(
                    name_node.text_range(),
                    format!("a type has no `{name}` at compile time (here `{shown}`)"),
                    "a type gives `name`, `qualifiedName`, `kind`, `fields`, `constructor`, `methods`, `variants`, `traits`, `supertype`, `hasSupertype`, `typeArgs`, `annotations` and `inner`",
                );
                self.error_expr(range)
            }
            (Meta::Field { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a field has no `{name}` at compile time"),
                    "a field gives `name`, `type`, `isVar`, `visibility`, `annotations`, `hasDefault` and `default`; read its value with `x.get(field)` and set it with `x.set(field, value)`",
                );
                self.error_expr(range)
            }
        };
        Some(e)
    }

    /// A meta-object where a value is needed.
    pub(super) fn meta_as_value(&mut self, node: &SyntaxNode, range: TextRange) -> ExprId {
        let text = node.text().to_string();
        self.error_help(
            range,
            format!("`{text}` exists only while the program is compiled, so it has no value at run time"),
            "use what it tells, such as `.name`, or go over it with `comptime for`",
        );
        self.error_expr(range)
    }

    fn type_name(&mut self, t: Ty, qualified: bool) -> String {
        match self.cx.hir.adt_of(t) {
            Some(_) if self.cx.hir.tuple_arity(t).is_some() => self.show(t),
            Some((adt, _)) => {
                let name = self.cx.hir.adts[adt.0 as usize].name.clone();
                let pkg = &self.cx.pkgs.names[self.cx.adt_pkg[adt.0 as usize]];
                if qualified && !pkg.is_empty() && self.cx.adt_pkg[adt.0 as usize] != self.cx.pkgs.prelude {
                    format!("{pkg}.{name}")
                } else {
                    name
                }
            }
            None => self.show(t),
        }
    }

    fn type_kind(&mut self, t: Ty, range: TextRange) -> ExprId {
        let Some(kind_adt) = self.cx.hir.type_kind else { return self.error_expr(range) };
        let name = match t {
            Ty::Unit => "Tuple",
            Ty::Nullable(_) | Ty::Null => "Nullable",
            Ty::Dyn(_) => "Trait",
            Ty::Fn(_) => "Function",
            _ if self.cx.hir.tuple_arity(t).is_some() => "Tuple",
            _ => match self.cx.hir.adt_of(t).map(|(a, _)| self.cx.hir.adts[a.0 as usize].kind) {
                Some(AdtKind::Value) => "Value",
                Some(AdtKind::Class) => "Class",
                Some(AdtKind::Enum) => "Enum",
                None => "Primitive",
            },
        };
        let variant = self.cx.hir.adts[kind_adt.0 as usize].variants.iter().position(|v| v.name == name).unwrap_or(0);
        self.alloc(ExprKind::Variant { adt: kind_adt, variant, fields: Vec::new() }, Ty::Adt(kind_adt), range)
    }

    /// The visibility of a field, a `Visibility` of the prelude: as wide as
    /// its type's where nothing narrows it (chapter 6.2).
    fn visibility(&mut self, adt: AdtId, index: usize, range: TextRange) -> ExprId {
        let owner = self.cx.hir.declaring(adt, index);
        let name = &self.cx.hir.adts[adt.0 as usize].fields[index].name;
        let vis = self.cx.member_vis[owner.0 as usize].get(name).copied();
        self.shown_visibility(vis, range)
    }

    fn shown_visibility(&mut self, vis: Option<Vis>, range: TextRange) -> ExprId {
        let Some(Item::Adt(of)) = self.cx.prelude_item("Visibility") else { return self.error_expr(range) };
        let shown = match vis {
            None | Some(Vis::Pub) => "Pub",
            Some(Vis::PubRead) => "PubRead",
            Some(Vis::Internal) => "Internal",
            Some(Vis::Protected) => "Protected",
            Some(Vis::Private) => "Private",
        };
        let variant = self.cx.hir.adts[of.0 as usize].variants.iter().position(|v| v.name == shown).unwrap_or(0);
        self.alloc(ExprKind::Variant { adt: of, variant, fields: Vec::new() }, Ty::Adt(of), range)
    }

    /// Whether the method `func` has type parameters of its own, besides
    /// those of the type that declares it.
    fn has_own_types(&self, owner: Ty, func: FuncId) -> bool {
        let def = &self.cx.hir.funcs[func.0 as usize];
        let on = match def.kind {
            crate::FuncKind::Method { adt, .. } | crate::FuncKind::Static { adt } => Some(adt),
            _ => self.cx.hir.adt_of(owner).map(|(a, _)| a),
        };
        def.generics.len() > on.map_or(0, |a| self.cx.hir.adts[a.0 as usize].generics.len())
    }

    /// Whether run-time reflection may call the constructor of `t`: not that
    /// of a `pub(read)` type, unless its author included every member.
    fn run_time_constructible(&self, t: Ty) -> bool {
        let Some((adt, _)) = self.cx.hir.adt_of(t) else { return false };
        let kind = self.cx.hir.adts[adt.0 as usize].kind;
        self.reach_of(adt)
            .is_some_and(|r| kind != AdtKind::Enum && (r == crate::Reach::All || !self.cx.read_only.contains(&adt)))
    }

    /// Whether run-time reflection may set the field: a `var` of a class, or
    /// any field of the copy it holds of a value, but a `pub(read)` one only
    /// when the author included every member. The `var` fields of a `shared
    /// class` change under its lock, in its own methods.
    fn run_time_settable(&self, adt: AdtId, index: usize) -> bool {
        let def = &self.cx.hir.adts[adt.0 as usize];
        let field = &def.fields[index];
        let owner = self.cx.hir.declaring(adt, index);
        let read = self.cx.member_vis[adt.0 as usize].get(&field.name) == Some(&Vis::PubRead);
        !def.shared
            && (def.kind == AdtKind::Value || field.mutable)
            && (!read || self.reach_of(owner) == Some(crate::Reach::All))
    }

    fn prelude_function(&self, name: &str) -> Option<FuncId> {
        match self.cx.prelude_item(name) {
            Some(Item::Func(f)) => Some(f),
            _ => None,
        }
    }

    /// `a.arguments` of an annotation written on a declaration: each by its
    /// name, as `dyn`.
    fn annotation_arguments(&mut self, at: usize, range: TextRange) -> ExprId {
        let u = self.cx.hir.annotations[at].clone();
        let names: Vec<String> =
            self.cx.hir.annotation_defs[u.ann.0 as usize].params.iter().map(|p| p.name.clone()).collect();
        let none = self.prelude_function("__noDynArgs");
        let with = self.prelude_function("__withDynArg");
        let (Some(none), Some(with), Some(dynamic)) = (none, with, self.cx.hir.dynamic) else {
            return self.error_expr(range);
        };
        let ty = self.cx.hir.funcs[none.0 as usize].ret;
        let mut out = self.plain_call(none, Vec::new(), ty, range);
        for (name, f) in names.into_iter().zip(&u.args) {
            let name = self.alloc(ExprKind::Lit(Lit::Str(name)), Ty::Str, range);
            let value = self.annotation_constant(*f, range);
            self.coerce(value, Ty::Adt(dynamic));
            out = self.plain_call(with, vec![out, name, value], ty, range);
        }
        out
    }

    /// `x.call(method) { param -> value }`: the method called with the value
    /// of the block for each of its parameters, unrolled like `comptime for`.
    pub(super) fn reflect_call_block(
        &mut self,
        callee: &SyntaxNode,
        args: &[ast::Arg],
        lambda: &SyntaxNode,
        range: TextRange,
    ) -> Option<ExprId> {
        if child(callee, NAME_REF)?.text() != "call" {
            return None;
        }
        let [first] = args else { return None };
        let Some(Meta::Method { owner, func }) = self.meta_of(&first.expr()?) else { return None };
        let base = callee.children().next()?;
        self.explicit_targs = None;
        let written: Vec<SyntaxNode> = child(lambda, LAMBDA_PARAMS)
            .map(|ps| ps.children().filter(|n| n.kind() == LAMBDA_PARAM).collect())
            .unwrap_or_default();
        let var = match written.as_slice() {
            [p] => p.text().to_string(),
            _ => {
                self.error_help(
                    lambda.text_range(),
                    "the block of `call` names the parameter it gives a value for",
                    "write `x.call(method) { param -> value }`",
                );
                return Some(self.error_expr(range));
            }
        };
        let taken = |p: &crate::Param| p.inout || p.lazy || p.variadic;
        if self.has_own_types(owner, func) || self.cx.hir.funcs[func.0 as usize].params.iter().any(taken) {
            let n = self.method_name(func);
            self.error_help(
                range,
                format!(
                    "`{n}` cannot be called with a block: it has type parameters, or an `inout`, `lazy` or variadic parameter"
                ),
                "give the arguments, `x.call(method, args...)`",
            );
            return Some(self.error_expr(range));
        }
        Some(self.reflect_method_call(&base, owner, func, Given::Block(lambda, &var), range))
    }

    /// The arguments of the block of `x.call(method) { param -> value }`.
    fn block_args(&mut self, owner: Ty, func: FuncId, lambda: &SyntaxNode, var: &str) -> Vec<(usize, ExprId)> {
        let mut out = Vec::new();
        for m in self.reflected_params(owner, func) {
            let Meta::Param { index, .. } = m else { continue };
            let ty = self.param_ty(owner, func, index);
            self.metas.push((var.to_string(), m));
            self.cx.meta_types.push((var.to_string(), ty, true));
            let e = self.block(lambda, Expect::Ty(ty));
            self.coerce(e, ty);
            self.cx.meta_types.pop();
            self.metas.pop();
            out.push((index, e));
        }
        out
    }

    /// `T.implements<Show>()` and `x.get(field)`. `None` when the call is
    /// not one of them.
    pub(super) fn reflect_call(
        &mut self,
        callee: &SyntaxNode,
        call: &SyntaxNode,
        args: &[ast::Arg],
        range: TextRange,
    ) -> Option<ExprId> {
        let base = callee.children().next()?;
        let name_node = child(callee, NAME_REF)?;
        let name = name_node.text().to_string();
        if let Some(meta) = self.meta_of(&base) {
            self.explicit_targs = None;
            return Some(match (meta, name.as_str()) {
                (Meta::Type(t), "implements") => {
                    let Some(yes) = self.reflect_implements(t, call, range) else {
                        return Some(self.error_expr(range));
                    };
                    if !args.is_empty() {
                        self.error(range, "`implements` takes no arguments");
                    }
                    self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
                }
                (Meta::Type(t), "derives") => self.reflect_derives(t, args, range),
                (Meta::Type(_) | Meta::Field { .. }, "hasCodec" | "writeWith" | "readWith" | "codecShape") => {
                    self.reflect_codec(meta, &name, args, range)
                }
                (Meta::Type(t), "fromText") => self.read_text(t, args, range),
                (_, "annotation") => return self.reflect_annotation(call),
                (Meta::Field { adt, index, .. }, "__told") => {
                    let field = self.cx.hir.adts[adt.0 as usize].fields[index].clone();
                    let part = self.part(adt, &field.name);
                    self.reflect_told(part, field.whole(), args, range)
                }
                (Meta::VariantField { adt, variant, index, .. }, "__told") => {
                    let field = self.cx.hir.adts[adt.0 as usize].variants[variant].fields[index].clone();
                    let part = self.variant_part(adt, field.name.clone());
                    self.reflect_told(part, field.whole(), args, range)
                }
                (Meta::Field { adt, index, .. }, "skips") => self.reflect_skips(adt, index, args, range),
                (Meta::Rule { at }, _) => self.own_rule(at, &name_node, args, range),
                (m, "error" | "warning") if !matches!(m, Meta::Type(t) if self.cx.hir.adt_of(t).is_none()) => {
                    return Some(self.decl_diagnostic(m, &name, args, range));
                }
                _ => {
                    self.error(name_node.text_range(), format!("`{name}` cannot be called on what reflection gives"));
                    self.error_expr(range)
                }
            });
        }
        if !matches!(name.as_str(), "get" | "set" | "isVariant" | "call") {
            return None;
        }
        let first = args.first().and_then(|a| a.expr())?;
        match self.meta_of(&first) {
            Some(Meta::Method { owner, func }) if name == "call" => {
                return Some(self.reflect_method_call(&base, owner, func, Given::Args(&args[1..]), range));
            }
            Some(Meta::Variant { owner, adt, index }) if name == "isVariant" => {
                return Some(self.reflect_is_variant(&base, owner, adt, index, range));
            }
            Some(Meta::VariantField { owner, adt, variant, index }) if name == "get" => {
                return Some(self.reflect_variant_field(&base, owner, adt, variant, index, range));
            }
            _ => {}
        }
        let Some(Meta::Field { owner, adt, index }) = self.meta_of(&first) else { return None };
        if name == "call" {
            return None;
        }
        if name == "set" {
            return Some(self.reflect_set(&base, owner, adt, index, args, range));
        }
        if args.len() != 1 {
            self.error(range, "`get` takes the field only");
        }
        let recv = self.expr(&base, Expect::Hint(owner));
        let rt = self.ty(recv);
        if rt == Ty::Error {
            return Some(self.error_expr(range));
        }
        if rt != owner {
            let (o, r) = (self.show(owner), self.show(rt));
            self.error_help(
                self.range(recv),
                format!("this field belongs to `{o}`, and this is {}", super::a(&r)),
                "read a field from the type it was listed from",
            );
            return Some(self.error_expr(range));
        }
        let ty = self.reflected_field_ty(owner, adt, index);
        Some(self.alloc(ExprKind::Field { base: recv, index }, ty, range))
    }

    /// Where the declaration reflection gives is written: its name.
    fn decl_location(&self, m: Meta) -> Option<(usize, TextRange)> {
        let name_in = |node: &SyntaxNode| node.children().find(|n| n.kind() == NAME).map(|n| n.text_range());
        let ctor_node = |adt: AdtId| match &self.cx.sources[self.cx.hir.adts[adt.0 as usize].ctor.0 as usize] {
            crate::collect::Source::Ctor { file, node } => Some((*file, node.clone())),
            _ => None,
        };
        let fun_node = |f: FuncId| match &self.cx.sources[self.as_written(f).0 as usize] {
            crate::collect::Source::Fun { file, node } => Some((*file, node.clone())),
            _ => None,
        };
        match m {
            Meta::Type(t) => {
                let (file, node) = ctor_node(self.cx.hir.adt_of(t)?.0)?;
                Some((file, name_in(&node)?))
            }
            Meta::Field { adt, index, .. } | Meta::Place { adt, index, .. } => {
                let (file, node) = ctor_node(adt)?;
                let Some(field) = self.cx.hir.adts[adt.0 as usize].fields.get(index) else {
                    return Some((file, name_in(&node)?));
                };
                let fname = &field.name;
                let found = node
                    .descendants()
                    .filter(|n| matches!(n.kind(), FIELD | BODY_FIELD))
                    .find(|n| n.children().find(|c| c.kind() == NAME).is_some_and(|c| c.text() == fname.as_str()))
                    .and_then(|n| name_in(&n));
                Some((file, found.or_else(|| name_in(&node))?))
            }
            Meta::Variant { adt, index, .. } | Meta::VariantField { adt, variant: index, .. } => {
                let (file, node) = ctor_node(adt)?;
                let vname = &self.cx.hir.adts[adt.0 as usize].variants[index].name;
                let found = node
                    .descendants()
                    .filter(|n| n.kind() == VARIANT)
                    .find(|n| n.children().find(|c| c.kind() == NAME).is_some_and(|c| c.text() == vname.as_str()))
                    .and_then(|n| name_in(&n));
                Some((file, found.or_else(|| name_in(&node))?))
            }
            Meta::Method { func, .. } => {
                let (file, node) = fun_node(func)?;
                Some((file, name_in(&node)?))
            }
            Meta::Param { func, index, .. } => {
                let def = &self.cx.hir.funcs[func.0 as usize];
                if let crate::FuncKind::Ctor { adt } = def.kind {
                    let fname = def.params[index].name.clone();
                    let (file, node) = ctor_node(adt)?;
                    let found = node
                        .descendants()
                        .filter(|n| n.kind() == FIELD)
                        .find(|n| n.children().find(|c| c.kind() == NAME).is_some_and(|c| c.text() == fname.as_str()))
                        .and_then(|n| name_in(&n));
                    return Some((file, found.or_else(|| name_in(&node))?));
                }
                let (file, node) = fun_node(func)?;
                let pname = &def.params[index].name;
                let found = node
                    .descendants()
                    .filter(|n| n.kind() == PARAM)
                    .find(|n| n.children().find(|c| c.kind() == NAME).is_some_and(|c| c.text() == pname.as_str()))
                    .and_then(|n| name_in(&n));
                Some((file, found.or_else(|| name_in(&node))?))
            }
            Meta::Rule { at } | Meta::Annotation { at } => {
                let span = self.cx.hir.annotations[at].span;
                Some((span.file, span.range))
            }
            Meta::Body { .. } | Meta::Code(_) => self.code_location(m),
            Meta::Trait { .. } | Meta::Constant { .. } | Meta::Package { .. } => None,
        }
    }

    /// `target.error(message)` and `field.warning(message)` in an
    /// annotation's check (13.9): a diagnostic at the declaration, with
    /// text the compiler knows.
    fn decl_diagnostic(&mut self, m: Meta, name: &str, args: &[ast::Arg], range: TextRange) -> ExprId {
        let Some(arg) = args.first().and_then(|a| a.expr()).filter(|_| args.len() == 1) else {
            self.error_help(range, format!("`{name}` takes the message"), format!("write `decl.{name}(\"...\")`"));
            return self.error_expr(range);
        };
        let e = self.expr(&arg, Expect::Ty(Ty::Str));
        let Some(text) = self.known_text(e).or_else(|| self.compile_time_text(e)) else {
            self.error_help(
                range,
                format!("`{name}` takes text the compiler knows"),
                "write a string, with reflection such as `${f.name}` inside",
            );
            return self.error_expr(range);
        };
        let (file, at) = self.decl_location(m).unwrap_or((self.file, range));
        let d = crate::Diagnostic { file, range: at, message: text, help: None };
        if name == "warning" {
            if !self.cx.hir.warnings.iter().any(|w| w.file == d.file && w.range == d.range && w.message == d.message) {
                self.cx.hir.warnings.push(d);
            }
        } else if self.cx.in_generated_body || self.in_check() {
            // Reported as the declaration's own error, not as a failure
            // of the check's expansion.
            if !self.cx.held_diags.iter().any(|w| w.file == d.file && w.range == d.range && w.message == d.message) {
                self.cx.held_diags.push(d);
            }
        } else {
            self.cx.diags.push(d);
        }
        self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range)
    }

    /// `x.set(field, value)`: the field assigned, as `x.field = value`
    /// would be, with the same checks.
    fn reflect_set(
        &mut self,
        base: &SyntaxNode,
        owner: Ty,
        adt: AdtId,
        index: usize,
        args: &[ast::Arg],
        range: TextRange,
    ) -> ExprId {
        let Some(value_node) = args.get(1).and_then(|a| a.expr()).filter(|_| args.len() == 2) else {
            self.error_help(range, "`set` takes the field and its value", "write `x.set(field, value)`");
            return self.error_expr(range);
        };
        let recv = self.expr(base, Expect::Hint(owner));
        let rt = self.ty(recv);
        if rt == Ty::Error {
            return self.error_expr(range);
        }
        if rt != owner {
            let (o, r) = (self.show(owner), self.show(rt));
            self.error_help(
                self.range(recv),
                format!("this field belongs to `{o}`, and this is {}", super::a(&r)),
                "set a field on the type it was listed from",
            );
            return self.error_expr(range);
        }
        let ty = self.reflected_field_ty(owner, adt, index);
        let target = self.alloc(ExprKind::Field { base: recv, index }, ty, range);
        // Run-time reflection asked `__settable`, by the author's choice.
        let ok = self.at_run_time() || self.check_assignable(target);
        let value = self.expr(&value_node, Expect::Ty(ty));
        if !ok {
            return self.error_expr(range);
        }
        let value = if self.at_run_time() {
            let whole = self.cx.hir.adts[adt.0 as usize].fields[index].whole();
            self.parts_tested(value, &whole)
        } else {
            value
        };
        // A guard runs on every write (4.4).
        if let Some(f) = self.setter_of(target) {
            return self.setter_call(f, recv, value, range);
        }
        self.hold_assigned(target, value);
        self.alloc(ExprKind::Block { stmts: vec![Stmt::Assign { target, value }], tail: None }, Ty::Unit, range)
    }

    /// Whether the function being checked is the `__dynCall` of a type,
    /// which calls its methods by a name found while the program runs.
    pub(super) fn calls_by_name(&self) -> bool {
        self.self_adt.is_some() && self.cx.hir.funcs[self.func.0 as usize].name.ends_with(".__dynCall")
    }

    /// The arguments of `func`, called by a name found while the program
    /// runs, once what is inside them was tested (32.2).
    pub(super) fn test_parts_of(&mut self, func: FuncId, args: &mut [(usize, ExprId)]) {
        for (i, e) in args {
            let whole = self.cx.hir.param_whole(func, *i);
            *e = self.parts_tested(*e, &whole);
        }
    }

    /// `x.call(method, args...)`: the method called on `x`, checked as
    /// `x.method(args...)` would be; a static function is called on the
    /// type.
    fn reflect_method_call(
        &mut self,
        base: &SyntaxNode,
        owner: Ty,
        func: FuncId,
        given: Given<'_>,
        range: TextRange,
    ) -> ExprId {
        let recv = self.expr(base, Expect::Hint(owner));
        let rt = self.ty(recv);
        if rt == Ty::Error {
            return self.error_expr(range);
        }
        if rt != owner {
            let (o, r) = (self.show(owner), self.show(rt));
            self.error_help(
                self.range(recv),
                format!("this method belongs to `{o}`, and this is {}", super::a(&r)),
                "call a method on the type it was listed from",
            );
            return self.error_expr(range);
        }
        let kind = self.cx.hir.funcs[func.0 as usize].kind;
        if let crate::FuncKind::Method { mutates: true, .. } = kind
            && let Err((msg, help)) = self.changeable(recv, func)
        {
            let n = self.method_name(func);
            let msg = format!("`{n}` is a `mut fun`: {msg}");
            match help {
                Some(h) => self.error_help(range, msg, h),
                None => self.error(range, msg),
            }
        }
        let receiver = if matches!(kind, crate::FuncKind::Static { .. }) { None } else { Some(recv) };
        let (lambda, var) = match given {
            Given::Args(args) => return self.finish_call(func, receiver, args, range, Expect::Infer),
            Given::Block(lambda, var) => (lambda, var),
        };
        self.with_copies(func, receiver, range, |ck| ck.block_call(owner, func, receiver, lambda, var, range))
    }

    /// The call of `x.call(method) { param -> value }`, whose arguments are
    /// held to what the method asks as written ones are.
    fn block_call(
        &mut self,
        owner: Ty,
        func: FuncId,
        receiver: Option<ExprId>,
        lambda: &SyntaxNode,
        var: &str,
        range: TextRange,
    ) -> ExprId {
        let kind = self.cx.hir.funcs[func.0 as usize].kind;
        let receiver = receiver.map(|r| self.receiver_for(func, r));
        let mut args = self.block_args(owner, func, lambda, var);
        if self.at_run_time() {
            self.test_parts_of(func, &mut args);
        }
        self.hold_arguments(func, receiver, &args);
        let after = self.ensured_by_caller(func);
        let mut held = Vec::new();
        if after || self.has_clause(func, false) {
            held = self.pledge(func, receiver, &mut args, &super::Infer::new(&[]), range);
        }
        let ret = self.cx.hir.funcs[func.0 as usize].ret;
        let ret = self.in_method(owner, func, ret);
        let targs = match kind {
            crate::FuncKind::Method { adt, .. } => self.cx.hir.ancestor(owner, adt),
            _ => Some(owner),
        };
        let targs = targs.and_then(|t| self.cx.hir.adt_of(t)).map(|(_, a)| a.to_vec()).unwrap_or_default();
        let call = self.alloc(ExprKind::Call { func, receiver, args, defaults: Vec::new(), targs }, ret, range);
        if after { self.checked_after(func, held, call) } else { call }
    }

    /// The receiver of a reflective call on an enum value, checked to be
    /// of the enum the variant was listed from.
    fn enum_receiver(&mut self, base: &SyntaxNode, owner: Ty) -> Option<ExprId> {
        let recv = self.expr(base, Expect::Hint(owner));
        let rt = self.ty(recv);
        if rt == Ty::Error {
            return None;
        }
        if rt != owner {
            let (o, r) = (self.show(owner), self.show(rt));
            self.error_help(
                self.range(recv),
                format!("this variant belongs to `{o}`, and this is {}", super::a(&r)),
                "ask about a variant of the type it was listed from",
            );
            return None;
        }
        Some(recv)
    }

    /// `x.isVariant(v)`: whether the enum value `x` is the variant `v`.
    fn reflect_is_variant(
        &mut self,
        base: &SyntaxNode,
        owner: Ty,
        adt: AdtId,
        variant: usize,
        range: TextRange,
    ) -> ExprId {
        let Some(recv) = self.enum_receiver(base, owner) else { return self.error_expr(range) };
        let pat = self.alloc_pat(PatKind::Variant { adt, variant, fields: Vec::new() }, owner, range);
        self.alloc(ExprKind::Matches { value: recv, pat }, Ty::Bool, range)
    }

    /// `x.get(field)` for a field of a variant: the field of `x`, which
    /// must be that variant (ask first with `x.isVariant(v)`); it fails
    /// otherwise.
    fn reflect_variant_field(
        &mut self,
        base: &SyntaxNode,
        owner: Ty,
        adt: AdtId,
        variant: usize,
        index: usize,
        range: TextRange,
    ) -> ExprId {
        let Some(recv) = self.enum_receiver(base, owner) else { return self.error_expr(range) };
        let ty = self.variant_field_ty(owner, adt, variant, index);
        let local = self.temp(ty);
        let bind = self.alloc_pat(PatKind::Bind(local), ty, range);
        let pat = self.alloc_pat(PatKind::Variant { adt, variant, fields: vec![(index, bind)] }, owner, range);
        let read = self.alloc(ExprKind::Local(local), ty, range);
        let mut arms = vec![crate::Arm { pat: Some(pat), guard: None, body: read }];
        if self.cx.hir.adts[adt.0 as usize].variants.len() > 1 {
            let vname = self.cx.hir.adts[adt.0 as usize].variants[variant].name.clone();
            let msg =
                self.alloc(ExprKind::Lit(Lit::Str(format!("the value is not the variant `{vname}`"))), Ty::Str, range);
            let fail = self.alloc(ExprKind::Builtin(crate::Builtin::Fail, vec![msg]), Ty::Never, range);
            let wild = self.alloc_pat(PatKind::Wild, owner, range);
            arms.push(crate::Arm { pat: Some(wild), guard: None, body: fail });
        }
        self.alloc(ExprKind::Match { scrutinee: Some(recv), arms }, ty, range)
    }

    /// `v.construct { field -> value }` for a variant `v`: the variant
    /// with each field given the value of the block, unrolled like
    /// `comptime for`.
    fn reflect_construct_variant(
        &mut self,
        owner: Ty,
        adt: AdtId,
        variant: usize,
        lambda: &SyntaxNode,
        range: TextRange,
    ) -> ExprId {
        let written: Vec<SyntaxNode> = child(lambda, LAMBDA_PARAMS)
            .map(|ps| ps.children().filter(|n| n.kind() == LAMBDA_PARAM).collect())
            .unwrap_or_default();
        let var = match written.as_slice() {
            [p] => p.text().to_string(),
            _ => {
                self.error_help(
                    lambda.text_range(),
                    "the block of `construct` names the field it gives a value for",
                    "write `variant.construct { field -> value }`",
                );
                return self.error_expr(range);
            }
        };
        let n = self.cx.hir.adts[adt.0 as usize].variants[variant].fields.len();
        let mut fields = Vec::new();
        for index in 0..n {
            let ty = self.variant_field_ty(owner, adt, variant, index);
            self.metas.push((var.clone(), Meta::VariantField { owner, adt, variant, index }));
            self.cx.meta_types.push((var.clone(), ty, true));
            let e = self.block(lambda, Expect::Ty(ty));
            self.cx.meta_types.pop();
            self.metas.pop();
            fields.push((index, e));
        }
        // As `T.construct`: all are computed before any is checked.
        let asks: Vec<Within> =
            self.cx.hir.adts[adt.0 as usize].variants[variant].fields.iter().map(|f| f.whole()).collect();
        let mut stmts = Vec::new();
        if asks.iter().any(|w| !w.is_none()) && super::enforce::function(self.cx, "__unmet").is_some() {
            let mut parts = Vec::new();
            for (index, e) in &mut fields {
                let ty = self.ty(*e);
                let local = self.temp(ty);
                stmts.push(Stmt::Let { local, init: Some(*e) });
                if !asks[*index].is_none() {
                    let whole = asks[*index].clone();
                    let field = self.cx.hir.adts[adt.0 as usize].variants[variant].fields[*index].name.clone();
                    let part = self.variant_part(adt, field);
                    parts.push(super::unmet::HeldPart { part, whole, local, ty });
                }
                *e = self.alloc(ExprKind::Local(local), ty, range);
                self.trusted.insert(*e);
            }
            stmts.extend(self.settle(parts, owner, &[], range));
        }
        let made = self.alloc(ExprKind::Variant { adt, variant, fields }, owner, range);
        self.hold_constructed(made);
        if stmts.is_empty() {
            return made;
        }
        self.alloc(ExprKind::Block { stmts, tail: Some(made) }, owner, range)
    }

    /// `T.construct(args...)`, a typed call of `T`'s constructor, and
    /// `T.construct { field -> value }`, which gives each parameter of the
    /// constructor the value of the block for its field: the block is
    /// unrolled like `comptime for`, so `?` and `return` in it leave the
    /// function, and each value is checked against its field's type.
    /// Either way the constructor runs, with its `init` blocks and guards.
    /// `None` when the call is not one of them.
    pub(super) fn reflect_construct(
        &mut self,
        callee: &SyntaxNode,
        args: &[ast::Arg],
        trailing: Option<&SyntaxNode>,
        range: TextRange,
        expect: Expect,
    ) -> Option<ExprId> {
        let name_node = child(callee, NAME_REF)?;
        if name_node.text() != "construct" {
            return None;
        }
        let base = callee.children().next()?;
        let meta = self.meta_of(&base)?;
        if let Meta::Variant { owner, adt, index } = meta {
            self.explicit_targs = None;
            let Some(lambda) = trailing.filter(|_| args.is_empty()) else {
                self.error_help(
                    range,
                    "a variant is built from a block for each field",
                    "write `variant.construct { field -> value }`",
                );
                return Some(self.error_expr(range));
            };
            return Some(self.reflect_construct_variant(owner, adt, index, lambda, range));
        }
        let Meta::Type(t) = meta else { return None };
        self.explicit_targs = None;
        let Some((adt, targs)) = self.cx.hir.adt_of(t).map(|(a, x)| (a, x.to_vec())) else {
            let shown = self.show(t);
            self.error(range, format!("`{shown}` has no constructor to call"));
            return Some(self.error_expr(range));
        };
        let def = self.cx.hir.adts[adt.0 as usize].clone();
        if def.kind == AdtKind::Enum {
            let shown = self.show(t);
            self.error_help(
                range,
                format!("`{shown}` has no constructor to call"),
                "`construct` makes a value or a class",
            );
            return Some(self.error_expr(range));
        }
        if self.cx.read_only.contains(&adt) && self.reflect_site().adt != Some(adt) && !self.at_run_time() {
            self.error_help(
                range,
                format!("`{}` is `pub(read)`, so only `{}` itself can make one", def.name, def.name),
                "use one of its static functions",
            );
            return Some(self.error_expr(range));
        }
        let Some(lambda) = trailing else {
            // The arguments as written, as in a call of the type's name.
            if !targs.is_empty() {
                self.explicit_targs = Some((targs, name_node.text_range()));
            }
            let e = self.finish_call(def.ctor, None, args, range, expect);
            self.explicit_targs = None;
            return Some(e);
        };
        if !args.is_empty() {
            self.error_help(
                range,
                "`construct` takes either the arguments or a block for each field, not both",
                "write `T.construct { field -> value }`",
            );
            return Some(self.error_expr(range));
        }
        let written: Vec<SyntaxNode> = child(lambda, LAMBDA_PARAMS)
            .map(|ps| ps.children().filter(|n| n.kind() == LAMBDA_PARAM).collect())
            .unwrap_or_default();
        let var = match written.as_slice() {
            [p] => p.text().to_string(),
            _ => {
                self.error_help(
                    lambda.text_range(),
                    "the block of `construct` names the field it gives a value for",
                    "write `T.construct { field -> value }`",
                );
                return Some(self.error_expr(range));
            }
        };
        let subst = self.cx.hir.adt_subst(t);
        let params = self.cx.hir.funcs[def.ctor.0 as usize].params.clone();
        let mut call_args = Vec::new();
        for (k, p) in params.iter().enumerate() {
            let field = def.fields.iter().position(|f| f.name == p.name);
            let ty = self.cx.hir.subst(p.ty, &subst);
            // What makes a value while the program runs asks for each
            // parameter, a field or not.
            let m = match field {
                _ if self.at_run_time() => Meta::Param { owner: t, func: def.ctor, index: k },
                Some(index) => Meta::Field { owner: t, adt, index },
                None => {
                    self.error_help(
                    range,
                    format!(
                        "`construct` asks for the value of each field, but the constructor of `{}` takes `{}`, which is not a field",
                        def.name, p.name
                    ),
                    format!("give the constructor's arguments instead, `T.construct(...)`, or make `{}` a field", p.name),
                );
                    return Some(self.error_expr(range));
                }
            };
            self.metas.push((var.clone(), m));
            self.cx.meta_types.push((var.clone(), ty, true));
            let e = self.block(lambda, Expect::Ty(ty));
            self.cx.meta_types.pop();
            self.metas.pop();
            call_args.push((k, e));
        }
        // Every value is computed before any is checked, so that a decoder
        // tells all that is broken (32.2).
        let mut stmts = Vec::new();
        if self.asks_parts(def.ctor) && super::enforce::function(self.cx, "__unmet").is_some() {
            let mut held = Vec::new();
            for (k, e) in &mut call_args {
                let ty = self.ty(*e);
                let local = self.temp(ty);
                stmts.push(Stmt::Let { local, init: Some(*e) });
                held.push((*k, local, ty));
                *e = self.alloc(ExprKind::Local(local), ty, range);
                self.trusted.insert(*e);
            }
            stmts.extend(self.settle_parts(def.ctor, t, &held, range));
        } else if self.at_run_time() {
            // No decoder is in the program, and what is inside the values
            // is tested all the same.
            self.test_parts_of(def.ctor, &mut call_args);
        }
        let call = ExprKind::Call { func: def.ctor, receiver: None, args: call_args, defaults: Vec::new(), targs };
        let call = self.alloc(call, t, range);
        self.hold_constructed(call);
        if stmts.is_empty() {
            return Some(call);
        }
        Some(self.alloc(ExprKind::Block { stmts, tail: Some(call) }, t, range))
    }

    /// `f.__told(v)`: tells the decoder whether `v` breaks the condition
    /// of the type of the field `f`, or a value inside it that of its own
    /// (32.2).
    fn reflect_told(
        &mut self,
        part: super::unmet::Part,
        whole: crate::within::Within,
        args: &[ast::Arg],
        range: TextRange,
    ) -> ExprId {
        let Some(value) = args.first().and_then(|a| a.expr()) else { return self.error_expr(range) };
        let value = self.expr(&value, Expect::Infer);
        let ty = self.ty(value);
        let local = self.temp(ty);
        let mut stmts = vec![Stmt::Let { local, init: Some(value) }];
        if let Some(c) = whole.own.filter(|_| ty != Ty::Error) {
            let cond = self.cx.hir.conds[c as usize].clone();
            let test = self.test_of(local, ty, &cond, range);
            stmts.extend(self.note_unmet(&part, (local, ty), test, c, range));
        }
        if !whole.parts.is_empty() && ty != Ty::Error {
            stmts.extend(self.each_noted(&part, local, ty, &whole.without_own(), range));
        }
        self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range)
    }

    /// Whether `t` implements the trait that the type argument of
    /// `T.implements<Show>()` names. A generic trait without its arguments,
    /// `T.implements<Source>()`, is one implemented with any.
    fn reflect_implements(&mut self, t: Ty, call: &SyntaxNode, range: TextRange) -> Option<bool> {
        let node = child(call, TYPE_ARGS).and_then(|ta| ta.children().find(|n| n.kind() == PATH_TYPE));
        let Some(node) = node else {
            self.error_help(
                range,
                "`implements` needs the trait",
                "write it as a type argument: `T.implements<Show>()`",
            );
            return None;
        };
        if child(&node, TYPE_ARGS).is_none() {
            let name = node.text().to_string();
            match self.cx.lookup(self.file, &name) {
                Some(Item::Trait(tr)) if self.cx.hir.trait_def(tr).generics.is_empty() => {
                    return Some(self.implements(t, &TraitRef { trait_: tr, args: Vec::new() }));
                }
                Some(Item::Trait(tr)) => {
                    return Some(!self.implemented_as(t, tr).is_empty());
                }
                _ if name.contains('.') => {}
                _ => {
                    self.error(range, format!("`{name}` is not a trait"));
                    return None;
                }
            }
        }
        let tr = self.cx.resolve_trait_ref(self.file, &node, self.self_adt)?;
        Some(self.implements(t, &tr) || self.implemented_as(t, tr.trait_).contains(&tr.args))
    }

    /// The arguments of each implementation of the trait `tr` by `t`.
    fn implemented_as(&mut self, t: Ty, tr: crate::TraitId) -> Vec<Vec<Ty>> {
        let mut found: Vec<Vec<Ty>> = self.trait_args(t, tr).into_iter().collect();
        if let Some((adt, _)) = self.cx.hir.adt_of(t) {
            let s = self.cx.hir.adt_subst(t);
            for i in self.cx.hir.adts[adt.0 as usize].impls.clone() {
                if i.trait_ref.trait_ == tr {
                    found.push(i.trait_ref.args.iter().map(|a| self.cx.hir.subst(*a, &s)).collect());
                }
            }
        }
        found
    }

    /// `comptime for x in T.fields { ... }`: the body, once for each.
    pub(super) fn comptime_for(&mut self, node: &SyntaxNode, range: TextRange) -> ExprId {
        let parts: Vec<SyntaxNode> = node.children().collect();
        let name = parts.iter().find(|n| n.kind() == BIND_PAT).map(|n| n.text().to_string());
        let list = parts.iter().find(|n| !matches!(n.kind(), BIND_PAT | BLOCK));
        let body = parts.iter().find(|n| n.kind() == BLOCK);
        let (Some(name), Some(list), Some(body)) = (name, list, body) else {
            self.error_help(
                range,
                "`comptime for` gives each thing one name",
                "write `comptime for f in T.fields { ... }`",
            );
            return self.error_expr(range);
        };
        let Some(items) = self.meta_list(list) else {
            self.error_help(
                list.text_range(),
                "`comptime for` goes over what reflection lists",
                "use `T.fields`, `T.constructor`, `T.methods`, `T.variants`, `T.traits`, `T.typeArgs` or `T.annotations` of a type parameter; a list known only at run time needs a plain `for`",
            );
            return self.error_expr(range);
        };
        // With a `break` or `continue` in it, it is a loop of one turn
        // around one for each item, which they leave.
        let jumps = body.descendants().any(|n| matches!(n.kind(), BREAK_EXPR | CONTINUE_EXPR));
        if jumps {
            self.read_label(node);
            let label = self.loop_label.take();
            self.loops.push(Loop { has_break: false, label, unrolled: true });
        }
        let mut stmts = Vec::new();
        let known = self.cx.meta_types.len();
        for m in items {
            self.metas.push((name.clone(), m));
            let named = match m {
                Meta::Type(t) => (name.clone(), t, false),
                Meta::Field { owner, adt, index } => {
                    self.cx.meta_types.push((format!("{name}.index"), Ty::Size(index as u32), false));
                    (name.clone(), self.reflected_field_ty(owner, adt, index), true)
                }
                Meta::Place { owner, adt, index, place } => {
                    // `f<p.index, p.place>()` gives the place's numbers.
                    self.cx.meta_types.push((format!("{name}.index"), Ty::Size(index as u32), false));
                    self.cx.meta_types.push((format!("{name}.place"), Ty::Size(place), false));
                    let position = crate::annotations::place_path(place).last().copied().unwrap_or(0);
                    self.cx.meta_types.push((format!("{name}.position"), Ty::Size(position as u32), false));
                    (name.clone(), self.place_ty(owner, adt, index, place), true)
                }
                // A variant names no type.
                Meta::Variant { .. } => (name.clone(), Ty::Error, true),
                Meta::VariantField { owner, adt, variant, index } => {
                    (name.clone(), self.variant_field_ty(owner, adt, variant, index), true)
                }
                Meta::Param { owner, func, index } => (name.clone(), self.param_ty(owner, func, index), true),
                // `m.returnType` is a type, and the method itself is none.
                Meta::Method { owner, func } => {
                    let ret = self.cx.hir.funcs[func.0 as usize].ret;
                    let ret = self.in_method(owner, func, ret);
                    self.cx.meta_types.push((format!("{name}.returnType"), ret, false));
                    (name.clone(), Ty::Error, true)
                }
                // A trait names no type.
                Meta::Trait { .. }
                | Meta::Rule { .. }
                | Meta::Annotation { .. }
                | Meta::Body { .. }
                | Meta::Package { .. } => (name.clone(), Ty::Error, true),
                Meta::Code(code) => (name.clone(), self.code_ty(code), true),
                Meta::Constant { func } => (name.clone(), self.cx.hir.funcs[func.0 as usize].ret, true),
            };
            self.cx.meta_types.push(named);
            if jumps {
                self.loops.push(Loop { has_break: false, label: None, unrolled: true });
            }
            let mut e = self.block(body, Expect::Discard);
            if jumps {
                e = self.one_turn(vec![Stmt::Expr(e)], range);
            }
            self.cx.meta_types.truncate(known);
            self.metas.pop();
            stmts.push(Stmt::Expr(e));
            // Always left here, as by the `break` of the branch that a
            // `comptime if` takes: the items after this one are not for it.
            if jumps && self.ty(e) == Ty::Never && self.loops.last().is_some_and(|l| l.has_break) {
                break;
            }
        }
        if jumps {
            return self.one_turn(stmts, range);
        }
        let diverges = stmts.iter().any(|s| matches!(s, Stmt::Expr(e) if self.ty(*e) == Ty::Never));
        self.alloc(ExprKind::Block { stmts, tail: None }, if diverges { Ty::Never } else { Ty::Unit }, range)
    }

    /// The innermost open loop, whose one turn is `stmts`.
    fn one_turn(&mut self, mut stmts: Vec<Stmt>, range: TextRange) -> ExprId {
        let left = self.loops.pop().expect("an open loop").has_break;
        let diverges = stmts.iter().any(|s| matches!(s, Stmt::Expr(e) if self.ty(*e) == Ty::Never));
        if !diverges {
            let end = self.alloc(ExprKind::Break(0), Ty::Never, range);
            stmts.push(Stmt::Expr(end));
        }
        let ends = left || !diverges;
        let body = self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Never, range);
        let cond = self.alloc(ExprKind::Lit(Lit::Bool(true)), Ty::Bool, range);
        self.alloc(ExprKind::While { cond, body }, if ends { Ty::Unit } else { Ty::Never }, range)
    }

    /// `comptime if cond { ... } else { ... }`: only the branch taken is
    /// checked, so the other may use what this type does not have.
    pub(super) fn comptime_if(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let parts: Vec<SyntaxNode> = node.children().collect();
        let Some(cond_node) = parts.first() else { return self.error_expr(range) };
        let outer = std::mem::replace(&mut self.scopes.barrier, self.scopes.frames.len());
        let cond = self.expr(cond_node, Expect::Ty(Ty::Bool));
        self.scopes.barrier = outer;
        self.body.comptime_conds.push(cond);
        let Some(then_node) = parts.get(1).filter(|n| n.kind() != ELSE_BRANCH) else {
            return self.error_expr(range);
        };
        let else_node = parts.iter().find(|n| n.kind() == ELSE_BRANCH).and_then(|e| e.children().next());
        let Some(taken) = self.compile_time_bool(cond) else { return self.error_expr(range) };
        let chosen = if taken { Some(then_node.clone()) } else { else_node.clone() };
        match chosen {
            Some(n) if n.kind() == IF_EXPR => self.comptime_if(&n, expect),
            Some(n) => {
                if else_node.is_none()
                    && let Expect::Ty(want) = expect
                    && want != Ty::Unit
                    && want != Ty::Error
                {
                    self.error_help(
                        range,
                        format!("an `if` without `else` has no value, and a `{}` is expected here", self.show(want)),
                        "add an `else` branch",
                    );
                }
                let inner = if else_node.is_none() { Expect::Discard } else { expect };
                let e = self.branch(&n, &[], inner);
                if else_node.is_none() && self.ty(e) != Ty::Never {
                    return self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(e)], tail: None }, Ty::Unit, range);
                }
                e
            }
            None => self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range),
        }
    }

    /// The text of a string expression, computed now; `None` when it
    /// cannot be, such as text read from a variable.
    pub(super) fn compile_time_text(&mut self, e: ExprId) -> Option<String> {
        if self.ty(e) != Ty::Str {
            return None;
        }
        let mut seen = std::collections::HashSet::new();
        let mut work: Vec<FuncId> = self.calls_in(&self.body);
        while let Some(f) = work.pop() {
            if !seen.insert(f) || f == self.func {
                continue;
            }
            ensure_body(self.cx, f);
            if let Some(b) = self.cx.hir.funcs[f.0 as usize].body.as_ref() {
                work.extend(self.calls_in(b));
            }
        }
        let is_const: Vec<bool> =
            self.cx.sources.iter().map(|s| matches!(s, crate::collect::Source::Const { .. })).collect();
        let func = self.func;
        self.cx.hir.funcs[func.0 as usize].body = Some(self.body.clone());
        let hir = &mut self.cx.hir;
        let result = std::thread::scope(|s| {
            std::thread::Builder::new()
                .name("dovy-comptime-text".into())
                .stack_size(crate::comptime::STACK_SIZE)
                .spawn_scoped(s, move || {
                    let mut it =
                        Interp::new(hir, Box::new(move |f| is_const.get(f.0 as usize).copied().unwrap_or(false)));
                    match it.eval_in(func, e) {
                        Ok(V::Str(t)) => Some(t.to_string()),
                        _ => None,
                    }
                })
                .expect("the compile-time interpreter's thread starts")
                .join()
        });
        self.cx.hir.funcs[func.0 as usize].body = None;
        match result {
            Ok(r) => r,
            Err(panic) => std::panic::resume_unwind(panic),
        }
    }

    /// In an annotation's check (13.9), a parameter of the annotation
    /// reads the argument of the use being checked: the function that
    /// computes it.
    pub(super) fn check_arg(&self, name: &str) -> Option<FuncId> {
        let x = self.cx.reflect.expansions.get(&self.func)?;
        if !self.cx.check_templates.contains(&x.template) {
            return None;
        }
        let on = match x.bindings.first()?.1 {
            Ty::Size(n) => crate::Annotated::Func(FuncId(n)),
            t => crate::Annotated::Adt(self.cx.hir.adt_of(t)?.0),
        };
        self.cx.check_args.get(&(x.template, on))?.iter().find(|(n, _)| n == name).map(|(_, f)| *f)
    }

    /// The value of a condition, computed now.
    fn compile_time_bool(&mut self, cond: ExprId) -> Option<bool> {
        if self.ty(cond) == Ty::Error {
            return None;
        }
        if let ExprKind::Lit(Lit::Bool(b)) = self.kind(cond) {
            return Some(*b);
        }
        // What the condition calls must be checked before it can run.
        let mut seen = std::collections::HashSet::new();
        let mut work: Vec<FuncId> = self.calls_in(&self.body);
        while let Some(f) = work.pop() {
            if !seen.insert(f) || f == self.func {
                continue;
            }
            ensure_body(self.cx, f);
            if let Some(b) = self.cx.hir.funcs[f.0 as usize].body.as_ref() {
                work.extend(self.calls_in(b));
            }
        }
        let is_const: Vec<bool> =
            self.cx.sources.iter().map(|s| matches!(s, crate::collect::Source::Const { .. })).collect();
        let func = self.func;
        self.cx.hir.funcs[func.0 as usize].body = Some(self.body.clone());
        let hir = &mut self.cx.hir;
        let result = std::thread::scope(|s| {
            std::thread::Builder::new()
                .name("dovy-comptime-if".into())
                .stack_size(crate::comptime::STACK_SIZE)
                .spawn_scoped(s, move || {
                    let mut it =
                        Interp::new(hir, Box::new(move |f| is_const.get(f.0 as usize).copied().unwrap_or(false)));
                    match it.eval_in(func, cond) {
                        Ok(V::Bool(b)) => Ok(Some(b)),
                        Ok(_) => Ok(None),
                        Err(e) => Err(e),
                    }
                })
                .expect("the compile-time interpreter's thread starts")
                .join()
        });
        self.cx.hir.funcs[func.0 as usize].body = None;
        let result = match result {
            Ok(r) => r,
            Err(panic) => std::panic::resume_unwind(panic),
        };
        match result {
            Ok(b) => b,
            // What it reads has an error of its own, already told.
            Err(e) if e.message.contains(crate::comptime::ERROR_READ) => None,
            Err(e) => {
                let r = self.range(cond);
                self.error_help(
                    r,
                    format!("the condition of `comptime if` cannot be computed at compile time: {}", e.message),
                    "it may use reflection (`T.kind`, `field.name`), constants and functions without effects",
                );
                None
            }
        }
    }

    /// The value of the constant `name` (its function `f`), computed now,
    /// as a pattern matching a `ty` (8.2): a number, character, `Bool` or
    /// string of that type.
    pub(super) fn const_pattern(&mut self, f: FuncId, name: &str, ty: Ty, range: TextRange) -> Option<Lit> {
        if f == self.func {
            self.error(range, format!("the constant `{name}` cannot be a pattern in its own value"));
            return None;
        }
        // The constant and what it calls must be checked before it runs.
        let mut seen = std::collections::HashSet::new();
        let mut work = vec![f];
        while let Some(g) = work.pop() {
            if !seen.insert(g) || g == self.func {
                continue;
            }
            ensure_body(self.cx, g);
            if let Some(b) = self.cx.hir.funcs[g.0 as usize].body.as_ref() {
                work.extend(self.calls_in(b));
            }
        }
        let cty = self.cx.hir.funcs[f.0 as usize].ret;
        if cty == Ty::Error || ty == Ty::Error {
            return None;
        }
        if !super::fits(cty, ty) {
            let (g, w) = (self.show(cty), self.show(ty));
            self.error(
                range,
                format!(
                    "the constant `{name}` is {}, but the value matched is {}",
                    super::a(g.as_str()),
                    super::a(w.as_str())
                ),
            );
            return None;
        }
        let root = self.cx.hir.funcs[f.0 as usize].body.as_ref().and_then(|b| b.root)?;
        let is_const: Vec<bool> =
            self.cx.sources.iter().map(|s| matches!(s, crate::collect::Source::Const { .. })).collect();
        let hir = &mut self.cx.hir;
        let result = std::thread::scope(|s| {
            std::thread::Builder::new()
                .name("dovy-const-pattern".into())
                .stack_size(crate::comptime::STACK_SIZE)
                .spawn_scoped(s, move || {
                    let mut it =
                        Interp::new(hir, Box::new(move |f| is_const.get(f.0 as usize).copied().unwrap_or(false)));
                    it.eval_in(f, root).map(|v| match v {
                        V::Int(i, _) => Some(Lit::Int(i)),
                        V::Float(x, _) => Some(Lit::Float(x)),
                        V::Bool(b) => Some(Lit::Bool(b)),
                        V::Char(c) => Some(Lit::Char(c)),
                        V::Str(s) => Some(Lit::Str(s.to_string())),
                        _ => None,
                    })
                })
                .expect("the compile-time interpreter's thread starts")
                .join()
        });
        let result = match result {
            Ok(r) => r,
            Err(panic) => std::panic::resume_unwind(panic),
        };
        match result {
            Ok(Some(lit)) => Some(lit),
            Ok(None) => {
                self.error_help(
                    range,
                    format!(
                        "the constant `{name}` is not a number, character, `Bool` or string, so it cannot be a pattern"
                    ),
                    format!("match on its fields, or compare in a guard: `x if x == {name} ->`"),
                );
                None
            }
            Err(e) => {
                self.error(range, format!("the constant `{name}` cannot be computed at compile time: {}", e.message));
                None
            }
        }
    }

    fn calls_in(&self, body: &crate::Body) -> Vec<FuncId> {
        body.exprs
            .iter()
            .filter_map(|e| match &e.kind {
                ExprKind::Call { func, .. } => Some(*func),
                _ => None,
            })
            .collect()
    }

    /// The expansion of reflective `func` for `targs`, checked; `None`
    /// when `func` is not reflective or an error was reported.
    pub(super) fn expand(&mut self, func: FuncId, targs: &[Ty], range: TextRange) -> Option<Option<FuncId>> {
        if !self.cx.reflect.is_template(func) {
            return None;
        }
        let def = &self.cx.hir.funcs[func.0 as usize];
        let fname = def.name.clone();
        if targs.contains(&Ty::Error) {
            return Some(None);
        }
        // A check of an annotation never runs: a generic type is checked
        // with its parameters standing for themselves.
        let check = self.cx.check_templates.contains(&func);
        if !check && targs.iter().any(|t| self.cx.hir.has_params(*t)) {
            self.error_help(
                range,
                format!("`{fname}` is expanded for each type it is called with, and here the type is not known yet"),
                "call it from a function without type parameters, or from another reflective function",
            );
            return Some(None);
        }
        // `test.reflect` reaches what its test does, all the way down (13.5).
        let site = if self.for_test_reflect() { self.reflect_site() } else { self.site_here() };
        let key = (func, targs.to_vec(), site);
        if let Some(&x) = self.cx.reflect.made.get(&key) {
            return Some(self.report_failed(x, &fname, targs, range));
        }
        let (id, mut kept) = match specialize(self.cx, func, targs, site) {
            Ok((id, kept)) => (id, kept),
            Err((message, help)) => {
                self.error_help(range, message, help);
                return Some(None);
            }
        };
        // `<name>ScriptApi(impl)` (31.3) keeps `impl` in functions scripts
        // call from any fiber: an implementation that cannot be shared is
        // said at the call, not inside the generated code.
        let unshared = |d: &crate::Diagnostic| d.message.starts_with("a `shared` function can capture only");
        let script_api =
            fname.ends_with("ScriptApi") && kept.iter().any(unshared) && !self.cx.reflect.is_expansion(self.func);
        if script_api {
            kept.retain(|d| !unshared(d));
        }
        let prelude = self.cx.hir.prelude_file;
        // The prelude is not the program's to read: what one of its functions
        // says of these types is said at the call.
        if self.file != prelude
            && let Some(d) = kept.iter().find(|d| d.file == prelude).cloned()
        {
            kept.retain(|d| d.file != prelude);
            if let Some(x) = self.cx.reflect.expansions.get_mut(&id) {
                x.refused = Some((d.message, d.help));
            }
        }
        if self.cx.in_generated_body {
            self.cx.held_diags.extend(kept);
        } else {
            self.cx.diags.extend(kept);
        }
        if script_api {
            let t = targs.first().map(|t| self.show(*t)).unwrap_or_default();
            self.error_help(
                range,
                format!("`{fname}` needs an implementation that can be shared, and `{t}` cannot: scripts call it from any fiber"),
                "make it a `shared class`, or a `value`",
            );
            return None;
        }
        Some(self.report_failed(id, &fname, targs, range))
    }

    /// Whether a call of `func` keeps it, and finds the expansion by the
    /// type of a value: every reflective member of a trait, and a method
    /// that may be found when the program runs. One of a type without type
    /// parameters is expanded at a call that names it, as a function.
    pub(super) fn found_late(&self, func: FuncId) -> bool {
        self.cx.reflect.late.contains(&func)
            && match self.cx.hir.funcs[func.0 as usize].kind {
                crate::FuncKind::Method { adt, .. } | crate::FuncKind::Static { adt } => {
                    !self.cx.hir.adts[adt.0 as usize].generics.is_empty()
                }
                _ => true,
            }
    }

    /// Make the expansion that a call of the member `func` for `targs`
    /// runs, when the types are known here and no subclass may replace it;
    /// `late::expand_late` makes the others. False when it has errors.
    pub(super) fn expand_member(&mut self, func: FuncId, targs: &[Ty], range: TextRange) -> bool {
        if targs.contains(&Ty::Error) {
            return false;
        }
        if targs.iter().any(|t| self.cx.hir.has_params(*t)) {
            return true;
        }
        let (f, t) = late::member_for(self.cx, func, targs.to_vec());
        let Some((x, _)) = late::late_expansion(self.cx, f, &t) else { return true };
        let name = self.cx.hir.funcs[f.0 as usize].name.clone();
        self.report_failed(x, &name, &t, range).is_some()
    }

    fn report_failed(&mut self, x: FuncId, fname: &str, targs: &[Ty], range: TextRange) -> Option<FuncId> {
        if !self.cx.reflect.expansions.get(&x).is_some_and(|e| e.failed) {
            return Some(x);
        }
        // The call may be left without a word of it, and another edit may
        // repair the expansion: this body is checked again next time.
        self.cx.incr.unsettled.insert(self.func);
        let prelude = self.cx.hir.prelude_file;
        if self.file != prelude
            && let Some((message, help)) = self.cx.reflect.expansions.get(&x).and_then(|e| e.refused.clone())
        {
            match help {
                Some(h) => self.error_help(range, message, h),
                None => self.error(range, message),
            }
            return None;
        }
        // Inside another expansion, the outermost call says it. A check the
        // compiler wrote is not the program's to read.
        if self.cx.reflect.is_expansion(self.func) || fname.starts_with("__") {
            return None;
        }
        let shown = targs
            .iter()
            .map(|t| match t {
                Ty::Size(n) if self.cx.check_templates.contains(&self.cx.reflect.expansions[&x].template) => {
                    format!("`{}`", self.cx.hir.funcs[*n as usize].name)
                }
                _ => format!("`{}`", self.show(*t)),
            })
            .collect::<Vec<_>>()
            .join(", ");
        self.error_help(
            range,
            format!("`{fname}` does not compile for {shown}"),
            "its body, expanded for these types, has the errors reported with it",
        );
        None
    }
}

/// The expansion of the reflective function `func` for `targs`, new, and
/// checked for what is seen from `site`, with the errors in it; or why it
/// is not made, with what to do about it.
pub(super) fn specialize(
    cx: &mut Cx,
    func: FuncId,
    targs: &[Ty],
    site: Site,
) -> Result<(FuncId, Vec<crate::Diagnostic>), (String, String)> {
    let def = &cx.hir.funcs[func.0 as usize];
    let fname = def.name.clone();
    let key = (func, targs.to_vec(), site);
    let count = cx.reflect.expansions.values().filter(|x| x.template == func).count();
    if count >= EXPANSION_LIMIT || cx.reflect.nesting >= NESTING_LIMIT {
        return Err((
            format!("`{fname}` is expanded for too many types"),
            "a reflective function that calls itself with ever larger types never ends; stop the recursion with `comptime if`".into(),
        ));
    }
    let bindings: Vec<_> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
    let mut name = format!("{fname}<{}>", targs.iter().map(|t| cx.show(*t)).collect::<Vec<_>>().join(", "));
    // The same types, asked for where other members are visible.
    let twins = cx.reflect.made.keys().filter(|(f, t, _)| *f == func && t == targs).count();
    if twins > 0 {
        name = format!("{name}${twins}");
    }
    let mut spec = FuncDef {
        name,
        kind: def.kind,
        params: def.params.clone(),
        ret: def.ret,
        body: None,
        span: def.span,
        generics: Vec::new(),
    };
    if let crate::FuncKind::Extension { recv, getter } = spec.kind {
        spec.kind = crate::FuncKind::Extension { recv: cx.hir.subst(recv, &bindings), getter };
    }
    let mut defaults = Vec::new();
    for p in &mut spec.params {
        // A default whose type depends on the types, or that reads an
        // earlier parameter whose type does, is expanded with them.
        let reads = |d: FuncId| cx.hir.funcs[d.0 as usize].params.iter().any(|q| cx.hir.has_params(q.ty));
        let depends = cx.hir.has_params(p.ty) || p.default.is_some_and(reads);
        p.ty = cx.hir.subst(p.ty, &bindings);
        if let Some(d) = p.default.filter(|_| depends) {
            let mut own = cx.hir.funcs[d.0 as usize].clone();
            own.name = format!("{}.{}$default", spec.name, p.name);
            own.ret = p.ty;
            for q in &mut own.params {
                q.ty = cx.hir.subst(q.ty, &bindings);
            }
            own.generics = Vec::new();
            let made = cx.add_func(own, cx.sources[d.0 as usize].clone(), RetState::Known);
            let x = Expansion { template: d, bindings: bindings.clone(), site, failed: false, refused: None };
            cx.reflect.expansions.insert(made, x);
            p.default = Some(made);
            defaults.push(made);
        }
    }
    spec.ret = cx.hir.subst(spec.ret, &bindings);
    let source = cx.sources[func.0 as usize].clone();
    let id = cx.add_func(spec, source, RetState::Known);
    cx.reflect.made.insert(key, id);
    // The clauses of the function are those of each expansion (32.6).
    if let Some(mut all) = cx.hir.contracts.get(&func).cloned() {
        for n in all.iter_mut().flat_map(|c| &mut c.named) {
            n.ty = cx.hir.subst(n.ty, &bindings);
            if let crate::contracts::Asks::Is(t) = n.asks {
                n.asks = crate::contracts::Asks::Is(cx.hir.subst(t, &bindings));
            }
        }
        cx.hir.contracts.insert(id, all);
        if cx.hir.called.contains(&func) {
            cx.hir.called.insert(id);
        }
    }
    cx.reflect.expansions.insert(id, Expansion { template: func, bindings, site, failed: false, refused: None });
    let before = cx.diags.len();
    cx.reflect.nesting += 1;
    for d in defaults {
        ensure_body(cx, d);
    }
    ensure_body(cx, id);
    cx.reflect.nesting -= 1;
    if cx.diags.len() > before
        && let Some(x) = cx.reflect.expansions.get_mut(&id)
    {
        x.failed = true;
    }
    // The same mistake in the template, met by several expansions, is
    // reported once.
    let mut kept: Vec<crate::Diagnostic> = Vec::new();
    for d in cx.diags.split_off(before) {
        let same = |e: &crate::Diagnostic| e.file == d.file && e.range == d.range && e.message == d.message;
        if !cx.diags.iter().any(same) && !kept.iter().any(same) {
            kept.push(d);
        }
    }
    Ok((id, kept))
}
