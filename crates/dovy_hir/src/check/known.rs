// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What is known about numbers (chapter 32), first stage: a `let` or a
//! parameter of an integer type, and the count of one that holds a list,
//! lie in a set that `if` conditions, their declared type and earlier
//! checks narrow. Where a value takes a type with a condition, the
//! condition is proved from that set, refused when it cannot hold, or
//! checked there as `require` would.

use dovy_syntax::TextRange;

use super::BodyCk;
use crate::conds::{LEAST, MOST, Set, Subject, named};
use crate::{BinOp, Builtin, ExprId, ExprKind, FuncId, InterpPart, Lit, LocalId, Logic, Stmt, Ty, UnOp};

/// A local, or the count of the list it holds.
pub(super) type Place = (LocalId, bool);

/// What a condition says when it holds, or when it does not.
#[derive(Debug, Default, Clone)]
pub(super) struct Known {
    /// Locals that are not null, or of a narrower type.
    pub types: Vec<(LocalId, Ty)>,
    /// Numbers that lie in a set.
    pub sets: Vec<(Place, Set)>,
}

impl BodyCk<'_> {
    /// What is known about numbers when `cond` is `positive`.
    pub(super) fn sets_of(&self, cond: ExprId, positive: bool) -> Vec<(Place, Set)> {
        match *self.kind(cond) {
            ExprKind::Logic(Logic::And, a, b) if positive => {
                let mut f = self.sets_of(a, true);
                f.extend(self.sets_of(b, true));
                f
            }
            ExprKind::Logic(Logic::Or, a, b) if !positive => {
                let mut f = self.sets_of(a, false);
                f.extend(self.sets_of(b, false));
                f
            }
            ExprKind::Unary(UnOp::Not, a) => self.sets_of(a, !positive),
            ExprKind::Binary(op, a, b) => {
                // `x < 5`, or `5 > x` turned around.
                let (place, n, op) =
                    match (self.counted_place(a), self.constant(b), self.constant(a), self.counted_place(b)) {
                        (Some(p), Some(n), _, _) => (p, n, op),
                        (_, _, Some(n), Some(p)) => {
                            let turned = match op {
                                BinOp::Lt => BinOp::Gt,
                                BinOp::Le => BinOp::Ge,
                                BinOp::Gt => BinOp::Lt,
                                BinOp::Ge => BinOp::Le,
                                other => other,
                            };
                            (p, n, turned)
                        }
                        _ => return Vec::new(),
                    };
                let set = match op {
                    BinOp::Lt => Set::between(LEAST, n - 1),
                    BinOp::Le => Set::between(LEAST, n),
                    BinOp::Gt => Set::between(n + 1, MOST),
                    BinOp::Ge => Set::between(n, MOST),
                    BinOp::Eq => Set::between(n, n),
                    BinOp::Ne => Set::between(n, n).complement(),
                    _ => return Vec::new(),
                };
                vec![(place, if positive { set } else { set.complement() })]
            }
            _ => Vec::new(),
        }
    }

    /// The place `e` reads: a `let` or a parameter of an integer type, or
    /// the count of one that holds a list. Neither can change.
    fn counted_place(&self, e: ExprId) -> Option<Place> {
        match self.kind(e) {
            ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable && matches!(self.ty(e), Ty::Int(_)) => {
                Some((*l, false))
            }
            ExprKind::Call { func, receiver: Some(r), args, .. }
                if args.is_empty() && self.cx.hir.funcs[func.0 as usize].name.ends_with(".count") =>
            {
                match *self.kind(*r) {
                    ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable && self.is_list(self.ty(*r)) => {
                        Some((l, true))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }

    fn is_list(&self, ty: Ty) -> bool {
        self.cx.hir.adt_of(ty).is_some_and(|(a, _)| Some(a) == self.cx.hir.list)
    }

    /// The integer constant `e` is.
    fn constant(&self, e: ExprId) -> Option<i128> {
        let n = match *self.kind(e) {
            ExprKind::Lit(Lit::Int(n)) => n,
            ExprKind::Unary(UnOp::Neg, a) => match *self.kind(a) {
                ExprKind::Lit(Lit::Int(n)) => -n,
                _ => return None,
            },
            _ => return None,
        };
        Some(n).filter(|n| named(*n))
    }

    /// Every number `place` can be here.
    fn known_place(&self, place: Place, ty: Ty) -> Set {
        let mut set = match (place.1, ty) {
            (true, _) => Set::between(0, MOST),
            (false, Ty::Int(t)) => Set::between(t.min(), t.max()),
            _ => Set::all(),
        };
        for (p, s) in &self.known {
            if *p == place {
                set = set.intersect(s);
            }
        }
        set
    }

    /// Every number that `subject` of the value `e` can be.
    fn known_of(&self, e: ExprId, subject: Subject) -> Set {
        let ty = self.ty(e);
        let all = match (subject, ty) {
            (Subject::Count, _) => Set::between(0, MOST),
            (Subject::It, Ty::Int(t)) => Set::between(t.min(), t.max()),
            _ => Set::all(),
        };
        match (self.kind(e), subject) {
            (ExprKind::ListLit(items), Subject::Count) => Set::between(items.len() as i128, items.len() as i128),
            (ExprKind::Local(l), _) if !self.body.locals[l.0 as usize].mutable => {
                self.known_place((*l, subject == Subject::Count), ty)
            }
            (ExprKind::Call { func, .. }, _) => match self.cx.hir.ret_conds.get(func) {
                Some(&c) if self.cx.hir.conds[c as usize].subject == subject => {
                    all.intersect(&self.cx.hir.conds[c as usize].set)
                }
                _ => all,
            },
            (_, Subject::It) => match self.constant(e) {
                Some(n) => Set::between(n, n),
                None => all,
            },
            _ => all,
        }
    }

    /// From here to the end of the block, `local` meets the condition `c`.
    pub(super) fn meets(&mut self, local: LocalId, c: u32) {
        let cond = &self.cx.hir.conds[c as usize];
        self.known.push(((local, cond.subject == Subject::Count), cond.set.clone()));
    }

    /// `value` where the condition `c` must hold: itself when the
    /// condition is proved, an error when it cannot hold, and otherwise
    /// the value once checked.
    pub(super) fn hold(&mut self, value: ExprId, c: u32) -> ExprId {
        let ty = self.ty(value);
        if matches!(ty, Ty::Error | Ty::Never) {
            return value;
        }
        let cond = self.cx.hir.conds[c as usize].clone();
        let range = self.range(value);
        let known = self.known_of(value, cond.subject);
        if known.within(&cond.set) {
            return value;
        }
        let what = match cond.subject {
            Subject::It => "it",
            Subject::Count => "its count",
        };
        if known.intersect(&cond.set).is_empty() {
            // Each interval the value can lie in: `0`, `from 1 to 9`, `at least 3`.
            let spans: Vec<String> = known.0.iter().map(|&(lo, hi)| span_text(lo, hi)).collect();
            let a = article(&cond.name);
            self.error_help(
                range,
                format!("this is never {a} `{}`: {what} is {}", cond.name, spans.join(" or ")),
                format!("{a} `{}` meets `{}`", cond.name, cond.text),
            );
            return value;
        }
        // let tmp = value; require(test, "..."); tmp
        let tmp = self.temp(ty);
        let test = self.test_of(tmp, ty, &cond.set, cond.subject, range);
        let read = self.read_subject(tmp, ty, cond.subject, range);
        let text =
            format!("this is not {} `{}`, which meets `{}`: {what} is ", article(&cond.name), cond.name, cond.text);
        let message =
            self.alloc(ExprKind::Interp(vec![InterpPart::Text(text), InterpPart::Expr(read)]), Ty::Str, range);
        let check = self.alloc(ExprKind::Builtin(Builtin::Require, vec![test, message]), Ty::Unit, range);
        let tail = self.alloc(ExprKind::Local(tmp), ty, range);
        let stmts = vec![Stmt::Let { local: tmp, init: Some(value) }, Stmt::Expr(check)];
        self.alloc(ExprKind::Block { stmts, tail: Some(tail) }, ty, range)
    }

    /// `tmp`, or its count.
    fn read_subject(&mut self, tmp: LocalId, ty: Ty, subject: Subject, range: TextRange) -> ExprId {
        let read = self.alloc(ExprKind::Local(tmp), ty, range);
        match subject {
            Subject::It => read,
            Subject::Count => self.member_of(read, "count", range, range),
        }
    }

    /// Whether the subject of `tmp` is in `set`: an `or` of its intervals,
    /// each written with the ends its type does not already give.
    fn test_of(&mut self, tmp: LocalId, ty: Ty, set: &Set, subject: Subject, range: TextRange) -> ExprId {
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

    /// The arguments written in a call of `func` meet the conditions of
    /// its parameters.
    pub(super) fn hold_arguments(&mut self, func: FuncId, written: &mut [(usize, ExprId)]) {
        if self.cx.hir.param_conds.is_empty() {
            return;
        }
        for (i, arg) in written.iter_mut() {
            if let Some(&c) = self.cx.hir.param_conds.get(&(func, *i)) {
                *arg = self.hold(*arg, c);
            }
        }
    }

    /// What the function gives meets the condition of its result type:
    /// each branch of an `if` and the last value of a block on their own,
    /// so a constant is proved where another branch is checked.
    pub(super) fn hold_result(&mut self, e: ExprId) -> ExprId {
        let Some(&c) = self.cx.hir.ret_conds.get(&self.func) else { return e };
        if self.ty(e) == Ty::Never {
            return e;
        }
        match self.kind(e).clone() {
            ExprKind::If { cond, then, els: Some(els) } => {
                let (then, els) = (self.hold_result(then), self.hold_result(els));
                self.body.exprs[e.0 as usize].kind = ExprKind::If { cond, then, els: Some(els) };
                e
            }
            ExprKind::Block { stmts, tail: Some(tail) } => {
                let tail = self.hold_result(tail);
                self.body.exprs[e.0 as usize].kind = ExprKind::Block { stmts, tail: Some(tail) };
                e
            }
            _ => self.hold(e, c),
        }
    }
}

/// `a` or `an`, before the name of a type.
pub(super) fn article(name: &str) -> &'static str {
    if name.starts_with(['A', 'E', 'I', 'O', 'U']) { "an" } else { "a" }
}

/// `5`, `from 1 to 9`, `at most 9`, `at least 1`.
fn span_text(lo: i128, hi: i128) -> String {
    match (lo <= LEAST, hi >= MOST) {
        _ if lo == hi => lo.to_string(),
        (true, true) => "any number".to_string(),
        (true, false) => format!("at most {hi}"),
        (false, true) => format!("at least {lo}"),
        (false, false) => format!("from {lo} to {hi}"),
    }
}
