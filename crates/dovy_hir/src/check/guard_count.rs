// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The guard of a list, a map or a set (chapter 4.4) whose body only tests
//! the count of the new value and stores it: `require(x.count < 100)`, then
//! `field = x`. An element is then added in place, since the value the
//! field had passed the guard and only the count changes. Where the count is
//! too high the element is taken back, and the setter is given the whole
//! new value, as for any other guard: it fails, and says why.

use super::*;
use dovy_syntax::SyntaxKind::*;

/// A change of a guarded collection that is made in place.
#[derive(Clone, Copy)]
pub(super) struct InPlace {
    field: ExprId,
    setter: FuncId,
    /// The highest count that the guard takes, when it tests it, and the
    /// member that takes back what was added.
    most: Option<(i64, &'static str)>,
}

/// The highest count that `test` takes, a comparison of `name.count` with a
/// number: `Some(None)` when it takes any that is higher.
fn count_test(test: &str, name: &str) -> Option<Option<i64>> {
    let count = format!("{name}.count");
    let words: Vec<&str> = test.split_whitespace().collect();
    let number = |s: &str| {
        let digits = s.starts_with(|c: char| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || c == '_');
        digits.then(|| s.replace('_', "").parse::<i64>().ok()).flatten()
    };
    let (sign, n) = match words[..] {
        ["not", empty] if empty == format!("{name}.isEmpty") => return Some(None),
        [a, sign, b] if a == count => (sign, number(b)?),
        [a, sign, b] if b == count => {
            let sign = match sign {
                "<" => ">",
                "<=" => ">=",
                ">" => "<",
                ">=" => "<=",
                other => other,
            };
            (sign, number(a)?)
        }
        _ => return None,
    };
    match sign {
        "<" if n > 0 => Some(Some(n - 1)),
        "<=" | "==" => Some(Some(n)),
        ">" | ">=" => Some(None),
        _ => None,
    }
}

/// The highest count that the guard declared by `setter` takes, when it
/// only tests the count and stores the value.
fn most_count(setter: &SyntaxNode) -> Option<Option<i64>> {
    let name = setter.descendants().find(|n| n.kind() == PARAM)?.text().to_string();
    let block = child(setter, BLOCK)?;
    let stmts: Vec<SyntaxNode> = block.children().collect();
    let (last, tests) = stmts.split_last()?;
    let stored = last.text().to_string();
    if name == "field" || stored.split_whitespace().ne(["field", "=", name.as_str()]) {
        return None;
    }
    let mut most: Option<i64> = None;
    for s in tests {
        let call = if s.kind() == EXPR_STMT { s.children().next()? } else { s.clone() };
        let callee = call.children().next().filter(|c| call.kind() == CALL_EXPR && c.text() == "require");
        callee?;
        let args: Vec<SyntaxNode> = child(&call, ARG_LIST)?.children().collect();
        if args.is_empty() || args.len() > 2 {
            return None;
        }
        let test = args[0].text().to_string();
        for part in test.split_whitespace().collect::<Vec<_>>().join(" ").split(" and ") {
            if let Some(n) = count_test(part, &name)? {
                most = Some(most.map_or(n, |m| m.min(n)));
            }
        }
    }
    Some(most)
}

impl BodyCk<'_> {
    /// How `func` changes `place` without a copy, where `place` is a guarded
    /// collection whose guard allows it.
    pub(super) fn in_place(&mut self, func: FuncId, place: ExprId) -> Option<InPlace> {
        let (field, setter) = self.guarded_around(place).filter(|g| g.0 == place)?;
        let ExprKind::Field { base, index } = *self.kind(field) else { return None };
        let hir = &self.cx.hir;
        let (class, _) = hir.adt_of(self.ty(base))?;
        let def = &hir.adts[class.0 as usize];
        // A subclass may have another guard, and a shared object is changed
        // under its lock.
        if def.open || def.shared || self.cx.members[class.0 as usize].contains_key("require") {
            return None;
        }
        let FuncKind::Method { adt, .. } = hir.funcs[func.0 as usize].kind else { return None };
        let name = hir.funcs[func.0 as usize].name.rsplit('.').next()?;
        let back = match name {
            "add" if hir.list == Some(adt) => Some("removeLast"),
            "set" if hir.list == Some(adt) => None,
            "set" if hir.map == Some(adt) => Some("remove"),
            "add" if hir.set == Some(adt) => Some("remove"),
            _ => return None,
        };
        let bt = self.ty(base);
        if self.assigned_cond(field).is_some() || self.constrained_field(bt, index).is_some() {
            return None;
        }
        let Source::Setter { node, .. } = &self.cx.sources[setter.0 as usize] else { return None };
        let most = most_count(node)?;
        Some(InPlace { field, setter, most: most.zip(back) })
    }

    /// Before the change: the object that holds the field, computed once.
    pub(super) fn before_in_place(&mut self, c: InPlace) {
        let ExprKind::Field { base, index } = *self.kind(c.field) else { return };
        // A `var` is given another object by what an argument does.
        let kept = matches!(*self.kind(base), ExprKind::Local(l) if !self.body.locals[l.0 as usize].mutable);
        if c.most.is_none() || kept {
            return;
        }
        let (ty, range) = (self.ty(base), self.range(c.field));
        let held = self.temp(ty);
        self.inout_copies.0.push(Stmt::Let { local: held, init: Some(base) });
        let from = self.alloc(ExprKind::Local(held), ty, range);
        self.body.exprs[c.field.0 as usize].kind = ExprKind::Field { base: from, index };
    }

    /// After the change that `call` makes: `if held.l.count > most { let x =
    /// held.l; held.l.removeLast(); held.l$set(x) }`.
    pub(super) fn after_in_place(&mut self, c: InPlace, call: ExprId) {
        let (Some((most, back)), ExprKind::Field { base, index }) = (c.most, self.kind(c.field).clone()) else {
            return;
        };
        let (ExprKind::Local(held), ExprKind::Call { args, .. }) = (self.kind(base).clone(), self.kind(call).clone())
        else {
            return;
        };
        let (bt, ty, range) = (self.ty(base), self.ty(c.field), self.range(c.field));
        // Not the text of a test that the program wrote.
        let none = TextRange::empty(range.end());
        // What finds the element again.
        let mut key = Vec::new();
        if back == "remove" {
            let Some(at) = args.iter().position(|a| a.0 == 0) else { return };
            // The arguments written before it, `set(value = f(), key = g())`,
            // are computed before it.
            for (i, &(_, of)) in args[..=at].iter().enumerate() {
                if i < at && self.fixed(of) {
                    continue;
                }
                let (kt, kr) = (self.ty(of), self.range(of));
                let kept = self.temp(kt);
                self.inout_copies.0.push(Stmt::Let { local: kept, init: Some(of) });
                let given = self.alloc(ExprKind::Local(kept), kt, kr);
                if let ExprKind::Call { args, .. } = &mut self.body.exprs[call.0 as usize].kind {
                    args[i].1 = given;
                }
                if i == at {
                    key.push((0, self.alloc(ExprKind::Local(kept), kt, range)));
                }
            }
        }
        let read = |ck: &mut Self, range: TextRange| {
            let from = ck.alloc(ExprKind::Local(held), bt, range);
            ck.alloc(ExprKind::Field { base: from, index }, ty, range)
        };
        let now = read(self, none);
        let count = self.member_of(now, "count", none, none);
        let limit = self.alloc(ExprKind::Lit(Lit::Int(most.into())), Ty::INT, none);
        let over = self.alloc(ExprKind::Binary(BinOp::Gt, count, limit), Ty::Bool, none);
        let whole = self.temp(ty);
        let with = read(self, range);
        let mut stmts = vec![Stmt::Let { local: whole, init: Some(with) }];
        let Some((adt, targs)) = self.cx.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec())) else { return };
        let Some(&Member::Method(undo)) = self.cx.members[adt.0 as usize].get(back) else { return };
        let subst = self.cx.hir.adt_subst(ty);
        let ret = self.cx.hir.funcs[undo.0 as usize].ret;
        let ret = self.cx.hir.subst(ret, &subst);
        let from = read(self, range);
        let taken = ExprKind::Call { func: undo, receiver: Some(from), args: key, defaults: Vec::new(), targs };
        stmts.push(Stmt::Expr(self.alloc(taken, ret, range)));
        let recv = self.alloc(ExprKind::Local(held), bt, range);
        let value = self.alloc(ExprKind::Local(whole), ty, range);
        stmts.push(Stmt::Expr(self.setter_call(c.setter, recv, value, range)));
        let then = self.alloc(ExprKind::Block { stmts, tail: None }, Ty::Unit, range);
        let test = self.alloc(ExprKind::If { cond: over, then, els: None }, Ty::Unit, range);
        self.inout_copies.1.push(Stmt::Expr(test));
    }
}
