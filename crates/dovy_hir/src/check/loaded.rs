// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Loading is in the type (chapter 24.6): which relations of a row are
//! loaded is a compile-time fact on the value (13.6). A repository method
//! with `@Load("orders.lines")` gives rows whose `orders` are loaded, and
//! their orders' `lines`; `repo.load(x, "orders")` gives `x`'s facts and
//! `orders`; a parameter marked `@Loaded("orders")` has them. The facts
//! flow through `let`, `?` and `for` over the rows. Reading a loaded
//! relation gives the rows themselves (`c.orders` is a `List<Order>`), and
//! reading the rows of one that is not loaded is an error. A value whose
//! loading the compiler does not follow (a lambda's parameter, a field, a
//! function's result) keeps the `Rel<T>`, read with `.value`, which fails
//! at run time naming `@Load` when the rows were not read.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use super::BodyCk;
use crate::{Annotated, ExprId, ExprKind, FuncId, FuncKind, Lit, Ty};

/// Whether `paths` load the relation `field`.
fn covers(paths: &[String], field: &str) -> bool {
    paths.iter().any(|p| p == field || p.strip_prefix(field).is_some_and(|r| r.starts_with('.')))
}

/// The paths loaded on the rows of `field`, from those of its owner.
fn below(paths: &[String], field: &str) -> Vec<String> {
    let prefix = format!("{field}.");
    paths.iter().filter_map(|p| p.strip_prefix(&prefix).map(str::to_string)).collect()
}

impl BodyCk<'_> {
    /// The paths loaded on the value of `e`, when the compiler follows it.
    pub(super) fn loaded_of(&self, e: ExprId) -> Option<Vec<String>> {
        match &self.body.exprs[e.0 as usize].kind {
            ExprKind::Local(l) => self.loaded.iter().rev().find(|(x, _)| x == l).map(|(_, p)| p.clone()),
            ExprKind::Try(x) => self.loaded_of(*x),
            _ => self.expr_loaded.get(&e).cloned(),
        }
    }

    /// Whether `t` is the `sql` package's `Rel<T>`.
    fn is_relation(&self, t: Ty) -> bool {
        let Some((adt, _)) = self.cx.hir.adt_of(t) else { return false };
        let Some(pkg) = self.cx.pkgs.names.iter().position(|n| n == "std.sql") else { return false };
        self.cx.hir.adt(adt).name == "Rel" && self.cx.adt_pkg.get(adt.0 as usize) == Some(&pkg)
    }

    /// `base.name` read as `field`: when it is a relation loaded on
    /// `base`, its rows, which carry the paths loaded below it.
    pub(super) fn relation_read(&mut self, base: ExprId, field: ExprId, name: &str, range: TextRange) -> ExprId {
        if !self.is_relation(self.ty(field)) {
            return field;
        }
        let Some(paths) = self.loaded_of(base) else { return field };
        if !covers(&paths, name) {
            return field;
        }
        let rows = self.member_of(field, "value", range, range);
        self.expr_loaded.insert(rows, below(&paths, name));
        self.unwrapped.insert(rows, name.to_string());
        rows
    }

    /// `x.rel.value` where the compiler knows `rel` is not loaded on `x`,
    /// or knows it is, so that `x.rel` already is the rows: reported.
    pub(super) fn unloaded_relation(&mut self, base: ExprId) -> bool {
        if let Some(name) = self.unwrapped.get(&base).cloned() {
            self.error_help(
                self.range(base),
                format!("`{name}` is loaded here, so this already is its rows"),
                "drop `.value`",
            );
            return true;
        }
        let ExprKind::Field { base: owner, index } = self.body.exprs[base.0 as usize].kind else { return false };
        if !self.is_relation(self.ty(base)) {
            return false;
        }
        let Some(paths) = self.loaded_of(owner) else { return false };
        let Some((adt, _)) = self.cx.hir.adt_of(self.ty(owner)) else { return false };
        let name = self.cx.hir.adt(adt).fields[index].name.clone();
        if covers(&paths, &name) {
            return false;
        }
        self.error_help(
            self.range(base),
            format!("`{name}` is not loaded here"),
            format!(
                "add `@Load(\"{name}\")` to the repository method that read it, call `repo.load(x, \"{name}\")`, or mark the parameter `@Loaded(\"{name}\")`"
            ),
        );
        true
    }

    /// What a call of a `@Repository` trait's method loads on its result:
    /// the paths of its `@Load`, or for `load(x, path)`, those of `x` and
    /// `path`. `None` for any other call.
    pub(super) fn repository_loads(&self, func: FuncId, written: &[(usize, ExprId)]) -> Option<Vec<String>> {
        let def = &self.cx.hir.funcs[func.0 as usize];
        let FuncKind::Trait { trait_, .. } = def.kind else { return None };
        let repository = self.cx.hir.annotations.iter().any(|u| {
            u.owner == Annotated::Trait(trait_) && self.cx.hir.annotation_defs[u.ann.0 as usize].name == "Repository"
        });
        if !repository {
            return None;
        }
        if def.name.rsplit('.').next() == Some("load") {
            let arg = |i: usize| written.iter().find(|(w, _)| *w == i).map(|(_, e)| *e);
            let mut paths = arg(0).and_then(|x| self.loaded_of(x)).unwrap_or_default();
            if let Some(ExprKind::Lit(Lit::Str(p))) = arg(1).map(|e| &self.body.exprs[e.0 as usize].kind) {
                paths.push(p.clone());
                return Some(paths);
            }
            return None;
        }
        let node = match self.cx.sources.get(func.0 as usize) {
            Some(crate::collect::Source::Fun { node, .. }) => Some(node.clone()),
            _ => None,
        };
        Some(node.and_then(|n| crate::web::annotation_named(&n, "Load")).map(|a| strings(&a)).unwrap_or_default())
    }

    /// The parameters marked `@Loaded("orders")` start with those paths.
    pub(super) fn loaded_params(&mut self, decl: &SyntaxNode) {
        let Some(list) = decl.children().find(|n| n.kind() == PARAM_LIST) else { return };
        for p in list.children().filter(|n| n.kind() == PARAM) {
            let Some(a) = crate::web::annotation_named(&p, "Loaded") else { continue };
            let Some(name) = crate::repo::name_of(&p) else { continue };
            let found = self.body.params.iter().copied().find(|l| self.body.locals[l.0 as usize].name == name);
            if let Some(l) = found {
                self.loaded.push((l, strings(&a)));
            }
        }
    }
}

/// Every string given to an annotation, in order.
fn strings(a: &SyntaxNode) -> Vec<String> {
    a.descendants()
        .filter(|n| n.kind() == STRING_LIT)
        .map(|l| l.text().to_string().trim_matches('"').to_string())
        .collect()
}
