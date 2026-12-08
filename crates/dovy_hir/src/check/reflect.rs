// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Compile-time reflection in a body (chapter 13.5): `T.name`, `T.kind`,
//! `T.fields`, `comptime for`, `comptime if`, `x.get(field)`, and the
//! expansion of a reflective function for the types of a call.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange, ast};

use super::{BodyCk, Expect, child, ensure_body};
use crate::collect::{Item, RetState, Vis};
use crate::comptime::{Interp, V};
use crate::reflect::{EXPANSION_LIMIT, Expansion, NESTING_LIMIT, Site};
use crate::{AdtId, AdtKind, ExprId, ExprKind, FuncDef, FuncId, Lit, Stmt, TraitRef, Ty};

/// Something that exists only while the compiler checks the program.
#[derive(Debug, Clone, Copy)]
pub(super) enum Meta {
    /// A type, bound to a type parameter: `T`.
    Type(Ty),
    /// A field of `owner`, from `T.fields`.
    Field { owner: Ty, adt: AdtId, index: usize },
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
                if matches!(t, Ty::Size(_)) {
                    return None;
                }
                Some(Meta::Type(t))
            }
            FIELD_EXPR => {
                // Only these members give meta-objects; checking the name
                // first keeps a long chain `a.b.c...` linear.
                let name = child(node, NAME_REF)?.text().to_string();
                if !matches!(name.as_str(), "inner" | "type") {
                    return None;
                }
                let base = node.children().next()?;
                match (self.meta_of(&base)?, name.as_str()) {
                    (Meta::Type(t), "inner") => self.inner_type(t).map(Meta::Type),
                    (Meta::Field { owner, adt, index }, "type") => {
                        Some(Meta::Type(self.reflected_field_ty(owner, adt, index)))
                    }
                    _ => None,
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

    fn reflected_field_ty(&mut self, owner: Ty, adt: AdtId, index: usize) -> Ty {
        let ty = self.field_ty(adt, index);
        let s = self.cx.hir.adt_subst(owner);
        self.cx.hir.subst(ty, &s)
    }

    /// The fields of `t` that reflection sees from `site`.
    fn reflected_fields(&mut self, t: Ty) -> Vec<Meta> {
        let Some((adt, _)) = self.cx.hir.adt_of(t) else { return Vec::new() };
        let def = &self.cx.hir.adts[adt.0 as usize];
        if def.kind == AdtKind::Enum {
            return Vec::new();
        }
        let site = self.reflect_site();
        let names: Vec<String> = def.fields.iter().map(|f| f.name.clone()).collect();
        names
            .iter()
            .enumerate()
            .filter(|(_, name)| self.reflection_sees(site, adt, name))
            .map(|(index, _)| Meta::Field { owner: t, adt, index })
            .collect()
    }

    fn reflection_sees(&self, site: Site, adt: AdtId, name: &str) -> bool {
        if site.adt == Some(adt) || (site.test && self.cx.pkgs.same_project(self.file, self.cx.adt_pkg[adt.0 as usize]))
        {
            return true;
        }
        match self.cx.member_vis[adt.0 as usize].get(name) {
            None | Some(Vis::Pub) | Some(Vis::PubRead) => true,
            Some(Vis::Internal) => self.cx.adt_pkg[adt.0 as usize] == site.pkg,
            Some(_) => false,
        }
    }

    /// `T.fields` and the like, which `comptime for` goes over.
    fn meta_list(&mut self, node: &SyntaxNode) -> Option<Vec<Meta>> {
        if node.kind() != FIELD_EXPR {
            return None;
        }
        let base = node.children().next()?;
        let name = child(node, NAME_REF)?.text().to_string();
        let Meta::Type(t) = self.meta_of(&base)? else { return None };
        match name.as_str() {
            "fields" => Some(self.reflected_fields(t)),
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
        let meta = self.meta_of(&base)?;
        if self.meta_of(node).is_some() || self.meta_list(node).is_some() {
            return Some(self.meta_as_value(node, range));
        }
        let e = match (meta, name.as_str()) {
            (Meta::Type(t), "name") => {
                let n = self.type_name(t, false);
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Type(t), "qualifiedName") => {
                let n = self.type_name(t, true);
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Type(t), "kind") => self.type_kind(t, range),
            (Meta::Field { adt, index, .. }, "name") => {
                let n = self.cx.hir.adts[adt.0 as usize].fields[index].name.clone();
                self.alloc(ExprKind::Lit(Lit::Str(n)), Ty::Str, range)
            }
            (Meta::Field { adt, index, .. }, "isVar") => {
                let def = &self.cx.hir.adts[adt.0 as usize];
                let var = def.kind == AdtKind::Class && def.fields[index].mutable;
                self.alloc(ExprKind::Lit(Lit::Bool(var)), Ty::Bool, range)
            }
            (Meta::Type(_), "constructor" | "variants" | "methods" | "traits" | "supertype")
            | (Meta::Field { .. }, "visibility" | "default" | "annotations") => {
                self.not_yet(name_node.text_range(), &format!("reflection's `{name}`"));
                self.error_expr(range)
            }
            (Meta::Type(t), _) => {
                let shown = self.show(t);
                self.error_help(
                    name_node.text_range(),
                    format!("a type has no `{name}` at compile time (here `{shown}`)"),
                    "a type gives `name`, `qualifiedName`, `kind`, `fields`, `typeArgs` and `inner`",
                );
                self.error_expr(range)
            }
            (Meta::Field { .. }, _) => {
                self.error_help(
                    name_node.text_range(),
                    format!("a field has no `{name}` at compile time"),
                    "a field gives `name`, `type` and `isVar`; read its value with `x.get(field)`",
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
                    let Some(tr) = self.named_trait(call, range) else { return Some(self.error_expr(range)) };
                    if !args.is_empty() {
                        self.error(range, "`implements` takes no arguments");
                    }
                    let yes = self.implements(t, &tr);
                    self.alloc(ExprKind::Lit(Lit::Bool(yes)), Ty::Bool, range)
                }
                (_, "annotation" | "construct") | (Meta::Field { .. }, "call") => {
                    self.not_yet(name_node.text_range(), &format!("reflection's `{name}`"));
                    self.error_expr(range)
                }
                _ => {
                    self.error(name_node.text_range(), format!("`{name}` cannot be called on what reflection gives"));
                    self.error_expr(range)
                }
            });
        }
        if !matches!(name.as_str(), "get" | "set") {
            return None;
        }
        let first = args.first().and_then(|a| a.expr())?;
        let Some(Meta::Field { owner, adt, index }) = self.meta_of(&first) else { return None };
        if name == "set" {
            self.not_yet(name_node.text_range(), "reflection's `set`");
            return Some(self.error_expr(range));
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
                format!("this field belongs to `{o}`, and this is {}", super::a(&format!("`{r}`"))),
                "read a field from the type it was listed from",
            );
            return Some(self.error_expr(range));
        }
        let ty = self.reflected_field_ty(owner, adt, index);
        Some(self.alloc(ExprKind::Field { base: recv, index }, ty, range))
    }

    fn named_trait(&mut self, call: &SyntaxNode, range: TextRange) -> Option<TraitRef> {
        let ta = child(call, TYPE_ARGS);
        let name =
            ta.as_ref().and_then(|ta| ta.children().find(|n| n.kind() == PATH_TYPE)).map(|n| n.text().to_string());
        let Some(name) = name else {
            self.error_help(
                range,
                "`implements` needs the trait",
                "write it as a type argument: `T.implements<Show>()`",
            );
            return None;
        };
        match self.cx.lookup(self.file, &name) {
            Some(Item::Trait(t)) if self.cx.hir.trait_def(t).generics.is_empty() => {
                Some(TraitRef { trait_: t, args: Vec::new() })
            }
            Some(Item::Trait(_)) => {
                self.not_yet(range, "`implements` with a generic trait");
                None
            }
            _ => {
                self.error(range, format!("`{name}` is not a trait"));
                None
            }
        }
    }

    /// `comptime for x in T.fields { ... }`: the body, once for each.
    pub(super) fn comptime_for(&mut self, node: &SyntaxNode, range: TextRange) -> ExprId {
        let parts: Vec<SyntaxNode> = node.children().collect();
        let name = parts.iter().find(|n| n.kind() == BIND_PAT).map(|n| n.text().to_string());
        let list = parts.iter().find(|n| !matches!(n.kind(), BIND_PAT | BLOCK));
        let body = parts.iter().find(|n| n.kind() == BLOCK);
        let (Some(name), Some(list), Some(body)) = (name, list, body) else {
            self.not_yet(range, "this form of `comptime for`");
            return self.error_expr(range);
        };
        let Some(items) = self.meta_list(list) else {
            self.error_help(
                list.text_range(),
                "`comptime for` goes over what reflection lists",
                "use `T.fields` or `T.typeArgs` of a type parameter; a list known only at run time needs a plain `for`",
            );
            return self.error_expr(range);
        };
        let mut stmts = Vec::new();
        self.unrolled.push(self.loops.len());
        for m in items {
            self.metas.push((name.clone(), m));
            let e = self.block(body, Expect::Discard);
            self.metas.pop();
            stmts.push(Stmt::Expr(e));
        }
        self.unrolled.pop();
        let diverges = stmts.iter().any(|s| matches!(s, Stmt::Expr(e) if self.ty(*e) == Ty::Never));
        self.alloc(ExprKind::Block { stmts, tail: None }, if diverges { Ty::Never } else { Ty::Unit }, range)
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

    fn calls_in(&self, body: &crate::Body) -> Vec<FuncId> {
        body.exprs
            .iter()
            .filter_map(|e| match &e.kind {
                ExprKind::Call { func, .. } => Some(*func),
                _ => None,
            })
            .collect()
    }

    /// `break` or `continue` directly in `comptime for`, which is not a
    /// loop when the program runs.
    pub(super) fn jump_out_of_unrolled(&self) -> bool {
        self.unrolled.last().is_some_and(|n| *n == self.loops.len())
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
        if targs.iter().any(|t| self.cx.hir.has_params(*t)) {
            self.error_help(
                range,
                format!("`{fname}` is expanded for each type it is called with, and here the type is not known yet"),
                "call it from a function without type parameters, or from another reflective function",
            );
            return Some(None);
        }
        let site = self.site_here();
        let key = (func, targs.to_vec(), site);
        if let Some(&x) = self.cx.reflect.made.get(&key) {
            return Some(self.report_failed(x, &fname, targs, range));
        }
        if def.params.iter().any(|p| p.default.is_some()) {
            self.not_yet(range, "a default argument in a function that reflects on its types");
            return Some(None);
        }
        let count = self.cx.reflect.expansions.values().filter(|x| x.template == func).count();
        if count >= EXPANSION_LIMIT || self.cx.reflect.nesting >= NESTING_LIMIT {
            self.error_help(
                range,
                format!("`{fname}` is expanded for too many types"),
                "a reflective function that calls itself with ever larger types never ends; stop the recursion with `comptime if`",
            );
            return Some(None);
        }
        let bindings: Vec<_> = def.generics.iter().copied().zip(targs.iter().copied()).collect();
        let mut name = format!("{fname}<{}>", targs.iter().map(|t| self.show(*t)).collect::<Vec<_>>().join(", "));
        // The same types, asked for where other members are visible.
        let twins = self.cx.reflect.made.keys().filter(|(f, t, _)| *f == func && t == targs).count();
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
        for p in &mut spec.params {
            p.ty = self.cx.hir.subst(p.ty, &bindings);
        }
        spec.ret = self.cx.hir.subst(spec.ret, &bindings);
        let source = self.cx.sources[func.0 as usize].clone();
        let id = self.cx.add_func(spec, source, RetState::Known);
        self.cx.reflect.made.insert(key, id);
        self.cx.reflect.expansions.insert(id, Expansion { template: func, bindings, site, failed: false });
        let before = self.cx.diags.len();
        self.cx.reflect.nesting += 1;
        ensure_body(self.cx, id);
        self.cx.reflect.nesting -= 1;
        if self.cx.diags.len() > before
            && let Some(x) = self.cx.reflect.expansions.get_mut(&id)
        {
            x.failed = true;
        }
        // The same mistake in the template, met by several expansions, is
        // reported once.
        let mut kept: Vec<crate::Diagnostic> = Vec::new();
        for d in self.cx.diags.split_off(before) {
            let same = |e: &crate::Diagnostic| e.file == d.file && e.range == d.range && e.message == d.message;
            if !self.cx.diags.iter().any(same) && !kept.iter().any(same) {
                kept.push(d);
            }
        }
        self.cx.diags.extend(kept);
        Some(self.report_failed(id, &fname, targs, range))
    }

    fn report_failed(&mut self, x: FuncId, fname: &str, targs: &[Ty], range: TextRange) -> Option<FuncId> {
        if !self.cx.reflect.expansions.get(&x).is_some_and(|e| e.failed) {
            return Some(x);
        }
        // Inside another expansion, the outermost call says it.
        if self.cx.reflect.is_expansion(self.func) {
            return None;
        }
        let shown = targs.iter().map(|t| format!("`{}`", self.show(*t))).collect::<Vec<_>>().join(", ");
        self.error_help(
            range,
            format!("`{fname}` does not compile for {shown}"),
            "its body, expanded for these types, has the errors reported with it",
        );
        None
    }
}
