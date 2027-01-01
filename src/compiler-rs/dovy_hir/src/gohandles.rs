// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Go handles stay on one fiber (chapter 15.11). Go checks nothing when two
//! goroutines use one value at once, so an object holding a Go value crosses
//! fibers only when `[go] concurrent` of the manifest says that Go documents
//! its type as safe for that.
//!
//! The rule is that of a plain class (chapter 11.5): the class of a handle
//! is not shareable, and every check that asks `Hir::shareable` refuses it,
//! alone, in a value, in a collection, behind a type parameter or captured
//! by a function. Its class is still written `shared class`, whose count
//! changes atomically, since Go may drop or make one on a fiber of its own.
//!
//! The compiler written in Dovy does the same in
//! `src/compiler/src/hir/gohandles.dovy` and `src/compiler/src/check/gohandles.dovy`.

use crate::{AdtKind, Hir, Ty};

/// Whether the class `name` of the package `package` keeps the Go values it
/// holds to one fiber: `GoValue` does, `SharedGoValue` does not, and any
/// other class is as the one it extends (`None`).
pub(crate) fn confined(package: &str, name: &str) -> Option<bool> {
    if package != "std.golang" && !package.ends_with(".std.golang") {
        return None;
    }
    match name {
        "GoValue" => Some(true),
        "SharedGoValue" => Some(false),
        _ => None,
    }
}

/// Whether the bindings of a Go package, `package`, may give `ty` to the
/// fiber that a goroutine calls: the end of a channel of handles. Each
/// handle moves through it: the one who sends it to Go gives Go a handle of
/// its own, and the one Go sends is made for its receiver. The channel
/// itself stays with the program's fiber that has it.
pub(crate) fn moves(hir: &Hir, package: &str, ty: Ty) -> bool {
    package.rsplit('.').next().is_some_and(|p| p.starts_with("__go_"))
        && hir.adt_of(ty).is_some_and(|(id, args)| {
            let def = hir.adt(id);
            def.name == "Channel"
                && hir.func(def.ctor).span.file == hir.prelude_file
                && args.first().is_some_and(|t| hir.adt_of(*t).is_some_and(|(a, _)| hir.adt(a).confined))
        })
}

/// The help for a value of `ty` that cannot cross fibers because of the Go
/// handle it is or holds, if it holds one.
pub(crate) fn help(hir: &Hir, ty: Ty) -> Option<&'static str> {
    holds(hir, &hir.tys, ty, &mut Vec::new()).then_some(
        "a Go value stays on the fiber that has it: give the task what it needs from it, or, if Go documents its type as safe for concurrent use, name the type in `[go] concurrent` of dovy.toml",
    )
}

/// Whether `ty` is a Go handle that stays on its fiber, or holds one.
fn holds(hir: &Hir, tys: &crate::TyTable, ty: Ty, seen: &mut Vec<Ty>) -> bool {
    if let Some(inner) = tys.inner(ty) {
        return holds(hir, tys, inner, seen);
    }
    let Some((id, args)) = tys.adt_of(ty) else { return false };
    let args = args.to_vec();
    if hir.adt(id).confined {
        return true;
    }
    if seen.contains(&ty) {
        return false;
    }
    seen.push(ty);
    // What a class of its own holds does not decide whether it is shared,
    // only what a value or a generic `shared class` does.
    let def = hir.adt(id);
    let held = def.kind != AdtKind::Class;
    let fields = def.fields.iter().chain(def.variants.iter().flat_map(|v| v.fields.iter())).filter(|_| held);
    let parts: Vec<Ty> = args.into_iter().chain(fields.map(|f| f.ty)).collect();
    parts.into_iter().any(|t| holds(hir, tys, t, seen))
}
