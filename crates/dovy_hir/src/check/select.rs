// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `select` (chapter 11.7): wait on several channels at once.
//!
//! ```text
//! select {
//!     msg from inbox -> handle(msg)
//!     job from jobs  -> run(job)
//!     after 5s       -> print("idle")
//! }
//! ```
//!
//! The arm of the first channel, in the order written, that has an item
//! is taken, with the item bound to its name. A channel that is closed and
//! drained never gives one. `after d` is taken once `d` has passed with no
//! item. Without it, a `select` whose channels are all closed and drained
//! takes no arm, and its value is null: `select { ... } ?? break` ends a
//! loop over channels.
//!
//! Any type with the members a `Channel` uses here (`watch`, `unwatch`,
//! `tryReceive` and `isDrained`) can be selected on, such as a channel
//! across machines (chapter 29.7).
//!
//! It is rewritten here into code over the prelude's `Selector`: the
//! channels ping it when they change, and the waiting loop runs no code of
//! the arms, whose bodies come after it, so `break`, `continue` and
//! `return` in them mean what they would anywhere else.
//!
//! ```text
//! {
//!     let sel = Selector(); let c1 = inbox; c1.watch(sel); ...
//!     let deadline = nowNanos() + d.nanos           // with `after`
//!     var taken = 0; var item1: T1? = null; ...
//!     while taken == 0 {
//!         sel.reset()
//!         item1 = c1.tryReceive()
//!         if item1 != null { taken = 1 } else { ...
//!             if c1.isDrained and ... { taken = -1 } else { sel.wait() }
//!             // or, with `after`: if not sel.waitTill(deadline) { taken = -2 }
//!         }
//!     }
//!     c1.unwatch(sel); ...
//!     if taken == 1 { let msg = item1!!; handle(msg) } else if ... else null
//! }
//! ```

use super::*;
use crate::collect::{Item, name_of};

struct ChannelArm {
    name: Option<(String, TextRange)>,
    /// The channel's type: `Channel`, or another with the same members
    /// (a channel across machines, 29.7).
    adt: AdtId,
    channel: LocalId,
    channel_ty: Ty,
    elem: Ty,
    item: LocalId,
    body: Option<SyntaxNode>,
}

impl BodyCk<'_> {
    /// The item type of `adt<args>` when it can be selected on like a
    /// `Channel`: it has `watch`, `unwatch`, `tryReceive` and `isDrained`.
    fn channel_like(&mut self, adt: AdtId, args: &[Ty]) -> Option<Ty> {
        let members = &self.cx.members[adt.0 as usize];
        let has = |n: &str| matches!(members.get(n), Some(Member::Method(_) | Member::Getter(_)));
        if !(has("watch") && has("unwatch") && has("isDrained")) {
            return None;
        }
        let Some(Member::Method(f)) = members.get("tryReceive").copied() else { return None };
        let generics = self.cx.hir.adts[adt.0 as usize].generics.clone();
        let subst: Vec<_> = generics.into_iter().zip(args.iter().copied()).collect();
        let ret = self.cx.hir.funcs[f.0 as usize].ret;
        let ret = self.cx.hir.subst(ret, &subst);
        self.cx.hir.inner(ret)
    }

    pub(super) fn select_expr(&mut self, node: &SyntaxNode, expect: Expect) -> ExprId {
        let range = node.text_range();
        let adt = |ck: &Self, name: &str| match ck.cx.prelude_item(name) {
            Some(Item::Adt(a)) => Some(a),
            _ => None,
        };
        let (Some(channel), Some(selector), Some(duration)) =
            (adt(self, "Channel"), adt(self, "Selector"), self.cx.hir.duration)
        else {
            return self.error_expr(range);
        };
        let sel_ty = Ty::Adt(selector);
        let mut stmts = Vec::new();
        let sel = self.temp(sel_ty);
        let ctor = self.cx.hir.adts[selector.0 as usize].ctor;
        let make = self.alloc(
            ExprKind::Call { func: ctor, receiver: None, args: Vec::new(), defaults: Vec::new(), targs: Vec::new() },
            sel_ty,
            range,
        );
        stmts.push(Stmt::Let { local: sel, init: Some(make) });

        // The channels, each evaluated once, in order; and `after`.
        let mut arms: Vec<ChannelArm> = Vec::new();
        let mut after: Option<(ExprId, Option<SyntaxNode>, TextRange)> = None;
        for arm in node.children().filter(|n| n.kind() == SELECT_ARM) {
            let arange = arm.text_range();
            let kids: Vec<SyntaxNode> = arm.children().collect();
            if crate::collect::token(&arm, AFTER_KW).is_some() {
                let Some(d) = kids.first() else { continue };
                let d = self.expr(d, Expect::Ty(Ty::Adt(duration)));
                if after.is_some() {
                    self.error(arange, "a `select` has at most one `after` arm");
                }
                after = Some((d, kids.get(1).cloned(), arange));
                continue;
            }
            let (Some(pat), Some(source)) = (kids.first(), kids.get(1)) else { continue };
            let name = match pat.kind() {
                BIND_PAT if crate::collect::token(pat, IS_KW).is_none() => name_of(pat),
                WILDCARD_PAT => None,
                _ => {
                    self.not_yet(pat.text_range(), "a pattern other than a name in a `select` arm");
                    None
                }
            };
            let c = self.expr(source, Expect::Infer);
            let cty = self.ty(c);
            let found = self.cx.hir.adt_of(cty).map(|(a, args)| (a, args.to_vec()));
            let like = found.as_ref().and_then(|(a, args)| self.channel_like(*a, args));
            let elem = match &found {
                Some((a, args)) if *a == channel => args[0],
                Some(_) if like.is_some() => like.unwrap_or(Ty::Error),
                _ if cty == Ty::Error => Ty::Error,
                _ => {
                    let shown = self.show(cty);
                    self.error(
                        source.text_range(),
                        format!("`select` receives from a `Channel`, and this is a `{shown}`"),
                    );
                    Ty::Error
                }
            };
            let local = self.temp(cty);
            stmts.push(Stmt::Let { local, init: Some(c) });
            let item_ty = if elem == Ty::Error { Ty::Error } else { self.cx.hir.nullable(elem) };
            let item = self.temp(item_ty);
            let adt = found.map(|(a, _)| a).unwrap_or(channel);
            arms.push(ChannelArm {
                name,
                adt,
                channel: local,
                channel_ty: cty,
                elem,
                item,
                body: kids.get(2).cloned(),
            });
        }
        if arms.iter().any(|a| a.elem == Ty::Error) {
            return self.error_expr(range);
        }
        if arms.is_empty() && after.is_none() {
            self.error(range, "a `select` needs at least one arm");
            return self.error_expr(range);
        }

        let member = |ck: &Self, adt: AdtId, name: &str| -> Option<FuncId> {
            match ck.cx.members[adt.0 as usize].get(name) {
                Some(Member::Method(f) | Member::Getter(f)) => Some(*f),
                _ => None,
            }
        };
        let call = |ck: &mut Self, adt: AdtId, recv: LocalId, rty: Ty, name: &str, args: Vec<ExprId>, ty: Ty| {
            let func = member(ck, adt, name).expect("the prelude declares it");
            let targs = ck.cx.hir.adt_of(rty).map(|(_, a)| a.to_vec()).unwrap_or_default();
            // A method that reflects on its type's parameters has a body
            // only in its expansion for them: a channel across machines.
            let (func, targs) = match ck.expand(func, &targs, range) {
                Some(Some(x)) => (x, Vec::new()),
                Some(None) => return ck.error_expr(range),
                None => (func, targs),
            };
            let receiver = Some(ck.alloc(ExprKind::Local(recv), rty, range));
            let args = args.into_iter().enumerate().collect();
            ck.alloc(ExprKind::Call { func, receiver, args, defaults: Vec::new(), targs }, ty, range)
        };
        let local = |ck: &mut Self, l: LocalId| {
            let ty = ck.body.locals[l.0 as usize].ty;
            ck.alloc(ExprKind::Local(l), ty, range)
        };
        let int = |ck: &mut Self, v: i128| ck.alloc(ExprKind::Lit(Lit::Int(v)), Ty::Int(IntTy::I64), range);

        for a in &arms {
            let s = local(self, sel);
            let watch = call(self, a.adt, a.channel, a.channel_ty, "watch", vec![s], Ty::Unit);
            stmts.push(Stmt::Expr(watch));
        }
        let deadline = after.as_ref().map(|(d, _, _)| {
            let dl = self.temp(Ty::Int(IntTy::I64));
            let now = match self.cx.prelude_item("nowNanos") {
                Some(Item::Func(f)) => f,
                _ => unreachable!("the prelude declares `nowNanos`"),
            };
            let now = self.alloc(
                ExprKind::Call { func: now, receiver: None, args: Vec::new(), defaults: Vec::new(), targs: Vec::new() },
                Ty::Int(IntTy::I64),
                range,
            );
            let nanos = self.alloc(ExprKind::Field { base: *d, index: 0 }, Ty::Int(IntTy::I64), range);
            let at = self.alloc(ExprKind::Binary(BinOp::Add, now, nanos), Ty::Int(IntTy::I64), range);
            stmts.push(Stmt::Let { local: dl, init: Some(at) });
            dl
        });
        let taken = self.temp(Ty::Int(IntTy::I64));
        let zero = int(self, 0);
        stmts.push(Stmt::Let { local: taken, init: Some(zero) });
        for a in &arms {
            let ty = self.body.locals[a.item.0 as usize].ty;
            let null = self.alloc(ExprKind::Lit(Lit::Null), ty, range);
            stmts.push(Stmt::Let { local: a.item, init: Some(null) });
        }

        // The waiting loop, built from its innermost `else` outwards.
        let set_taken = |ck: &mut Self, v: i128| {
            let target = local(ck, taken);
            let value = int(ck, v);
            let block = ExprKind::Block { stmts: vec![Stmt::Assign { target, value }], tail: None };
            ck.alloc(block, Ty::Unit, range)
        };
        let mut rest = match deadline {
            Some(dl) => {
                let d = local(self, dl);
                let woke = call(self, selector, sel, sel_ty, "waitTill", vec![d], Ty::Bool);
                let timed_out = self.alloc(ExprKind::Unary(UnOp::Not, woke), Ty::Bool, range);
                let then = set_taken(self, -2);
                self.alloc(ExprKind::If { cond: timed_out, then, els: None }, Ty::Unit, range)
            }
            None => {
                let mut drained: Option<ExprId> = None;
                for a in &arms {
                    let d = call(self, a.adt, a.channel, a.channel_ty, "isDrained", Vec::new(), Ty::Bool);
                    drained = Some(match drained {
                        None => d,
                        Some(prev) => self.alloc(ExprKind::Logic(Logic::And, prev, d), Ty::Bool, range),
                    });
                }
                let wait = call(self, selector, sel, sel_ty, "wait", Vec::new(), Ty::Unit);
                match drained {
                    Some(cond) => {
                        let then = set_taken(self, -1);
                        self.alloc(ExprKind::If { cond, then, els: Some(wait) }, Ty::Unit, range)
                    }
                    None => wait,
                }
            }
        };
        for (i, a) in arms.iter().enumerate().rev() {
            let item_ty = self.body.locals[a.item.0 as usize].ty;
            let received = call(self, a.adt, a.channel, a.channel_ty, "tryReceive", Vec::new(), item_ty);
            let target = local(self, a.item);
            let item = local(self, a.item);
            let got = self.alloc(ExprKind::IsNull { value: item, negated: true }, Ty::Bool, range);
            let then = set_taken(self, i as i128 + 1);
            let test = self.alloc(ExprKind::If { cond: got, then, els: Some(rest) }, Ty::Unit, range);
            let block = ExprKind::Block { stmts: vec![Stmt::Assign { target, value: received }], tail: Some(test) };
            rest = self.alloc(block, Ty::Unit, range);
        }
        let reset = call(self, selector, sel, sel_ty, "reset", Vec::new(), Ty::Unit);
        let step = self.alloc(ExprKind::Block { stmts: vec![Stmt::Expr(reset)], tail: Some(rest) }, Ty::Unit, range);
        let t = local(self, taken);
        let z = int(self, 0);
        let waiting = self.alloc(ExprKind::Binary(BinOp::Eq, t, z), Ty::Bool, range);
        let looped = self.alloc(ExprKind::While { cond: waiting, body: step }, Ty::Unit, range);
        stmts.push(Stmt::Expr(looped));
        for a in &arms {
            let s = local(self, sel);
            let unwatch = call(self, a.adt, a.channel, a.channel_ty, "unwatch", vec![s], Ty::Unit);
            stmts.push(Stmt::Expr(unwatch));
        }

        // The arms' bodies, after the loop.
        let discard = matches!(expect, Expect::Discard);
        let mut bodies: Vec<ExprId> = Vec::new();
        let mut first: Option<Ty> = None;
        for a in &arms {
            self.scopes.push();
            let item = local(self, a.item);
            let value = self.alloc(ExprKind::NonNull(item), a.elem, range);
            let bind = match &a.name {
                Some((n, _)) => self.add_local(n.clone(), a.elem, false, false),
                None => self.temp(a.elem),
            };
            let body = match &a.body {
                Some(b) if discard => self.expr(b, Expect::Discard),
                Some(b) => match first {
                    Some(t) => self.expr(b, Expect::Hint(t)),
                    None => self.expr(b, expect),
                },
                None => self.error_expr(range),
            };
            self.scopes.pop();
            if first.is_none() && self.ty(body) != Ty::Never {
                first = Some(self.ty(body));
            }
            let bty = self.ty(body);
            let block = ExprKind::Block { stmts: vec![Stmt::Let { local: bind, init: Some(value) }], tail: Some(body) };
            bodies.push(self.alloc(block, bty, range));
        }
        let after_body = after.map(|(_, b, arange)| match b {
            Some(b) if discard => self.expr(&b, Expect::Discard),
            Some(b) => match first {
                Some(t) => self.expr(&b, Expect::Hint(t)),
                None => self.expr(&b, expect),
            },
            None => self.error_expr(arange),
        });
        if let Some(b) = after_body
            && first.is_none()
            && self.ty(b) != Ty::Never
        {
            first = Some(self.ty(b));
        }

        // The type: the arms' common type, nullable without `after`.
        let mut ty = if discard { Ty::Unit } else { first.unwrap_or(Ty::Never) };
        if !discard {
            for b in bodies.iter().chain(after_body.iter()) {
                let bt = self.ty(*b);
                match self.lub(ty, bt) {
                    Some(t) => ty = t,
                    None => {
                        let (x, y) = (self.show(ty), self.show(bt));
                        self.error_help(
                            self.range(*b),
                            format!("the arms of this `select` have different types: `{x}` and `{y}`"),
                            "every arm must give a value of the same type",
                        );
                        return self.error_expr(range);
                    }
                }
            }
            if after_body.is_none() && ty != Ty::Never {
                ty = self.cx.hir.nullable(ty);
            }
            for b in bodies.iter().chain(after_body.iter()) {
                self.coerce(*b, ty);
            }
        }
        let mut result = match after_body {
            Some(b) => b,
            None if discard => self.alloc(ExprKind::Lit(Lit::Unit), Ty::Unit, range),
            None => self.alloc(ExprKind::Lit(Lit::Null), ty, range),
        };
        let all_never = bodies.iter().all(|b| self.ty(*b) == Ty::Never);
        for (i, b) in bodies.into_iter().enumerate().rev() {
            let t = local(self, taken);
            let k = int(self, i as i128 + 1);
            let cond = self.alloc(ExprKind::Binary(BinOp::Eq, t, k), Ty::Bool, range);
            let ity = if discard { Ty::Unit } else { ty };
            result = self.alloc(ExprKind::If { cond, then: b, els: Some(result) }, ity, range);
        }
        let _ = all_never;
        let rty = self.ty(result);
        self.alloc(ExprKind::Block { stmts, tail: Some(result) }, rty, range)
    }
}
