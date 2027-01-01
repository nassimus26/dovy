// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The checked bodies of a file's functions as text (`dovy bodies`), for
//! the compiler written in Dovy (`src/compiler/src/check/`) to print the same:
//! for each function of the first file, its result, its locals, and each
//! expression in the order the checker made them, with its kind, what it
//! refers to and its type; then the errors found in the file.

use std::fmt::Write;

use crate::{Arm, Body, Builtin, ExprKind, Hir, InterpPart, Lit, PatKind, Stmt};

/// Text as a string literal writes it: `\\`, `\"`, `\n`, `\r`, `\t`, and
/// other control characters as `\u{..}`.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn lit(l: &Lit) -> String {
    match l {
        Lit::Int(v) => v.to_string(),
        // Floating-point values are compared by type only: the two
        // compilers write their digits differently.
        Lit::Float(_) => "float".into(),
        Lit::Bool(b) => b.to_string(),
        Lit::Char(c) => format!("char {}", *c as u32),
        Lit::Str(s) => quoted(s),
        Lit::Unit => "unit".into(),
        Lit::Null => "null".into(),
    }
}

/// Whether `name` is that of an expansion of a reflective function,
/// `name<Type, ...>` or `name<Type>$n`. Expansions are numbered in the
/// order they are made, which differs while the compiler written in Dovy
/// leaves some bodies out; they are shown by name instead.
fn is_expansion_name(name: &str) -> bool {
    let base = match name.rfind(">$") {
        Some(i) if name[i + 2..].chars().all(|c| c.is_ascii_digit()) && i + 2 < name.len() => &name[..=i],
        _ => name,
    };
    base.ends_with('>')
}

/// A function called: its number, or an expansion's name.
fn func_ref(hir: &Hir, f: usize) -> String {
    let name = &hir.funcs[f].name;
    if !is_expansion_name(name) {
        return format!("f{f}");
    }
    // The same types expanded for another site are numbered in the order
    // they are made too.
    let base = match name.rfind(">$") {
        Some(i) => &name[..=i],
        None => name.as_str(),
    };
    format!("x {base}")
}

fn ids<T: Copy>(items: &[T], id: impl Fn(T) -> u32) -> String {
    items.iter().map(|i| id(*i).to_string()).collect::<Vec<_>>().join(" ")
}

fn builtin(b: Builtin) -> &'static str {
    match b {
        Builtin::Print => "print",
        Builtin::Fail => "fail",
        Builtin::Require => "require",
        Builtin::Assert => "assert",
        Builtin::Convert => "convert",
        Builtin::ByteCount => "byteCount",
        Builtin::CharCount => "charCount",
        Builtin::Intrinsic => "intrinsic",
        Builtin::WaitUntil => "waitUntil",
        Builtin::Identity => "identity",
        Builtin::Address => "address",
        Builtin::Tag => "tag",
        Builtin::ToC => "toC",
        Builtin::FromC => "fromC",
    }
}

fn arms(arms: &[Arm]) -> String {
    let shown: Vec<String> = arms
        .iter()
        .map(|a| {
            let pat = a.pat.map_or("-".to_string(), |p| format!("p{}", p.0));
            let guard = a.guard.map_or(String::new(), |g| format!(" if {}", g.0));
            format!("{pat}{guard} -> {}", a.body.0)
        })
        .collect();
    shown.join(", ")
}

fn stmt(s: &Stmt) -> String {
    match s {
        Stmt::Let { local, init: Some(e) } => format!("let l{} = {}", local.0, e.0),
        Stmt::Let { local, init: None } => format!("let l{}", local.0),
        Stmt::Expr(e) => e.0.to_string(),
        Stmt::Use { local, init, close } => format!("use l{} = {} close {}", local.0, init.0, close.0),
        Stmt::Assign { target, value } => format!("{} = {}", target.0, value.0),
        Stmt::CompoundAssign { target, op, value } => format!("{} {op:?}= {}", target.0, value.0),
    }
}

fn kind(hir: &Hir, k: &ExprKind) -> String {
    let show = |t| hir.show(t);
    match k {
        ExprKind::Lit(l) => format!("Lit {}", lit(l)),
        ExprKind::Local(l) => format!("Local l{}", l.0),
        ExprKind::SizeParam(p) => format!("SizeParam {}", hir.params[p.0 as usize].name),
        ExprKind::Lambda { params, body, captures, .. } => {
            format!("Lambda ({}) {} captures ({})", ids(params, |l| l.0), body.0, ids(captures, |l| l.0))
        }
        ExprKind::Async(e) => format!("Async {}", e.0),
        ExprKind::Await(e) => format!("Await {}", e.0),
        ExprKind::CCallback(f) => format!("CCallback f{}", f.0),
        ExprKind::CallC { callee, args } => format!("CallC {} ({})", callee.0, ids(args, |e| e.0)),
        ExprKind::Upcast(e) => format!("Upcast {}", e.0),
        ExprKind::CallValue { callee, args } => format!("CallValue {} ({})", callee.0, ids(args, |e| e.0)),
        ExprKind::Field { base, index } => format!("Field {}.{index}", base.0),
        ExprKind::Call { func, receiver, args, defaults, targs } => {
            let mut out = format!("Call {}", func_ref(hir, func.0 as usize));
            if let Some(r) = receiver {
                let _ = write!(out, " on {}", r.0);
            }
            let args: Vec<String> = args.iter().map(|(p, e)| format!("{p}:{}", e.0)).collect();
            let _ = write!(out, " ({})", args.join(" "));
            if !defaults.is_empty() {
                let _ = write!(out, " defaults ({})", ids(defaults, |d| d as u32));
            }
            if !targs.is_empty() {
                let targs: Vec<String> = targs.iter().map(|t| show(*t)).collect();
                let _ = write!(out, " <{}>", targs.join(", "));
            }
            out
        }
        ExprKind::New { adt, fields } => format!("New {} ({})", hir.adts[adt.0 as usize].name, ids(fields, |e| e.0)),
        ExprKind::Variant { adt, variant, fields } => {
            let adt = &hir.adts[adt.0 as usize];
            let fields: Vec<String> = fields.iter().map(|(f, e)| format!("{f}:{}", e.0)).collect();
            format!("Variant {}.{} ({})", adt.name, adt.variants[*variant].name, fields.join(" "))
        }
        ExprKind::Match { scrutinee, arms: a } => {
            let on = scrutinee.map_or("-".to_string(), |s| s.0.to_string());
            format!("Match {on} {{{}}}", arms(a))
        }
        ExprKind::Builtin(b, args) => format!("Builtin {} ({})", builtin(*b), ids(args, |e| e.0)),
        ExprKind::Lift(e) => format!("Lift {}", e.0),
        ExprKind::ToDyn(e) => format!("ToDyn {}", e.0),
        ExprKind::NonNull(e) => format!("NonNull {}", e.0),
        ExprKind::TypeTest { value, target, negated } => {
            format!("TypeTest {} {}{}", value.0, if *negated { "not " } else { "" }, show(*target))
        }
        ExprKind::Downcast(e) => format!("Downcast {}", e.0),
        ExprKind::Cast { value, target, optional } => {
            format!("Cast {} {}{}", value.0, if *optional { "? " } else { "" }, show(*target))
        }
        ExprKind::Matches { value, pat } => format!("Matches {} p{}", value.0, pat.0),
        ExprKind::IsNull { value, negated } => format!("IsNull {}{}", if *negated { "not " } else { "" }, value.0),
        ExprKind::Try(e) => format!("Try {}", e.0),
        ExprKind::Elvis { value, default } => format!("Elvis {} {}", value.0, default.0),
        ExprKind::SafeAccess { base, tmp, access } => format!("SafeAccess {} l{} {}", base.0, tmp.0, access.0),
        ExprKind::Unary(op, e) => format!("Unary {op:?} {}", e.0),
        ExprKind::Binary(op, l, r) => format!("Binary {op:?} {} {}", l.0, r.0),
        ExprKind::Logic(op, l, r) => format!("Logic {op:?} {} {}", l.0, r.0),
        ExprKind::Block { stmts, tail } => {
            let stmts: Vec<String> = stmts.iter().map(stmt).collect();
            let tail = tail.map_or(String::new(), |t| format!(" tail {}", t.0));
            format!("Block [{}]{tail}", stmts.join("; "))
        }
        ExprKind::If { cond, then, els } => {
            let els = els.map_or(String::new(), |e| format!(" else {}", e.0));
            format!("If {} then {}{els}", cond.0, then.0)
        }
        ExprKind::While { cond, body } => format!("While {} {}", cond.0, body.0),
        ExprKind::ForEach { var, list, body } => format!("ForEach l{} in {} {}", var.0, list.0, body.0),
        ExprKind::ListLit(items) => format!("ListLit ({})", ids(items, |e| e.0)),
        ExprKind::ForRange { var, start, end, inclusive, body } => {
            let dots = if *inclusive { ".." } else { "..<" };
            format!("ForRange l{} in {}{dots}{} {}", var.0, start.0, end.0, body.0)
        }
        ExprKind::Return(Some(e)) => format!("Return {}", e.0),
        ExprKind::Return(None) => "Return".into(),
        ExprKind::Break(0) => "Break".into(),
        ExprKind::Continue(0) => "Continue".into(),
        ExprKind::Break(n) => format!("Break {n}"),
        ExprKind::Continue(n) => format!("Continue {n}"),
        ExprKind::Interp(parts) => {
            let parts: Vec<String> = parts
                .iter()
                .map(|p| match p {
                    InterpPart::Text(t) => quoted(t),
                    InterpPart::Expr(e) => e.0.to_string(),
                })
                .collect();
            format!("Interp ({})", parts.join(" "))
        }
        ExprKind::Error => "Error".into(),
    }
}

fn pat(hir: &Hir, body: &Body, k: &PatKind) -> String {
    let fields =
        |fs: &[(usize, crate::PatId)]| fs.iter().map(|(i, p)| format!("{i}:p{}", p.0)).collect::<Vec<_>>().join(" ");
    let _ = body;
    match k {
        PatKind::Wild => "Wild".into(),
        PatKind::Bind(l) => format!("Bind l{}", l.0),
        PatKind::Lit(l) => format!("Lit {}", lit(l)),
        PatKind::Range { lo, hi, inclusive } => {
            format!("Range {}{}{}", lit(lo), if *inclusive { ".." } else { "..<" }, lit(hi))
        }
        PatKind::List { before, after, rest, whole } => {
            let whole = whole.map_or(String::new(), |l| format!(" whole l{}", l.0));
            format!(
                "List ({}) ({}){}{whole}",
                ids(before, |p| p.0),
                ids(after, |p| p.0),
                if *rest { " rest" } else { "" }
            )
        }
        PatKind::Variant { adt, variant, fields: fs } => {
            let adt = &hir.adts[adt.0 as usize];
            format!("Variant {}.{} ({})", adt.name, adt.variants[*variant].name, fields(fs))
        }
        PatKind::Fields { adt, fields: fs } => format!("Fields {} ({})", hir.adts[adt.0 as usize].name, fields(fs)),
        PatKind::Or(ps) => format!("Or ({})", ids(ps, |p| p.0)),
        PatKind::Null => "Null".into(),
        PatKind::Some(p) => format!("Some p{}", p.0),
        PatKind::Type { target, bind } => {
            let bind = bind.map_or(String::new(), |l| format!(" l{}", l.0));
            format!("Type {}{bind}", hir.show(*target))
        }
    }
}

/// The dump of `hir`'s functions declared in file 0, then `errors`, the
/// diagnostics of that file as `(start, message)`.
pub(crate) fn dump(hir: &Hir, errors: &[(usize, String)]) -> String {
    let mut out = dump_files(hir, |file| file == 0);
    for (at, message) in errors {
        let _ = writeln!(out, "error {at}: {message}");
    }
    out
}

/// The bodies of the functions written in the files `shown` accepts.
pub(crate) fn dump_files(hir: &Hir, shown: impl Fn(usize) -> bool) -> String {
    let mut out = String::new();
    for (i, f) in hir.funcs.iter().enumerate() {
        if !shown(f.span.file) {
            continue;
        }
        let Some(body) = &f.body else { continue };
        let id = if is_expansion_name(&f.name) { "x".to_string() } else { i.to_string() };
        let _ = writeln!(out, "fun {id} {}: {}", f.name, hir.show(f.ret));
        for (l, local) in body.locals.iter().enumerate() {
            let flags = format!(
                "{}{}{}",
                if local.mutable { "var " } else { "" },
                if local.boxed { "boxed " } else { "" },
                if local.inout { "inout " } else { "" }
            );
            let _ = writeln!(out, "  l{l} {flags}{}: {}", local.name, hir.show(local.ty));
        }
        if !body.params.is_empty() {
            let _ = writeln!(out, "  params {}", ids(&body.params, |l| l.0));
        }
        for (p, pt) in body.pats.iter().enumerate() {
            let _ = writeln!(out, "  p{p} {}: {}", pat(hir, body, &pt.kind), hir.show(pt.ty));
        }
        for (e, expr) in body.exprs.iter().enumerate() {
            let _ = writeln!(out, "  {e} {}: {}", kind(hir, &expr.kind), hir.show(expr.ty));
        }
        if let Some(root) = body.root {
            let _ = writeln!(out, "  root {}", root.0);
        }
    }
    out
}
