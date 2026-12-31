// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a piece of code does with one variable, for the loops that work on
//! a list in place (27.5 and 14.5).

use crate::{Body, ExprId, ExprKind, FuncDef, Hir, InterpPart, LocalId, Stmt};

/// Whether parameter `p` of `def` is only read during the call, as `ok`
/// allows it: the list of `Simd.load(list, start)`, or a parameter that a
/// function whose body is such a load hands on to it.
fn lent(
    hir: &Hir,
    def: &FuncDef,
    args: &[(usize, ExprId)],
    p: usize,
    ok: &dyn Fn(&FuncDef, &[(usize, ExprId)]) -> bool,
) -> bool {
    if def.name == "Simd.load" || def.name == "Simd.loadPartial" {
        return p == 0 && ok(def, args);
    }
    let Some(body) = def.body.as_ref().filter(|_| matches!(def.kind, crate::FuncKind::Free)) else { return false };
    let Some(ExprKind::Call { func, args: inner, .. }) = body.single().map(|e| &body.expr(e).kind) else {
        return false;
    };
    let load = hir.func(*func);
    let Some(x) = body.params.get(p).filter(|_| def.params.len() == body.params.len()) else { return false };
    load.name == "Simd.load"
        && ok(load, inner)
        && inner.iter().all(|(q, a)| {
            (*q == 0 && matches!(body.expr(*a).kind, ExprKind::Local(l) if l == *x))
                || only(hir, body, *a, *x, false, &|_, _| false)
        })
}

/// Whether `e` uses the variable `x` only as `ok` allows: each call with
/// `x` as its receiver must satisfy `ok`, `x` is never assigned or given
/// to an `inout` parameter, and, unless `reads`, it is never used as a
/// value either (which would share the list it holds). Anything this does
/// not know counts as another use.
pub fn only(
    hir: &Hir,
    body: &Body,
    e: ExprId,
    x: LocalId,
    reads: bool,
    ok: &dyn Fn(&FuncDef, &[(usize, ExprId)]) -> bool,
) -> bool {
    let all = |ids: &[ExprId]| ids.iter().all(|a| only(hir, body, *a, x, reads, ok));
    match &body.expr(e).kind {
        ExprKind::Local(l) => reads || *l != x,
        ExprKind::Lit(_) | ExprKind::SizeParam(_) | ExprKind::Break(_) | ExprKind::Continue(_) => true,
        ExprKind::Field { base, .. } => only(hir, body, *base, x, reads, ok),
        ExprKind::Call { func, receiver, args, .. } => {
            let def = &hir.funcs[func.0 as usize];
            let own = receiver.is_some_and(|r| matches!(body.expr(r).kind, ExprKind::Local(l) if l == x));
            if own {
                if !ok(def, args) {
                    return false;
                }
            } else if let Some(r) = receiver {
                // A `mut fun` on an element of `x`, `x[i].add(v)`, changes
                // what `x` holds.
                if matches!(def.kind, crate::FuncKind::Method { mutates: true, .. } | crate::FuncKind::Trait { .. })
                    && element_of(body, *r, x)
                {
                    return false;
                }
                if !only(hir, body, *r, x, reads, ok) {
                    return false;
                }
            }
            // `&x` given to an `inout` parameter changes it.
            args.iter().all(|(p, a)| {
                let inout = def.params.get(*p).is_some_and(|q| q.inout);
                let is_x = matches!(body.expr(*a).kind, ExprKind::Local(l) if l == x);
                !(inout && is_x) && (is_x && lent(hir, def, args, *p, ok) || only(hir, body, *a, x, reads, ok))
            })
        }
        ExprKind::Builtin(_, args) | ExprKind::ListLit(args) => all(args),
        ExprKind::New { fields, .. } => all(fields),
        ExprKind::Variant { fields, .. } => fields.iter().all(|(_, a)| only(hir, body, *a, x, reads, ok)),
        ExprKind::Unary(_, a)
        | ExprKind::Lift(a)
        | ExprKind::NonNull(a)
        | ExprKind::Upcast(a)
        | ExprKind::Downcast(a)
        | ExprKind::Try(a) => only(hir, body, *a, x, reads, ok),
        ExprKind::Cast { value, .. } | ExprKind::IsNull { value, .. } => only(hir, body, *value, x, reads, ok),
        ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => {
            only(hir, body, *a, x, reads, ok) && only(hir, body, *b, x, reads, ok)
        }
        ExprKind::Elvis { value, default } => {
            only(hir, body, *value, x, reads, ok) && only(hir, body, *default, x, reads, ok)
        }
        ExprKind::If { cond, then, els } => {
            only(hir, body, *cond, x, reads, ok)
                && only(hir, body, *then, x, reads, ok)
                && els.is_none_or(|e| only(hir, body, e, x, reads, ok))
        }
        ExprKind::While { cond, body: b } => only(hir, body, *cond, x, reads, ok) && only(hir, body, *b, x, reads, ok),
        ExprKind::ForRange { var, start, end, body: b, .. } => {
            *var != x
                && only(hir, body, *start, x, reads, ok)
                && only(hir, body, *end, x, reads, ok)
                && only(hir, body, *b, x, reads, ok)
        }
        ExprKind::ForEach { var, list, body: b } => {
            *var != x && only(hir, body, *list, x, reads, ok) && only(hir, body, *b, x, reads, ok)
        }
        ExprKind::Return(v) => v.is_none_or(|v| only(hir, body, v, x, reads, ok)),
        ExprKind::Interp(parts) => parts.iter().all(|p| match p {
            InterpPart::Text(_) => true,
            InterpPart::Expr(a) => only(hir, body, *a, x, reads, ok),
        }),
        ExprKind::Block { stmts, tail } => {
            let target_is_x = |t: ExprId| matches!(body.expr(t).kind, ExprKind::Local(l) if l == x);
            stmts.iter().all(|s| match s {
                // Declared here: not the variable of the code around.
                Stmt::Let { local, init } => *local != x && init.is_none_or(|e| only(hir, body, e, x, reads, ok)),
                Stmt::Expr(e) => only(hir, body, *e, x, reads, ok),
                Stmt::Use { .. } => false,
                Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. } => {
                    !target_is_x(*target)
                        && only(hir, body, *target, x, reads, ok)
                        && only(hir, body, *value, x, reads, ok)
                }
            }) && tail.is_none_or(|t| only(hir, body, t, x, reads, ok))
        }
        _ => false,
    }
}

/// Whether `e` is reached from the variable `x` through calls on it:
/// `x[i]`, `x[i][j]`.
fn element_of(body: &Body, e: ExprId, x: LocalId) -> bool {
    match &body.expr(e).kind {
        ExprKind::Call { receiver: Some(r), .. } => {
            matches!(body.expr(*r).kind, ExprKind::Local(l) if l == x) || element_of(body, *r, x)
        }
        _ => false,
    }
}
