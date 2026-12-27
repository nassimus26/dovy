// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Tuples (chapter 2.7), and taking values apart in `let`, `for` and
//! assignment (chapters 3.1 and 7.13).

use super::*;

impl BodyCk<'_> {
    /// `(a, b)`: the prelude's `TupleN`, each element checked against the
    /// one the context expects. `()` is `Unit`.
    pub(super) fn tuple_lit(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let elems: Vec<SyntaxNode> = node.children().collect();
        if elems.is_empty() {
            return self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range);
        }
        if elems.len() == 1 {
            self.error_help(range, "a tuple has two or more elements", "drop the comma to group an expression");
            return self.error_expr(range);
        }
        let Some(adt) = self.cx.tuple_adt(self.file, range, elems.len()) else { return self.error_expr(range) };
        let want: Option<Vec<Ty>> = expect
            .hint()
            .map(|h| self.strip(h))
            .and_then(|h| self.cx.hir.adt_of(h).filter(|(a, _)| *a == adt).map(|(_, args)| args.to_vec()));
        let mut ids = Vec::new();
        for (i, e) in elems.iter().enumerate() {
            let id = match &want {
                Some(w) => self.expr(e, Expect::Ty(w[i])),
                None => self.expr(e, Expect::Infer),
            };
            ids.push(id);
        }
        let mut tys: Vec<Ty> = match want {
            Some(w) => w,
            None => ids.iter().map(|e| self.ty(*e)).collect(),
        };
        if tys.contains(&Ty::Error) {
            return self.error_expr(range);
        }
        for (i, t) in tys.iter_mut().enumerate() {
            match *t {
                Ty::Null => {
                    self.error_help(
                        self.range(ids[i]),
                        "the type of `null` alone is unknown",
                        "write the tuple's type: `let t: (Int?, String) = (null, \"\")`",
                    );
                    return self.error_expr(range);
                }
                Ty::Never => *t = Ty::Unit,
                _ => {}
            }
        }
        let ty = self.cx.hir.app(adt, tys);
        self.alloc(ExprKind::New { adt, fields: ids }, ty, range)
    }

    /// `t.0`, and `t.0.1`, which the lexer reads as `t` then `0.1`.
    pub(super) fn tuple_field(&mut self, node: &SyntaxNode, base: &SyntaxNode) -> ExprId {
        let range = node.text_range();
        let safe = token(node, QUESTION_DOT).is_some();
        let Some(tok) = node
            .children_with_tokens()
            .filter_map(|t| t.into_token())
            .find(|t| matches!(t.kind(), INT_NUMBER | FLOAT_NUMBER))
        else {
            return self.error_expr(range);
        };
        let text = tok.text().to_string();
        let parts: Option<Vec<usize>> = text.split('.').map(|p| p.parse::<usize>().ok()).collect();
        let Some(indexes) = parts.filter(|p| !p.is_empty() && text.chars().all(|c| c.is_ascii_digit() || c == '.'))
        else {
            self.error_help(
                tok.text_range(),
                format!("`.{text}` is not an element of a tuple"),
                "elements are numbered from 0: `t.0`, `t.1`",
            );
            return self.error_expr(range);
        };
        let base = self.expr(base, Expect::Infer);
        let trange = tok.text_range();
        let element = move |ck: &mut Self, recv: ExprId| {
            let mut e = recv;
            for i in &indexes {
                e = ck.tuple_element(e, *i, trange);
            }
            e
        };
        if safe {
            return self.safe_access(base, range, element);
        }
        element(self, base)
    }

    fn tuple_element(&mut self, base: ExprId, index: usize, range: TextRange) -> ExprId {
        let bt = self.ty(base);
        let whole = self.range(base).cover(range);
        if bt == Ty::Error {
            return self.error_expr(whole);
        }
        let Some(n) = self.cx.hir.tuple_arity(bt) else {
            let shown = self.show(bt);
            let help = if self.cx.hir.tuple_arity(self.strip(bt)).is_some() {
                "it may be null: read it with `?.`".to_string()
            } else {
                "read a field by its name".to_string()
            };
            self.error_help(range, format!("`.{index}` reads an element of a tuple, and this is {}", a(&shown)), help);
            return self.error_expr(whole);
        };
        if index >= n {
            let shown = self.show(bt);
            self.error(range, format!("`{shown}` has elements 0 to {}, so there is no `.{index}`", n - 1));
            return self.error_expr(whole);
        }
        let (adt, _) = self.cx.hir.adt_of(bt).unwrap();
        let raw = self.field_ty(adt, index);
        let ty = self.member_ty(bt, raw);
        self.alloc(ExprKind::Field { base, index }, ty, whole)
    }

    /// `(a, b) = (b, a + b)`: the right side is evaluated first, into a
    /// temporary, then each target is assigned in order (chapter 7.13).
    pub(super) fn tuple_assign(&mut self, lhs: &SyntaxNode, rhs: &SyntaxNode) -> Option<Stmt> {
        let shape = self.assign_targets(lhs);
        let want = self.shape_ty(&shape);
        let value = match want {
            Some(t) => self.expr(rhs, Expect::Ty(t)),
            None => self.expr(rhs, Expect::Infer),
        };
        let vt = self.ty(value);
        let tmp = self.temp(vt);
        let mut out = Vec::new();
        self.assign_from(&shape, vt, tmp, &mut Vec::new(), &mut out);
        self.pending.extend(out);
        Some(Stmt::Let { local: tmp, init: Some(value) })
    }

    fn assign_targets(&mut self, node: &SyntaxNode) -> Target {
        match node.kind() {
            TUPLE_EXPR => Target::Tuple(node.text_range(), node.children().map(|n| self.assign_targets(&n)).collect()),
            PAREN_EXPR if let Some(inner) = node.children().next() => self.assign_targets(&inner),
            PATH_EXPR if node.text() == "_" => Target::Skip,
            INDEX_EXPR => {
                self.error_help(
                    node.text_range(),
                    "an element of a collection cannot be a target here",
                    "take the values apart with `let`, then assign the element on its own line",
                );
                Target::Bad
            }
            _ => {
                let target = self.expr(node, Expect::Infer);
                if self.check_assignable(target) { Target::One(target) } else { Target::Bad }
            }
        }
    }

    /// The type the right side must have, when every target's is known.
    fn shape_ty(&mut self, shape: &Target) -> Option<Ty> {
        match shape {
            Target::One(e) => Some(self.ty(*e)).filter(|t| *t != Ty::Error),
            Target::Tuple(range, parts) => {
                let tys: Option<Vec<Ty>> = parts.iter().map(|p| self.shape_ty(p)).collect();
                let tys = tys?;
                let adt = self.cx.tuple_adt(self.file, *range, tys.len())?;
                Some(self.cx.hir.app(adt, tys))
            }
            Target::Skip | Target::Bad => None,
        }
    }

    fn assign_from(&mut self, shape: &Target, ty: Ty, src: LocalId, path: &mut Vec<(usize, Ty)>, out: &mut Vec<Stmt>) {
        match shape {
            Target::Skip | Target::Bad => {}
            Target::One(target) => {
                if ty == Ty::Error {
                    return;
                }
                let value = self.place(src, path, self.range(*target));
                let want = self.ty(*target);
                self.coerce(value, want);
                self.hold_assigned(*target, value);
                out.push(Stmt::Assign { target: *target, value });
            }
            Target::Tuple(range, parts) => {
                if ty == Ty::Error {
                    return;
                }
                let n = self.cx.hir.tuple_arity(ty);
                if n != Some(parts.len()) {
                    let shown = self.show(ty);
                    self.error(
                        *range,
                        format!("this takes apart {} values, and the right side is `{shown}`", parts.len()),
                    );
                    return;
                }
                let (adt, _) = self.cx.hir.adt_of(ty).unwrap();
                for (i, p) in parts.iter().enumerate() {
                    let raw = self.field_ty(adt, i);
                    let et = self.member_ty(ty, raw);
                    path.push((i, et));
                    self.assign_from(p, et, src, path, out);
                    path.pop();
                }
            }
        }
    }

    /// `src.i.j...`, read afresh.
    pub(super) fn place(&mut self, src: LocalId, path: &[(usize, Ty)], range: TextRange) -> ExprId {
        let mut e = self.alloc(ExprKind::Local(src), self.body.locals[src.0 as usize].ty, range);
        for (index, ty) in path {
            e = self.alloc(ExprKind::Field { base: e, index: *index }, *ty, range);
        }
        e
    }
}

/// What a destructuring assignment assigns to.
pub(super) enum Target {
    One(ExprId),
    Tuple(TextRange, Vec<Target>),
    /// `_`: the element is dropped.
    Skip,
    /// A target already reported.
    Bad,
}
