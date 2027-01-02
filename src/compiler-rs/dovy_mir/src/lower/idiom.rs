// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Functions whose whole body is an algorithm the compiler knows a faster
//! way to compute, with the same result for every input (chapter 27.5).
//! One is recognised today: the two-row Wagner-Fischer edit distance of
//! the bytes of two strings, which runs as the prelude's
//! `__byteEditDistance` (the bit-parallel algorithm of Myers and Hyyrö).
//!
//! A body is recognised by its checked form, written out with its locals
//! numbered as declared, every call named by the prelude function it
//! reaches (a call to anything else stops the match), and the operands of
//! `+`, `==`, `min` and `max` in a fixed order. The text must be one of
//! [`EDIT_DISTANCE`]: the shapes listed are the function as people write
//! it, so a body that differs in any other way is compiled as written.
//! `@AsWritten` keeps a function from being recognised. The compiler
//! written in Dovy does the same (`src/compiler/src/lower/idiom.dovy`).
//! `DOVY_SHAPES=1` prints the text of each function with the signature,
//! for adding a shape.

use std::collections::HashMap;

use dovy_hir as hir;
use dovy_hir::{BinOp, Builtin, Expr, ExprId, ExprKind, FuncKind, Hir, Lit, Stmt, Ty};

/// The shapes of the two-row edit distance, as [`shape`] writes them: the
/// shorter string along the row, or the first one.
pub const EDIT_DISTANCE: [&str; 2] = [
    "{let l2=if(Le(#(l0),#(l1)),{=l0},{=l1});let l3=if(Le(#(l0),#(l1)),{=l1},{=l0});let l4=#(l2);let l5=#(l3);let l6=List<Int>();let l7=List<Int>();for(l8,0,l4,..,{List.add<Int>(l6;l8);List.add<Int>(l7;0);});for(l9,1,l5,..,{List.set<Int>(l7;0,l9);let l10=String.byteAt(l3;Sub(l9,1));for(l11,1,l4,..,{let l12=if(Eq(String.byteAt(l2;Sub(l11,1)),l10),{=0},{=1});List.set<Int>(l7;l11,min<Int>(Add(List.get<Int>(l6;Sub(l11,1)),l12),min<Int>(Add(1,List.get<Int>(l6;l11)),Add(1,List.get<Int>(l7;Sub(l11,1))))));});let l13=l6;l6:=l7;l7:=l13;});=ret(List.get<Int>(l6;l4))}",
    "{let l2=#(l0);let l3=#(l1);let l4=List<Int>();let l5=List<Int>();for(l6,0,l2,..,{List.add<Int>(l4;l6);List.add<Int>(l5;0);});for(l7,1,l3,..,{List.set<Int>(l5;0,l7);let l8=String.byteAt(l1;Sub(l7,1));for(l9,1,l2,..,{let l10=if(Eq(String.byteAt(l0;Sub(l9,1)),l8),{=0},{=1});List.set<Int>(l5;l9,min<Int>(Add(List.get<Int>(l4;Sub(l9,1)),l10),min<Int>(Add(1,List.get<Int>(l4;l9)),Add(1,List.get<Int>(l5;Sub(l9,1))))));});let l11=l4;l4:=l5;l5:=l11;});=ret(List.get<Int>(l4;l2))}",
];

/// The functions of the program recognised, each with the body it is
/// lowered from instead of its own.
pub fn recognise(hir: &Hir) -> HashMap<hir::FuncId, hir::Body> {
    let mut out = HashMap::new();
    let Some(target) = hir
        .funcs
        .iter()
        .position(|f| f.name == "__byteEditDistance" && f.span.file == hir.prelude_file)
        .map(|i| hir::FuncId(i as u32))
    else {
        return out;
    };
    for (i, def) in hir.funcs.iter().enumerate() {
        let id = hir::FuncId(i as u32);
        if !matches!(def.kind, FuncKind::Free)
            || !def.generics.is_empty()
            || def.span.file == hir.prelude_file
            || def.ret != Ty::INT
            || def.params.len() != 2
            || def.params.iter().any(|p| p.ty != Ty::Str || p.inout || p.lazy || p.variadic)
        {
            continue;
        }
        let Some(body) = &def.body else { continue };
        let Some(root) = body.root else { continue };
        if body.params.len() != 2 || hir.has_builtin(hir::Annotated::Func(id), "AsWritten") {
            continue;
        }
        let text = shape(hir, body, root);
        if std::env::var_os("DOVY_SHAPES").is_some() {
            eprintln!("{}: {text}", def.name);
        }
        if EDIT_DISTANCE.contains(&text.as_str()) {
            out.insert(id, call_body(body, root, target));
        }
    }
    out
}

/// A body that returns `target(a, b)` of the parameters `a` and `b`.
fn call_body(body: &hir::Body, root: ExprId, target: hir::FuncId) -> hir::Body {
    let span = body.expr(root).span;
    let (a, b) = (body.params[0], body.params[1]);
    let keep = a.0.max(b.0) as usize + 1;
    let exprs = vec![
        Expr { kind: ExprKind::Local(a), ty: Ty::Str, span },
        Expr { kind: ExprKind::Local(b), ty: Ty::Str, span },
        Expr {
            kind: ExprKind::Call {
                func: target,
                receiver: None,
                args: vec![(0, ExprId(0)), (1, ExprId(1))],
                defaults: Vec::new(),
                targs: Vec::new(),
            },
            ty: Ty::INT,
            span,
        },
    ];
    hir::Body {
        locals: body.locals[..keep].to_vec(),
        params: body.params.clone(),
        exprs,
        pats: Vec::new(),
        root: Some(ExprId(2)),
        discarded: Vec::new(),
        comptime: Vec::new(),
        comptime_conds: Vec::new(),
        direct: Vec::new(),
        live_lanes: Vec::new(),
        tested: Vec::new(),
        proved: Vec::new(),
        settled: Vec::new(),
        never_taken: Vec::new(),
        may_break: Vec::new(),
        facts: Vec::new(),
        known: Vec::new(),
        conditions: Default::default(),
        late_locals: Vec::new(),
    }
}

/// The text a body is recognised by (see the module's comment); `?` where
/// it has something no recognised shape has.
pub fn shape(hir: &Hir, body: &hir::Body, e: ExprId) -> String {
    let at = |x: ExprId| shape(hir, body, x);
    match &body.expr(e).kind {
        ExprKind::Lit(Lit::Int(v)) => v.to_string(),
        ExprKind::Local(l) => format!("l{}", l.0),
        ExprKind::Builtin(Builtin::ByteCount, xs) if xs.len() == 1 => format!("#({})", at(xs[0])),
        ExprKind::Binary(op, a, b) => {
            let (x, y) = (at(*a), at(*b));
            let (x, y) = if matches!(op, BinOp::Add | BinOp::Eq) && y < x { (y, x) } else { (x, y) };
            format!("{op:?}({x},{y})")
        }
        ExprKind::If { cond, then, els } => {
            let els = els.map_or("_".to_string(), at);
            format!("if({},{},{els})", at(*cond), at(*then))
        }
        ExprKind::Block { stmts, tail } => {
            let mut out = String::from("{");
            for s in stmts {
                out.push_str(&match s {
                    Stmt::Let { local, init: Some(x) } => format!("let l{}={}", local.0, at(*x)),
                    Stmt::Expr(x) => at(*x),
                    Stmt::Assign { target, value } => format!("{}:={}", at(*target), at(*value)),
                    _ => "?".to_string(),
                });
                out.push(';');
            }
            if let Some(t) = tail {
                out.push('=');
                out.push_str(&at(*t));
            }
            out.push('}');
            out
        }
        ExprKind::ForRange { var, start, end, inclusive, body: b } => {
            let range = if *inclusive { ".." } else { "..<" };
            format!("for(l{},{},{},{range},{})", var.0, at(*start), at(*end), at(*b))
        }
        ExprKind::Return(Some(x)) => format!("ret({})", at(*x)),
        ExprKind::Call { func, receiver, args, defaults, targs } => {
            let def = hir.func(*func);
            if def.span.file != hir.prelude_file
                || !defaults.is_empty()
                || targs.len() > 1
                || targs.iter().any(|t| *t != Ty::INT)
                || args.iter().enumerate().any(|(i, (p, _))| *p != i)
            {
                return "?".to_string();
            }
            let mut shown: Vec<String> = args.iter().map(|(_, x)| at(*x)).collect();
            if matches!(def.name.as_str(), "min" | "max") {
                shown.sort();
            }
            let targs = if targs.is_empty() { "" } else { "<Int>" };
            let receiver = receiver.map_or(String::new(), |r| format!("{};", at(r)));
            format!("{}{targs}({receiver}{})", def.name, shown.join(","))
        }
        _ => "?".to_string(),
    }
}
