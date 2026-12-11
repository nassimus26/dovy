// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The cluster manifest (chapter 29.8): what a build lets other nodes
//! call, and the shape of every value that crosses machines, one line
//! each, so that two builds can be compared before a rolling upgrade.
//!
//! ```text
//! dovy-cluster-manifest 1
//! method OrderBook.place(order: Order) -> Int
//! task t0(shard: Shard) -> Int
//! type Order = value(item: String, quantity: Int = default, urgent#7: Bool = default)
//! type Status = enum(Open, Shipped(at: Int))
//! ```
//!
//! Values cross machines in the wire format of chapter 29.3, field by
//! field under ids: a field's `@Id` (written `name#id`), else one its name
//! gives. A reader skips fields it does not know and gives a missing field
//! its default (`= default`), so a type can change compatibly in one
//! direction or both; an enum's variants are known by name.

use std::collections::{BTreeMap, BTreeSet};

use crate::{AdtKind, Annotated, ExprKind, Hir, Lit, Ty};

const HEADER: &str = "dovy-cluster-manifest 1";

/// The manifest of a checked program: empty but for its header when
/// nothing in it crosses machines.
pub fn cluster_manifest(hir: &Hir) -> String {
    if hir.remote_classes.is_empty() && hir.remote_tasks.is_empty() {
        return format!("{HEADER}\n");
    }
    let mut hir = hir.clone();
    let mut lines = BTreeSet::new();
    let mut types = Vec::new();
    for (adt, methods) in hir.remote_classes.clone() {
        let class = hir.adts[adt.0 as usize].name.clone();
        for (name, f) in methods {
            let def = hir.funcs[f.0 as usize].clone();
            let params: Vec<String> = def.params.iter().map(|p| format!("{}: {}", p.name, hir.show(p.ty))).collect();
            lines.insert(format!("method {class}.{name}({}) -> {}", params.join(", "), hir.show(def.ret)));
            types.extend(def.params.iter().map(|p| p.ty));
            types.push(def.ret);
        }
    }
    for t in hir.remote_tasks.clone() {
        let captures: Vec<String> = t.captures.iter().map(|(n, ty)| format!("{n}: {}", hir.show(*ty))).collect();
        lines.insert(format!("task {}({}) -> {}", t.key, captures.join(", "), hir.show(t.ret)));
        types.extend(t.captures.iter().map(|c| c.1));
        types.push(t.ret);
    }
    let mut shapes = BTreeMap::new();
    for ty in types {
        shape_of(&mut hir, ty, &mut shapes);
    }
    for (name, shape) in shapes {
        lines.insert(format!("type {name} = {shape}"));
    }
    let mut out = String::from(HEADER);
    out.push('\n');
    for l in lines {
        out.push_str(&l);
        out.push('\n');
    }
    out
}

/// The shapes of `ty` and of the types inside it, by name.
fn shape_of(hir: &mut Hir, ty: Ty, shapes: &mut BTreeMap<String, String>) {
    match ty {
        Ty::Nullable(_) => {
            if let Some(inner) = hir.inner(ty) {
                shape_of(hir, inner, shapes);
            }
        }
        Ty::Adt(_) | Ty::App(_) => {
            let name = hir.show(ty);
            if shapes.contains_key(&name) {
                return;
            }
            let Some((id, args)) = hir.adt_of(ty) else { return };
            let args = args.to_vec();
            if [hir.list, hir.set, hir.map].contains(&Some(id)) {
                for a in args {
                    shape_of(hir, a, shapes);
                }
                return;
            }
            let def = hir.adts[id.0 as usize].clone();
            if def.name == "Bytes" || def.kind == AdtKind::Class {
                return;
            }
            let subst: Vec<_> = def.generics.iter().copied().zip(args.iter().copied()).collect();
            // Taken before the fields, so that a recursive type ends.
            shapes.insert(name.clone(), String::new());
            let mut inner = Vec::new();
            let mut field = |hir: &mut Hir, f: &crate::FieldDef, tag: &str, default: bool| {
                let t = hir.subst(f.ty, &subst);
                inner.push(t);
                format!("{}{tag}: {}{}", f.name, hir.show(t), if default { " = default" } else { "" })
            };
            let shape = if def.kind == AdtKind::Enum {
                let variants: Vec<String> = def
                    .variants
                    .iter()
                    .map(|v| {
                        if v.fields.is_empty() {
                            v.name.clone()
                        } else {
                            let fs: Vec<String> = v.fields.iter().map(|f| field(hir, f, "", false)).collect();
                            format!("{}({})", v.name, fs.join(", "))
                        }
                    })
                    .collect();
                format!("enum({})", variants.join(", "))
            } else {
                let ctor = hir.funcs[def.ctor.0 as usize].params.clone();
                // The fields a build keeps without knowing them travel as
                // the others' ids, not as a field of their own.
                let kept: Vec<bool> = def
                    .fields
                    .iter()
                    .map(|f| hir.adt_of(f.ty).is_none_or(|(a, _)| hir.adts[a.0 as usize].name != "UnknownFields"))
                    .collect();
                let fs: Vec<String> = def
                    .fields
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| kept[*i])
                    .map(|(i, f)| {
                        let tag = field_id(hir, id, i).map(|n| format!("#{n}")).unwrap_or_default();
                        let default = ctor.iter().any(|p| p.name == f.name && p.default.is_some());
                        field(hir, f, &tag, default)
                    })
                    .collect();
                format!("value({})", fs.join(", "))
            };
            shapes.insert(name, shape);
            for t in inner {
                shape_of(hir, t, shapes);
            }
        }
        _ => {}
    }
}

/// The `@Id` written on field `index` of `adt`, if any.
fn field_id(hir: &Hir, adt: crate::AdtId, index: usize) -> Option<i128> {
    let u = hir
        .annotations_on(Annotated::Field(adt, index))
        .find(|u| hir.annotation_defs[u.ann.0 as usize].name == "Id")?;
    let f = *u.args.first()?;
    let body = hir.funcs[f.0 as usize].body.as_ref()?;
    match &body.expr(body.root?).kind {
        ExprKind::Lit(Lit::Int(n)) => Some(*n),
        _ => None,
    }
}

/// Whether `text` is a cluster manifest.
pub fn is_manifest(text: &str) -> bool {
    text.lines().next() == Some(HEADER)
}

/// What a rolling upgrade from the build of `old` to that of `new` would
/// break, one finding per line, with the direction: old to new is a call
/// or value from an old node reaching a new one. Empty when the two can
/// run side by side.
pub fn compare(old: &str, new: &str) -> Vec<String> {
    let parse = |text: &str| -> BTreeMap<String, String> {
        text.lines()
            .skip(1)
            .filter_map(|l| {
                let (kind, rest) = l.split_once(' ')?;
                let cut = rest.find(['(', ' ']).unwrap_or(rest.len());
                Some((format!("{kind} {}", &rest[..cut]), rest[cut..].trim_start_matches(" = ").to_string()))
            })
            .collect()
    };
    let (old, new) = (parse(old), parse(new));
    let mut out = Vec::new();
    for (key, before) in &old {
        let (kind, name) = key.split_once(' ').unwrap_or(("", key));
        match new.get(key) {
            None if kind == "type" => {}
            None => out.push(format!(
                "{kind} `{name}` is gone in the new build: old to new, its calls get `Gone`; remove its callers first"
            )),
            Some(after) if after == before => {}
            Some(after) if kind == "task" => out.push(format!(
                "remote task `{name}` changed, from `{before}` to `{after}`: tasks are known by their place in the build, so mixed builds cannot run them; name the work with a published object"
            )),
            Some(after) if kind == "type" => out.extend(type_change(name, before, after)),
            Some(after) => out.push(format!(
                "{kind} `{name}` changed, from `{before}` to `{after}`: incompatible both ways; add a new method, such as `{}V2`, instead",
                name.rsplit('.').next().unwrap_or(name)
            )),
        }
    }
    for key in new.keys().filter(|k| !old.contains_key(*k) && !k.starts_with("type ")) {
        let (kind, name) = key.split_once(' ').unwrap_or(("", key));
        if kind == "task" {
            out.push(format!(
                "remote task `{name}` is new: new to old, an old node does not have it and answers `Gone`"
            ));
        } else {
            out.push(format!(
                "{kind} `{name}` is new: new to old, old nodes answer `Gone`; upgrade every node before calling it"
            ));
        }
    }
    out
}

/// How a type's change breaks the exchange of its values, in each
/// direction; `None` when values still pass both ways.
fn type_change(name: &str, before: &str, after: &str) -> Option<String> {
    let old_to_new = readable(before, after);
    let new_to_old = readable(after, before);
    let line = match (old_to_new, new_to_old) {
        (Ok(()), Ok(())) => return None,
        (Ok(()), Err(why)) => format!(
            "type `{name}` changed: old to new is compatible; new to old is not, since {why}: upgrade the readers first"
        ),
        (Err(why), Ok(())) => format!(
            "type `{name}` changed: new to old is compatible; old to new is not, since {why}: upgrade the writers first"
        ),
        (Err(a), Err(b)) => format!(
            "type `{name}` changed, from `{before}` to `{after}`: incompatible both ways: old to new, {a}; new to old, {b}"
        ),
    };
    Some(line)
}

/// Whether values written with shape `from` can be read with shape `to`:
/// every field the reader needs is sent or has a default, fields both
/// know have one type, and every variant sent is known to the reader.
fn readable(from: &str, to: &str) -> Result<(), String> {
    match (fields_of(from, "value("), fields_of(to, "value(")) {
        (Some(sent), Some(read)) => return fields_readable(&sent, &read, ""),
        (None, None) => {}
        _ => return Err("one is a value and the other an enum".to_string()),
    }
    let (Some(sent), Some(read)) = (fields_of(from, "enum("), fields_of(to, "enum(")) else {
        return if from == to { Ok(()) } else { Err(format!("`{from}` is read as `{to}`")) };
    };
    let variant = |v: &str| -> (String, Vec<String>) {
        match v.split_once('(') {
            Some((n, rest)) => (n.trim().to_string(), split_top(rest.strip_suffix(')').unwrap_or(rest))),
            None => (v.trim().to_string(), Vec::new()),
        }
    };
    let read: BTreeMap<String, Vec<String>> = read.iter().map(|v| variant(v)).collect();
    for v in &sent {
        let (name, fields) = variant(v);
        let Some(known) = read.get(&name) else {
            return Err(format!("the reader does not know the variant `{name}`"));
        };
        fields_readable(&fields, known, &format!(" of `{name}`"))?;
    }
    Ok(())
}

/// The items of a shape `value(...)` or `enum(...)` with that prefix.
fn fields_of(shape: &str, prefix: &str) -> Option<Vec<String>> {
    Some(split_top(shape.strip_prefix(prefix)?.strip_suffix(')')?))
}

/// The fields of a value or variant, as written in the manifest, by their
/// wire key (the `#id`, else the name): their type and whether they have a
/// default.
fn keyed(fields: &[String]) -> BTreeMap<String, (String, String, bool)> {
    fields
        .iter()
        .filter_map(|f| {
            let (head, rest) = f.split_once(": ")?;
            let (ty, default) = match rest.strip_suffix(" = default") {
                Some(t) => (t.to_string(), true),
                None => (rest.to_string(), false),
            };
            let (name, key) = match head.split_once('#') {
                Some((n, id)) => (n.to_string(), format!("#{id}")),
                None => (head.to_string(), head.to_string()),
            };
            Some((key, (name, ty, default)))
        })
        .collect()
}

fn fields_readable(sent: &[String], read: &[String], of: &str) -> Result<(), String> {
    let sent = keyed(sent);
    for (key, (name, ty, default)) in keyed(read) {
        match sent.get(&key) {
            Some((_, t, _)) if *t != ty => {
                return Err(format!("field `{name}`{of} is a `{t}` written and a `{ty}` read"));
            }
            Some(_) => {}
            None if default => {}
            None => return Err(format!("the reader needs field `{name}`{of}, which is not sent and has no default")),
        }
    }
    Ok(())
}

/// The parts of `s` separated by commas outside parentheses and angle
/// brackets.
fn split_top(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0);
    for (i, c) in s.char_indices() {
        match c {
            '(' | '<' | '[' => depth += 1,
            ')' | '>' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(s[start..i].trim().to_string());
                start = i + 1;
            }
            _ => {}
        }
    }
    if !s[start..].trim().is_empty() {
        out.push(s[start..].trim().to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_builds() {
        let old = "dovy-cluster-manifest 1\nmethod Book.place(o: Order) -> Int\nmethod Book.total() -> Int\ntype Order = value(item: String)\ntype Status = enum(Open, Shipped(at: Int))\n";
        let new = "dovy-cluster-manifest 1\nmethod Book.place(o: Order) -> Int\nmethod Book.count() -> Int\ntype Order = value(item: String, quantity: Int)\ntype Status = enum(Open, Shipped(at: Int), Lost)\n";
        let found = compare(old, new);
        assert_eq!(found.len(), 4, "{found:#?}");
        assert!(found[0].starts_with("method `Book.total` is gone"));
        assert!(
            found[1].starts_with("type `Order` changed: new to old is compatible; old to new is not"),
            "{}",
            found[1]
        );
        assert!(
            found[2].starts_with("type `Status` changed: old to new is compatible; new to old is not"),
            "{}",
            found[2]
        );
        assert!(found[3].starts_with("method `Book.count` is new"));
        assert!(compare(old, old).is_empty());
        // A field with a default, a renamed field under a fixed id, and a
        // field the reader skips: compatible both ways.
        let a = "dovy-cluster-manifest 1\ntype Order = value(item: String, urgent#7: Bool = default, gone: Int = default)\n";
        let b = "dovy-cluster-manifest 1\ntype Order = value(item: String, rush#7: Bool = default, note: String = default)\n";
        assert!(compare(a, b).is_empty(), "{:#?}", compare(a, b));
        let c = "dovy-cluster-manifest 1\ntype Order = value(item: Int)\n";
        assert!(compare(a, c)[0].contains("incompatible both ways"), "{:#?}", compare(a, c));
    }
}
