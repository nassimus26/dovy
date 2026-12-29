// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the functions written beside another take from its `requires`
//! (chapter 32.6): the derivatives of a `@Differentiable` function (27.8),
//! the launcher of a `@Kernel` and the `twiceOn` of an `@Op` (27.7) are
//! called in its place, and the variants of a kernel and the
//! implementations of an operation run where it would.

use dovy_syntax::{SyntaxKind::FUN_DECL, SyntaxNode};

use super::{Clause, Given};
use crate::collect::{Cx, Item, Source};
use crate::{FuncId, FuncKind};

/// What a derivative is named after its function and `__`, before the
/// parameters it is by.
const DERIVATIVES: [&str; 7] = ["vjpSized", "vjp", "jvp", "grad", "valueAndGrad", "valueAndStep", "jacobian"];

pub(crate) fn share(cx: &mut Cx) {
    let asks = |cx: &Cx, f: FuncId| cx.hir.contracts.get(&f).is_some_and(|all| all.iter().any(|c| !c.ensures));
    let mut of: Vec<FuncId> = cx.hir.contracts.keys().copied().filter(|f| asks(cx, *f)).collect();
    of.sort_by_key(|f| f.0);
    if of.is_empty() {
        return;
    }
    for &f in &of {
        own_refused(cx, f);
    }
    for f in of.into_iter().filter(|f| asks(cx, *f)).collect::<Vec<_>>() {
        let def = &cx.hir.funcs[f.0 as usize];
        let (name, file) = (def.name.clone(), def.span.file);
        if !matches!(def.kind, FuncKind::Free) {
            continue;
        }
        for g in derivatives(cx, file, &name) {
            give(cx, f, g, 0);
        }
        let Source::Fun { node, .. } = cx.sources[f.0 as usize].clone() else { continue };
        if crate::kernel::is_kernel(&node) {
            if let Some(g) = free(cx, file, &crate::kernel::launcher_name(&name)) {
                launched(cx, f, g);
            }
        } else if crate::kernel::is_op(&node) {
            if let Some(g) = free(cx, file, &format!("{name}On")) {
                give(cx, f, g, 0);
            }
        } else {
            continue;
        }
        let Some(root) = node.ancestors().last() else { continue };
        let parts = root.children().filter(|d| d.kind() == FUN_DECL);
        for part in parts.filter(|d| crate::kernel::stands_for(d).as_deref() == Some(&name)) {
            if let Some(g) = crate::collect::name_of(&part).and_then(|(n, _)| free(cx, file, &n)) {
                give(cx, f, g, 0);
                cx.hir.called.insert(g);
            }
        }
    }
}

fn free(cx: &Cx, file: usize, name: &str) -> Option<FuncId> {
    match cx.lookup(file, name) {
        Some(Item::Func(f)) if cx.hir.funcs[f.0 as usize].span.file == file => Some(f),
        _ => None,
    }
}

/// The functions `sq__grad`, `sq__vjp_0` and so on of `sq`, in its file.
fn derivatives(cx: &Cx, file: usize, name: &str) -> Vec<FuncId> {
    let which = |n: &str| {
        let rest = n.strip_prefix(name)?.strip_prefix("__")?;
        let by = DERIVATIVES.iter().find_map(|d| rest.strip_prefix(d))?;
        by.chars().all(|c| c == '_' || c.is_ascii_digit()).then_some(())
    };
    let all = cx.hir.funcs.iter().enumerate();
    all.filter(|(_, d)| d.span.file == file && matches!(d.kind, FuncKind::Free) && which(&d.name).is_some())
        .map(|(i, _)| FuncId(i as u32))
        .collect()
}

/// The clauses of `f` also hold for the calls of `g`, whose parameters are
/// those of `f` after the first `skipped`.
fn give(cx: &mut Cx, f: FuncId, g: FuncId, skipped: usize) {
    let mut all: Vec<Clause> = cx.hir.contracts[&f].iter().filter(|c| !c.ensures).cloned().collect();
    for c in &mut all {
        c.named.iter_mut().filter_map(|n| n.param.as_mut()).for_each(|p| *p -= skipped);
        for a in c.calls.iter_mut().flat_map(|c| &mut c.args) {
            if let Given::Param(p) = a {
                *p -= skipped;
            }
        }
    }
    cx.hir.contracts.entry(g).or_default().extend(all);
}

/// The launcher `g` of the kernel `f`, which is given everything but the
/// `Thread`.
fn launched(cx: &mut Cx, f: FuncId, g: FuncId) {
    let first = |c: &&Clause| {
        !c.ensures
            && (c.named.iter().any(|n| n.param == Some(0)) || c.calls.iter().any(|c| c.args.contains(&Given::Param(0))))
    };
    if let Some(c) = cx.hir.contracts[&f].iter().find(first) {
        let (file, range) = (cx.hir.funcs[f.0 as usize].span.file, c.range);
        let what = "the `requires` of a kernel is met by its launch, which knows no `Thread`";
        cx.error(file, range, what, Some("test what one thread needs in the body".into()));
        cx.hir.contracts.remove(&f);
        return;
    }
    give(cx, f, g, 1);
}

/// A variant of a kernel, and an implementation or the derivative of an
/// operation, writes no `requires` of its own: its callers name the kernel
/// or the operation.
fn own_refused(cx: &mut Cx, f: FuncId) {
    let Source::Fun { node, file } = cx.sources[f.0 as usize].clone() else { return };
    let node: SyntaxNode = node;
    let Some(base) = crate::kernel::stands_for(&node) else { return };
    let Some(own) = cx.hir.contracts[&f].iter().find(|c| !c.ensures).map(|c| c.range) else { return };
    let name = cx.hir.funcs[f.0 as usize].name.clone();
    let what = format!("`{name}` takes the `requires` of `{base}`, and cannot write one");
    cx.error(file, own, what, Some(format!("write it on `{base}`, so that every caller meets it")));
    cx.hir.contracts.entry(f).or_default().retain(|c| c.ensures);
}
