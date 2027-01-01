// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `disabling(Timed) { ... }` and `replacing(Cached, with = NoCache) { ... }`
//! in a test (13.6): a build of tests finds the annotations they name, and
//! `wrap.rs` gives each function those wrap a choice made when it is
//! called, by what the prelude's `__annotationSwaps` holds for the task.
//! Any other build is as if they did not exist.

use crate::AnnId;
use crate::collect::{Cx, Item};
use dovy_syntax::SyntaxKind::*;
use dovy_syntax::{Parse, SyntaxNode};

/// The functions of the prelude whose arguments name annotations.
const CALLS: [&str; 2] = ["disabling", "replacing"];

/// Whether `node` is an argument of a call of one of [`CALLS`].
pub(crate) fn is_argument(node: &SyntaxNode) -> bool {
    node.parent()
        .filter(|a| a.kind() == ARG)
        .and_then(|a| a.parent()?.parent())
        .filter(|c| c.kind() == CALL_EXPR)
        .and_then(|c| c.children().next())
        .is_some_and(|f| CALLS.iter().any(|n| f.text() == *n))
}

/// The annotation that `node`, `Name` or `package.Name`, names in `file`.
pub(crate) fn named(cx: &Cx, file: usize, node: &SyntaxNode) -> Option<AnnId> {
    let text = node.text().to_string();
    let found = match text.split_once('.') {
        None => cx.lookup(file, &format!("@{}", text.trim())),
        Some((pkg, name)) => cx.pkgs.exported(cx.pkgs.alias(file, pkg.trim())?, &format!("@{}", name.trim())),
    };
    match found {
        Some(Item::Annotation(id)) => Some(id),
        _ => None,
    }
}

/// The name the running program knows an annotation by.
pub(crate) fn key(cx: &Cx, ann: AnnId) -> String {
    let def = &cx.hir.annotation_defs[ann.0 as usize];
    format!("{}.{}", cx.pkgs.names[cx.pkgs.pkg_of(def.span.file)], def.name)
}

/// Find what the tests of the build turn off and replace.
pub(crate) fn read(cx: &mut Cx, files: &[Parse]) {
    if cx.tests.is_none() {
        return;
    }
    for (file, parse) in files.iter().enumerate() {
        if cx.pkgs.pkg_of(file) == cx.pkgs.prelude {
            continue;
        }
        let text = parse.syntax().text().to_string();
        if !CALLS.iter().any(|c| text.contains(&format!("{c}("))) {
            continue;
        }
        for call in parse.syntax().descendants().filter(|n| n.kind() == CALL_EXPR) {
            let Some(list) = call.children().find(|n| n.kind() == ARG_LIST) else { continue };
            let args: Vec<SyntaxNode> = list
                .children()
                .filter(|a| a.kind() == ARG)
                .filter_map(|a| a.children().filter(|n| n.kind() != NAME).last())
                .filter(is_argument)
                .collect();
            // What names no annotation is reported where the call is checked.
            let Some(ids) = args.iter().map(|a| named(cx, file, a)).collect::<Option<Vec<_>>>() else { continue };
            let mut wraps = true;
            for (a, id) in args.iter().zip(&ids) {
                crate::annotations::named_at(cx, file, a, *id);
                if !crate::wrap::wraps(cx, *id) {
                    wraps = false;
                    let name = cx.hir.annotation_defs[id.0 as usize].name.clone();
                    let help = if cx.composed.contains_key(id) {
                        "it is composed of others: name the one to change"
                    } else {
                        "what an annotation checks, generates or registers is decided when the program is compiled"
                    };
                    cx.error(
                        file,
                        a.text_range(),
                        format!("`@{name}` does not wrap functions, so a test cannot change it"),
                        Some(help.into()),
                    );
                }
            }
            let by = match ids[..] {
                [_] => None,
                [a, b] if wraps => match missing(cx, a, b) {
                    None => Some(b),
                    Some(p) => {
                        let (of, name) = (
                            cx.hir.annotation_defs[a.0 as usize].name.clone(),
                            cx.hir.annotation_defs[b.0 as usize].name.clone(),
                        );
                        cx.error(
                            file,
                            args[1].text_range(),
                            format!("`@{name}` cannot take the place of `@{of}`: nothing gives its parameter `{p}`"),
                            Some(format!("give `{p}` a default, or the name and the type of a parameter of `@{of}`")),
                        );
                        continue;
                    }
                },
                _ => continue,
            };
            if wraps {
                let list = cx.swaps.entry(ids[0]).or_default();
                if !list.contains(&by) {
                    list.push(by);
                }
            }
        }
    }
}

/// The first parameter of `b` that no argument of a use of `a` gives.
fn missing(cx: &Cx, a: AnnId, b: AnnId) -> Option<String> {
    let of = &cx.hir.annotation_defs[a.0 as usize].params;
    cx.hir.annotation_defs[b.0 as usize]
        .params
        .iter()
        .find(|p| p.default.is_none() && !of.iter().any(|q| q.name == p.name && q.ty == p.ty))
        .map(|p| p.name.clone())
}

/// The arguments of `b` where a use of `a` with `args` is replaced: those
/// of the parameters they share, and the defaults of the others.
pub(crate) fn arguments(cx: &Cx, a: AnnId, args: &[crate::FuncId], b: AnnId) -> Vec<crate::FuncId> {
    let of = &cx.hir.annotation_defs[a.0 as usize].params;
    cx.hir.annotation_defs[b.0 as usize]
        .params
        .iter()
        .filter_map(|p| {
            let shared = of.iter().position(|q| q.name == p.name && q.ty == p.ty);
            shared.and_then(|i| args.get(i).copied()).or(p.default)
        })
        .collect()
}
