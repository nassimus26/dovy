// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The compact formats a type derives (chapter 24.2): `@Derive(Binary)` on
//! a type that cannot be written in that format is an error at the type,
//! which names the field. The packages check the same at each call, for a
//! type without the annotation.

use dovy_syntax::SyntaxNode;
use dovy_syntax::ast::{self, AstNode};

use crate::collect::{Cx, Item, Member, RetState, Source};
use crate::ty::{FloatTy, IntTy};
use crate::{AdtId, AdtKind, Annotated, Span, Ty};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Binary,
    Avro,
    Proto,
}

impl Format {
    pub fn named(name: &str) -> Option<Format> {
        match name {
            "Binary" => Some(Format::Binary),
            "Avro" => Some(Format::Avro),
            "Proto" => Some(Format::Proto),
            _ => None,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Format::Binary => "Binary",
            Format::Avro => "Avro",
            Format::Proto => "Proto",
        }
    }
}

/// `@Derive(Binary)` on `adt`, with the place of the name.
#[derive(Debug, Clone, Copy)]
pub struct Derived {
    pub adt: AdtId,
    pub format: Format,
    pub span: Span,
}

/// The formats the `@Skip` of a field names, then its direction, each by
/// the last name of the path written; a direction left out is `null`.
pub(crate) fn skip_on(cx: &Cx, adt: AdtId, index: usize) -> Option<Vec<String>> {
    let owner = Annotated::Field(cx.hir.declaring(adt, index), index);
    let used = cx.hir.builtin_on(owner, "Skip")?;
    let last = |f: &crate::FuncId| match &cx.sources[f.0 as usize] {
        Source::Default { expr, .. } => last_name(&expr.text().to_string()),
        _ => String::new(),
    };
    Some(used.args.iter().map(last).collect())
}

/// The last name of a path: `Json` for `Format.Json`.
pub(crate) fn last_name(path: &str) -> String {
    path.rsplit('.').next().unwrap_or("").trim().to_string()
}

/// Whether a field is not in what is written in `format`.
fn left_out(cx: &Cx, adt: AdtId, index: usize, format: Format) -> bool {
    skip_on(cx, adt, index).is_some_and(|mut used| {
        let on = used.pop().unwrap_or_default();
        on != "Decode" && (used.is_empty() || used.iter().any(|f| f == format.name()))
    })
}

pub(crate) fn check(cx: &mut Cx) {
    check_ids(cx);
    for d in std::mem::take(&mut cx.derived_formats) {
        let def = &cx.hir.adts[d.adt.0 as usize];
        let args: Vec<Ty> = def.generics.iter().map(|p| Ty::Param(*p)).collect();
        let name = def.name.clone();
        let ty = if args.is_empty() { Ty::Adt(d.adt) } else { cx.hir.app(d.adt, args) };
        let mut path = Vec::new();
        let Some(reason) = unfit(cx, ty, d.format, &mut path, &mut Vec::new()) else { continue };
        let format = d.format.name();
        let message = match path.is_empty() {
            true => format!("`{name}` cannot be written as {format}: it is {reason}"),
            false => format!("`{name}` cannot be written as {format}: its `{}` is {reason}", path.join(".")),
        };
        let help = match (path.is_empty(), d.format) {
            (true, _) => "write a `value` with what it holds instead".to_string(),
            (false, _) => format!("leave it out with `@Skip(Format.{format})`, or give it a type that is only data"),
        };
        cx.error(d.span.file, d.span.range, message, Some(help));
    }
}

/// Why a `ty` cannot be written in `format`, with the fields that lead
/// there in `path`; `None` when it can, as far as its declaration tells.
fn unfit(cx: &mut Cx, ty: Ty, format: Format, path: &mut Vec<String>, seen: &mut Vec<Ty>) -> Option<String> {
    let shown = format!("`{}`", cx.show(ty));
    match ty {
        Ty::Int(IntTy::U64) if format != Format::Proto => {
            return Some(format!("a {shown}, which it has no number for"));
        }
        Ty::Float(f) if !matches!(f, FloatTy::F64 | FloatTy::F32) => {
            return Some(format!("a {shown}, which it has no number for"));
        }
        Ty::Dyn(_) => return Some(format!("{shown}, a trait, whose type is not known to a reader")),
        Ty::Fn(_) => return Some("a function".to_string()),
        Ty::Nullable(_) => {
            let inner = cx.hir.inner(ty)?;
            return unfit(cx, inner, format, path, seen);
        }
        Ty::Adt(_) | Ty::App(_) => {}
        _ => return None,
    }
    if seen.contains(&ty) {
        return None;
    }
    seen.push(ty);
    let (adt, args) = cx.hir.adt_of(ty).map(|(a, x)| (a, x.to_vec()))?;
    let is = |cx: &Cx, name: &str| matches!(cx.prelude_item(name), Some(Item::Adt(a)) if a == adt);
    if is(cx, "Bytes") || is(cx, "Duration") {
        return None;
    }
    if crate::codecs::of(cx, Annotated::Adt(adt), Some(format.name())).is_some() {
        return None;
    }
    if format == Format::Proto && cx.hir.text_forms.contains_key(&adt) {
        return None;
    }
    let whole = ["List", "Set", "Array"].iter().any(|n| is(cx, n));
    if whole || is(cx, "Map") {
        if format == Format::Avro && !whole && !matches!(args[0], Ty::Str | Ty::Param(_)) {
            return Some(format!("a {shown}, and the keys of its maps are strings"));
        }
        if format == Format::Proto && !whole && !proto_key(cx, args[0]) {
            return Some(format!("a {shown}, and the keys of its maps are strings, integers and booleans"));
        }
        for a in args {
            if let Some(reason) = unfit(cx, a, format, path, seen) {
                return Some(reason);
            }
        }
        return None;
    }
    let def = cx.hir.adts[adt.0 as usize].clone();
    let tuple = def.fields.len() > 1 && is(cx, &format!("Tuple{}", def.fields.len()));
    if tuple && format != Format::Binary {
        return Some("a tuple, whose items have no names".to_string());
    }
    if def.kind == AdtKind::Class && format == Format::Binary {
        return Some(format!("a {shown}, a class, whose identity a copy would lose"));
    }
    if is(cx, "Simd") || is(cx, "Mask") {
        return Some(format!("a {shown}, which is for computing; an `Array` holds the same numbers"));
    }
    let subst = cx.hir.adt_subst(ty);
    let mut fields: Vec<(String, Ty)> = Vec::new();
    if def.kind == AdtKind::Enum {
        for v in &def.variants {
            fields.extend(v.fields.iter().map(|f| (format!("{}.{}", v.name, f.name), f.ty)));
        }
    } else {
        for (i, f) in def.fields.iter().enumerate() {
            let owner = Annotated::Field(cx.hir.declaring(adt, i), i);
            let coded = crate::codecs::of(cx, owner, Some(format.name())).is_some();
            let ruled =
                cx.hir.annotations_on(owner).any(|u| cx.hir.annotation_defs[u.ann.0 as usize].include.is_some());
            if !coded && !ruled && !left_out(cx, adt, i, format) {
                fields.push((f.name.clone(), f.ty));
            }
        }
    }
    for (name, t) in fields {
        let t = cx.hir.subst(t, &subst);
        path.push(name);
        if let Some(reason) = unfit(cx, t, format, path, seen) {
            return Some(reason);
        }
        path.pop();
    }
    None
}

/// Whether a map of Protocol Buffers has a `ty` as its key: a string, an
/// integer or a boolean, or a value written as one.
fn proto_key(cx: &mut Cx, ty: Ty) -> bool {
    if matches!(ty, Ty::Str | Ty::Int(_) | Ty::Bool | Ty::Char | Ty::Param(_)) {
        return true;
    }
    let Some((adt, _)) = cx.hir.adt_of(ty) else { return false };
    let timed = ["Duration", "Instant"].contains(&cx.hir.adts[adt.0 as usize].name.as_str());
    if cx.hir.text_forms.contains_key(&adt) {
        return !timed;
    }
    let def = &cx.hir.adts[adt.0 as usize];
    if def.kind != AdtKind::Value || def.fields.len() != 1 || cx.hir.has_builtin(Annotated::Adt(adt), "AsObject") {
        return false;
    }
    let held = def.fields[0].ty;
    let subst = cx.hir.adt_subst(ty);
    let held = cx.hir.subst(held, &subst);
    proto_key(cx, held)
}

/// The numbers that `@Id` of `encoding.binary` gives the fields of a type:
/// each from 1 to 536870911, and only once.
fn check_ids(cx: &mut Cx) {
    let mut seen: std::collections::HashMap<(AdtId, i64), String> = std::collections::HashMap::new();
    for i in 0..cx.hir.annotations.len() {
        let used = &cx.hir.annotations[i];
        let def = &cx.hir.annotation_defs[used.ann.0 as usize];
        let Annotated::Field(adt, index) = used.owner else { continue };
        if def.builtin || def.name != "Id" || def.params.len() != 1 || def.params[0].name != "value" {
            continue;
        }
        let Some(Source::Default { expr, .. }) = used.args.first().map(|f| &cx.sources[f.0 as usize]) else { continue };
        let Ok(n) = expr.text().to_string().trim().replace('_', "").parse::<i64>() else { continue };
        let span = used.span;
        let field = cx.hir.adts[adt.0 as usize].fields[index].name.clone();
        if !(1..=536_870_911).contains(&n) {
            cx.error(span.file, span.range, "the number of a field is from 1 to 536870911", None);
        } else if let Some(other) = seen.get(&(adt, n)) {
            let message = format!("`{field}` and `{other}` have the same number, {n}");
            cx.error(span.file, span.range, message, Some("give each field its own, and never use one again".into()));
        } else {
            seen.insert((adt, n), field);
        }
    }
}

/// `@EncodedAs(String)` on a type: the formats a person reads write it as
/// `show()` gives it, and read it with its static `parse`.
pub(crate) fn encoded_as(cx: &mut Cx, file: usize, node: &SyntaxNode, owner: Annotated) {
    let range = node.text_range();
    let list = node.children().find_map(ast::ArgList::cast);
    let args: Vec<ast::Arg> = list.iter().flat_map(|l| l.args()).collect();
    let text = |a: &ast::Arg| a.name().is_none() && a.expr().is_some_and(|e| e.text() == "String");
    if args.len() != 1 || !text(&args[0]) {
        cx.error(file, range, "`@EncodedAs` takes the type it is written as, `String`: `@EncodedAs(String)`", None);
        return;
    }
    // On a field, for that field only: a codec that writes its text.
    let field = match owner {
        Annotated::Field(adt, index) => Some(cx.hir.adts[adt.0 as usize].fields[index].ty),
        _ => None,
    };
    let held = field.map(|ty| cx.hir.adt_of(cx.hir.inner(ty).unwrap_or(ty)).map(|(a, _)| a));
    let adt = match (owner, held) {
        (Annotated::Adt(adt), _) | (_, Some(Some(adt))) => adt,
        _ => {
            cx.error(
                file,
                range,
                "`@EncodedAs` is used on a type or a field: a value, a class or an enum that has a text",
                None,
            );
            return;
        }
    };
    let def = &cx.hir.adts[adt.0 as usize];
    let name = def.name.clone();
    if !def.generics.is_empty() {
        cx.error(file, range, format!("`@EncodedAs` is not for a generic type, as `{name}` is"), None);
        return;
    }
    if field.is_none() && cx.hir.text_forms.contains_key(&adt) {
        cx.error(file, range, "`@EncodedAs` is written twice", None);
        return;
    }
    let shows = matches!(cx.members[adt.0 as usize].get("show"), Some(Member::Method(_)));
    let ret = match cx.members[adt.0 as usize].get("parse") {
        Some(Member::Static(f)) if cx.ret_state[f.0 as usize] == RetState::Known => cx.hir.funcs[f.0 as usize].ret,
        _ => Ty::Error,
    };
    let this = Ty::Adt(adt);
    let body = match cx.hir.result_of(ret) {
        _ if !shows => None,
        Some((ok, Ty::Str)) if ok == this => Some(format!("return {name}.parse(text)")),
        Some((ok, _)) if ok == this => {
            Some(format!("return match {name}.parse(text) {{\n    Ok(x) -> Ok(x)\n    Err(e) -> Err(e.message)\n}}"))
        }
        _ if cx.hir.inner(ret) == Some(this) => {
            Some(format!("return Ok({name}.parse(text) ?? return Err(\"`$text` is not a `{name}`\"))"))
        }
        _ => None,
    };
    let Some(body) = body else {
        cx.error(
            file,
            range,
            format!("`{name}` cannot be written as text and read again"),
            Some(format!(
                "give it `fun show(): String` and `pub static fun parse(text: String): {name}?`, or a `Result<{name}, E>`"
            )),
        );
        return;
    };
    if let Some(ty) = field {
        let read = body.strip_prefix("return ").unwrap_or(&body);
        crate::codecs::text_field(cx, file, range, owner, ty, adt, read);
        return;
    }
    let code = format!("fun fromText(text: String): Result<{name}, String> {{\n{body}\n}}\n");
    if let Some(f) = crate::wrap::generated_fun(cx, file, range, &format!("{name}.fromText"), &code) {
        cx.hir.text_forms.insert(adt, f);
    }
}
