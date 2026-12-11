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
//! type Order = value(item: String, quantity: Int)
//! type Status = enum(Open, Shipped(at: Int))
//! ```

use std::collections::{BTreeMap, BTreeSet};

use crate::{AdtKind, Hir, Ty};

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
            let mut field = |hir: &mut Hir, f: &crate::FieldDef| {
                let t = hir.subst(f.ty, &subst);
                inner.push(t);
                format!("{}: {}", f.name, hir.show(t))
            };
            let shape = if def.kind == AdtKind::Enum {
                let variants: Vec<String> = def
                    .variants
                    .iter()
                    .map(|v| {
                        if v.fields.is_empty() {
                            v.name.clone()
                        } else {
                            let fs: Vec<String> = v.fields.iter().map(|f| field(hir, f)).collect();
                            format!("{}({})", v.name, fs.join(", "))
                        }
                    })
                    .collect();
                format!("enum({})", variants.join(", "))
            } else {
                let fs: Vec<String> = def.fields.iter().map(|f| field(hir, f)).collect();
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
            Some(after) if kind == "type" => out.push(type_change(name, before, after)),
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

/// How a type's change breaks the exchange of its values.
fn type_change(name: &str, before: &str, after: &str) -> String {
    let variants = |s: &str| -> Option<Vec<String>> {
        let inner = s.strip_prefix("enum(")?.strip_suffix(')')?;
        Some(split_top(inner))
    };
    if let (Some(b), Some(a)) = (variants(before), variants(after))
        && a.len() > b.len()
        && a[..b.len()] == b[..]
    {
        let added: Vec<String> = a[b.len()..].iter().map(|v| format!("`{v}`")).collect();
        return format!(
            "type `{name}` gained {}: old to new is compatible; new to old is not, since old nodes cannot read the new variants: upgrade the readers first",
            added.join(", ")
        );
    }
    format!(
        "type `{name}` changed, from `{before}` to `{after}`: incompatible both ways, since values are sent field by field in declaration order"
    )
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
        assert!(found[1].starts_with("type `Order` changed"));
        assert!(found[2].starts_with("type `Status` gained `Lost`"));
        assert!(found[3].starts_with("method `Book.count` is new"));
        assert!(compare(old, old).is_empty());
    }
}
