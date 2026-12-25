// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The built-in constraints of validation (chapter 24.1): which types each
//! may be written on, the type its arguments have there, and the arguments
//! that no value could meet. The checks themselves are written in Dovy, in
//! `std/validation`.

use crate::collect::{Cx, Item};
use crate::{Annotated, AnnotationUse, Diagnostic, ExprKind, FloatTy, FuncId, Hir, Lit, Ty};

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

/// The type of the field `owner` names, without its `?`; `None` when it is
/// not known yet or is not a field.
fn field_ty(cx: &Cx, owner: Annotated) -> Option<Ty> {
    let Annotated::Field(adt, index) = owner else { return None };
    let ty = cx.hir.adts[adt.0 as usize].fields.get(index)?.ty;
    let ty = cx.hir.inner(ty).unwrap_or(ty);
    (ty != Ty::Error).then_some(ty)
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
