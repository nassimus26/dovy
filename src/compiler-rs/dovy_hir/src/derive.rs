// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Generated members (chapter 4.8): written as Dovy source, parsed, and
//! checked like members the author wrote, so they follow every rule of
//! the language. Their positions are those of the type's name.

use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{SyntaxNode, TextRange};

use crate::collect::{Cx, Member, Source, name_of};
use crate::{AdtId, AdtKind, Annotated, FuncKind, Ty};

/// Whether `adt` shows its contents: values and enums always, classes
/// with `@Data` or `@Derive(Show)`.
fn shows_contents(cx: &Cx, adt: AdtId) -> bool {
    let def = &cx.hir.adts[adt.0 as usize];
    def.kind != AdtKind::Class
        || cx.hir.has_builtin(Annotated::Adt(adt), "Data")
        || cx.hir.derives.iter().any(|d| d.adt == adt && Some(d.trait_) == cx.hir.show_trait)
}

/// Whether `adt` derives `Eq` and `Hash`: `@Data`, or `@Derive` naming
/// either (each implies the other: equal objects have equal hashes).
fn derives_equality(cx: &Cx, adt: AdtId) -> bool {
    cx.hir.has_builtin(Annotated::Adt(adt), "Data")
        || cx
            .hir
            .derives
            .iter()
            .any(|d| d.adt == adt && (Some(d.trait_) == cx.hir.eq_trait || Some(d.trait_) == cx.hir.hash_trait))
}

/// Parse `text`, a member of `id` written by the compiler, and declare it
/// as a method placed at `at`.
fn add_method(cx: &mut Cx, id: AdtId, file: usize, at: TextRange, member: &str, text: &str) -> Option<crate::FuncId> {
    add_member(cx, id, file, at, member, text, false)
}

/// A generated property, `get` or `static get`, written as Dovy text.
fn add_property(cx: &mut Cx, id: AdtId, file: usize, at: TextRange, member: &str, text: &str, is_static: bool) {
    let name = cx.hir.adts[id.0 as usize].name.clone();
    cx.hir.generated.push((id, text.to_string()));
    // A property is written inside a type.
    let parse = dovy_syntax::parse(&format!("class __Generated {{\n{text}}}\n"));
    assert!(parse.errors().is_empty(), "generated `{member}` of `{name}` parses:\n{text}\n{:?}", parse.errors());
    let Some(node) = parse.syntax().descendants().find(|d| d.kind() == PROPERTY) else { return };
    let generics = cx.hir.adts[id.0 as usize].generics.clone();
    let outer = std::mem::replace(&mut cx.scope, generics);
    let kind = if is_static { FuncKind::Static { adt: id } } else { FuncKind::Method { adt: id, mutates: false } };
    let f = crate::collect::property_signature(cx, file, &node, &name, kind, Some(id), false);
    cx.scope = outer;
    cx.sources[f.0 as usize] = Source::Generated { file, node: node.clone(), at };
    cx.hir.funcs[f.0 as usize].span.range = at;
    // Parsed inside `class __Generated {`: its positions count that line.
    if let Some(base) = cx.write_generated(file, id, member, text) {
        cx.gen_place.insert(f, base - "class __Generated {\n".len() as i64);
    }
    let m = if is_static { Member::StaticGetter(f) } else { Member::Getter(f) };
    cx.members[id.0 as usize].insert(member.into(), m);
}

/// `__dynCall` for each type a program declares (chapter 2.15): its public
/// methods, reached by name from a `dyn` with arguments converted from
/// `dyn`. A method that takes a function, a nullable, `inout`, `lazy` or
/// variadic parameter, is generic or mentions its type's parameters,
/// changes a value, or implements an
/// operator for more than one right operand, is left out.
pub(crate) fn dyn_calls(cx: &mut Cx, adts: &[(AdtId, usize, TextRange)]) {
    let Some(crate::collect::Item::Trait(tr)) = cx.prelude_item("DynCalls") else { return };
    for &(id, file, at) in adts {
        if cx.adt_pkg[id.0 as usize] == cx.pkgs.prelude || cx.members[id.0 as usize].contains_key("__dynCall") {
            continue;
        }
        let own = cx.hir.adts[id.0 as usize].generics.len();
        let mut methods: Vec<(String, crate::FuncId)> = cx.members[id.0 as usize]
            .iter()
            .filter_map(|(n, m)| match m {
                Member::Method(f) => Some((n.clone(), *f)),
                _ => None,
            })
            .collect();
        methods.sort();
        let mut arms = String::new();
        for (name, f) in methods {
            let def = &cx.hir.funcs[f.0 as usize];
            // A method implementing a trait is reached through the trait,
            // so through `dyn` too (`use` closes a `Closeable` held).
            let public = matches!(
                cx.member_vis[id.0 as usize].get(&name),
                None | Some(crate::collect::Vis::Pub) | Some(crate::collect::Vis::PubRead)
            ) || cx.hir.adts[id.0 as usize].impls.iter().any(|i| i.funcs.contains(&f));
            let plain = |t: Ty| !matches!(t, Ty::Fn(_) | Ty::Nullable(_) | Ty::Null);
            if !public
                || name.starts_with("__")
                || matches!(name.as_str(), "show" | "get")
                // An operator implemented once per right operand
                // (`add$2`) is not picked by a name alone.
                || (crate::check::operator_of_method(&name).is_some() && {
                    let second = format!("{}$", def.name);
                    cx.hir.funcs.iter().any(|g| g.name.starts_with(&second))
                })
                || def.generics.len() > own
                || matches!(def.kind, FuncKind::Method { mutates: true, .. })
                || !matches!(def.kind, FuncKind::Method { .. })
                // Only `unsafe` code calls one that is `unsafe`.
                || cx.hir.unsafe_funcs.contains(&f)
                || def.params.iter().any(|p| p.inout || p.lazy || p.variadic || !plain(p.ty))
                // A generic type's own parameters in the signature: the
                // conversions from and to `dyn` are expanded per type,
                // which is not known in the generic body.
                || def.params.iter().any(|p| cx.hir.has_params(p.ty))
                || cx.hir.has_params(def.ret)
            {
                continue;
            }
            let n = def.params.len();
            let args: Vec<String> = (0..n).map(|i| format!("__dynArg(args, {i}, name)")).collect();
            let call = format!("self.{name}({})", args.join(", "));
            let result = if def.ret == Ty::Unit || def.ret == Ty::Never {
                format!("{call}\n            __nullDyn()")
            } else {
                format!("__toDyn({call})")
            };
            arms.push_str(&format!(
                "        \"{name}\" -> {{\n            __dynArity(name, args, {n})\n            {result}\n        }}\n"
            ));
        }
        let text = format!(
            "pub fun __dynCall(name: String, args: List<dyn>): dyn? = match name {{\n{arms}        else -> null\n    }}\n"
        );
        let Some(f) = add_method(cx, id, file, at, "__dynCall", &text) else { continue };
        cx.hir.unlocked.insert(f);
        cx.hir.adts[id.0 as usize].impls.push(crate::Impl {
            trait_ref: crate::TraitRef { trait_: tr, args: Vec::new() },
            funcs: vec![f],
            conds: Vec::new(),
        });
    }
}

/// The types marked `@Derive(Reflect)` implement `Reflectable`, and so do
/// the classes below them (chapter 13.5): the trait's default is expanded
/// for each. `adts` lists superclasses first.
pub(crate) fn reflectable(cx: &mut Cx, adts: &[crate::collect::AdtSyntax]) {
    let Some(crate::collect::Item::Trait(tr)) = cx.prelude_item("Reflectable") else { return };
    let funcs: Vec<crate::FuncId> = cx.hir.trait_def(tr).members.iter().map(|m| m.func).collect();
    let has = |cx: &Cx, id: AdtId| cx.hir.adts[id.0 as usize].impls.iter().any(|i| i.trait_ref.trait_ == tr);
    for a in adts {
        let above = cx.hir.adts[a.id.0 as usize].parent.and_then(|t| cx.hir.adt_of(t)).map(|x| x.0);
        let marked = cx.hir.reflected.iter().any(|(m, _)| *m == a.id);
        if (marked || above.is_some_and(|p| has(cx, p))) && !has(cx, a.id) {
            let trait_ref = crate::TraitRef { trait_: tr, args: Vec::new() };
            cx.hir.adts[a.id.0 as usize].impls.push(crate::Impl { trait_ref, funcs: funcs.clone(), conds: Vec::new() });
            for m in cx.hir.trait_def(tr).members.clone() {
                cx.members[a.id.0 as usize].entry(m.name).or_insert(Member::Method(m.func));
            }
        }
    }
    if !cx.hir.reflected.is_empty() {
        crate::inherit::tables(cx, adts);
    }
}

/// The members of an enum whose variants carry no fields (chapter 2.6):
/// `name`, `parse` and `all`, and with a backing value `raw` and
/// `fromRaw`. A member the enum declares itself wins.
pub(crate) fn enum_members(cx: &mut Cx, adts: &[(AdtId, usize, TextRange)]) {
    for &(id, file, at) in adts {
        let def = cx.hir.adts[id.0 as usize].clone();
        if def.kind != AdtKind::Enum
            || def.variants.is_empty()
            || !def.generics.is_empty()
            || def.variants.iter().any(|v| !v.fields.is_empty())
        {
            continue;
        }
        let name = def.name.clone();
        let short = name.rsplit('.').next().unwrap_or(&name).to_string();
        let free = |cx: &Cx, m: &str| !cx.members[id.0 as usize].contains_key(m);
        let each = |f: &dyn Fn(usize, &str) -> String| -> String {
            def.variants.iter().enumerate().map(|(i, v)| f(i, &v.name)).collect()
        };
        if free(cx, "name") {
            let arms = each(&|_, v| format!("        {short}.{v} -> \"{v}\"\n"));
            add_property(
                cx,
                id,
                file,
                at,
                "name",
                &format!("pub get name: String = match self {{\n{arms}    }}\n"),
                false,
            );
        }
        if free(cx, "parse") {
            let arms = each(&|_, v| format!("        \"{v}\" -> {short}.{v}\n"));
            let text = format!(
                "pub static fun parse(text: String): {short}? = match text {{\n{arms}        else -> null\n    }}\n"
            );
            add_member(cx, id, file, at, "parse", &text, true);
        }
        if free(cx, "all") {
            let list: Vec<String> = def.variants.iter().map(|v| format!("{short}.{}", v.name)).collect();
            let text = format!("pub static get all: List<{short}> = [{}]\n", list.join(", "));
            add_property(cx, id, file, at, "all", &text, true);
        }
        let Some(backing) = cx.hir.backings.get(&id).cloned() else { continue };
        let ty = cx.show(backing.ty);
        let raw = |r: &crate::RawValue| match r {
            crate::RawValue::Int(n) => n.to_string(),
            crate::RawValue::Str(s) => s.clone(),
        };
        if free(cx, "raw") {
            let arms = each(&|i, v| format!("        {short}.{v} -> {}\n", raw(&backing.values[i])));
            add_property(cx, id, file, at, "raw", &format!("pub get raw: {ty} = match self {{\n{arms}    }}\n"), false);
        }
        if free(cx, "fromRaw") {
            let arms = each(&|i, v| format!("        {} -> {short}.{v}\n", raw(&backing.values[i])));
            let text = format!(
                "pub static fun fromRaw(raw: {ty}): {short}? = match raw {{\n{arms}        else -> null\n    }}\n"
            );
            add_member(cx, id, file, at, "fromRaw", &text, true);
        }
    }
}

pub(crate) fn add_member(
    cx: &mut Cx,
    id: AdtId,
    file: usize,
    at: TextRange,
    member: &str,
    text: &str,
    is_static: bool,
) -> Option<crate::FuncId> {
    let name = cx.hir.adts[id.0 as usize].name.clone();
    if member != "__dynCall" {
        cx.hir.generated.push((id, text.to_string()));
    }
    let parse = dovy_syntax::parse(text);
    if !parse.errors().is_empty() {
        // A member written from the user's own signature repeats its
        // mistake, a parameter without a type for one. The file's error
        // is already said; without one, the fault is the compiler's.
        let said = cx.diags.iter().any(|d| d.file == file);
        assert!(said, "generated `{member}` of `{name}` parses:\n{text}\n{:?}", parse.errors());
        return None;
    }
    let node = parse.tree().decls().find(|d| d.kind() == FUN_DECL)?;
    let generics = cx.hir.adts[id.0 as usize].generics.clone();
    let outer = std::mem::replace(&mut cx.scope, generics);
    let kind = if is_static { FuncKind::Static { adt: id } } else { FuncKind::Method { adt: id, mutates: false } };
    let f = crate::collect::method_signature(cx, file, &node, format!("{name}.{member}"), kind, id);
    cx.scope = outer;
    let f = f?;
    if crate::collect::method_annotations(cx, file, &node) == Some(true) {
        cx.hir.parks_locked.push(f);
    }
    cx.sources[f.0 as usize] = Source::Generated { file, node: node.clone(), at };
    cx.hir.funcs[f.0 as usize].span.range = at;
    if member != "__dynCall"
        && member != "__remoteCall"
        && let Some(base) = cx.write_generated(file, id, member, text)
    {
        cx.gen_place.insert(f, base);
        // It starts at the annotation that asked for it, for a breakpoint
        // set on that line.
        let asked = match member {
            "builder" => Some("Builder"),
            "__eq" | "hash" | "__hash" | "show" => Some("Data"),
            _ => None,
        };
        if let Some(entry) = asked.and_then(|a| cx.generated_entry(id, a)) {
            cx.hir.funcs[f.0 as usize].span.range = entry;
        }
    }
    let m = if is_static { Member::Static(f) } else { Member::Method(f) };
    cx.members[id.0 as usize].insert(member.into(), m);
    Some(f)
}

/// `@Data` and `@Derive(Eq, Hash)` on classes, and `@Key` (chapter 4.8):
/// a class compares and hashes its header fields, or its `@Key` fields.
/// Values and enums have equality already.
pub(crate) fn equality(cx: &mut Cx, adts: &[(AdtId, usize, TextRange)]) {
    for &(id, file, at) in adts {
        let def = cx.hir.adts[id.0 as usize].clone();
        if def.kind != AdtKind::Class {
            if let Some(u) = cx.hir.builtin_on(Annotated::Adt(id), "Data") {
                let what = if def.kind == AdtKind::Enum { "an enum" } else { "a value" };
                cx.hir.warnings.push(crate::Diagnostic {
                    file: u.span.file,
                    range: u.span.range,
                    message: format!("`@Data` is redundant on {what}"),
                    help: Some(format!("{what} already compares, hashes and shows its contents")),
                });
            }
            // `==` on a value or an enum compares its contents, always.
            if let Some(Member::Method(f)) = cx.members[id.0 as usize].get("eq").copied() {
                let own = cx.hir.self_ty(id);
                let f = &cx.hir.funcs[f.0 as usize];
                if f.ret == Ty::Bool && f.params.len() == 1 && f.params[0].ty == own {
                    cx.hir.warnings.push(crate::Diagnostic {
                        file: f.span.file,
                        range: f.span.range,
                        message: format!("`==` does not call this `eq`: `{}` compares its fields", def.name),
                        help: Some("compare a normalized field, or give the method another name".into()),
                    });
                }
            }
            continue;
        }
        let derived = derives_equality(cx, id);
        let keys: Vec<(usize, crate::Span)> = (0..def.fields.len())
            .filter_map(|i| cx.hir.builtin_on(Annotated::Field(id, i), "Key").map(|u| (i, u.span)))
            .collect();
        for (i, span) in &keys {
            if !derived {
                cx.error(
                    span.file,
                    span.range,
                    format!("`@Key` chooses the fields `==` compares, but `{}` has no derived `==`", def.name),
                    Some("add `@Derive(Eq, Hash)` or `@Data` to the class".into()),
                );
            } else if def.fields[*i].mutable {
                cx.hir.warnings.push(crate::Diagnostic {
                    file: span.file,
                    range: span.range,
                    message: format!("the key field `{}` is a `var`", def.fields[*i].name),
                    help: Some("a key should not change: a map or set holding the object would lose it".into()),
                });
            }
        }
        if !derived {
            continue;
        }
        let ty = self_type(cx, id);
        let eq = add_method(cx, id, file, at, "__eq", &format!("fun __eq(other: {ty}): Bool = intrinsic()\n"));
        // One written by hand is what a key calls; `__hash` then stands for
        // the fields `==` compares, where the object is a part of another
        // value, as the generated one does for a value.
        let hash = match cx.members[id.0 as usize].get("hash") {
            Some(_) => add_method(cx, id, file, at, "__hash", "fun __hash(): Int = intrinsic()\n"),
            None => add_method(cx, id, file, at, "hash", "pub fun hash(): Int = intrinsic()\n"),
        };
        if let (Some(eq), Some(hash)) = (eq, hash) {
            cx.hir.eq_methods.insert(id, (eq, hash));
        }
    }
}

/// The type `adt` names inside its own declaration: `Box<T>`.
fn self_type(cx: &Cx, adt: AdtId) -> String {
    let def = &cx.hir.adts[adt.0 as usize];
    if def.generics.is_empty() {
        return def.name.clone();
    }
    let names: Vec<String> = def.generics.iter().map(|p| cx.hir.params[p.0 as usize].name.clone()).collect();
    format!("{}<{}>", def.name, names.join(", "))
}

/// Whether values of `ty` have an order, given the types that derive one.
fn ordered(cx: &Cx, ty: Ty, deriving: &[AdtId]) -> bool {
    match ty {
        Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Str | Ty::Bool => true,
        Ty::Nullable(_) => cx.hir.inner(ty).is_some_and(|t| ordered(cx, t, deriving)),
        Ty::Param(p) => cx.hir.params[p.0 as usize].bounds.iter().any(|b| Some(b.trait_) == cx.hir.ord_trait),
        _ => cx.hir.adt_of(ty).is_some_and(|(adt, _)| {
            deriving.contains(&adt)
                || cx.hir.adts[adt.0 as usize].impls.iter().any(|i| Some(i.trait_ref.trait_) == cx.hir.ord_trait)
        }),
    }
}

/// Statements that return early when `x` and `y`, of type `ty`, differ in
/// order; `k` keeps the names of temporaries apart.
fn compare_text(cx: &Cx, x: &str, y: &str, ty: Ty, k: &mut usize) -> String {
    *k += 1;
    match ty {
        Ty::Bool => format!("if not {x} and {y} {{\n return -1\n }}\nif {x} and not {y} {{\n return 1\n }}\n"),
        Ty::Nullable(_) => {
            let inner = cx.hir.inner(ty).unwrap();
            let (a, b) = (format!("__a{k}"), format!("__b{k}"));
            let rest = compare_text(cx, &a, &b, inner, k);
            format!(
                "let {a} = {x}\nlet {b} = {y}\nif {a} == null {{\n if {b} != null {{\n return -1\n }}\n }} else if {b} == null {{\n return 1\n }} else {{\n{rest} }}\n"
            )
        }
        _ => format!("if {x} < {y} {{\n return -1\n }}\nif {x} > {y} {{\n return 1\n }}\n"),
    }
}

/// `@Derive(Ord)` (chapter 4.8): `compare(other)` orders by the compared
/// fields in declaration order; an enum by variant first, in declaration
/// order, then by the variant's fields.
pub(crate) fn orders(cx: &mut Cx, adts: &[(AdtId, usize, TextRange)]) {
    let ord = cx.hir.ord_trait;
    let deriving: Vec<(AdtId, crate::Span)> =
        cx.hir.derives.iter().filter(|d| Some(d.trait_) == ord).map(|d| (d.adt, d.span)).collect();
    let ids: Vec<AdtId> = deriving.iter().map(|d| d.0).collect();
    for &(id, file, at) in adts {
        let Some(&(_, span)) = deriving.iter().find(|d| d.0 == id) else { continue };
        if cx.members[id.0 as usize].contains_key("compare") {
            continue;
        }
        let def = cx.hir.adts[id.0 as usize].clone();
        let fields: Vec<(String, Ty)> = match def.kind {
            AdtKind::Enum => {
                def.variants.iter().flat_map(|v| v.fields.iter().map(|f| (f.name.clone(), f.ty))).collect()
            }
            _ => cx.hir.eq_fields(id).into_iter().map(|i| (def.fields[i].name.clone(), def.fields[i].ty)).collect(),
        };
        let mut ok = true;
        for (fname, fty) in &fields {
            if !ordered(cx, *fty, &ids) {
                let t = cx.show(*fty);
                let help = match fty {
                    Ty::Param(_) => format!("bound it: `{t}: Ord`"),
                    _ => format!("give `{t}` an order with `@Derive(Ord)`, or leave `Ord` out"),
                };
                cx.error(
                    span.file,
                    span.range,
                    format!("`Ord` compares `{fname}`, and `{t}` has no order"),
                    Some(help),
                );
                ok = false;
            }
        }
        if !ok {
            continue;
        }
        let ty = self_type(cx, id);
        let mut k = 0;
        let body = match def.kind {
            AdtKind::Enum => {
                let mut arms = String::new();
                for v in &def.variants {
                    if v.fields.is_empty() {
                        continue;
                    }
                    let xs: Vec<String> = (0..v.fields.len()).map(|i| format!("__x{i}")).collect();
                    let ys: Vec<String> = (0..v.fields.len()).map(|i| format!("__y{i}")).collect();
                    let mut cmps = String::new();
                    for (i, f) in v.fields.iter().enumerate() {
                        cmps.push_str(&compare_text(cx, &xs[i], &ys[i], f.ty, &mut k));
                    }
                    let (name, vname) = (&def.name, &v.name);
                    arms.push_str(&format!(
                        "        {name}.{vname}({}) -> match other {{\n            {name}.{vname}({}) -> {{\n{cmps}            }}\n            else -> {{ }}\n        }}\n",
                        xs.join(", "),
                        ys.join(", ")
                    ));
                }
                let matching = if arms.is_empty() {
                    String::new()
                } else {
                    format!("    match self {{\n{arms}        else -> {{ }}\n    }}\n")
                };
                format!(
                    "    let __t = __tag(self) - __tag(other)\n    if __t != 0 {{\n        return __t\n    }}\n{matching}"
                )
            }
            _ => {
                let mut cmps = String::new();
                for (fname, fty) in &fields {
                    cmps.push_str(&compare_text(cx, &format!("self.{fname}"), &format!("other.{fname}"), *fty, &mut k));
                }
                cmps
            }
        };
        let text = format!("pub fun compare(other: {ty}): Int {{\n{body}    return 0\n}}\n");
        if let Some(f) = add_method(cx, id, file, at, "compare", &text) {
            cx.hir.ord_methods.insert(id, f);
        }
    }
}

/// The value `@Derive(Default)` gives a field of type `ty`, if its type
/// has one: zero, empty, `false` or `null` (chapter 4.8).
fn default_text(cx: &Cx, ty: Ty, deriving: &[AdtId]) -> Option<String> {
    Some(match ty {
        Ty::Int(_) => "0".into(),
        Ty::Float(_) => "0.0".into(),
        Ty::Bool => "false".into(),
        Ty::Str => "\"\"".into(),
        Ty::Nullable(_) => "null".into(),
        _ => {
            let (adt, args) = cx.hir.adt_of(ty)?;
            if Some(adt) == cx.hir.list {
                "[]".into()
            } else if Some(adt) == cx.hir.map {
                "[:]".into()
            } else if Some(adt) == cx.hir.set {
                "Set()".into()
            } else if deriving.contains(&adt) && args.is_empty() {
                format!("{}.default()", cx.hir.adts[adt.0 as usize].name)
            } else {
                return None;
            }
        }
    })
}

/// `@Derive(Default)`: `static fun default()` calls the constructor with
/// each header field's default, or its type's.
pub(crate) fn defaults(cx: &mut Cx, adts: &[(AdtId, usize, TextRange)]) {
    let deriving: Vec<(AdtId, crate::Span)> = cx.hir.derive_default.clone();
    let ids: Vec<AdtId> = deriving.iter().map(|d| d.0).collect();
    for &(id, file, at) in adts {
        let Some(&(_, span)) = deriving.iter().find(|d| d.0 == id) else { continue };
        let def = cx.hir.adts[id.0 as usize].clone();
        if def.kind == AdtKind::Enum {
            cx.error(
                span.file,
                span.range,
                "an enum has no `Default` to derive".to_string(),
                Some("write `static fun default()` returning the variant that is the default".into()),
            );
            continue;
        }
        if cx.members[id.0 as usize].contains_key("default") {
            continue;
        }
        let params = cx.hir.funcs[def.ctor.0 as usize].params.clone();
        let mut args = Vec::new();
        let mut ok = true;
        for p in params.iter().filter(|p| p.default.is_none()) {
            match default_text(cx, p.ty, &ids) {
                Some(v) => args.push(format!("{} = {v}", p.name)),
                None => {
                    let t = cx.show(p.ty);
                    cx.error(
                        span.file,
                        span.range,
                        format!("`Default` needs a value for `{}`, and `{t}` has no default", p.name),
                        Some(format!("give the field a default in the header: `{}: {t} = ...`", p.name)),
                    );
                    ok = false;
                }
            }
        }
        if !ok {
            continue;
        }
        let ty = self_type(cx, id);
        let vis = if cx.read_only.contains(&id) { "" } else { "pub " };
        let text = format!("{vis}static fun default(): {ty} = {}({})\n", def.name, args.join(", "));
        add_member(cx, id, file, at, "default", &text, true);
    }
}

/// The builder of a type marked `@Builder`, as a declaration to parse
/// (chapter 4.8): a value holding each header field, required ones as
/// `T?` until set, with one method per field and `build()`.
pub(crate) fn builder_decl(cx: &mut Cx, file: usize, decl: &SyntaxNode) -> Option<SyntaxNode> {
    let marked = decl
        .children()
        .filter(|n| n.kind() == ANNOTATION)
        .find(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Builder"))?;
    let name = decl.children().find(|n| n.kind() == NAME)?.text().to_string();
    if crate::collect::vis_of(decl) == crate::collect::Vis::PubRead {
        cx.not_yet(file, marked.text_range(), "`@Builder` on a `pub(read)` type");
        return None;
    }
    let builder = format!("{name}Builder");
    let params = decl.children().find(|n| n.kind() == TYPE_PARAMS);
    let generic_names: Vec<String> = params
        .iter()
        .flat_map(|p| p.children().filter(|n| n.kind() == TYPE_PARAM))
        .filter_map(|tp| tp.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()))
        .collect();
    let args = if generic_names.is_empty() { String::new() } else { format!("<{}>", generic_names.join(", ")) };
    let params_text = params.map(|p| p.text().to_string()).unwrap_or_default();
    let mut fields = Vec::new();
    let mut methods = String::new();
    let mut checks = String::new();
    let mut ctor_args = Vec::new();
    for f in decl.children().find(|n| n.kind() == HEADER)?.children().filter(|n| n.kind() == FIELD) {
        let fname = f.children().find(|n| n.kind() == NAME)?.text().to_string();
        let ty = f.children().find(|n| crate::collect::is_type_node(n.kind()))?.text().to_string();
        let nullable = ty.trim_end().ends_with('?');
        if ty.contains("->") {
            cx.not_yet(file, marked.text_range(), "`@Builder` with a field of function type");
            return None;
        }
        let slot = format!("__{fname}");
        match crate::collect::initializer(&f) {
            Some(init) => {
                fields.push(format!("    {slot}: {ty} = {},", init.text()));
                ctor_args.push(format!("{fname} = {slot}"));
                methods.push_str(&format!(
                    "    pub fun {fname}(value: {ty}): {builder}{args} = self.copy({slot} = value)\n"
                ));
            }
            None if nullable => {
                fields.push(format!("    {slot}: {ty} = null,"));
                fields.push(format!("    __has_{fname}: Bool = false,"));
                ctor_args.push(format!("{fname} = {slot}"));
                methods.push_str(&format!(
                    "    pub fun {fname}(value: {ty}): {builder}{args} = self.copy({slot} = value, __has_{fname} = true)\n"
                ));
                checks.push_str(&format!(
                    "        if not __has_{fname} {{\n            return Err(BuildError.MissingField(\"{fname}\"))\n        }}\n"
                ));
            }
            None => {
                fields.push(format!("    {slot}: {ty}? = null,"));
                ctor_args.push(format!("{fname} = __v_{fname}"));
                methods.push_str(&format!(
                    "    pub fun {fname}(value: {ty}): {builder}{args} = self.copy({slot} = value)\n"
                ));
                checks.push_str(&format!(
                    "        let __v_{fname} = {slot}\n        if __v_{fname} == null {{\n            return Err(BuildError.MissingField(\"{fname}\"))\n        }}\n"
                ));
            }
        }
    }
    let vis = match crate::collect::vis_of(decl) {
        crate::collect::Vis::Pub | crate::collect::Vis::PubRead => "pub ",
        crate::collect::Vis::Internal => "internal ",
        _ => "",
    };
    let text = format!(
        "{vis}value {builder}{params_text}(\n{}\n) {{\n{methods}    pub fun build(): Result<{name}{args}, BuildError> {{\n{checks}        return Ok({name}({}))\n    }}\n}}\n",
        fields.join("\n"),
        ctor_args.join(", ")
    );
    let parse = dovy_syntax::parse(&text);
    if !parse.errors().is_empty() {
        cx.not_yet(file, marked.text_range(), "`@Builder` on this type");
        return None;
    }
    parse.tree().decls().find(|d| d.kind() == VALUE_DECL)
}

/// The columns of a value type marked `@Soa`, as a declaration to parse
/// (chapter 4.8): `NameSoa`, a growable list of `Name` kept as one list
/// per field, each a public column, read and written as a list of `Name`
/// is (`xs[i]`, `xs[i] = v`, `add`, `for`). `Err` with why when the type
/// cannot have one.
pub(crate) fn soa_decl(
    decl: &SyntaxNode,
    kind: crate::AdtKind,
) -> Option<Result<SyntaxNode, (TextRange, String, String)>> {
    let marked = decl
        .children()
        .filter(|n| n.kind() == ANNOTATION)
        .find(|a| a.children().find(|n| n.kind() == PATH).is_some_and(|p| p.text() == "Soa"))?;
    let refuse = |why: &str, help: &str| Some(Err((marked.text_range(), why.to_string(), help.to_string())));
    if kind != crate::AdtKind::Value {
        return refuse(
            "`@Soa` is for value types",
            "a class is shared by reference and an enum's variants differ, so neither splits into columns",
        );
    }
    let name = decl.children().find(|n| n.kind() == NAME)?.text().to_string();
    let soa = format!("{name}Soa");
    let params = decl.children().find(|n| n.kind() == TYPE_PARAMS);
    let generic_names: Vec<String> = params
        .iter()
        .flat_map(|p| p.children().filter(|n| n.kind() == TYPE_PARAM))
        .filter_map(|tp| tp.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()))
        .collect();
    let args = if generic_names.is_empty() { String::new() } else { format!("<{}>", generic_names.join(", ")) };
    let params_text = params.map(|p| p.text().to_string()).unwrap_or_default();
    let mut names = Vec::new();
    let mut columns = Vec::new();
    for f in decl.children().find(|n| n.kind() == HEADER)?.children().filter(|n| n.kind() == FIELD) {
        let fname = f.children().find(|n| n.kind() == NAME)?.text().to_string();
        let ty = f.children().find(|n| crate::collect::is_type_node(n.kind()))?.text().to_string();
        columns.push(format!("    pub {fname}: List<{ty}> = [],"));
        names.push(fname);
    }
    let Some(first) = names.first().cloned() else {
        return refuse("`@Soa` needs a type with fields", "declare the fields in the type's header");
    };
    let vis = match crate::collect::vis_of(decl) {
        crate::collect::Vis::Pub | crate::collect::Vis::PubRead => "pub ",
        crate::collect::Vis::Internal => "internal ",
        _ => "",
    };
    let me = format!("{name}{args}");
    let each = |f: &dyn Fn(&str) -> String| names.iter().map(|n| f(n)).collect::<Vec<_>>();
    let make = each(&|n| format!("{n} = {n}[index]")).join(", ");
    let set = each(&|n| format!("        {n}[index] = element.{n}\n")).concat();
    let add = each(&|n| format!("        {n}.add(element.{n})\n")).concat();
    let drop = each(&|n| format!("        _ = {n}.removeLast()\n")).concat();
    let clear = each(&|n| format!("        {n}.clear()\n")).concat();
    let text = format!(
        "{vis}value {soa}{params_text}(\n{}\n) : Growable<{me}> {{\n\
         \x20   pub get count: Int = {first}.count\n\
         \x20   pub get isEmpty: Bool = {first}.count == 0\n\
         \x20   pub get first: {me}? = if {first}.count == 0 {{ null }} else {{ get(0) }}\n\
         \x20   pub get last: {me}? = if {first}.count == 0 {{ null }} else {{ get({first}.count - 1) }}\n\
         \x20   pub fun get(index: Int): {me} = {name}({make})\n\
         \x20   pub mut fun set(index: Int, element: {me}) {{\n{set}    }}\n\
         \x20   pub mut fun add(element: {me}) {{\n{add}    }}\n\
         \x20   pub mut fun removeLast(): {me}? {{\n        if {first}.count == 0 {{\n            return null\n        }}\n        let out = get({first}.count - 1)\n{drop}        return out\n    }}\n\
         \x20   pub mut fun clear() {{\n{clear}    }}\n\
         \x20   pub fun iterator(): IndexedIterator<{me}, {soa}{args}> = IndexedIterator(self, 0)\n\
         \x20   pub fun toList(): List<{me}> {{\n        var out: List<{me}> = []\n        out.reserve({first}.count)\n        for i in 0..<{first}.count {{\n            out.add(get(i))\n        }}\n        return out\n    }}\n\
         \x20   pub fun show(): String = toList().show()\n\
         \x20   pub static fun of(elements: List<{me}>): {soa}{args} {{\n        var out = {soa}{args}()\n        for e in elements {{\n            out.add(e)\n        }}\n        return out\n    }}\n\
         }}\n",
        columns.join("\n")
    );
    let parse = dovy_syntax::parse(&text);
    if !parse.errors().is_empty() {
        return refuse("`@Soa` cannot be written for this type", "");
    }
    parse.tree().decls().find(|d| d.kind() == VALUE_DECL).map(Ok)
}

/// `T.builder()` on each type marked `@Builder`.
pub(crate) fn builders(cx: &mut Cx) {
    for (builder, target, at) in cx.builders.clone() {
        if cx.members[target.0 as usize].contains_key("builder") {
            continue;
        }
        let file = cx.hir.funcs[cx.hir.adts[builder.0 as usize].ctor.0 as usize].span.file;
        let generics = cx.hir.adts[target.0 as usize].generics.clone();
        let bname = cx.hir.adts[builder.0 as usize].name.clone();
        // The builder's type arguments are the target's.
        let own: Vec<String> = generics.iter().map(|p| cx.hir.params[p.0 as usize].name.clone()).collect();
        let ret = if own.is_empty() { bname.clone() } else { format!("{bname}<{}>", own.join(", ")) };
        let text = format!("pub static fun builder(): {ret} = {bname}()\n");
        add_member(cx, target, file, at, "builder", &text, true);
    }
}

/// The text of a part of `show()` reading `expr`, of type `ty`.
fn part(cx: &Cx, expr: &str, ty: Ty) -> String {
    match cx.hir.fn_of(ty) {
        Some(_) => "<function>".to_string(),
        None => format!("${{{expr}}}"),
    }
}

/// Whether field `i` of `adt` is `@Hidden`, where it is declared: in the
/// type, in its superclass or in its trait with fields.
pub(crate) fn is_hidden(cx: &Cx, adt: AdtId, i: usize) -> bool {
    if cx.hir.has_builtin(Annotated::Field(adt, i), "Hidden") {
        return true;
    }
    let def = &cx.hir.adts[adt.0 as usize];
    if i >= def.inherited {
        return false;
    }
    match def.parent.and_then(|p| cx.hir.adt_of(p)) {
        Some((parent, _)) => is_hidden(cx, parent, i),
        None => cx
            .trait_states
            .get(&adt)
            .and_then(|(_, tr)| cx.hir.trait_inits.get(&tr.trait_))
            .is_some_and(|&(_, parts)| cx.hir.has_builtin(Annotated::Field(parts, i), "Hidden")),
    }
}

const UNSAFE_SHOW: &str = "`show()` cannot be `unsafe`: `print` and text call it from safe code";
const UNSAFE_SHOW_HELP: &str = "give the `unsafe` method another name";

/// The generated `show()` of each type that does not write one.
pub(crate) fn shows(cx: &mut Cx, adts: &[(AdtId, usize, TextRange)]) {
    for &(id, file, at) in adts {
        let written = cx.members[id.0 as usize].get("show").copied();
        match written {
            // A type that names `Show`, or a trait that extends it, has that
            // trait's member, which stands for the one made here.
            Some(Member::Method(f)) if matches!(cx.hir.funcs[f.0 as usize].kind, FuncKind::Trait { trait_, .. } if Some(trait_) == cx.hir.show_trait) =>
            {
                cx.members[id.0 as usize].remove("show");
            }
            Some(Member::Method(f)) => {
                let def = &cx.hir.funcs[f.0 as usize];
                if def.params.is_empty() && def.ret == Ty::Str {
                    // `print` and `"${x}"` call it, in safe code too.
                    if cx.hir.unsafe_funcs.contains(&f) && matches!(def.kind, FuncKind::Method { adt, .. } if adt == id)
                    {
                        let span = def.span;
                        cx.error(span.file, span.range, UNSAFE_SHOW.to_string(), Some(UNSAFE_SHOW_HELP.into()));
                    }
                    cx.hir.show_methods.insert(id, f);
                }
                continue;
            }
            Some(_) => continue,
            None => {}
        }
        let def = cx.hir.adts[id.0 as usize].clone();
        let name = def.name.clone();
        let body = match def.kind {
            AdtKind::Enum => {
                let mut arms = String::new();
                for v in &def.variants {
                    if v.fields.is_empty() {
                        arms.push_str(&format!("        {name}.{} -> \"{}\"\n", v.name, v.name));
                        continue;
                    }
                    let binds: Vec<String> = (0..v.fields.len()).map(|i| format!("__{i}")).collect();
                    let shown: Vec<String> = v
                        .fields
                        .iter()
                        .enumerate()
                        .map(|(i, f)| {
                            let p = part(cx, &binds[i], f.ty);
                            if v.named && Some(id) != cx.hir.result { format!("{}={p}", f.name) } else { p }
                        })
                        .collect();
                    arms.push_str(&format!(
                        "        {name}.{}({}) -> \"{}({})\"\n",
                        v.name,
                        binds.join(", "),
                        v.name,
                        shown.join(", ")
                    ));
                }
                format!("match self {{\n{arms}    }}")
            }
            _ if shows_contents(cx, id) => {
                // The header's fields: a class's body fields are its own
                // business (chapter 4.8).
                let shown: Vec<String> = cx
                    .hir
                    .header_fields(id)
                    .into_iter()
                    .filter(|i| !is_hidden(cx, id, *i))
                    .map(|i| &def.fields[i])
                    .map(|f| format!("{}={}", f.name, part(cx, &format!("self.{}", f.name), f.ty)))
                    .collect();
                format!("\"{name}({})\"", shown.join(", "))
            }
            _ => format!("\"{name}@${{__identity(self)}}\""),
        };
        let text = format!("pub fun show(): String = {body}\n");
        if let Some(f) = add_method(cx, id, file, at, "show", &text) {
            cx.hir.show_methods.insert(id, f);
        }
    }
}

/// Whether values of `ty` can cross machines (chapter 29.3): numbers,
/// text, lists, sets and maps of such values, and values and enums whose
/// fields can; never an object, whose identity a copy would lose, a
/// function, a trait object or a type parameter.
pub(crate) fn transferable(hir: &crate::Hir, ty: Ty) -> bool {
    transferable_in(hir, &mut hir.tys.clone(), ty, &mut Vec::new())
}

fn transferable_in(hir: &crate::Hir, tys: &mut crate::TyTable, ty: Ty, seen: &mut Vec<Ty>) -> bool {
    match ty {
        Ty::Unit | Ty::Bool | Ty::Char | Ty::Str | Ty::Int(_) | Ty::Float(_) => true,
        Ty::Nullable(_) => {
            let inner = tys.inner(ty).unwrap();
            transferable_in(hir, tys, inner, seen)
        }
        Ty::Adt(_) | Ty::App(_) => {
            if seen.contains(&ty) {
                return true;
            }
            seen.push(ty);
            let Some((id, args)) = tys.adt_of(ty) else { return false };
            let args = args.to_vec();
            if [hir.list, hir.set, hir.map].contains(&Some(id)) {
                return args.iter().all(|a| transferable_in(hir, tys, *a, seen));
            }
            let def = &hir.adts[id.0 as usize];
            if def.kind == AdtKind::Class {
                return false;
            }
            let subst: Vec<_> = def.generics.iter().copied().zip(args.iter().copied()).collect();
            let fields: Vec<Ty> =
                def.fields.iter().chain(def.variants.iter().flat_map(|v| v.fields.iter())).map(|f| f.ty).collect();
            fields.into_iter().all(|f| {
                let f = tys.subst(f, &subst);
                transferable_in(hir, tys, f, seen)
            })
        }
        _ => false,
    }
}

/// The method of a published object that a remote call reaches (29.5): a
/// public method that changes no value, with no type parameters of its
/// own, whose parameters and result can cross machines.
pub(crate) fn remote_method(cx: &Cx, id: AdtId, name: &str) -> Result<crate::FuncId, String> {
    let Some(Member::Method(f)) = cx.members[id.0 as usize].get(name).copied() else {
        return Err("no such method".into());
    };
    let public = matches!(cx.member_vis[id.0 as usize].get(name), None | Some(crate::collect::Vis::Pub));
    let def = &cx.hir.funcs[f.0 as usize];
    if !public || name.starts_with("__") {
        return Err("it is not public".into());
    }
    if def.generics.len() > cx.hir.adts[id.0 as usize].generics.len() {
        return Err("it has type parameters of its own".into());
    }
    if def.params.iter().any(|p| p.inout || p.lazy || p.variadic) {
        return Err("it takes an `inout`, `lazy` or variadic parameter".into());
    }
    for p in &def.params {
        if !transferable(&cx.hir, p.ty) {
            return Err(format!("its parameter `{}` cannot cross machines", p.name));
        }
    }
    if !transferable(&cx.hir, def.ret) {
        return Err("its result cannot cross machines".into());
    }
    Ok(f)
}

/// `__remoteCall` for each `shared class` of a program that uses the
/// cluster (chapter 29.5), declared in a file that imports `cluster`: its
/// remote methods, reached by name with their arguments in the binary
/// format, so that `cluster.publish` can serve the object to other nodes.
/// The parameter types are written as the class writes them, in its file.
pub(crate) fn remote_calls(cx: &mut Cx, adts: &[crate::collect::AdtSyntax]) {
    let Some(pkg) = cx.pkgs.names.iter().position(|n| n == "std.cluster") else { return };
    let Some(crate::collect::Item::Trait(tr)) = cx.pkgs.exported(pkg, "Published") else { return };
    for a in adts {
        let def = &cx.hir.adts[a.id.0 as usize];
        if def.kind != AdtKind::Class || !def.shared || !def.generics.is_empty() {
            continue;
        }
        let pkg_name = &cx.pkgs.names[cx.adt_pkg[a.id.0 as usize]];
        if pkg_name == "std" || pkg_name.starts_with("std.") || cx.adt_pkg[a.id.0 as usize] == cx.pkgs.prelude {
            continue;
        }
        if cx.members[a.id.0 as usize].contains_key("__remoteCall") {
            continue;
        }
        let Some(bind) = crate::web::alias(cx, a.file, "std.cluster") else { continue };
        let Some((_, at)) = name_of(&a.node) else { continue };
        let body = a.node.children().find(|n| n.kind() == BODY);
        let mut arms = String::new();
        let mut reached = Vec::new();
        for fun in body.iter().flat_map(|b| b.children()).filter(|n| n.kind() == FUN_DECL) {
            let Some(name) = fun.children().find(|n| n.kind() == NAME).map(|n| n.text().to_string()) else { continue };
            let Ok(f) = remote_method(cx, a.id, &name) else { continue };
            let mut types = Vec::new();
            for p in fun.children().filter(|n| n.kind() == PARAM_LIST).flat_map(|l| l.children()) {
                if p.kind() != PARAM {
                    continue;
                }
                let text = p.text().to_string();
                let before_default = text.split('=').next().unwrap_or("");
                let Some((_, ty)) = before_default.split_once(':') else { continue };
                types.push(ty.trim().to_string());
            }
            let n = cx.hir.funcs[f.0 as usize].params.len();
            if types.len() != n {
                continue;
            }
            let mut lines = format!(
                "            if args.count != {n} {{\n                return Err(\"incompatible: `{name}` takes {n} arguments\")\n            }}\n"
            );
            for (i, t) in types.iter().enumerate() {
                lines.push_str(&format!("            let a{i}: {t} = {bind}.decodeArg<{t}>(args[{i}])?\n"));
            }
            let call = format!("self.{name}({})", (0..n).map(|i| format!("a{i}")).collect::<Vec<_>>().join(", "));
            let ret = cx.hir.funcs[f.0 as usize].ret;
            if ret == Ty::Unit {
                lines.push_str(&format!("            {call}\n            Ok(Bytes.empty())\n"));
            } else {
                lines.push_str(&format!("            Ok({bind}.encodeArg({call}))\n"));
            }
            arms.push_str(&format!("        \"{name}\" -> {{\n{lines}        }}\n"));
            reached.push((name.clone(), f));
        }
        let text = format!(
            "pub fun __remoteCall(name: String, args: List<Bytes>): Result<Bytes, String> = match name {{\n{arms}        else -> Err(\"gone:$name\")\n    }}\n"
        );
        let Some(f) = add_method(cx, a.id, a.file, at, "__remoteCall", &text) else { continue };
        cx.hir.adts[a.id.0 as usize].impls.push(crate::Impl {
            trait_ref: crate::TraitRef { trait_: tr, args: Vec::new() },
            funcs: vec![f],
            conds: Vec::new(),
        });
        cx.hir.remote_classes.push((a.id, reached));
    }
}

/// A trait with exactly one required method and no state (5.3, "Traits
/// from lambdas"): the text of the hidden class that implements it by
/// calling a function, which a lambda given where the trait is expected
/// becomes. `None` for any other trait, and for one this does not cover
/// yet: annotations, modifiers, parents, a `where` clause, nested types,
/// type parameters with defaults, a required
/// method with modifiers, type parameters of its own, `Self`, or an
/// `inout`, `lazy`, variadic or default parameter.
pub(crate) fn lambda_impl_decl(decl: &SyntaxNode) -> Option<String> {
    // Parents are fine: a parent's required member makes the hidden class
    // incomplete, which then says nothing and is not used.
    if decl.children().any(|n| matches!(n.kind(), ANNOTATION | MODIFIERS | HEADER | WHERE_CLAUSE)) {
        return None;
    }
    let name = decl.children().find(|n| n.kind() == NAME)?.text().to_string();
    let params = decl.children().find(|n| n.kind() == TYPE_PARAMS);
    let mut generic_names = Vec::new();
    for tp in params.iter().flat_map(|p| p.children().filter(|n| n.kind() == TYPE_PARAM)) {
        // A default of a type parameter, which may name `Self`.
        if tp.children_with_tokens().any(|t| t.kind() == EQ) {
            return None;
        }
        generic_names.push(tp.children().find(|n| n.kind() == NAME)?.text().to_string());
    }
    let args = if generic_names.is_empty() { String::new() } else { format!("<{}>", generic_names.join(", ")) };
    let params_text = params.map(|p| p.text().to_string()).unwrap_or_default();
    let body = decl.children().find(|n| n.kind() == BODY)?;
    let mut required = None;
    for m in body.children() {
        match m.kind() {
            FUN_DECL if m.children().any(|n| n.kind() == FUN_BODY) => {}
            FUN_DECL if required.is_none() => required = Some(m),
            // A type nested in the trait is not seen outside it.
            _ => return None,
        }
    }
    let f = required?;
    // A `mut fun` cannot be called through `any`, which is all a lambda
    // gives; `Self` would be the hidden class, which a lambda cannot name.
    // The effects the method is held to are those of the function (34.4).
    let mut marks = String::new();
    for a in f.children().filter(|n| n.kind() == ANNOTATION) {
        marks += crate::marks::mark_of(&a)?;
        marks.push(' ');
    }
    if f.children().any(|n| matches!(n.kind(), MODIFIERS | TYPE_PARAMS | WHERE_CLAUSE))
        || f.descendants_with_tokens().any(|t| t.kind() == SELF_TYPE_KW)
    {
        return None;
    }
    let fname = f.children().find(|n| n.kind() == NAME)?.text().to_string();
    let ret = match f.children().find(|n| n.kind() == RET_TYPE) {
        Some(r) => r.children().find(|n| crate::collect::is_type_node(n.kind()))?.text().to_string(),
        None => "Unit".to_string(),
    };
    let mut written = Vec::new();
    let mut types = Vec::new();
    let mut names = Vec::new();
    for p in f.children().find(|n| n.kind() == PARAM_LIST)?.children().filter(|n| n.kind() == PARAM) {
        if p.children_with_tokens().any(|t| matches!(t.kind(), ANNOTATION | INOUT_KW | LAZY_KW | DOT3 | EQ)) {
            return None;
        }
        let pname = p.children().find(|n| n.kind() == NAME)?.text().to_string();
        let ty = p.children().find(|n| crate::collect::is_type_node(n.kind()))?.text().to_string();
        written.push(format!("{pname}: {ty}"));
        types.push(ty);
        names.push(pname);
    }
    Some(format!(
        "class __Lambda_{name}{params_text}(__f: {marks}({}) -> {ret}) : {name}{args} {{\n    fun {fname}({}): {ret} = __f({})\n}}\n",
        types.join(", "),
        written.join(", "),
        names.join(", ")
    ))
}
