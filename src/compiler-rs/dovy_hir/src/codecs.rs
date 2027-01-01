// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A type's own encoding (chapter 24.2): `@Codec(C)` on a type or a field,
//! an annotation declared as `Codec<T>`, and `FieldRule`. Each use gives
//! three functions, which write a value, read one and give its shape; the
//! formats call them through reflection (`T.hasCodec`, `T.writeWith`,
//! `T.readWith`, `T.codecShape`, and the same on a field).

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::ast::{self, AstNode};
use dovy_syntax::{SyntaxNode, TextRange};

use crate::annotations::{Via, through};
use crate::collect::{Cx, Item, RetState, Source, fun_signature, name_of};
use crate::{AdtId, AnnCodec, AnnId, Annotated, CodecUse, FuncId, FuncKind, Ty};

/// The name of the format at a place of `Format`: none past the last,
/// where only what holds in every format does, but for one past that,
/// the whole of a value as JSON shows it.
pub(crate) fn format_at(place: usize, formats: &[String]) -> Option<&str> {
    let place = if place == formats.len() + 1 { 0 } else { place };
    formats.get(place).map(String::as_str)
}

/// The codec of `owner` in `format`.
pub(crate) fn of<'a>(cx: &'a Cx, owner: Annotated, format: Option<&str>) -> Option<&'a CodecUse> {
    cx.hir.codecs.iter().find(|u| {
        u.owner == owner && (u.formats.is_empty() || format.is_some_and(|f| u.formats.iter().any(|g| g == f)))
    })
}

/// `name` of the package `encoding.codec`, under a name only generated
/// code of `file` uses; none when the program does not hold the package.
fn runtime(cx: &mut Cx, file: usize, name: &str) -> Option<String> {
    let pkg = cx.pkgs.names.iter().position(|n| n == "std.encoding.codec" || n.ends_with(".std.encoding.codec"))?;
    let item = cx.pkgs.items[pkg].get(name).cloned()?;
    let bound = format!("__dovy_codec{name}");
    cx.insert_item(file, bound.clone(), item);
    Some(bound)
}

/// What a codec does, as the text of three expressions over `x`, `out` and
/// `input`; `read` gives a `Result` of the value.
struct Code {
    write: String,
    read: String,
    shape: String,
}

/// Generates the functions of a codec of `owner`, whose values are of the
/// type `ty`: a null is written as one, and the codec is for the others.
fn add(cx: &mut Cx, file: usize, range: TextRange, owner: Annotated, ty: Ty, formats: Vec<String>, code: &Code) {
    let clash = cx.hir.codecs.iter().any(|u| {
        u.owner == owner
            && (u.formats.is_empty() || formats.is_empty() || u.formats.iter().any(|f| formats.contains(f)))
    });
    if clash {
        let what = if matches!(owner, Annotated::Adt(_)) { "type" } else { "field" };
        cx.error(file, range, format!("this {what} has two codecs for the same format"), None);
        return;
    }
    let names = ["Writer", "Reader", "CodecError", "Shape"].map(|n| runtime(cx, file, n));
    let [Some(writer), Some(reader), Some(error), Some(shape)] = names else { return };
    let n = cx.hir.codecs.len();
    let nullable = matches!(ty, Ty::Nullable(_));
    let Code { write, read, shape: shown } = code;
    let texts = [
        match nullable {
            true => format!(
                "fun __dovy_codecWrite{n}(x: Unit, out: {writer}) {{\n    if x == null {{\n        out.nothing()\n    }} else {{\n        {write}\n    }}\n}}\n"
            ),
            false => format!("fun __dovy_codecWrite{n}(x: Unit, out: {writer}) {{\n    {write}\n}}\n"),
        },
        match nullable {
            true => format!(
                "fun __dovy_codecRead{n}(input: {reader}): Result<Unit, {error}> {{\n    if input.isNull {{\n        return Ok(null)\n    }}\n    return Ok({read}?)\n}}\n"
            ),
            false => {
                format!("fun __dovy_codecRead{n}(input: {reader}): Result<Unit, {error}> {{\n    return {read}\n}}\n")
            }
        },
        match nullable {
            true => format!("fun __dovy_codecShape{n}(): {shape} {{\n    return {shape}.Optional({shown})\n}}\n"),
            false => format!("fun __dovy_codecShape{n}(): {shape} {{\n    return {shown}\n}}\n"),
        },
    ];
    let mut made = Vec::new();
    for (what, text) in ["Write", "Read", "Shape"].iter().zip(&texts) {
        let Some(f) = crate::wrap::generated_fun(cx, file, range, &format!("__dovy_codec{what}{n}"), text) else {
            return;
        };
        made.push(f);
    }
    // The type is put in place of `Unit`: its name may not be known in the
    // file of a composed annotation.
    cx.hir.funcs[made[0].0 as usize].params[0].ty = ty;
    let ret = cx.hir.funcs[made[1].0 as usize].ret;
    if let (Some((result, _)), Some((_, e))) = (cx.hir.adt_of(ret).map(|(a, x)| (a, x.to_vec())), cx.hir.result_of(ret))
    {
        cx.hir.funcs[made[1].0 as usize].ret = cx.hir.app(result, vec![ty, e]);
    }
    cx.hir.codecs.push(CodecUse { owner, formats, write: made[0], read: made[1], shape: made[2] });
}

/// The type of what `owner` holds: a type that has no parameters, or a
/// field's.
fn held(cx: &Cx, owner: Annotated) -> Result<Ty, &'static str> {
    match owner {
        Annotated::Adt(adt) if cx.hir.adts[adt.0 as usize].generics.is_empty() => Ok(Ty::Adt(adt)),
        Annotated::Adt(_) => Err("is not for a generic type"),
        Annotated::Field(adt, index) if cx.hir.adts[adt.0 as usize].generics.is_empty() => {
            Ok(cx.hir.adts[adt.0 as usize].fields[index].ty)
        }
        Annotated::Field(..) => Err("is not for a field of a generic type"),
        _ => Err("is used on a type or on a field"),
    }
}

/// `@Codec(MoneyCodec)` and `@Codec(MoneyCodec, format = Format.Json)`.
pub(crate) fn written(cx: &mut Cx, file: usize, node: &SyntaxNode, owner: Annotated, via: Option<&Via<'_>>) {
    let range = node.text_range();
    let ty = match held(cx, owner) {
        Ok(ty) => ty,
        Err(why) => {
            cx.error(file, range, format!("`@Codec` {why}"), None);
            return;
        }
    };
    let mut codec: Option<SyntaxNode> = None;
    let mut formats = Vec::new();
    let list = node.children().find_map(ast::ArgList::cast);
    let mut malformed = false;
    for a in list.iter().flat_map(|l| l.args()) {
        let Some(e) = a.expr() else { continue };
        let (_, e) = through(via, file, e);
        match a.name().map(|n| n.syntax().text().to_string()).as_deref() {
            None if codec.is_none() && !a.is_spread() => codec = Some(e),
            Some("format") if formats.is_empty() => match named_format(cx, &e) {
                Some(f) => formats.push(f),
                None => malformed = true,
            },
            _ => malformed = true,
        }
    }
    let Some(codec) = codec.filter(|_| !malformed) else {
        cx.error(
            file,
            range,
            "`@Codec` takes the codec, and the one format it is for when it is not for all",
            Some("write `@Codec(MoneyCodec)` or `@Codec(MoneyCodec, format = Format.Json)`".into()),
        );
        return;
    };
    let mut c = codec.text().to_string();
    // A type by its name is the codec it makes without arguments; whether
    // it is a codec of this type.
    let named = (codec.kind() == PATH_EXPR).then(|| cx.lookup(file, &c)).flatten();
    let last = crate::formats::last_name(&c);
    let qualified = codec.kind() == FIELD_EXPR
        && last.starts_with(|c: char| c.is_ascii_uppercase())
        && last.contains(|c: char| c.is_ascii_lowercase());
    if let Some(Item::Adt(a)) = named
        && let Some(of) = codec_type(cx, a)
        && of != cx.hir.inner(ty).unwrap_or(ty)
    {
        let (shown, of) = (cx.hir.show(cx.hir.inner(ty).unwrap_or(ty)), cx.hir.show(of));
        cx.error(file, range, format!("`{c}` is a codec of `{of}`, not of `{shown}`"), None);
        return;
    }
    if qualified || matches!(named, Some(Item::Adt(_))) {
        c.push_str("()");
    }
    let code = Code {
        write: format!("{c}.encode(x, out)"),
        read: format!("{c}.decode(input)"),
        shape: format!("{c}.shape()"),
    };
    add(cx, file, range, owner, ty, formats, &code);
}

/// The `T` of the `Codec<T>` that `adt` implements.
fn codec_type(cx: &Cx, adt: AdtId) -> Option<Ty> {
    cx.hir.adts[adt.0 as usize]
        .impls
        .iter()
        .find(|i| cx.hir.traits[i.trait_ref.trait_.0 as usize].name == "Codec")
        .and_then(|i| i.trait_ref.args.first().copied())
}

fn named_format(cx: &Cx, e: &SyntaxNode) -> Option<String> {
    let name = crate::formats::last_name(&e.text().to_string());
    let known = matches!(cx.prelude_item("Format"), Some(Item::Adt(f))
        if cx.hir.adts[f.0 as usize].variants.iter().any(|v| v.name == name));
    (known && matches!(e.kind(), PATH_EXPR | FIELD_EXPR)).then_some(name)
}

/// The use, just read, of an annotation that is a `Codec<T>`.
pub(crate) fn annotated(cx: &mut Cx, file: usize, range: TextRange, owner: Annotated, ann: AnnId) {
    let def = cx.hir.annotation_defs[ann.0 as usize].clone();
    if def.include.is_some() {
        let more = cx.hir.annotations_on(owner).filter(|u| cx.hir.annotation_defs[u.ann.0 as usize].include.is_some());
        if more.count() > 1 {
            cx.error(file, range, "this field has two rules that say whether it is written", None);
        }
        return;
    }
    let Some(codec) = def.codec else { return };
    let ty = match held(cx, owner) {
        Ok(ty) => ty,
        Err(why) => {
            cx.error(file, range, format!("`@{}` {why}", def.name), None);
            return;
        }
    };
    let bare = cx.hir.inner(ty).unwrap_or(ty);
    if bare != codec.ty {
        let (of, shown) = (cx.hir.show(codec.ty), cx.hir.show(bare));
        cx.error(file, range, format!("`@{}` is a codec of `{of}`, not of `{shown}`", def.name), None);
        return;
    }
    let Some(used) = cx.hir.annotations.last().cloned() else { return };
    // A parameter `formats` says which it is for.
    let mut formats = Vec::new();
    if let Some(k) = def.params.iter().position(|p| p.name == "formats")
        && let Some(Source::Default { expr, .. }) = used.args.get(k).map(|f| cx.sources[f.0 as usize].clone())
    {
        formats = expr.children().filter_map(|e| named_format(cx, &e)).collect();
    }
    let args = crate::wrap::args_text(cx, file, &used.args);
    let args = args.strip_prefix(", ").map(|a| format!("{a}, ")).unwrap_or_default();
    let mut call = |f: FuncId| {
        let name = format!("__dovy_codecOf{}", f.0);
        cx.insert_item(file, name.clone(), Item::Func(f));
        name
    };
    let (encode, decode) = (call(codec.encode), call(codec.decode));
    let shape = codec.shape.map(&mut call);
    let shape = match shape {
        Some(f) => format!("{f}({})", args.trim_end_matches(", ")),
        None => match runtime(cx, file, "Shape") {
            Some(s) => format!("{s}.Text"),
            None => return,
        },
    };
    let code = Code { write: format!("{encode}({args}x, out)"), read: format!("{decode}({args}input)"), shape };
    add(cx, file, range, owner, ty, formats, &code);
}

/// `@EncodedAs(String)` on a field: its text, in the formats a person
/// reads and in Protocol Buffers. `read` gives a `Result<T, String>` of
/// `text`.
pub(crate) fn text_field(cx: &mut Cx, file: usize, range: TextRange, owner: Annotated, ty: Ty, adt: AdtId, read: &str) {
    if let Err(why) = held(cx, owner) {
        cx.error(file, range, format!("`@EncodedAs` {why}"), None);
        return;
    }
    let name = cx.hir.adts[adt.0 as usize].name.clone();
    let bound = format!("__dovy_codecText{}", adt.0);
    cx.insert_item(file, bound.clone(), Item::Adt(adt));
    let n = cx.hir.funcs.len();
    let read = read.replace(&format!("{name}.parse("), &format!("{bound}.parse("));
    let code = format!("fun __dovy_textOf{n}(text: String): Result<{bound}, String> {{\n    return {read}\n}}\n");
    let Some(f) = crate::wrap::generated_fun(cx, file, range, &format!("{name}.fromText"), &code) else { return };
    let of = format!("__dovy_codecOf{}", f.0);
    cx.insert_item(file, of.clone(), Item::Func(f));
    let Some(shape) = runtime(cx, file, "Shape") else { return };
    let Some(parsed) = runtime(cx, file, "__parsed") else { return };
    let formats = ["Json", "Toml", "Yaml", "Csv", "Xml", "Proto"].map(String::from).to_vec();
    let code = Code {
        write: "out.text(\"$x\")".into(),
        read: format!("{parsed}(input) {{ {of}(it) }}"),
        shape: format!("{shape}.Text"),
    };
    add(cx, file, range, owner, ty, formats, &code);
}

/// `annotation Masked(keep: Int) on Field : Codec<String> { ... }`: its
/// functions `encode`, `decode` and `shape`, each taking the annotation's
/// arguments first.
pub(crate) fn declare(cx: &mut Cx, file: usize, ann: AnnId, decl: &SyntaxNode) {
    let name = cx.hir.annotation_defs[ann.0 as usize].name.clone();
    let parent =
        decl.children().find(|n| n.kind() == PARENTS).and_then(|p| p.descendants().find(|n| n.kind() == PATH_TYPE));
    let arg = parent.as_ref().and_then(crate::collect::type_args).and_then(|a| a.into_iter().next());
    let Some(arg) = arg else { return };
    let ty = cx.resolve_type(file, &arg, None);
    let mut found: [Option<FuncId>; 3] = [None; 3];
    for (f, fname, range) in functions(cx, file, decl, "a codec") {
        let Some(k) = ["encode", "decode", "shape"].iter().position(|n| *n == fname) else {
            cx.error(
                file,
                range,
                format!("a codec has no `{fname}`"),
                Some("it has `encode`, `decode` and `shape`; write another function outside it".into()),
            );
            continue;
        };
        let Some(id) = fun_signature(cx, file, &f, format!("@{name}.{fname}"), FuncKind::Free, None, false) else {
            continue;
        };
        let def = &mut cx.hir.funcs[id.0 as usize];
        let written = f.children().any(|n| n.kind() == RET_TYPE);
        let good = match k {
            0 => def.params.len() == 2 && def.params[0].ty == ty,
            1 => def.params.len() == 1 && written,
            _ => def.params.is_empty() && written,
        };
        if k == 0 && !written {
            def.ret = Ty::Unit;
            cx.ret_state[id.0 as usize] = RetState::Known;
        }
        if !good {
            let shown = cx.hir.show(ty);
            let form = match k {
                0 => format!("`encode` takes the value and the writer: `fun encode(x: {shown}, out: Writer)`"),
                1 => format!("`decode` takes the reader: `fun decode(input: Reader): Result<{shown}, CodecError>`"),
                _ => "`shape` takes nothing: `fun shape(): Shape`".into(),
            };
            cx.error(file, range, form, None);
            return;
        }
        crate::constraints::with_arguments(cx, ann, id, file, range);
        found[k] = Some(id);
    }
    if let [Some(encode), Some(decode), shape] = found {
        cx.hir.annotation_defs[ann.0 as usize].codec = Some(AnnCodec { ty, encode, decode, shape });
    } else {
        cx.error(file, arg.text_range(), format!("`@{name}` is a codec, so it has an `encode` and a `decode`"), None);
    }
}

/// `annotation AdminOnly on Field : FieldRule { fun include(...): Bool }`.
pub(crate) fn declare_rule(cx: &mut Cx, file: usize, ann: AnnId, decl: &SyntaxNode) {
    let name = cx.hir.annotation_defs[ann.0 as usize].name.clone();
    let mut done = false;
    for (f, fname, range) in functions(cx, file, decl, "a field's rule") {
        let id = (fname == "include")
            .then(|| fun_signature(cx, file, &f, format!("@{name}.include"), FuncKind::Free, None, false))
            .flatten();
        let good = id.is_some_and(|id| {
            let def = &cx.hir.funcs[id.0 as usize];
            let of = |k: usize| cx.hir.show(def.params[k].ty);
            def.params.len() == 2 && of(0) == "Format" && of(1) == "Direction" && def.ret == Ty::Bool
        });
        let Some(id) = id.filter(|_| good) else {
            cx.error(
                file,
                range,
                "a field's rule has one function, `include`",
                Some("write `fun include(format: Format, direction: Direction): Bool`".into()),
            );
            return;
        };
        crate::constraints::with_arguments(cx, ann, id, file, range);
        cx.hir.annotation_defs[ann.0 as usize].include = Some(id);
        done = true;
    }
    if !done {
        cx.error(file, decl.text_range(), format!("`@{name}` is a `FieldRule`, so it has an `include`"), None);
    }
}

/// The functions of an annotation's body, each with its name and place.
fn functions(cx: &mut Cx, file: usize, decl: &SyntaxNode, what: &str) -> Vec<(SyntaxNode, String, TextRange)> {
    let body = decl.children().find(|n| n.kind() == BODY);
    let mut out = Vec::new();
    for f in body.iter().flat_map(|b| b.children().collect::<Vec<_>>()) {
        match if f.kind() == FUN_DECL { name_of(&f) } else { None } {
            Some((name, range)) => out.push((f, name, range)),
            None => cx.error(file, f.text_range(), format!("the body of {what} holds its functions only"), None),
        }
    }
    out
}
