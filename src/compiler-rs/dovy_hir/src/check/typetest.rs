// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Type tests and casts (chapter 2.16): `x is T`, `x is not T`, `x as T`
//! and `x as? T`, on class hierarchies, trait values and nullable values.

use super::*;
use crate::PatKind;

/// The article before a type's name: `an Admin`, `a User`, `an any Shape`.
pub(crate) fn a(name: &str) -> &'static str {
    if name.starts_with(['A', 'E', 'I', 'O', 'a', 'e', 'i', 'o']) { "an" } else { "a" }
}

impl BodyCk<'_> {
    /// Whether a value of type `from` can be tested for `to`: `to` is a
    /// subclass of a class `from`, implements a trait `from`, or is the
    /// `T` of a `T?`. Reports why not.
    pub(super) fn testable(&mut self, from: Ty, to: Ty, range: TextRange) -> bool {
        if from == Ty::Error || to == Ty::Error {
            return false;
        }
        let (fs, ts) = (self.show(from), self.show(to));
        if self.cx.hir.inner(to).is_some() {
            self.error_help(
                range,
                format!("a value is tested for `{ts}` without the `?`"),
                "test for null with `== null`",
            );
            return false;
        }
        // Code is made for each type it is given, so the test itself could
        // be made; a context key tells its values apart so (11.9).
        if self.cx.hir.has_params(to) && self.file != self.cx.hir.prelude_file {
            self.error_help(
                range,
                format!("`{ts}` names a type parameter, which is not known at run time"),
                "test for a type the program names, or add a bound and call the trait's members",
            );
            return false;
        }
        let inner = self.cx.hir.inner(from).unwrap_or(from);
        // A `dyn` may hold a value of any type (chapter 2.15).
        if self.cx.hir.is_dyn(inner) && inner != to {
            return true;
        }
        if inner == to {
            if inner == from {
                self.cx.hir.warnings.push(crate::Diagnostic {
                    file: self.file,
                    range,
                    message: format!("this is always {} `{ts}`, so the test is always true", a(&ts)),
                    help: Some("remove the test".into()),
                });
            }
            return true;
        }
        let class = |ck: &Self, t: Ty| {
            ck.cx.hir.adt_of(t).filter(|(a, _)| ck.cx.hir.adts[a.0 as usize].kind == AdtKind::Class).map(|(a, _)| a)
        };
        if let (Some(base), Some(_)) = (class(self, inner), class(self, to)) {
            if self.cx.hir.ancestor(to, base) == Some(inner) {
                return true;
            }
            let help = if self.cx.hir.adts[base.0 as usize].open {
                format!("only a subclass of `{fs}` can be tested for")
            } else {
                format!("`{fs}` is not `open`, so nothing else is {} `{fs}`", a(&fs))
            };
            self.error_help(range, format!("{} `{fs}` is never {} `{ts}`", a(&fs), a(&ts)), help);
            return false;
        }
        if let Some(tr) = self.cx.hir.dyn_of(inner).cloned() {
            if self.implements(to, &tr) {
                return true;
            }
            let name = self.show_trait(&tr);
            self.error_help(
                range,
                format!("`{ts}` does not implement `{name}`, so {} `{fs}` is never one", a(&fs)),
                "only a type that implements the trait can be in an `any` value",
            );
            return false;
        }
        self.error_help(
            range,
            format!("{} `{fs}` is always {} `{fs}`, never {} `{ts}`", a(&fs), a(&fs), a(&ts)),
            "types are tested on classes that have subclasses, on `any` values and on nullable values",
        );
        false
    }

    /// The type a pattern names without type arguments, `is Admin`.
    pub(super) fn named_type(&mut self, adt: crate::AdtId, range: TextRange) -> Ty {
        let def = &self.cx.hir.adts[adt.0 as usize];
        if !def.generics.is_empty() {
            let name = def.name.clone();
            self.error_help(
                range,
                format!("`{name}` takes type arguments, so the test names them"),
                format!("in a `match` arm: `is {name}<...>`"),
            );
            return Ty::Error;
        }
        self.cx.hir.app(adt, Vec::new())
    }

    /// `x is T`, `x is not T`, or `x is pattern`.
    pub(super) fn is_expr(&mut self, node: &SyntaxNode) -> ExprId {
        let range = node.text_range();
        let negated = token(node, NOT_KW).is_some();
        let Some(subject) = node.children().next() else { return self.error_expr(range) };
        let value = self.expr(&subject, Expect::Infer);
        let ty = self.ty(value);
        let Some(pnode) = node.children().nth(1) else { return self.error_expr(range) };
        if let Some((to, c)) = self.condition_named(&pnode) {
            if !self.condition_fits(ty, to, c, pnode.text_range()) {
                return self.error_expr(range);
            }
            let test = self.meets_test(value, c, range);
            return if negated { self.alloc(ExprKind::Unary(UnOp::Not, test), Ty::Bool, range) } else { test };
        }
        let mut binds = pattern::Binds::default();
        let pat = self.pattern(&pnode, ty, &mut binds);
        if let Some((name, ..)) = binds.first_bound() {
            self.error_help(
                pnode.text_range(),
                format!("`is` cannot bind `{name}`: it would exist only where the test is true"),
                "use `match`, or test the type and use the variable itself, which is narrowed",
            );
            return self.error_expr(range);
        }
        let kind = match self.body.pat(pat).kind.clone() {
            PatKind::Type { target, bind: None } => ExprKind::TypeTest { value, target, negated },
            PatKind::Wild if ty == Ty::Error => return self.error_expr(range),
            _ => {
                let test = self.alloc(ExprKind::Matches { value, pat }, Ty::Bool, range);
                if !negated {
                    return test;
                }
                ExprKind::Unary(UnOp::Not, test)
            }
        };
        self.alloc(kind, Ty::Bool, range)
    }

    /// The type a pattern names and its condition, when it has one:
    /// `x is Port`, `x is NonEmpty<Int>`.
    fn condition_named(&mut self, node: &SyntaxNode) -> Option<(Ty, u32)> {
        if node.kind() == TYPE_PAT {
            let target = node.children().find(|n| crate::collect::is_type_node(n.kind()))?;
            let (to, cond) = self.cx.resolve_with_cond(self.file, &target, self.self_adt);
            return Some((to, cond?));
        }
        let found = match node.kind() {
            PATH_PAT => self.path_item(&paths::path_names(node)),
            BIND_PAT if token(node, IS_KW).is_none() => self.cx.lookup(self.file, &name_of(node)?.0),
            _ => None,
        };
        let Some(Item::Alias(id)) = found else { return None };
        let to = self.cx.alias_type(id);
        Some((to, self.cx.aliases[id].cond.filter(|_| self.cx.aliases[id].generics.is_empty())?))
    }

    /// `x as T` and `x as? T`.
    pub(super) fn cast_expr(&mut self, node: &SyntaxNode) -> ExprId {
        let range = node.text_range();
        let optional = token(node, QUESTION).is_some();
        let Some(subject) = node.children().next() else { return self.error_expr(range) };
        let Some(tnode) = node.children().find(|n| crate::collect::is_type_node(n.kind())) else {
            return self.error_expr(range);
        };
        let value = self.expr(&subject, Expect::Infer);
        let from = self.ty(value);
        let (to, cond) = self.cx.resolve_with_cond(self.file, &tnode, self.self_adt);
        // `x as Port` fails where the condition does; `x as? Port` is null.
        if let Some(c) = cond {
            if !self.condition_fits(from, to, c, tnode.text_range()) {
                return self.error_expr(range);
            }
            if optional {
                return self.met_or_null(value, c, range);
            }
            self.hold_written(value, c);
            return value;
        }
        if from == Ty::Error || to == Ty::Error {
            return self.error_expr(range);
        }
        let value = self.dyn_convert(value, to, range);
        // A held value (`any`, `dyn`) is tested for a number like any type.
        let inner = self.cx.hir.inner(from).unwrap_or(from);
        let held = self.cx.hir.dyn_of(inner).is_some() || self.cx.hir.is_dyn(inner);
        if (matches!(to, Ty::Int(_) | Ty::Float(_)) && !held) || matches!(from, Ty::Int(_) | Ty::Float(_)) {
            let ts = self.show(to);
            self.error_help(
                range,
                "numbers convert with the type's name, not `as`",
                format!("write `{ts}(x)`, which fails when the value does not fit, or `{ts}.wrapping(x)`"),
            );
            return self.error_expr(range);
        }
        let result = if optional { self.cx.hir.nullable(to) } else { to };
        // Up the hierarchy, or into a trait value: always succeeds.
        if self.converts(from, to) {
            self.coerce(value, to);
            if optional {
                return self.alloc(ExprKind::Lift(value), result, range);
            }
            return value;
        }
        if !self.testable(from, to, range) {
            return self.error_expr(range);
        }
        self.alloc(ExprKind::Cast { value, target: to, optional }, result, range)
    }

    /// Whether a value of `from` is a `to` without a test.
    fn converts(&mut self, from: Ty, to: Ty) -> bool {
        if from == to {
            return true;
        }
        if let Some((base, _)) = self.cx.hir.adt_of(to)
            && self.cx.hir.ancestor(from, base) == Some(to)
        {
            return true;
        }
        match self.cx.hir.dyn_of(to).cloned() {
            Some(tr) => self.cx.hir.inner(from).is_none() && self.implements(from, &tr),
            None => false,
        }
    }
}
