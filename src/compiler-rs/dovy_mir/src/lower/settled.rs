// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The tests whose answer the facts already give (chapter 32.10): only the
//! code of that answer is made. What such a test computes is left out too
//! where computing it does nothing else; a call is still made.

use dovy_hir::{self as hir, Builtin, ExprId, ExprKind, Lit, Logic, PatId, Stmt, Ty, UnOp};

use super::FnLower;

impl FnLower<'_, '_> {
    /// The answer of the condition `e`, where the facts give it.
    fn answer(&self, e: ExprId) -> Option<bool> {
        let settled = if self.doubted { &[][..] } else { &self.body.settled[..] };
        if let Ok(at) = settled.binary_search_by_key(&e.0, |s| s.0.0) {
            return Some(settled[at].1);
        }
        match self.body.expr(e).kind {
            ExprKind::Unary(UnOp::Not, a) => self.answer(a).map(|b| !b),
            // Either side can decide: `n > 3 and never`.
            ExprKind::Logic(op, a, b) => {
                let decides = op == Logic::Or;
                match (self.answer(a), self.answer(b)) {
                    (Some(x), _) | (_, Some(x)) if x == decides => Some(decides),
                    (Some(_), Some(_)) => Some(!decides),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// The answer of `e`, when nothing has to be computed for it.
    pub(super) fn quiet_answer(&self, e: ExprId) -> Option<bool> {
        self.answer(e).filter(|_| self.quiet(e))
    }

    /// Whether the condition `e` is known to give `answer`. When it is, what
    /// `e` does besides giving it is done here.
    pub(super) fn always(&mut self, e: ExprId, answer: bool) -> bool {
        self.known_bool(e).or_else(|| self.answer(e)) == Some(answer) && self.decided(e).is_some()
    }

    /// The answer of the condition `e`, where it is known. What `e` does
    /// besides giving it is done here.
    pub(super) fn decided(&mut self, e: ExprId) -> Option<bool> {
        if let Some(known) = self.known_bool(e) {
            return Some(known);
        }
        let answer = self.answer(e)?;
        self.condition(e);
        Some(answer)
    }

    /// Whether the pattern `p` of an arm never matches.
    pub(super) fn never_taken(&self, p: Option<PatId>) -> bool {
        !self.doubted && p.is_some_and(|p| self.body.never_taken.binary_search_by_key(&p.0, |q| q.0).is_ok())
    }

    /// Whether computing `e` gives its value and does nothing else: no
    /// call, and nothing that can fail.
    fn quiet(&self, e: ExprId) -> bool {
        match &self.body.expr(e).kind {
            ExprKind::Lit(_) | ExprKind::Local(_) => true,
            ExprKind::Field { base: x, .. }
            | ExprKind::Unary(UnOp::Not, x)
            | ExprKind::IsNull { value: x, .. }
            | ExprKind::NonNull(x)
            | ExprKind::Lift(x) => self.quiet(*x),
            ExprKind::Unary(UnOp::Neg, x) => {
                matches!(self.body.expr(*x).kind, ExprKind::Lit(Lit::Int(_) | Lit::Float(_)))
            }
            ExprKind::Binary(op, a, b) => {
                let number = matches!(self.ty(*a), Ty::Int(_) | Ty::Float(_));
                number && (op.is_comparison() || self.proved(e)) && self.quiet(*a) && self.quiet(*b)
            }
            ExprKind::Logic(_, a, b) => self.quiet(*a) && self.quiet(*b),
            ExprKind::Builtin(Builtin::ByteCount, args) => args.iter().all(|a| self.quiet(*a)),
            ExprKind::Call { func, receiver: Some(r), args, .. } => {
                args.is_empty() && self.gives_count(*func, self.ty(*r)) && self.quiet(*r)
            }
            ExprKind::Block { stmts, tail: Some(x) } => {
                let quiet = |s: &Stmt| matches!(s, Stmt::Let { init: Some(i), .. } if self.quiet(*i));
                stmts.iter().all(quiet) && self.quiet(*x)
            }
            _ => false,
        }
    }

    /// Whether `func` is the `count` or the `isEmpty` of a list, a map, a
    /// set or a string, `of` being the type it is called on.
    fn gives_count(&self, func: hir::FuncId, of: Ty) -> bool {
        let hir = self.l.hir;
        let def = hir.func(func);
        let counted =
            of == Ty::Str || hir.adt_of(of).is_some_and(|(a, _)| [hir.list, hir.map, hir.set].contains(&Some(a)));
        counted && def.span.file == hir.prelude_file && matches!(def.name.rsplit('.').next(), Some("count" | "isEmpty"))
    }
}
