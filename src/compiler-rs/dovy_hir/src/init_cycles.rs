// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Initialization cycles (chapter 12.2): a top-level value whose
//! initializer needs that same value, directly or through other values and
//! the functions their initializers call. Without this check the program
//! would recurse until its stack ran out; it is an error at compile time,
//! which shows the chain.

use std::collections::{HashMap, HashSet, VecDeque};

use crate::collect::{Cx, Source};
use crate::{Diagnostic, ExprKind, FuncId, Span};

/// A function as the chain shows it: a parameter's default is
/// `the default of `y` in `add``, not the name of the function computing it.
fn shown(name: &str) -> String {
    match name.strip_suffix("$default").and_then(|n| n.rsplit_once('.')) {
        Some((func, param)) => format!("the default of `{param}` in `{func}`"),
        None => format!("`{name}`"),
    }
}

/// Each function's statically known calls, with where each is written.
fn calls(cx: &Cx) -> Vec<Vec<(FuncId, Span)>> {
    let mut out = vec![Vec::new(); cx.hir.funcs.len()];
    for (i, f) in cx.hir.funcs.iter().enumerate() {
        let Some(body) = &f.body else { continue };
        for e in &body.exprs {
            if let ExprKind::Call { func, defaults, .. } = &e.kind {
                if !out[i].iter().any(|(g, _): &(FuncId, Span)| g == func) {
                    out[i].push((*func, e.span));
                }
                // Omitted arguments run their parameters' defaults.
                for d in defaults {
                    if let Some(def) = cx.hir.funcs[func.0 as usize].params.get(*d).and_then(|p| p.default)
                        && !out[i].iter().any(|(g, _)| *g == def)
                    {
                        out[i].push((def, e.span));
                    }
                }
            }
        }
    }
    // A reflective member runs as one of its expansions (13.5).
    let mut late: Vec<_> = cx.hir.late.iter().map(|((f, _), x)| (*f, *x)).collect();
    late.sort_by_key(|(_, x)| x.0);
    for (f, x) in late {
        out[f.0 as usize].push((x, cx.hir.funcs[f.0 as usize].span));
    }
    out
}

pub(crate) fn check(cx: &Cx, diags: &mut Vec<Diagnostic>) {
    let is_value = |f: FuncId| matches!(cx.sources[f.0 as usize], Source::Const { .. });
    let edges = calls(cx);
    let mut reported: HashSet<Vec<FuncId>> = HashSet::new();
    for start in (0..cx.hir.funcs.len()).map(|i| FuncId(i as u32)).filter(|f| is_value(*f)) {
        // The shortest way back to `start`, by breadth-first search.
        let mut prev: HashMap<FuncId, FuncId> = HashMap::new();
        let mut queue = VecDeque::from([start]);
        let mut seen = HashSet::from([start]);
        let mut closing = None;
        'search: while let Some(f) = queue.pop_front() {
            for &(g, _) in &edges[f.0 as usize] {
                if g == start {
                    closing = Some(f);
                    break 'search;
                }
                if seen.insert(g) {
                    prev.insert(g, f);
                    queue.push_back(g);
                }
            }
        }
        let Some(last) = closing else { continue };
        let mut chain = vec![last];
        while let Some(p) = prev.get(chain.last().unwrap()) {
            chain.push(*p);
        }
        chain.reverse(); // start, ..., last
        let mut key: Vec<FuncId> = chain.iter().copied().filter(|f| is_value(*f)).collect();
        key.sort();
        if !reported.insert(key) {
            continue;
        }
        let name = |f: FuncId| cx.hir.funcs[f.0 as usize].name.clone();
        let mut text = format!("`{}`", name(start));
        let mut path = chain.clone();
        path.push(start);
        for w in path.windows(2) {
            let verb = if is_value(w[1]) { "reads" } else { "calls" };
            let which = if w[0] == start { "" } else { ", which" };
            text.push_str(&format!("{which} {verb} {}", shown(&name(w[1]))));
        }
        let at = path
            .get(1)
            .and_then(|next| edges[start.0 as usize].iter().find(|(g, _)| g == next))
            .map_or(cx.hir.funcs[start.0 as usize].span, |(_, s)| *s);
        diags.push(Diagnostic {
            file: at.file,
            range: at.range,
            message: format!("`{}` needs its own value to be computed: {text}", name(start)),
            help: Some("a top-level value cannot depend on itself; compute one of them from a literal, or pass the value as a parameter".into()),
        });
    }
}
