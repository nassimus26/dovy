// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The order in which locks are taken (chapter 11.6), in calls that are not
//! written: `show()`, reading a `lazy let`, `close()` when an object is let
//! go of. The proof on the checked program (`dovy_hir`'s `effects.rs`) has
//! the graph of the calls that are written: while an object of one class is
//! locked, one of another class is. This one adds what the lowered program
//! calls besides, and refuses a cycle that goes through it.
//!
//! A function given to a call runs where it is given, unless what is called
//! never calls it: one that is only kept runs later, elsewhere. Two objects
//! of one class are not told apart here, so a class that takes its own lock
//! again adds nothing.
//!
//! The compiler written in Dovy has the same (`compiler/src/mir/lockorder.dovy`).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use crate::effects::{Breach, Effect, Found, From, Froms, Step, Steps};
use crate::{FuncId, Loc, Program};

/// How a function comes to take a lock.
enum Take {
    /// As it is written, from the function's name on.
    Written(String),
    Via(FuncId),
}

type Takes = Vec<BTreeMap<u32, Take>>;

/// What a lock is taken after, in a call that is not written.
struct Edge {
    from: u32,
    to: u32,
    func: FuncId,
    at: Loc,
    text: String,
}

fn functions(froms: &Froms) -> impl Iterator<Item = FuncId> {
    froms.iter().filter_map(|f| if let From::Func(g) = f { Some(*g) } else { None })
}

/// The functions given to `g` that it may call.
fn given(program: &Program, any: &Found, g: FuncId, args: &[Froms]) -> Vec<FuncId> {
    // What a `@NoSuspend` function calls is not followed.
    let all = program.functions[g.0 as usize].marks.no_suspend.is_some();
    let calls = |k: usize| all || any.calls(g, k);
    args.iter().enumerate().filter(|(k, _)| calls(*k)).flat_map(|(_, a)| functions(a)).collect()
}

/// What a step may run.
fn runs(program: &Program, any: &Found, s: &Step, lambdas: &HashMap<u32, Vec<FuncId>>) -> Vec<FuncId> {
    let mut out = Vec::new();
    match s {
        Step::LetGo(g) => out.push(*g),
        Step::Call(g, args) => {
            out.push(*g);
            out.extend(given(program, any, *g, args));
        }
        Step::Value(what, args, _, ty) => {
            out.extend(functions(what));
            if what.iter().any(|w| matches!(w, From::Any | From::Capture(..))) {
                out.extend(ty.and_then(|t| lambdas.get(&t)).into_iter().flatten());
            }
            out.extend(args.iter().flat_map(functions));
        }
    }
    out
}

/// The locks each function may take, to a fixed point over the calls.
fn takes(program: &Program, runs: &[Vec<Vec<FuncId>>]) -> Takes {
    let mut out: Takes = Vec::with_capacity(program.functions.len());
    for f in &program.functions {
        let mut mine = BTreeMap::new();
        if let Some(a) = f.marks.object.filter(|a| f.marks.of.is_some() && program.locks.names.contains_key(a)) {
            mine.insert(a, Take::Written(f.name.clone()));
        }
        for (a, path) in f.marks.of.and_then(|n| program.locks.takes.get(&n)).into_iter().flatten() {
            mine.entry(*a).or_insert_with(|| Take::Written(path.clone()));
        }
        out.push(mine);
    }
    loop {
        let mut changed = false;
        for (i, steps) in runs.iter().enumerate() {
            for g in steps.iter().flatten() {
                let new: Vec<u32> = out[g.0 as usize].keys().filter(|a| !out[i].contains_key(a)).copied().collect();
                for a in new {
                    out[i].insert(a, Take::Via(*g));
                    changed = true;
                }
            }
        }
        if !changed {
            return out;
        }
    }
}

/// `f → g → A.m`: how `f` comes to take the lock of `class`. Lambdas and
/// the functions the compiler makes have no name to show.
fn path(program: &Program, takes: &Takes, f: FuncId, class: u32) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut at = f;
    loop {
        match &takes[at.0 as usize][&class] {
            Take::Written(text) => {
                parts.push(text.clone());
                return parts.join(" → ");
            }
            Take::Via(g) => {
                let name = &program.functions[at.0 as usize].name;
                if !name.contains(".<lambda:") && !name.starts_with("close ") && !name.starts_with("drop ") {
                    parts.push(name.clone());
                }
                at = *g;
            }
        }
    }
}

/// The errors of the cycles that go through a call that is not written.
pub(crate) fn cycles(
    program: &Program,
    steps: &Steps,
    any: &Found,
    lambdas: &HashMap<u32, Vec<FuncId>>,
) -> Vec<Breach> {
    let locks = &program.locks;
    if locks.names.len() < 2 {
        return Vec::new();
    }
    let runs: Vec<Vec<Vec<FuncId>>> =
        steps.iter().map(|mine| mine.iter().map(|(s, _)| runs(program, any, s, lambdas)).collect()).collect();
    let takes = takes(program, &runs);
    let mut edges: Vec<Edge> = Vec::new();
    let mut seen: BTreeSet<(u32, u32)> = locks.edges.keys().copied().collect();
    let held = |f: FuncId| {
        let marks = &program.functions[f.0 as usize].marks;
        marks.object.filter(|_| marks.lock.is_some())
    };
    for (i, f) in program.functions.iter().enumerate() {
        let me = FuncId(i as u32);
        for ((s, at), to) in steps[i].iter().zip(&runs[i]) {
            let mut add = |from: u32, g: FuncId| {
                for class in takes[g.0 as usize].keys() {
                    if *class != from && seen.insert((from, *class)) {
                        let path = path(program, &takes, g, *class);
                        let how =
                            if matches!(s, Step::LetGo(_)) { "lets go of an object, which calls" } else { "calls" };
                        let text = format!("{} holds {} and {how} {path}", f.name, locks.names[&from]);
                        edges.push(Edge { from, to: *class, func: me, at: *at, text });
                    }
                }
            };
            if let Some(from) = held(me) {
                to.iter().for_each(|g| add(from, *g));
            }
            // A lambda given to what holds a lock runs under it.
            if let Step::Call(g, args) = s
                && let Some(from) = held(*g)
            {
                given(program, any, *g, args).into_iter().for_each(|l| add(from, l));
            }
        }
    }
    let mut graph: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
    for (from, to) in seen {
        graph.entry(from).or_default().insert(to);
    }
    let mut reported: BTreeSet<Vec<u32>> = BTreeSet::new();
    let mut out = Vec::new();
    for e in &edges {
        let Some(cycle) = back(&graph, e.from, e.to) else { continue };
        let mut key = cycle.clone();
        let min = (0..key.len()).min_by_key(|i| key[*i]).unwrap_or(0);
        key.rotate_left(min);
        if !reported.insert(key) {
            continue;
        }
        let next = |i: usize| cycle[(i + 1) % cycle.len()];
        let names: Vec<String> = cycle.iter().chain([&e.from]).map(|a| format!("`{}`", locks.names[a])).collect();
        let lines: Vec<&str> = (0..cycle.len())
            .filter_map(|i| {
                let pair = (cycle[i], next(i));
                let mine = edges.iter().find(|e| (e.from, e.to) == pair).map(|e| &e.text);
                mine.or_else(|| locks.edges.get(&pair)).map(String::as_str)
            })
            .collect();
        out.push(Breach {
            func: e.func,
            effect: Effect::Park,
            message: format!("lock-order cycle: {}", names.join(" → ")),
            help: format!(
                "{}\ntake the locks in one order everywhere, or together with `locked(a, b) {{ ... }}`",
                lines.join("\n")
            ),
            at: Some(e.at),
        });
    }
    out
}

/// The shortest cycle that starts with `from` and then `to`.
fn back(graph: &BTreeMap<u32, BTreeSet<u32>>, from: u32, to: u32) -> Option<Vec<u32>> {
    let mut prev: BTreeMap<u32, u32> = BTreeMap::from([(to, from)]);
    let mut queue = VecDeque::from([to]);
    while let Some(a) = queue.pop_front() {
        for b in graph.get(&a).into_iter().flatten() {
            if *b == from {
                let mut out = vec![a];
                while *out.last()? != to {
                    out.push(prev[out.last()?]);
                }
                out.push(from);
                out.reverse();
                return Some(out);
            }
            if let std::collections::btree_map::Entry::Vacant(v) = prev.entry(*b) {
                v.insert(a);
                queue.push_back(*b);
            }
        }
    }
    None
}
