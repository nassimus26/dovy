// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The built-in constraints of validation (chapter 24.1): which types each
//! may be written on, the type its arguments have there, and the arguments
//! that no value could meet. The checks themselves are written in Dovy, in
//! `src/std/validation`.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, Item};
use crate::comptime::{Interp, V};
use crate::{
    AdtId, AnnId, Annotated, AnnotationUse, Body, Diagnostic, ExprId, ExprKind, FloatTy, FuncId, FuncKind, Hir, Lit,
    Param, Rule, Span, Stmt, Ty,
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

impl Hir {
    /// Whether `ann` is a constraint: a built-in one, or one of the
    /// program's own, declared as `Constraint<T>`.
    pub fn is_constraint(&self, ann: AnnId) -> bool {
        let def = &self.annotation_defs[ann.0 as usize];
        !def.rules.is_empty() || (def.builtin && is_constraint(&def.name))
    }

    /// The rule of the constraint `ann` that checks a `ty`.
    pub(crate) fn rule_of(&self, ann: AnnId, ty: Ty) -> Option<&Rule> {
        let rules = &self.annotation_defs[ann.0 as usize].rules;
        let exact = rules.iter().find(|r| r.trait_.is_none() && r.ty == ty);
        exact.or_else(|| self.rule_for(ann, self.adt_of(ty)?.0))
    }

    /// The rule of the constraint `ann` that checks every `adt`: one for
    /// it, or for a trait it or a class it extends implements.
    pub(crate) fn rule_for(&self, ann: AnnId, adt: AdtId) -> Option<&Rule> {
        self.annotation_defs[ann.0 as usize].rules.iter().find(|r| {
            let Some(t) = r.trait_ else { return self.adt_of(r.ty).is_some_and(|(a, _)| a == adt) };
            let mut at = Some(adt);
            while let Some(a) = at {
                let def = &self.adts[a.0 as usize];
                if def.impls.iter().any(|i| i.trait_ref.trait_ == t) {
                    return true;
                }
                at = def.parent.and_then(|p| self.adt_of(p)).map(|(p, _)| p);
            }
            false
        })
    }
}

/// `annotation Even on Field : Constraint<Int> { fun isValid(value: Int): Bool = ... }`:
/// its functions, each taking the annotation's arguments first.
pub(crate) fn declare(cx: &mut Cx, file: usize, ann: AnnId, decl: &SyntaxNode) {
    let name = cx.hir.annotation_defs[ann.0 as usize].name.clone();
    // The type nodes `T` of its parents `Constraint<T>`.
    let mut checked: Vec<SyntaxNode> = Vec::new();
    let parents = decl.children().filter(|n| n.kind() == PARENTS).flat_map(|n| n.children().collect::<Vec<_>>());
    for p in parents.filter(|n| n.kind() == PARENT) {
        let ty = p.children().find(|n| n.kind() == PATH_TYPE);
        let named = ty.as_ref().and_then(|t| t.children().find(|n| n.kind() == PATH)).map(|n| n.text().to_string());
        let args = ty.as_ref().and_then(crate::collect::type_args).unwrap_or_default();
        match named.as_deref() {
            Some("Constraint" | "validation.Constraint") if args.len() == 1 => {
                // An import of the trait is used.
                cx.lookup(file, "Constraint");
                checked.push(args[0].clone());
            }
            Some("Codec" | "codec.Codec") if args.len() == 1 => {
                // An import of the trait is used.
                cx.lookup(file, "Codec");
                crate::codecs::declare(cx, file, ann, decl);
                return;
            }
            Some("FieldRule") if args.is_empty() => {
                crate::codecs::declare_rule(cx, file, ann, decl);
                return;
            }
            _ => cx.error(
                file,
                p.text_range(),
                "an annotation is declared as `Constraint<T>`, where `T` is what it checks, `Codec<T>` or `FieldRule`",
                None,
            ),
        }
    }
    if checked.is_empty() {
        return;
    }
    let body = decl.children().find(|n| n.kind() == BODY);
    let funs: Vec<SyntaxNode> = body.iter().flat_map(|b| b.children().collect::<Vec<_>>()).collect();
    let words = |n: &SyntaxNode| n.text().to_string().split_whitespace().collect::<Vec<_>>().join(" ");
    let mut checks: Vec<(SyntaxNode, Rule)> = Vec::new();
    let mut malformed = false;
    for f in &funs {
        let fname = if f.kind() == FUN_DECL { crate::collect::name_of(f) } else { None };
        let Some((fname, frange)) = fname else {
            cx.error(file, f.text_range(), "the body of a constraint holds its functions only", None);
            continue;
        };
        if fname == "apply" {
            let id = arguments_check(cx, file, &name, f);
            if let Some(id) = id {
                with_arguments(cx, ann, id, file, frange);
            }
            cx.hir.annotation_defs[ann.0 as usize].apply = id;
            continue;
        }
        let (want, count) = match fname.as_str() {
            "isValid" => (Ty::Bool, 1),
            "message" | "field" => (Ty::Str, 0),
            _ => {
                cx.error(
                    file,
                    frange,
                    format!("a constraint has no `{fname}`"),
                    Some("it has `isValid`, `message`, `field` and `apply`; write another function outside it".into()),
                );
                continue;
            }
        };
        let kind = crate::FuncKind::Free;
        let Some(id) = crate::collect::fun_signature(cx, file, f, format!("@{name}.{fname}"), kind, None, false) else {
            continue;
        };
        let written = f.children().any(|n| n.kind() == RET_TYPE);
        let def = &mut cx.hir.funcs[id.0 as usize];
        if def.params.len() != count || (written && def.ret != want && def.ret != Ty::Error) {
            let form = match fname.as_str() {
                "isValid" => "`isValid` takes the value and gives a `Bool`: `fun isValid(value: T): Bool`".to_string(),
                _ => format!("`{fname}` takes nothing and gives a `String`: `fun {fname}(): String`"),
            };
            cx.error(file, frange, form, None);
            malformed |= fname == "isValid";
            continue;
        }
        def.ret = want;
        cx.ret_state[id.0 as usize] = crate::collect::RetState::Known;
        if fname == "isValid" {
            let ty = cx.hir.funcs[id.0 as usize].params[0].ty;
            let node = f
                .descendants()
                .find(|n| n.kind() == PARAM)
                .and_then(|p| crate::collect::written_type(&p))
                .filter(|_| ty != Ty::Error);
            if let Some(node) = node {
                let trait_ = (node.kind() == SOME_TYPE)
                    .then(|| node.children().find(|n| n.kind() == PATH_TYPE))
                    .flatten()
                    .and_then(|t| cx.resolve_trait_ref(file, &t, None))
                    .map(|t| t.trait_);
                checks.push((node, Rule { ty, trait_, is_valid: id }));
            }
        } else if fname == "message" {
            cx.hir.annotation_defs[ann.0 as usize].message = Some(id);
        } else {
            cx.hir.annotation_defs[ann.0 as usize].field = Some(id);
        }
        with_arguments(cx, ann, id, file, frange);
    }
    for t in &checked {
        match checks.iter().position(|(n, _)| words(n) == words(t)) {
            Some(k) => {
                let (_, rule) = checks.remove(k);
                cx.hir.annotation_defs[ann.0 as usize].rules.push(rule);
            }
            None if malformed => {}
            None => cx.error(
                file,
                t.text_range(),
                format!("`@{name}` does not say what a valid `{}` is", words(t)),
                Some(format!("write `fun isValid(value: {}): Bool` in its body", words(t))),
            ),
        }
    }
    for (n, _) in checks {
        let shown = words(&n);
        cx.error(
            file,
            n.text_range(),
            format!("`@{name}` is not declared for `{shown}`"),
            Some(format!("add `Constraint<{shown}>` after its `:`")),
        );
    }
}

/// Puts the parameters of the annotation `ann` before those of its
/// function `f`.
pub(crate) fn with_arguments(cx: &mut Cx, ann: AnnId, f: FuncId, file: usize, range: TextRange) {
    let own: Vec<Param> = cx.hir.annotation_defs[ann.0 as usize]
        .params
        .iter()
        .map(|p| Param { name: p.name.clone(), ty: p.ty, default: None, inout: false, lazy: false, variadic: false })
        .collect();
    let value = cx.hir.funcs[f.0 as usize].params.first().map(|p| p.name.clone());
    if let Some(v) = value.filter(|v| own.iter().any(|p| p.name == *v)) {
        cx.error(file, range, format!("`{v}` names the value and an argument of the annotation"), None);
    }
    cx.hir.funcs[f.0 as usize].params.splice(0..0, own);
}

/// `comptime fun apply(target: Decl) { if n <= 0 { target.error("...") } }`
/// of a constraint, as a function that fails with the error's message.
fn arguments_check(cx: &mut Cx, file: usize, name: &str, fun: &SyntaxNode) -> Option<FuncId> {
    let target = fun.descendants().find(|n| n.kind() == PARAM).and_then(|p| crate::collect::name_of(&p));
    let block = fun.descendants().find(|n| n.kind() == BLOCK);
    let (Some((target, _)), Some(block)) = (target, block) else {
        cx.error(
            file,
            fun.text_range(),
            "`apply` of a constraint checks its arguments: `comptime fun apply(target: Decl) { ... }`",
            None,
        );
        return None;
    };
    // Names of the same length, so the code keeps its positions.
    let from = format!("{target}.error");
    let to = format!("{:width$}", "fail", width = from.len());
    let text = block.text().to_string();
    let inner = text.strip_prefix('{')?.strip_suffix('}')?.replace(&from, &to);
    let offset = usize::from(block.text_range().start()) + 1;
    crate::wrap::placed_fun(cx, file, block.text_range(), &format!("@{name}.apply"), "fun apply() {", offset, &inner)
}

/// Why the constraint `ann` cannot be written on `owner`.
pub(crate) fn misfit(cx: &Cx, ann: AnnId, owner: Annotated) -> Option<String> {
    let def = &cx.hir.annotation_defs[ann.0 as usize];
    let name = &def.name;
    let on = if def.builtin { on(name) } else { None };
    if on.is_none() && def.rules.is_empty() {
        return None;
    }
    let own = |shown: String| {
        let what: Vec<String> = def
            .rules
            .iter()
            .map(|r| match r.trait_ {
                Some(t) => format!("a type that implements `{}`", cx.hir.traits[t.0 as usize].name),
                None => format!("`{}`", cx.hir.show(r.ty)),
            })
            .collect();
        format!("`@{name}` checks {}, not {shown}", what.join(" or "))
    };
    if let Annotated::Adt(adt) | Annotated::Place(adt, crate::annotations::WHOLE, _) = owner {
        let shown = &cx.hir.adts[adt.0 as usize].name;
        return cx.hir.rule_for(ann, adt).is_none().then(|| own(format!("`{shown}`")));
    }
    if let Annotated::Place(adt, index, place) = owner
        && crate::annotations::layer_of(place).0 > 0
    {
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
    let Some(on) = on else { return cx.hir.rule_of(ann, ty).is_none().then(|| own(format!("`{}`", cx.hir.show(ty)))) };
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

/// What `apply` of the program's own constraints says about the arguments
/// of each use.
fn own_arguments(hir: &mut Hir) -> Vec<Diagnostic> {
    let applied: Vec<(FuncId, AnnotationUse)> = hir
        .annotations
        .iter()
        .filter_map(|u| Some((hir.annotation_defs[u.ann.0 as usize].apply?, u.clone())))
        .collect();
    let mut out: Vec<Diagnostic> = Vec::new();
    if applied.is_empty() {
        return out;
    }
    let mut it = Interp::new(hir, Box::new(|_| false));
    for (apply, u) in applied {
        let args: Result<Vec<V>, _> = u.args.iter().map(|a| it.eval_call(*a, Vec::new())).collect();
        let Ok(args) = args else { continue };
        if let Err(e) = it.eval_call(apply, args) {
            // At the argument given to the composed annotation, if one was.
            let outside = |s: &Span| s.file != u.span.file || !u.span.range.contains_range(s.range);
            let at = u.args.iter().map(|a| it.hir().funcs[a.0 as usize].span).find(outside);
            let at = at.filter(|_| layered(u.owner)).unwrap_or(u.span);
            let d = Diagnostic { file: at.file, range: at.range, message: e.message, help: None };
            // Said once for a use a composed annotation repeats.
            if !out.iter().any(|o| o.file == d.file && o.range == d.range && o.message == d.message) {
                out.push(d);
            }
        }
    }
    out
}

/// Whether a composed annotation brings what is written on `owner`.
fn layered(owner: Annotated) -> bool {
    matches!(owner, Annotated::Place(_, _, p) if crate::annotations::layer_of(p).1 > 0)
}

/// What makes the answer of a function depend on more than its arguments,
/// by the name of the prelude's function that does it.
const IMPURE: &[(&str, &str)] = &[
    ("nowNanos", "reads the clock"),
    ("__clockWallNanos", "reads the clock"),
    ("__wallNanos", "reads the clock"),
    ("__cpuNanos", "reads the clock"),
    ("__sleepFor", "waits"),
    ("__clockSettle", "waits"),
    ("__clockGroup", "changes shared state"),
    ("__cancelTask", "cancels a task"),
    ("readLine", "reads the input"),
    ("__printError", "prints"),
    ("__fs", "reads or writes files"),
    ("__fsNow", "reads or writes files"),
    ("__fsStatus", "reads or writes files"),
    ("__argAt", "reads the command line"),
    ("__argCount", "reads the command line"),
    ("__setExitStatus", "sets the exit status"),
    ("__contextGet", "reads the context"),
    ("__contextSwap", "changes the context"),
    ("__atomicAdd", "changes shared state"),
    ("__atomicCas", "changes shared state"),
    ("__atomicLoad", "reads shared state"),
    ("__atomicStore", "changes shared state"),
    ("__atomicSwap", "changes shared state"),
];

/// What the expression `e` does that a constraint may not, itself.
pub(crate) fn impure(hir: &Hir, e: &ExprKind) -> Option<&'static str> {
    match e {
        ExprKind::Builtin(crate::Builtin::Print, _) => Some("prints"),
        ExprKind::Builtin(crate::Builtin::WaitUntil, _) => Some("waits"),
        ExprKind::Async(_) | ExprKind::Await(_) => Some("starts or waits for a task"),
        ExprKind::CallC { .. } => Some("calls C code"),
        ExprKind::Call { func, .. } => {
            let f = &hir.funcs[func.0 as usize];
            if hir.foreign.contains(func) {
                return Some("calls C code");
            }
            let short = f.name.rsplit('.').next().unwrap_or(&f.name);
            let own = f.span.file == hir.prelude_file;
            IMPURE.iter().find(|(n, _)| own && *n == short).map(|(_, what)| *what)
        }
        _ => None,
    }
}

/// `isValid` of the program's own constraints runs every time a value is
/// made or changed, so it may use the value and the annotation's arguments
/// only: whatever else one reaches is an error, at the call in it.
pub(crate) fn check_pure(hir: &Hir) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut known: std::collections::HashMap<FuncId, Option<&'static str>> = Default::default();
    // What `f` does that a constraint may not, itself or through a call.
    fn reaches(
        hir: &Hir,
        f: FuncId,
        known: &mut std::collections::HashMap<FuncId, Option<&'static str>>,
    ) -> Option<&'static str> {
        if let Some(k) = known.get(&f) {
            return *k;
        }
        known.insert(f, None);
        let mut found = None;
        for e in hir.funcs[f.0 as usize].body.iter().flat_map(|b| &b.exprs) {
            found = impure(hir, &e.kind).or_else(|| match &e.kind {
                ExprKind::Call { func, .. } => reaches(hir, *func, known),
                _ => None,
            });
            if found.is_some() {
                break;
            }
        }
        known.insert(f, found);
        found
    }
    for def in &hir.annotation_defs {
        for r in &def.rules {
            for e in hir.funcs[r.is_valid.0 as usize].body.iter().flat_map(|b| &b.exprs) {
                let what = impure(hir, &e.kind).or_else(|| match &e.kind {
                    ExprKind::Call { func, .. } => reaches(hir, *func, &mut known),
                    _ => None,
                });
                if let Some(what) = what {
                    out.push(Diagnostic {
                        file: e.span.file,
                        range: e.span.range,
                        message: format!(
                            "`isValid` of `@{}` depends on the value and the annotation's arguments only, and this {what}",
                            def.name
                        ),
                        help: Some("it runs every time a value is made or changed, and gives the same answer for the same value".into()),
                    });
                    break;
                }
            }
        }
    }
    out
}

/// Why `text`, the `message` of the constraint `name`, says nothing for
/// one of its `{argument}`s.
fn unknown_placeholder(hir: &Hir, u: &AnnotationUse, name: &str, text: &str) -> Option<String> {
    let params = &hir.annotation_defs[u.ann.0 as usize].params;
    let own: Vec<&str> =
        params.iter().map(|p| p.name.as_str()).filter(|p| !matches!(*p, "message" | "messageKey" | "groups")).collect();
    for piece in text.split('{').skip(1) {
        let Some((word, _)) = piece.split_once('}') else { continue };
        let is_name = !word.is_empty() && word.chars().all(|c| c.is_ascii_alphanumeric());
        if is_name && !own.contains(&word) {
            let has = match own.is_empty() {
                true => "it takes none".to_string(),
                false => {
                    format!("it has {}", own.iter().map(|p| format!("`{{{p}}}`")).collect::<Vec<_>>().join(" and "))
                }
            };
            return Some(format!("`{{{word}}}` is not an argument of `@{name}`: {has}"));
        }
        if own.contains(&word) && matches!(arg(hir, u, word), Arg::Null) {
            return Some(format!("`{{{word}}}` is not given to this `@{name}`"));
        }
    }
    None
}

/// Arguments no value could meet, or that say nothing, once computed.
pub(crate) fn check_args(hir: &mut Hir) -> Vec<Diagnostic> {
    let mut out = own_arguments(hir);
    let hir = &*hir;
    for (name, u) in uses(hir) {
        if let Arg::Str(text) = arg(hir, u, "message")
            && let Some(message) = unknown_placeholder(hir, u, name, &text)
        {
            out.push(Diagnostic { file: u.span.file, range: u.span.range, message, help: None });
        }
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
    /// It is an argument or the result of the function `of`.
    argument: bool,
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

/// The check that `checks`, made for a signature, does of its parameter
/// number `k`.
fn argument_check(hir: &Hir, checks: FuncId, k: usize) -> Option<FuncId> {
    let body = hir.funcs[checks.0 as usize].body.as_ref()?;
    let local = body.params.get(k)?;
    body.exprs.iter().find_map(|e| match &e.kind {
        ExprKind::Call { func, args, .. } if hir.funcs[func.0 as usize].name.starts_with("__ruled<") => {
            let (_, a) = args.first()?;
            matches!(&body.exprs[a.0 as usize].kind, ExprKind::Local(l) if l == local).then_some(*func)
        }
        _ => None,
    })
}

/// The prelude's function `name`.
fn rule_function(hir: &Hir, name: &str) -> Option<FuncId> {
    (0..hir.funcs.len())
        .map(|i| FuncId(i as u32))
        .find(|f| hir.funcs[f.0 as usize].name == name && hir.funcs[f.0 as usize].span.file == hir.prelude_file)
}

/// The constants the program's own code gives to constrained fields.
pub(crate) fn constant_sites(cx: &Cx) -> Vec<ConstantSite> {
    let hir = &cx.hir;
    let mut out = Vec::new();
    let is_const = |f: FuncId| matches!(cx.sources[f.0 as usize], crate::collect::Source::Const { .. });
    let rule = rule_function(hir, "check");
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
                    out.push(ConstantSite {
                        owner: d,
                        value: root,
                        check: Some(check),
                        of,
                        argument: false,
                        kept: None,
                    });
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
                        b.exprs.iter().any(|e| {
                            matches!(&e.kind, ExprKind::Call { func, .. } if Some(*func) == rule
                            || hir.funcs[func.0 as usize].name == "__broken")
                        })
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
                        out.push(ConstantSite {
                            owner,
                            value: *a,
                            check: Some(*check),
                            of: of.clone(),
                            argument: false,
                            kept: None,
                        });
                    }
                }
                if *ruled && all {
                    out.push(ConstantSite { owner, value: at, check: None, of, argument: false, kept: None });
                }
            } else if let Some(s) = cx.signatures.get(func)
                && let Some(checks) = s.check
            {
                for (p, a) in args {
                    if let Some(k) = s.params.iter().position(|i| i == p)
                        && is_constant(hir, &is_const, body, *a)
                        && let Some(check) = argument_check(hir, checks, k)
                    {
                        let of = callee.name.clone();
                        out.push(ConstantSite { owner, value: *a, check: Some(check), of, argument: true, kept: None });
                    }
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
                let argument = cx.signatures.values().any(|s| hir.adts[s.adt.0 as usize].name == of);
                out.push(ConstantSite { owner, value: *a, check: Some(check), of, argument, kept: Some(at) });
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
    let fails: Vec<Span> = rule_function(hir, "__ruleBroken")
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
            let mut d = refuse(span, &s.of, said.join("; "));
            if s.argument {
                d.help = None;
            }
            diags.push(d);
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
