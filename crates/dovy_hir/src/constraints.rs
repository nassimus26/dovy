// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The built-in constraints of validation (chapter 24.1): which types each
//! may be written on, the type its arguments have there, and the arguments
//! that no value could meet. The checks themselves are written in Dovy, in
//! `std/validation`.

use crate::collect::{Cx, Item};
use crate::comptime::{Interp, V};
use crate::{
    Annotated, AnnotationUse, Body, Diagnostic, ExprId, ExprKind, FloatTy, FuncId, FuncKind, Hir, Lit, Span, Stmt, Ty,
};

/// What a constraint is written on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum On {
    /// Any number, `Decimal` or `Duration`.
    Number,
    /// An integer or `Decimal`.
    Exact,
    /// A string.
    Text,
    /// A string or a collection.
    Sized,
    List,
    /// A string or a number of the language.
    Constant,
    Time,
}

fn on(name: &str) -> Option<On> {
    Some(match name {
        "Range" | "Positive" | "NonNegative" | "Negative" => On::Number,
        "Digits" => On::Exact,
        "NotBlank" | "Pattern" | "Email" | "Url" | "Uuid" | "IpAddress" | "Hostname" => On::Text,
        "Length" | "NotEmpty" => On::Sized,
        "Distinct" => On::List,
        "OneOf" => On::Constant,
        "Past" | "PastOrPresent" | "Future" | "FutureOrPresent" => On::Time,
        _ => return None,
    })
}

/// Whether the prelude's annotation `name` is a constraint.
pub fn is_constraint(name: &str) -> bool {
    on(name).is_some()
}

impl On {
    fn describe(self) -> &'static str {
        match self {
            On::Number => "a number, a `Decimal` or a `Duration`",
            On::Exact => "an integer or a `Decimal`",
            On::Text => "a `String`",
            On::Sized => "a string or a collection",
            On::List => "a `List`",
            On::Constant => "a string or a number",
            On::Time => "a date or a time",
        }
    }
}

/// The type of the field `owner` names, or of the type argument inside it,
/// without its `?`; `None` when it is not known yet or is not a field.
fn field_ty(cx: &Cx, owner: Annotated) -> Option<Ty> {
    let (adt, index, place) = match owner {
        Annotated::Field(adt, index) => (adt, index, 0),
        Annotated::Place(adt, index, place) => (adt, index, place),
        _ => return None,
    };
    let ty = place_ty(&cx.hir, cx.hir.adts[adt.0 as usize].fields.get(index)?.ty, place)?;
    let ty = cx.hir.inner(ty).unwrap_or(ty);
    (ty != Ty::Error).then_some(ty)
}

/// The type at `place` inside `ty`.
pub(crate) fn place_ty(hir: &Hir, ty: Ty, place: u32) -> Option<Ty> {
    let mut ty = ty;
    for k in crate::annotations::place_path(place) {
        ty = *hir.adt_of(hir.inner(ty).unwrap_or(ty))?.1.get(k)?;
    }
    Some(ty)
}

/// Whether `ty` implements the prelude's trait `name`.
fn has_trait(cx: &Cx, ty: Ty, name: &str) -> bool {
    let (Some((adt, _)), Some(Item::Trait(t))) = (cx.hir.adt_of(ty), cx.prelude_item(name)) else { return false };
    cx.hir.adts[adt.0 as usize].impls.iter().any(|i| i.trait_ref.trait_ == t)
}

fn is_prelude(cx: &Cx, ty: Ty, name: &str) -> bool {
    matches!((cx.hir.adt_of(ty), cx.prelude_item(name)), (Some((a, _)), Some(Item::Adt(b))) if a == b)
}

fn fits(cx: &Cx, on: On, ty: Ty) -> bool {
    // A field of a type parameter's type is known where it is checked.
    if matches!(ty, Ty::Param(_)) {
        return true;
    }
    let list = || is_prelude(cx, ty, "List");
    match on {
        On::Number => {
            matches!(ty, Ty::Int(_) | Ty::Float(_))
                || is_prelude(cx, ty, "Duration")
                || has_trait(cx, ty, "__ConstrainedNumber")
        }
        On::Exact => matches!(ty, Ty::Int(_)) || has_trait(cx, ty, "__ConstrainedNumber"),
        On::Text => ty == Ty::Str,
        On::Sized => {
            ty == Ty::Str
                || list()
                || is_prelude(cx, ty, "Set")
                || is_prelude(cx, ty, "Map")
                || cx.hir.adt_of(ty).is_some_and(|(a, _)| cx.pkgs.names[cx.adt_pkg[a.0 as usize]] == "std.collections")
        }
        On::List => list(),
        On::Constant => matches!(ty, Ty::Str | Ty::Int(_) | Ty::Float(_)),
        On::Time => has_trait(cx, ty, "__ConstrainedTime"),
    }
}

/// Why the built-in constraint `name` cannot be written on `owner`.
pub(crate) fn misfit(cx: &Cx, name: &str, owner: Annotated) -> Option<String> {
    let on = on(name)?;
    if let Annotated::Place(adt, index, place) = owner {
        let outer = match crate::annotations::outer_place(place) {
            0 => Annotated::Field(adt, index),
            p => Annotated::Place(adt, index, p),
        };
        let holder = field_ty(cx, outer)?;
        if !["List", "Set", "Map"].iter().any(|n| is_prelude(cx, holder, n)) {
            let shown = cx.hir.show(holder);
            return Some(format!(
                "a constraint on a type argument checks what a `List`, `Set` or `Map` holds, not `{shown}`"
            ));
        }
    }
    let ty = field_ty(cx, owner)?;
    if fits(cx, on, ty) {
        return None;
    }
    Some(format!("`@{name}` is written on {}, not on `{}`", on.describe(), cx.hir.show(ty)))
}

/// The type the parameter `param` of the built-in constraint `name` has on
/// `owner`: the bounds of `@Range` and the constants of `@OneOf` are values
/// of the field's type. `None` when it is the one declared.
pub(crate) fn arg_ty(cx: &mut Cx, name: &str, param: &str, owner: Annotated) -> Option<Ty> {
    let ty = field_ty(cx, owner)?;
    match (name, param) {
        ("Range", "min" | "max") => {
            let bound = match ty {
                // Compared as `f64`, which holds every value of the others.
                Ty::Float(_) => Ty::Float(FloatTy::F64),
                Ty::Int(crate::IntTy::U64) => ty,
                _ if is_prelude(cx, ty, "Duration") => ty,
                // Written as a float: its shortest text is the number
                // written, which the check reads exactly.
                _ if has_trait(cx, ty, "__ConstrainedNumber") => Ty::Float(FloatTy::F64),
                _ => return None,
            };
            Some(cx.hir.nullable(bound))
        }
        ("OneOf", "values") if matches!(ty, Ty::Int(_) | Ty::Float(_)) => {
            let Some(Item::Adt(list)) = cx.prelude_item("List") else { return None };
            Some(cx.hir.app(list, vec![ty]))
        }
        _ => None,
    }
}

/// The value of a computed argument.
enum Arg {
    Null,
    Num(f64),
    Str(String),
    Other,
}

fn arg(hir: &Hir, u: &AnnotationUse, param: &str) -> Arg {
    let def = &hir.annotation_defs[u.ann.0 as usize];
    let read = |f: &FuncId| {
        let body = hir.funcs[f.0 as usize].body.as_ref()?;
        let mut e = body.root?;
        loop {
            e = match &body.expr(e).kind {
                ExprKind::Lift(x) => *x,
                // A `Duration` is its nanoseconds.
                ExprKind::New { fields, .. } if fields.len() == 1 => fields[0],
                ExprKind::Lit(Lit::Null) => return Some(Arg::Null),
                ExprKind::Lit(Lit::Int(n)) => return Some(Arg::Num(*n as f64)),
                ExprKind::Lit(Lit::Float(x)) => return Some(Arg::Num(*x)),
                ExprKind::Lit(Lit::Str(s)) => return Some(Arg::Str(s.clone())),
                _ => return Some(Arg::Other),
            };
        }
    };
    def.params.iter().position(|p| p.name == param).and_then(|i| u.args.get(i)).and_then(read).unwrap_or(Arg::Other)
}

/// The uses of the built-in constraints outside the standard library's
/// prelude, with their names.
fn uses(hir: &Hir) -> impl Iterator<Item = (&str, &AnnotationUse)> {
    hir.annotations.iter().filter_map(|u| {
        let name = hir.builtin_name_of(u.ann)?;
        on(name).map(|_| (name, u))
    })
}

/// The patterns of `@Pattern`, once computed, to check as `Regex("...")`
/// is (chapter 17.4).
pub(crate) fn patterns(hir: &Hir) -> Vec<(crate::Span, String)> {
    uses(hir)
        .filter(|(name, _)| *name == "Pattern")
        .filter_map(|(_, u)| match arg(hir, u, "regex") {
            Arg::Str(s) => Some((hir.funcs[u.args[0].0 as usize].span, s)),
            _ => None,
        })
        .collect()
}

/// Arguments no value could meet, or that say nothing, once computed.
pub(crate) fn check_args(hir: &Hir) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    for (name, u) in uses(hir) {
        let mut error = |message: String, help: Option<String>| {
            out.push(Diagnostic { file: u.span.file, range: u.span.range, message, help });
        };
        match name {
            "Range" | "Length" => {
                let (min, max) = (arg(hir, u, "min"), arg(hir, u, "max"));
                if matches!((&min, &max), (Arg::Null, Arg::Null)) {
                    error(
                        format!("`@{name}` has no bound"),
                        Some(format!("write both, `@{name}(1..10)`, or one: `min = 1` or `max = 10`")),
                    );
                }
                if let (Arg::Num(a), Arg::Num(b)) = (&min, &max)
                    && a > b
                {
                    error(format!("no value meets this `@{name}`: its `min` is above its `max`"), None);
                }
                if name == "Length"
                    && let Arg::Num(b) = max
                    && b < 0.0
                {
                    error("no value meets this `@Length`: its `max` is below zero".into(), None);
                }
            }
            "Digits" => {
                for p in ["integer", "fraction"] {
                    if let Arg::Num(n) = arg(hir, u, p)
                        && n < 0.0
                    {
                        error(format!("`{p}` of `@Digits` is a number of digits, zero or above"), None);
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// A constant given to a constrained field, checked by the compiler, or a
/// constructor call of constants, whose `init` rules are run (24.1).
pub(crate) struct ConstantSite {
    /// The function it is written in.
    owner: FuncId,
    /// The constant, or the constructor's call.
    value: ExprId,
    /// The check of the field; `None` to run the constructor.
    check: Option<FuncId>,
    /// The type of the value being made.
    of: String,
    /// The call that checks the constant when the program runs, which is
    /// left out once the compiler has.
    kept: Option<ExprId>,
}

/// Whether `e` is made of literals, constants and what the prelude makes
/// of them, such as `5.seconds`.
fn is_constant(hir: &Hir, consts: &dyn Fn(FuncId) -> bool, body: &Body, e: ExprId) -> bool {
    let all = |xs: &[ExprId]| xs.iter().all(|x| is_constant(hir, consts, body, *x));
    match &body.exprs[e.0 as usize].kind {
        ExprKind::Lit(_) => true,
        ExprKind::Unary(_, x) | ExprKind::Lift(x) => all(&[*x]),
        ExprKind::Binary(_, a, b) => all(&[*a, *b]),
        ExprKind::ListLit(xs) | ExprKind::Builtin(crate::Builtin::Convert, xs) => all(xs),
        ExprKind::Call { func, receiver, args, .. } => {
            let xs: Vec<ExprId> = receiver.iter().copied().chain(args.iter().map(|(_, x)| *x)).collect();
            consts(*func) || (!xs.is_empty() && hir.funcs[func.0 as usize].span.file == hir.prelude_file && all(&xs))
        }
        ExprKind::Block { .. } => map_entries(hir, body, e).is_some_and(|xs| all(&xs)),
        _ => false,
    }
}

/// The keys and values of the map literal `e`, which is a block that makes
/// an empty map and sets each entry.
fn map_entries(hir: &Hir, body: &Body, e: ExprId) -> Option<Vec<ExprId>> {
    let kind = |x: ExprId| &body.exprs[x.0 as usize].kind;
    let ExprKind::Block { stmts, tail: Some(tail) } = kind(e) else { return None };
    let (Stmt::Let { local, init: Some(make) }, sets) = stmts.split_first()? else { return None };
    let ExprKind::Call { func, receiver: None, args, .. } = kind(*make) else { return None };
    let is_map = matches!(hir.funcs[func.0 as usize].kind, FuncKind::Ctor { adt } if Some(adt) == hir.map);
    let holder = |x: ExprId| matches!(kind(x), ExprKind::Local(l) if l == local);
    if !is_map || !args.is_empty() || !holder(*tail) {
        return None;
    }
    let mut out = Vec::new();
    for s in sets {
        let Stmt::Expr(set) = s else { return None };
        let ExprKind::Call { receiver: Some(r), args, .. } = kind(*set) else { return None };
        if !holder(*r) {
            return None;
        }
        out.extend(args.iter().map(|(_, x)| *x));
    }
    Some(out)
}

/// The checks the constructor `ctor` makes, each with the parameter that
/// gives the field its value.
fn ctor_checks(hir: &Hir, ctor: FuncId) -> Vec<(usize, FuncId)> {
    let def = &hir.funcs[ctor.0 as usize];
    let (FuncKind::Ctor { adt }, Some(body)) = (def.kind, &def.body) else { return Vec::new() };
    let adt = &hir.adts[adt.0 as usize];
    let mut out = Vec::new();
    for e in &body.exprs {
        let ExprKind::Call { func, args, .. } = &e.kind else { continue };
        if !hir.funcs[func.0 as usize].name.starts_with("__ruled<") {
            continue;
        }
        let Some(ExprKind::Field { index, .. }) = args.first().map(|(_, a)| &body.exprs[a.0 as usize].kind) else {
            continue;
        };
        // An inherited field gets what the constructor passes on.
        if *index < adt.inherited {
            continue;
        }
        let Some(param) = def.params.iter().position(|p| p.name == adt.fields[*index].name) else { continue };
        // `init` may give a `var` field another value.
        let local = body.params.get(param);
        let changed = body.exprs.iter().any(|e| {
            let ExprKind::Block { stmts, .. } = &e.kind else { return false };
            stmts.iter().any(|s| {
                let (Stmt::Assign { target, .. } | Stmt::CompoundAssign { target, .. }) = s else { return false };
                matches!(&body.exprs[target.0 as usize].kind, ExprKind::Local(l) if Some(l) == local)
            })
        });
        if !changed {
            out.push((param, *func));
        }
    }
    out
}

/// The prelude's `check`.
fn rule_function(hir: &Hir) -> Option<FuncId> {
    (0..hir.funcs.len())
        .map(|i| FuncId(i as u32))
        .find(|f| hir.funcs[f.0 as usize].name == "check" && hir.funcs[f.0 as usize].span.file == hir.prelude_file)
}

/// The constants the program's own code gives to constrained fields.
pub(crate) fn constant_sites(cx: &Cx) -> Vec<ConstantSite> {
    let hir = &cx.hir;
    let mut out = Vec::new();
    let is_const = |f: FuncId| matches!(cx.sources[f.0 as usize], crate::collect::Source::Const { .. });
    let rule = rule_function(hir);
    let mut ctors: std::collections::HashMap<FuncId, (Vec<(usize, FuncId)>, bool)> = Default::default();
    for (i, def) in hir.funcs.iter().enumerate() {
        let std = cx.pkgs.file_pkg.get(def.span.file).is_some_and(|p| cx.pkgs.names[*p].starts_with("std."));
        if def.span.file == hir.prelude_file || std {
            continue;
        }
        let owner = FuncId(i as u32);
        // The defaults of a constructor's parameters.
        if let FuncKind::Ctor { adt } = def.kind {
            for (p, check) in ctor_checks(hir, owner) {
                if let Some(d) = def.params[p].default
                    && let Some(body) = &hir.funcs[d.0 as usize].body
                    && let Some(root) = body.root
                    && is_constant(hir, &is_const, body, root)
                {
                    let of = hir.adts[adt.0 as usize].name.clone();
                    out.push(ConstantSite { owner: d, value: root, check: Some(check), of, kept: None });
                }
            }
        }
        let Some(body) = &def.body else { continue };
        for (k, e) in body.exprs.iter().enumerate() {
            let at = ExprId(k as u32);
            let ExprKind::Call { func, args, .. } = &e.kind else { continue };
            let callee = &hir.funcs[func.0 as usize];
            if let FuncKind::Ctor { adt } = callee.kind {
                if body.may_break.contains(&at) {
                    continue;
                }
                let (checks, ruled) = ctors.entry(*func).or_insert_with(|| {
                    let ruled = callee.body.as_ref().is_some_and(|b| {
                        b.exprs.iter().any(|e| matches!(&e.kind, ExprKind::Call { func, .. } if Some(*func) == rule))
                    });
                    (ctor_checks(hir, *func), ruled)
                });
                if checks.is_empty() && !*ruled {
                    continue;
                }
                let of = hir.adts[adt.0 as usize].name.clone();
                let mut all = true;
                for (p, a) in args {
                    if !is_constant(hir, &is_const, body, *a) {
                        all = false;
                        continue;
                    }
                    for (_, check) in checks.iter().filter(|(q, _)| q == p) {
                        out.push(ConstantSite { owner, value: *a, check: Some(*check), of: of.clone(), kept: None });
                    }
                }
                if *ruled && all {
                    out.push(ConstantSite { owner, value: at, check: None, of, kept: None });
                }
            } else if callee.name.starts_with("__kept<")
                && let Some((_, a)) = args.first()
                && is_constant(hir, &is_const, body, *a)
                && let Some(check) = callee.body.as_ref().and_then(|b| {
                    b.exprs.iter().find_map(|e| match &e.kind {
                        ExprKind::Call { func, .. } if hir.funcs[func.0 as usize].name.starts_with("__ruled<") => {
                            Some(*func)
                        }
                        _ => None,
                    })
                })
            {
                let of = callee.name["__kept<".len()..].split([',', '<']).next().unwrap_or("").to_string();
                out.push(ConstantSite { owner, value: *a, check: Some(check), of, kept: Some(at) });
            }
        }
    }
    out
}

/// Each constant checked by running what the program would run. What the
/// compiler cannot run, such as `@Past`, is left to the program.
pub(crate) fn check_constants(hir: &mut Hir, sites: Vec<ConstantSite>) -> Vec<Diagnostic> {
    let mut diags: Vec<Diagnostic> = Vec::new();
    if sites.is_empty() {
        return diags;
    }
    let refuse = |span: Span, of: &str, what: String| Diagnostic {
        file: span.file,
        range: span.range,
        message: format!("this breaks a constraint of `{of}`: {what}"),
        help: Some(format!("for a value that may be wrong, `{of}.checked(...)` gives a `Result`")),
    };
    let fails: Vec<Span> = rule_function(hir)
        .and_then(|f| hir.funcs[f.0 as usize].body.as_ref())
        .map(|b| {
            let fail = |e: &&crate::Expr| matches!(e.kind, ExprKind::Builtin(crate::Builtin::Fail, _));
            b.exprs.iter().filter(fail).map(|e| e.span).collect()
        })
        .unwrap_or_default();
    let mut proven = Vec::new();
    let mut it = Interp::new(hir, Box::new(|_| false));
    for s in sites {
        let span = |it: &mut Interp| {
            let body = it.hir().funcs[s.owner.0 as usize].body.as_ref();
            body.map(|b| b.exprs[s.value.0 as usize].span)
        };
        let Some(span) = span(&mut it) else { continue };
        let Some(check) = s.check else {
            let covers = |d: &Diagnostic| d.file == span.file && span.range.contains_range(d.range);
            if diags.iter().any(covers) {
                continue;
            }
            if let Err(e) = it.eval_in(s.owner, s.value)
                && fails.contains(&e.span)
            {
                diags.push(refuse(span, &s.of, e.message));
            }
            continue;
        };
        let Ok(value) = it.eval_in(s.owner, s.value) else { continue };
        let Ok(V::List(found)) = it.eval_call(check, vec![value, V::List(Default::default())]) else { continue };
        let said: Vec<String> = found
            .iter()
            .filter_map(|v| match v {
                V::Val(a) => match a.fields.as_slice() {
                    [V::Str(path), V::Str(message), ..] => Some(format!("{path}: {message}")),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        if !said.is_empty() {
            diags.push(refuse(span, &s.of, said.join("; ")));
        } else if let Some(kept) = s.kept {
            proven.push((s.owner, kept, s.value));
        }
    }
    drop(it);
    for (f, kept, value) in proven {
        if let Some(body) = &mut hir.funcs[f.0 as usize].body {
            body.exprs[kept.0 as usize].kind = body.exprs[value.0 as usize].kind.clone();
        }
    }
    diags
}
