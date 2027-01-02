// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The order in which locks are taken (chapter 11.6), with the calls that are
//! not written: `show()`, reading a `lazy let`, `close()` when an object is
//! let go of. The proof on the checked program (`dovy_hir`'s `effects.rs`)
//! refuses the cycles of the calls that are written. This one has the graph
//! of all that the lowered program calls, where a generic function or class is
//! apart for each set of type arguments: while an object of one class is
//! locked, one of another class is.
//!
//! What is called is not always known: a function value may be any function of
//! its type, a method that of any type behind an `any Trait`. A cycle of what
//! is known is an error. One that needs what only may be called
//! ([`Order::guess`]) is a warning: the program may be right.
//!
//! A function given to a call runs where it is given, unless what is called
//! never calls it: one that is only kept runs later, elsewhere, wherever a
//! function value of its type is called. One given to what calls it under a
//! lock runs under that lock, through any number of functions ([`Under`]).
//!
//! Two objects of one class make a cycle with themselves, so a lock is known
//! by whose it is ([`Whose`]): a fiber that takes again a lock it holds waits
//! for nothing. A lambda has the objects of the function that wrote it. One
//! that comes back in what a method calls, an object that keeps it, has them
//! as they were in the calls that method makes ([`Origins`]); one that only
//! has the type of what is called says nothing of two objects of one class.
//!
//! `locked(a, b)` takes the locks of two objects of one class by address.
//! Those of two classes it takes in the order the rest of the program does
//! ([`Order::choose`]): by address, it could take them the other way.
//!
//! The compiler written in Dovy has the same (`src/compiler/src/mir/lockorder.dovy`).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use crate::fast::HashMap;

use crate::effects::{Breach, Effect, Found, From, Froms, Step, Steps};
use crate::{Callee, FuncId, Function, Loc, Program, RuntimeFn, Stmt};

/// The object a lock is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Whose {
    /// What this parameter or this local holds.
    One(From),
    /// Any object of the class.
    Any,
    /// What this was when a lambda was written, which may be the one that is
    /// called: it has the type.
    Maybe(From),
    /// Any object, in such a lambda.
    Guess,
    /// One that is let go of: nothing else has it, so its lock is free.
    Ended,
}

impl Whose {
    /// The object that is all of `froms`.
    fn of(froms: Option<&Froms>) -> Whose {
        let mut all = froms.into_iter().flatten().filter(|f| !matches!(f, From::Free));
        match (all.next(), all.next()) {
            (Some(one @ (From::Param(..) | From::Local(..))), None) => Whose::One(*one),
            _ => Whose::Any,
        }
    }
}

/// How a function comes to take a lock.
enum Take {
    /// As it is written, from the function's name on.
    Written(String),
    /// Through this function, where it is the lock of this object.
    Via(FuncId, Whose),
}

type Lock = (u32, Whose);
type Takes = Vec<BTreeMap<Lock, Take>>;

/// For each function, the parameters it runs while locks are held, each
/// with those locks.
type Under = Vec<BTreeSet<(usize, Vec<Lock>)>>;

/// What a parameter or a local that a lambda captured is, as each function
/// knows it from the calls it makes of the one that wrote the lambda.
type Origins = Vec<BTreeMap<From, BTreeSet<Whose>>>;

/// What is taken after a lock.
#[derive(Clone)]
struct Edge {
    from: u32,
    to: u32,
    func: FuncId,
    at: Loc,
    text: String,
}

/// A function that a step runs.
#[derive(Clone, Copy)]
struct Run<'a> {
    to: FuncId,
    /// What it is given, where that is known.
    args: Option<&'a [Froms]>,
    /// Whether it is the very function the step names, and not one that a
    /// value of its type may be.
    known: bool,
    let_go: bool,
}

/// What a function that runs a parameter under locks is given.
struct Given<'a> {
    /// The parameter's type.
    ty: Option<u32>,
    froms: &'a Froms,
    locks: Vec<Lock>,
    /// The function, when only its type says that it is the one called.
    by: Option<FuncId>,
}

struct Order<'a> {
    program: &'a Program,
    steps: &'a Steps,
    /// The parameters each function calls.
    calls: &'a Found,
    lambdas: &'a HashMap<u32, Vec<FuncId>>,
    /// The generic classes of the standard library, which the program has no
    /// name for.
    inner: BTreeSet<u32>,
    /// Whether what only may be called counts too.
    guess: bool,
}

/// From here on, and below [`LAZY`], a class is a generic one with these type
/// arguments: this and a number in the order of the functions.
pub(crate) const INSTANCE: u32 = 1 << 30;

/// From here on a class is a `lazy let`, this and the number of the function
/// that reads it: the first fiber to read it computes it, and the others wait
/// for that one.
pub(crate) const LAZY: u32 = 1 << 31;

/// The class whose lock `f` takes, as a method of it: one of the program or
/// of the standard library.
pub(crate) fn lock_of(program: &Program, f: &Function) -> Option<u32> {
    f.marks.locked.filter(|a| f.marks.of.is_some() && program.locks.names.contains_key(a))
}

/// The function whose parameter or local `one` is.
fn writer(one: &From) -> FuncId {
    match one {
        From::Param(f, _) | From::Local(f, _) | From::Capture(f, _) | From::Func(f) => *f,
        From::Free | From::Any => FuncId(u32::MAX),
    }
}

/// The locks and those held besides, each once.
fn with(mut locks: Vec<Lock>, more: &[Lock]) -> Vec<Lock> {
    locks.extend(more);
    locks.sort();
    locks.dedup();
    locks
}

impl<'a> Order<'a> {
    fn name(&self, f: FuncId) -> &'a str {
        &self.program.functions[f.0 as usize].name
    }

    /// The lock `f` holds for the whole call.
    fn held(&self, f: FuncId) -> Vec<Lock> {
        let marks = &self.program.functions[f.0 as usize].marks;
        let class = marks.locked.filter(|a| marks.lock.is_some() && self.program.locks.names.contains_key(a));
        class.map(|a| (a, Whose::One(From::Param(f, 0)))).into_iter().collect()
    }

    /// The lock `f` runs its parameters under. A generic class of the
    /// standard library, a `ConcurrentMap`, may let go of what the program
    /// gave it under a lock of its own, which [`Order::held`] leaves out; a
    /// function that the program gives it runs under that lock too.
    fn held_for_given(&self, f: FuncId) -> Vec<Lock> {
        let class = lock_of(self.program, &self.program.functions[f.0 as usize]);
        class.map(|a| (a, Whose::One(From::Param(f, 0)))).into_iter().collect()
    }

    /// The other classes an object of `class` may be of.
    fn kin(&self, class: u32) -> &'a [u32] {
        self.program.locks.kin.get(&class).map_or(&[], Vec::as_slice)
    }

    /// Whether one object may be of both classes.
    fn alike(&self, a: u32, b: u32) -> bool {
        a == b || self.kin(a).contains(&b)
    }

    /// The functions among `froms`, a value of the type `ty`.
    fn functions<'b>(&self, froms: &Froms, ty: Option<u32>) -> Vec<Run<'b>> {
        let run = |to, known| Run { to, args: None, known, let_go: false };
        let mut out: Vec<Run> =
            froms.iter().filter_map(|f| if let From::Func(g) = f { Some(run(*g, true)) } else { None }).collect();
        if froms.iter().any(|w| matches!(w, From::Any | From::Local(..) | From::Capture(..))) {
            let all = ty.and_then(|t| self.lambdas.get(&t)).map_or(&[][..], Vec::as_slice);
            // The only one of its type is the one.
            if self.guess || all.len() == 1 {
                out.extend(all.iter().map(|l| run(*l, false)));
            }
        }
        out
    }

    /// What a step runs.
    fn runs(&self, s: &'a Step) -> Vec<Run<'a>> {
        match s {
            Step::LetGo(_, false) | Step::Call(_, _, false) if !self.guess => Vec::new(),
            Step::LetGo(g, _) => vec![Run { to: *g, args: None, known: true, let_go: true }],
            Step::Call(g, args, _) => {
                let mut out = vec![Run { to: *g, args: Some(args), known: true, let_go: false }];
                for (_, k) in self.calls.calls(*g).filter(|(owner, _)| owner == g) {
                    let given = args.get(k).map(|a| self.functions(a, self.calls.ty((*g, k))));
                    out.extend(given.into_iter().flatten());
                }
                out
            }
            Step::Value(what, args, _, ty) => {
                let mut out = self.functions(what, *ty);
                out.extend(args.iter().flat_map(|a| self.functions(a, None)));
                out
            }
        }
    }

    /// `whose` in `run.to`, as `me`, which runs it, knows it.
    fn seen_from(&self, me: FuncId, run: Run, whose: Whose) -> Whose {
        let here = match whose {
            Whose::One(From::Param(of, k)) if of == run.to => {
                // What the compiler makes to let go of an object closes it.
                let f = &self.program.functions[me.0 as usize];
                let closes = f.marks.of.is_none() && (f.name.starts_with("close ") || f.name.starts_with("drop "));
                if run.let_go || closes {
                    return Whose::Ended;
                }
                run.args.map_or(Whose::Any, |a| Whose::of(a.get(k)))
            }
            Whose::One(From::Local(of, _)) if of == run.to => Whose::Any,
            other => other,
        };
        match here {
            Whose::One(one) if !run.known => Whose::Maybe(one),
            Whose::Any if !run.known => Whose::Guess,
            other => other,
        }
    }

    /// The locks each function may take, to a fixed point over the calls.
    fn takes(&self, runs: &[Vec<Vec<Run>>]) -> Takes {
        let mut out: Takes = Vec::with_capacity(self.program.functions.len());
        for (i, f) in self.program.functions.iter().enumerate() {
            let mut mine = BTreeMap::new();
            if let Some(a) = lock_of(self.program, f) {
                mine.insert((a, Whose::One(From::Param(FuncId(i as u32), 0))), Take::Written(f.name.clone()));
            }
            out.push(mine);
        }
        loop {
            let mut changed = false;
            for (i, steps) in runs.iter().enumerate() {
                for run in steps.iter().flatten() {
                    let there: Vec<Lock> = out[run.to.0 as usize].keys().copied().collect();
                    for (class, whose) in there {
                        let here = (class, self.seen_from(FuncId(i as u32), *run, whose));
                        if let Entry::Vacant(v) = out[i].entry(here) {
                            v.insert(Take::Via(run.to, whose));
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                return out;
            }
        }
    }

    /// See [`Origins`].
    fn origins(&self, runs: &[Vec<Vec<Run>>], takes: &Takes) -> Origins {
        let mut captured: BTreeSet<From> = BTreeSet::new();
        for mine in takes {
            captured.extend(mine.keys().filter_map(|(_, whose)| match whose {
                Whose::Maybe(one) => Some(*one),
                _ => None,
            }));
        }
        let mut out: Origins = vec![BTreeMap::new(); runs.len()];
        for one in &captured {
            out[writer(one).0 as usize].insert(*one, [Whose::One(*one)].into());
        }
        if captured.is_empty() {
            return out;
        }
        loop {
            let mut changed = false;
            for (i, steps) in runs.iter().enumerate() {
                for run in steps.iter().flatten().filter(|run| run.known) {
                    let there = out[run.to.0 as usize].iter().flat_map(|(one, all)| all.iter().map(|w| (*one, *w)));
                    let all: Vec<(From, Whose)> = there.collect();
                    for (one, whose) in all {
                        let whose = self.seen_from(FuncId(i as u32), *run, whose);
                        changed |= out[i].entry(one).or_default().insert(whose);
                    }
                }
            }
            if !changed {
                return out;
            }
        }
    }

    /// What `me` gives to a function that runs a parameter under locks. One
    /// called through a function value is any of those the value may be, by
    /// its type when `me` was given it.
    fn given_under<'b>(&self, under: &Under, me: FuncId, s: &'b Step, own: &[Lock]) -> Vec<Given<'b>> {
        let (args, called): (&'b [Froms], Vec<(FuncId, bool)>) = match s {
            Step::LetGo(..) => return Vec::new(),
            Step::Call(_, _, false) if !self.guess => return Vec::new(),
            Step::Call(g, args, _) => (args, vec![(*g, true)]),
            Step::Value(what, args, _, ty) => {
                let mut all = self.functions(what, *ty);
                if what.iter().any(|w| matches!(w, From::Param(..))) {
                    all.extend(self.functions(&[From::Any].into(), *ty));
                }
                (args, all.iter().map(|run| (run.to, run.known)).collect())
            }
        };
        let mut out = Vec::new();
        for (to, known) in called {
            let run = Run { to, args: Some(args), known, let_go: false };
            for (k, locks) in &under[to.0 as usize] {
                let Some(given) = args.get(*k) else { continue };
                let locks = locks.iter().map(|(a, whose)| (*a, self.seen_from(me, run, *whose))).collect();
                let by = (!known).then_some(to);
                out.push(Given { ty: self.calls.ty((to, *k)), froms: given, locks: with(locks, own), by });
            }
        }
        out
    }

    fn under(&self) -> Under {
        let program = self.program;
        let mut out: Under = Vec::with_capacity(program.functions.len());
        for (i, f) in program.functions.iter().enumerate() {
            let me = FuncId(i as u32);
            let mut held = self.held_for_given(me);
            for (k, class) in f.marks.both.iter().enumerate() {
                let class = class.filter(|a| program.locks.names.contains_key(a));
                held.extend(class.map(|a| (a, Whose::One(From::Param(me, k)))));
            }
            let mine = self.calls.calls(me).filter(|(owner, _)| *owner == me && !held.is_empty());
            out.push(mine.map(|(_, k)| (k, with(held.clone(), &[]))).collect());
        }
        loop {
            let mut new: Vec<((FuncId, usize), Vec<Lock>)> = Vec::new();
            for (i, steps) in self.steps.iter().enumerate() {
                let me = FuncId(i as u32);
                let own = self.held_for_given(me);
                for (s, _) in steps {
                    for Given { ty, froms, locks, .. } in self.given_under(&out, me, s, &own) {
                        let mut add = |param| new.push((param, locks.clone()));
                        for from in froms {
                            if let From::Param(owner, k) = from {
                                add((*owner, *k));
                            }
                        }
                        // A lambda calls what the function that wrote it was
                        // given.
                        self.functions(froms, ty).iter().flat_map(|l| self.calls.calls(l.to)).for_each(&mut add);
                    }
                }
            }
            let mut changed = false;
            for ((owner, k), locks) in new {
                changed |= out[owner.0 as usize].insert((k, locks));
            }
            if !changed {
                return out;
            }
        }
    }

    /// `f → g → A.m`: how `f` comes to take a lock. Lambdas and the
    /// functions the compiler makes have no name to show.
    fn path(&self, takes: &Takes, f: FuncId, (class, whose): Lock) -> String {
        let mut parts: Vec<&str> = Vec::new();
        let (mut at, mut whose) = (f, whose);
        loop {
            match &takes[at.0 as usize][&(class, whose)] {
                Take::Written(text) => {
                    parts.push(text);
                    return parts.join(" → ");
                }
                Take::Via(g, there) => {
                    let name = self.name(at);
                    let made = name.starts_with("close ") || name.starts_with("drop ");
                    // A `lazy let` says it all.
                    let again = name.strip_suffix(".init").is_some_and(|n| parts.last() == Some(&n));
                    if !name.contains(".<lambda:") && !made && !again {
                        parts.push(name);
                    }
                    (at, whose) = (*g, *there);
                }
            }
        }
    }

    /// Whether `lambda`, given to a method in the step `s`, calls one of the
    /// same object that takes a lock of `class`: `m.compute(1) { m.remove(2) }`.
    fn same_object(&self, s: &Step, lambda: FuncId, class: u32, takes: &Takes) -> bool {
        let Step::Call(_, args, _) = s else { return false };
        let whose = Whose::of(args.first());
        let calls = |(s, _): &(Step, Loc)| match s {
            Step::Call(g, args, _) => {
                Whose::of(args.first()) == whose && takes[g.0 as usize].keys().any(|(a, _)| *a == class)
            }
            _ => false,
        };
        matches!(whose, Whose::One(_)) && self.steps[lambda.0 as usize].iter().any(calls)
    }

    /// What is taken under a lock, one for each two classes.
    fn edges(&self) -> Vec<Edge> {
        let mut seen: BTreeSet<(u32, u32)> = BTreeSet::new();
        let runs: Vec<Vec<Vec<Run>>> =
            self.steps.iter().map(|mine| mine.iter().map(|(s, _)| self.runs(s)).collect()).collect();
        let takes = self.takes(&runs);
        let origins = self.origins(&runs, &takes);
        let under = self.under();
        let mut out = Vec::new();
        for (i, steps) in self.steps.iter().enumerate() {
            let me = FuncId(i as u32);
            let own = self.held(me);
            for ((s, at), runs) in steps.iter().zip(&runs[i]) {
                let mut add = |held: &[Lock], run: Run, by: Option<FuncId>| {
                    // Who holds the locks, and where that is said.
                    let (who, at) = by.map_or((me, *at), |l| (l, self.program.functions[l.0 as usize].loc));
                    for (class, there) in takes[run.to.0 as usize].keys() {
                        // One read while it is computed fails at once: no
                        // fiber waits.
                        if *class >= LAZY && held.iter().any(|(a, _)| a == class) {
                            continue;
                        }
                        let whose = self.seen_from(me, run, *there);
                        let again = |w: &Whose| held.iter().any(|(a, v)| v == w && self.alike(*a, *class));
                        // Whether another object of its class may be locked.
                        let another = match &whose {
                            Whose::One(_) if again(&whose) => continue,
                            Whose::Maybe(one) => match origins[i].get(one) {
                                Some(all) if all.iter().all(|w| matches!(w, Whose::One(_)) && again(w)) => continue,
                                was => was.is_some(),
                            },
                            Whose::Guess | Whose::Ended => false,
                            Whose::One(_) | Whose::Any => true,
                        };
                        for (from, of) in held {
                            // A lock known by a type says nothing of two
                            // objects of one class either.
                            let another = another && !matches!(of, Whose::Maybe(_) | Whose::Guess);
                            if self.alike(*from, *class) && !another {
                                continue;
                            }
                            // Two maps of one type are not told from one map.
                            if from == class
                                && !self.guess
                                && self.inner.contains(class)
                                && !self.same_object(s, run.to, *class, &takes)
                            {
                                continue;
                            }
                            if !seen.insert((*from, *class)) {
                                continue;
                            }
                            let path = self.path(&takes, run.to, (*class, *there));
                            let how = if run.let_go { "lets go of an object, which calls" } else { "calls" };
                            let name = &self.program.locks.names[from];
                            let text = if *from >= LAZY {
                                let path = path.strip_prefix(&format!("{name}.init → ")).unwrap_or(&path);
                                format!("`{name}` is computed once, and {how} {path}")
                            } else {
                                format!("{} holds {name} and {how} {path}", self.name(who))
                            };
                            for to in self.kin(*class) {
                                if seen.insert((*from, *to)) {
                                    out.push(Edge { from: *from, to: *to, func: who, at, text: text.clone() });
                                }
                            }
                            out.push(Edge { from: *from, to: *class, func: who, at, text });
                        }
                    }
                };
                runs.iter().for_each(|run| add(&own, *run, None));
                // A lambda given to what holds a lock runs under it.
                for Given { ty, froms, locks, by } in self.given_under(&under, me, s, &own) {
                    self.functions(froms, ty).into_iter().for_each(|l| add(&locks, l, by));
                }
            }
        }
        out
    }

    /// The order in which `locked(a, b)` takes the locks of two classes, for
    /// each two it is called with, and where it is called: the one some call
    /// takes them in already, through any number of others, else the one some
    /// call may take them in, else that of their declarations. Each is a new
    /// edge. One that some class of the program makes impossible both ways is
    /// in a cycle.
    fn choose(&self, sure: &mut Graph, all: &mut Graph) -> (Firsts, Vec<Edge>) {
        let mut firsts = Firsts::new();
        let mut edges = Vec::new();
        let named = |a: &u32| self.program.locks.names.contains_key(a);
        for (i, f) in self.program.functions.iter().enumerate() {
            let [Some(a), Some(b)] = f.marks.both[..] else { continue };
            if !f.name.starts_with("locked") || self.alike(a, b) || firsts.contains(&(a, b)) || firsts.contains(&(b, a))
            {
                continue;
            }
            let (first, second) = match (named(&a), named(&b)) {
                // One of the prelude's locks is taken last: nothing is
                // taken under it.
                (true, false) => (a, b),
                (false, true) => (b, a),
                (false, false) => continue,
                _ if self.leads(sure, a, b) => (a, b),
                _ if self.leads(sure, b, a) => (b, a),
                _ if self.leads(all, a, b) => (a, b),
                _ if self.leads(all, b, a) => (b, a),
                _ => (a.min(b), a.max(b)),
            };
            firsts.insert((first, second));
            let (Some(one), Some(other)) =
                (self.program.locks.names.get(&first), self.program.locks.names.get(&second))
            else {
                continue;
            };
            let me = FuncId(i as u32);
            let mut calls = self.steps.iter().enumerate().flat_map(|(k, mine)| mine.iter().map(move |s| (k, s)));
            let call = calls.find(|(_, (s, _))| matches!(s, Step::Call(g, ..) if *g == me));
            let (func, at) = call.map_or((me, f.loc), |(k, (_, at))| (FuncId(k as u32), *at));
            let text = format!("{} takes {one} and then {other} with `locked`", self.name(func));
            for to in self.kin(second).iter().chain([&second]) {
                all.entry(first).or_default().insert(*to);
                sure.entry(first).or_default().insert(*to);
                edges.push(Edge { from: first, to: *to, func, at, text: text.clone() });
            }
        }
        (firsts, edges)
    }

    /// Whether a lock of the class `to` is taken after one of `from`,
    /// through any number of others.
    fn leads(&self, graph: &Graph, from: u32, to: u32) -> bool {
        let mut seen: BTreeSet<u32> = self.kin(from).iter().copied().chain([from]).collect();
        let mut queue: Vec<u32> = seen.iter().copied().collect();
        while let Some(a) = queue.pop() {
            for b in graph.get(&a).into_iter().flatten() {
                if *b == to {
                    return true;
                }
                if seen.insert(*b) {
                    queue.push(*b);
                }
            }
        }
        false
    }
}

/// The classes whose locks are taken while that of each is held.
type Graph = BTreeMap<u32, BTreeSet<u32>>;

fn graph(edges: &[Edge]) -> Graph {
    let mut out = Graph::new();
    for e in edges {
        out.entry(e.from).or_default().insert(e.to);
    }
    out
}

/// Two classes whose locks `locked` takes, the first one first.
pub(crate) type Firsts = BTreeSet<(u32, u32)>;

/// Make each `locked(a, b)` of two classes take their locks in that order.
pub(crate) fn settle(program: &mut Program, firsts: &Firsts) {
    for f in &mut program.functions {
        let [Some(a), Some(b)] = f.marks.both[..] else { continue };
        let swap = firsts.contains(&(b, a));
        if !swap && !firsts.contains(&(a, b)) {
            continue;
        }
        for s in f.blocks.iter_mut().flat_map(|b| &mut b.stmts) {
            if let Stmt::Call { callee: Callee::Runtime(rt @ RuntimeFn::MonitorEnterPair), args, .. } = &mut s.kind {
                *rt = RuntimeFn::MonitorEnterOrder;
                if swap {
                    args.reverse();
                }
            }
        }
    }
}

/// The most statements a method has that a short lock is held for, with what
/// it calls.
const SHORT: usize = 48;

/// Give a short lock ([`RuntimeFn::ShortEnter`]) to the classes whose every
/// method is a few plain steps: a counter, the totals of a shop. Its fiber
/// keeps the processor while it holds one, and those that find it taken wait
/// on theirs, so nothing done under it may wait, take a lock, go round a loop
/// or let go of an object, whose `close()` may do any of it. Not for a class
/// whose objects `locked` takes, for as long as its body runs, nor for one
/// that has such a class above or below it.
///
/// In release builds only: a program whose code is replaced while it runs
/// must not have two kinds of lock for one object.
pub(crate) fn shorten(program: &mut Program) {
    let mut long: BTreeSet<u32> = program.functions.iter().flat_map(|f| &f.marks.both).flatten().copied().collect();
    let enters =
        |s: &crate::Statement| matches!(s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::MonitorEnter), .. });
    let locked = |f: &Function| f.blocks.first().and_then(|b| b.stmts.first()).is_some_and(enters);
    // A `show()` that nothing asks for is lowered too.
    let reached = crate::reach::reach(program).parent;
    let mut methods = Vec::new();
    for (i, f) in program.functions.iter().enumerate().filter(|(_, f)| locked(f)) {
        // Every method with a lock says whose; one that didn't could be of any.
        let Some(class) = f.marks.locked else { return };
        methods.push((i, class));
        let runs = reached.contains_key(&FuncId(i as u32));
        if runs && !long.contains(&class) && plain(program, f, true, 3).is_none_or(|n| n > SHORT) {
            long.insert(class);
        }
    }
    // An object of a class is one of those above it too, whose methods take
    // its lock: all of a family have the same.
    let mut more: Vec<u32> = long.iter().copied().collect();
    while let Some(class) = more.pop() {
        more.extend(program.locks.kin.get(&class).into_iter().flatten().filter(|k| long.insert(**k)));
    }
    for (i, class) in methods {
        if long.contains(&class) {
            continue;
        }
        for s in program.functions[i].blocks.iter_mut().flat_map(|b| &mut b.stmts) {
            if let Stmt::Call { callee: Callee::Runtime(rt), .. } = &mut s.kind {
                match rt {
                    RuntimeFn::MonitorEnter => *rt = RuntimeFn::ShortEnter,
                    RuntimeFn::MonitorExit => *rt = RuntimeFn::ShortExit,
                    _ => {}
                }
            }
        }
    }
}

/// How many statements `f` runs at most, with those of what it calls, `deep`
/// calls down; `None` if it does anything but compute, read, write and fail.
/// `method`: the lock of `f` itself is taken and given back.
fn plain(program: &Program, f: &Function, method: bool, deep: u32) -> Option<usize> {
    if f.abi != crate::Abi::Dovy {
        return None;
    }
    let mut count = 0;
    for (b, block) in f.blocks.iter().enumerate() {
        for (n, s) in block.stmts.iter().enumerate() {
            count += 1;
            let Stmt::Call { callee, .. } = &s.kind else { continue };
            match callee {
                Callee::Func(g) if deep > 0 => {
                    count += plain(program, &program.functions[g.0 as usize], false, deep - 1)?;
                }
                Callee::Runtime(RuntimeFn::MonitorEnter) if method && b == 0 && n == 0 => {}
                Callee::Runtime(RuntimeFn::MonitorExit) if method => {}
                // A poll gives no other fiber its turn while a short lock is
                // held.
                Callee::Runtime(RuntimeFn::Rethrow | RuntimeFn::Retain | RuntimeFn::RetainStr | RuntimeFn::Poll) => {}
                _ => return None,
            }
        }
    }
    (!turns(f)).then_some(count)
}

/// Whether a block of `f` can come back to itself.
fn turns(f: &Function) -> bool {
    // How many ways into each block are left; without a loop, taking away the
    // blocks that have none takes them all.
    let next = |b: &crate::Block| match b.term {
        crate::Terminator::Goto(a) => [Some(a), None],
        crate::Terminator::Branch { then, els, .. } => [Some(then), Some(els)],
        _ => [None, None],
    };
    let mut ways = vec![0; f.blocks.len()];
    for to in f.blocks.iter().flat_map(next).flatten() {
        ways[to.0 as usize] += 1;
    }
    let mut free: Vec<usize> = (0..ways.len()).filter(|b| ways[*b] == 0).collect();
    let mut left = ways.len();
    while let Some(b) = free.pop() {
        left -= 1;
        for to in next(&f.blocks[b]).into_iter().flatten() {
            ways[to.0 as usize] -= 1;
            if ways[to.0 as usize] == 0 {
                free.push(to.0 as usize);
            }
        }
    }
    left > 0
}

/// The end of the help under a cycle that may be none.
const MAY_BE: &str = "\nit is not known here which function or object that is: where it is never the one of the cycle, the program is right";

/// The cycles of the locks, those that are sure or else those that may be,
/// and the order in which `locked` takes the locks of two classes.
pub(crate) fn cycles(
    program: &Program,
    steps: &Steps,
    calls: &Found,
    lambdas: &HashMap<u32, Vec<FuncId>>,
) -> (Vec<Breach>, Firsts) {
    let marks = program.functions.iter().map(|f| &f.marks);
    let inner = marks.filter(|m| m.of.is_some() && m.lock.is_none()).filter_map(|m| m.locked).collect();
    let mut order = Order { program, steps, calls, lambdas, inner, guess: false };
    let mut sure = order.edges();
    order.guess = true;
    let mut all = order.edges();
    let (mut known, mut may) = (graph(&sure), graph(&all));
    let (firsts, both) = order.choose(&mut known, &mut may);
    sure.extend(both.iter().cloned());
    all.extend(both);
    let mut out = order.report(&known, &sure, false);
    if out.is_empty() {
        out = order.report(&may, &all, true);
    }
    (out, firsts)
}

impl Order<'_> {
    /// Each cycle of the graph once, with every edge.
    fn report(&self, graph: &Graph, edges: &[Edge], possible: bool) -> Vec<Breach> {
        let (order, locks) = (self, &self.program.locks);
        let mut reported: BTreeSet<Vec<u32>> = BTreeSet::new();
        let mut out = Vec::new();
        for e in edges {
            let Some(cycle) = back(graph, e.from, e.to) else { continue };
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
                    edges.iter().find(|e| (e.from, e.to) == pair).map(|e| e.text.as_str())
                })
                .collect();
            let lazy = cycle.iter().filter(|a| **a >= LAZY).count();
            let both = if lazy == cycle.len() {
                "two fibers that each read one first wait for each other: compute one of them from what both need"
            } else if lazy > 0 {
                "a fiber that computes the `lazy let` waits for the lock, and one that holds it waits for the `lazy let`: read it before the lock is taken"
            } else if cycle.iter().any(|a| order.inner.contains(a)) {
                "a function given to a collection to run as one step runs under its lock: take no other lock in it, and change no collection there"
            } else if cycle.len() == 1 {
                "two instances of one class: take both with `locked(a, b) { ... }`, which orders them"
            } else {
                "take the locks in one order everywhere, or together with `locked(a, b) { ... }`"
            };
            out.push(Breach {
                func: e.func,
                effect: Effect::Park,
                message: format!(
                    "{}{} cycle: {}",
                    if possible { "possible " } else { "" },
                    if lazy == cycle.len() { "`lazy let`" } else { "lock-order" },
                    names.join(" → ")
                ),
                help: format!("{}\n{both}{}", lines.join("\n"), if possible { MAY_BE } else { "" }),
                at: Some(e.at),
                possible,
            });
        }
        out
    }
}

/// The shortest cycle that starts with `from` and then `to`, if there is one.
fn back(graph: &Graph, from: u32, to: u32) -> Option<Vec<u32>> {
    if from == to {
        return Some(vec![from]);
    }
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
