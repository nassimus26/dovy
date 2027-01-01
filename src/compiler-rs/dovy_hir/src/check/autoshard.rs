// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Functions marked `@AutoShard` (chapter 29.10). Their parameters are
//! `ShardedTensor`s and their body is ordinary tensor code over them,
//! such as `= (x @ w1).relu() @ w2`. Before such a body is checked, the
//! checker writes a twin of the function, `__autoShard_f`, whose
//! parameters and result are `cluster.Planned`, with the same body: the
//! operators of `Planned` then record the computation as a plan. The
//! function's own body becomes `cluster.plannedRun([x, w1, w2]) { ps ->
//! __autoShard_f(ps[0], ps[1], ps[2]) }`, which makes a plan on the
//! tensors' mesh, records the body, chooses the shardings of every
//! intermediate result for the whole body and runs it, giving a
//! `Result<ShardedTensor, MeshError>`.

use dovy_syntax::SyntaxKind::*;

use crate::collect::{Cx, Item, Source, child};
use crate::{Annotated, FuncId, FuncKind};

/// Whether `f` is marked with the cluster's `@AutoShard`.
fn marked(cx: &Cx, f: FuncId) -> bool {
    cx.hir.annotations.iter().any(|u| {
        matches!(u.owner, Annotated::Func(g) if g == f) && {
            let def = &cx.hir.annotation_defs[u.ann.0 as usize];
            def.name == "AutoShard"
                && cx.pkgs.file_pkg.get(def.span.file).is_some_and(|p| cx.pkgs.names[*p] == "std.cluster")
        }
    })
}

/// Rewrites the body of `f` when it is marked `@AutoShard`, as described
/// above; reports what keeps it from being planned.
pub(super) fn rewrite(cx: &mut Cx, f: FuncId) {
    let i = f.0 as usize;
    let Source::Fun { file, node } = cx.sources[i].clone() else { return };
    if !marked(cx, f) {
        return;
    }
    let range = node.text_range();
    let def = &cx.hir.funcs[i];
    if def.kind != FuncKind::Free || !def.generics.is_empty() {
        cx.not_yet(file, range, "`@AutoShard` on a method or a generic function");
        return;
    }
    let Some(body) = child(&node, FUN_BODY) else {
        cx.not_yet(file, range, "`@AutoShard` on a function without a body");
        return;
    };
    let params: Vec<String> = def.params.iter().map(|p| p.name.clone()).collect();
    // Each parameter's text, `x: ShardedTensor` or `rate: f32 = 0.1`: the
    // sharded ones become planned values in the twin, the others are
    // passed through as they are.
    let texts: Vec<String> = child(&node, PARAM_LIST)
        .map(|l| l.children().filter(|c| c.kind() == PARAM).map(|c| c.text().to_string()).collect())
        .unwrap_or_default();
    if texts.len() != params.len() {
        return;
    }
    let sharded: Vec<bool> = texts
        .iter()
        .map(|t| {
            let ty = t.split_once(':').map(|(_, ty)| ty.split('=').next().unwrap_or("").trim()).unwrap_or("");
            ty == "ShardedTensor" || ty == "cluster.ShardedTensor"
        })
        .collect();
    if !sharded.iter().any(|s| *s) {
        cx.not_yet(file, range, "`@AutoShard` on a function without `ShardedTensor` parameters");
        return;
    }
    let bare = def.name.rsplit('.').next().unwrap_or(&def.name).to_string();
    let twin = format!("__autoShard_{bare}");
    let body_text = body.text().to_string();
    // The twin: the same body over planned values.
    let typed: Vec<String> = params
        .iter()
        .zip(&texts)
        .zip(&sharded)
        .map(
            |((p, t), s)| {
                if *s { format!("{p}: cluster.Planned") } else { t.split('=').next().unwrap_or(t).trim().to_string() }
            },
        )
        .collect();
    let twin_source = format!("fun {twin}({}): cluster.Planned {body_text}\n", typed.join(", "));
    let parse = dovy_syntax::parse(&twin_source);
    let Some(decl) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { return };
    let decl = decl.clone();
    let scope = std::mem::take(&mut cx.scope);
    let entry = crate::collect::fun_signature(cx, file, &decl, twin.clone(), FuncKind::Free, None, false);
    cx.scope = scope;
    let Some(entry) = entry else { return };
    cx.sources[entry.0 as usize] = Source::Generated { file, node: decl, at: range };
    cx.hir.funcs[entry.0 as usize].span.range = range;
    let pkg = cx.pkgs.pkg_of(file);
    cx.pkgs.items[pkg].insert(twin.clone(), Item::Func(entry));
    // The function itself: the plan made, recorded by the twin and run.
    let head = node.text().slice(..(body.text_range().start() - range.start())).to_string();
    let mut inputs = Vec::new();
    let mut picks = Vec::new();
    for (p, s) in params.iter().zip(&sharded) {
        if *s {
            picks.push(format!("ps[{}]", inputs.len()));
            inputs.push(p.clone());
        } else {
            picks.push(p.clone());
        }
    }
    let own_source =
        format!("{head}= cluster.plannedRun([{}]) {{ ps -> {twin}({}) }}\n", inputs.join(", "), picks.join(", "));
    let parse = dovy_syntax::parse(&own_source);
    let Some(own) = parse.tree().decls().find(|d| d.kind() == FUN_DECL) else { return };
    cx.sources[i] = Source::Generated { file, node: own.clone(), at: range };
    super::ensure_body(cx, entry);
}
