// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What the compiler proves about object locks (chapter 11.6), over the
//! whole program once every body is checked:
//!
//! 1. **No parking while holding a lock.** For every function the pass
//!    infers whether it may park (sleep, read input, await a task, end a
//!    block that started one, wait on a condition of another object), from
//!    the call graph, through trait implementations and lambdas. A method
//!    of a `shared class` that holds its lock and may park is an error
//!    showing the call path, unless it is marked `@ParksLocked`.
//! 2. **No lock-order deadlocks.** While one object's lock is held, a call
//!    that takes another's makes an edge between their classes; a cycle is
//!    an error showing every edge. Two instances of one class make a cycle
//!    with itself; `locked(a, b) { ... }` takes both in a fixed order.
//!
//! Taking a lock in an order the second proof accepts is not parking in
//! the sense of the first: the wait is bounded by work that cannot wait
//! for this fiber. `waitUntil` gives its own object's lock back, so it
//! parks only for the other locks held. `print` writes to the standard
//! output without parking.
//!
//! A lambda counts as running where it is written, holding the locks held
//! there; one passed to a method holding a lock runs under that lock too.
//! A function value called from anywhere but a parameter may be any lambda
//! of a type it may hold ([`Shapes`]).
//!
//! In an incremental check (chapter 21.3) the pass is three queries, each
//! with early cut-off:
//!
//! - `effects(fn)`: the facts of one body and its lambdas. Taken from the
//!   previous check when the body was, and the trait implementations a
//!   call may reach are unchanged.
//! - `lockOrder(program)`: the facts of every node solved to a fixed
//!   point. Taken from the previous check when every node's facts are
//!   unchanged, which an edit that adds no call, lock or parking keeps.
//! - the walk of one body under the solution, giving its lock-order edges
//!   and its errors: taken from the previous check, moved with the body,
//!   when the body and the solution are unchanged.
//!
//! The cycles of the lock-order graph are found again each time, from the
//! edges: that is cheap, and an error names edges of many bodies.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::Hash;

use crate::handed::{self, Handed, Places};
use crate::incremental::{self, Incr};
use crate::{
    AdtId, AdtKind, Body, Builtin, Diagnostic, ExprId, ExprKind, FuncId, FuncKind, Hir, LocalId, ParamId, Span, Stmt,
    Ty,
};

/// Why a node may park or take a lock: the first step of the path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Why {
    /// A primitive, named.
    Here(String),
    /// A call to a node that may.
    Via(Node),
}

/// A function body, or a lambda inside one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Node {
    Func(FuncId),
    Lambda(FuncId, ExprId),
}

/// The receiver of a call, as far as locks are concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Recv {
    None,
    SelfObj,
    Local(LocalId),
    Other,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Facts {
    /// Parking primitives other than `waitUntil` on its own object.
    parks: Option<Why>,
    /// `waitUntil` on the object whose method this is.
    self_wait: bool,
    /// Calls: the possible callees, the receiver.
    calls: Vec<(Vec<FuncId>, Recv)>,
    /// Which of `calls` are of a trait's method on a type parameter, with
    /// that method: see [`Pass::bound`].
    bound: BTreeMap<usize, FuncId>,
    /// Lambdas that run as part of this node.
    inline: Vec<Node>,
    /// Calls through function values that are not parameters, by the
    /// function type called.
    value_calls: Vec<Ty>,
    /// The function's own parameters called here, by place.
    pub(crate) param_calls: Vec<usize>,
    /// Function values given to one of these functions, at this place.
    pub(crate) hands: Vec<(Vec<FuncId>, usize, Handed)>,
    /// Locks taken right here: an unlocked access to a `var` field of
    /// another shared object, or `locked(a, b)`.
    takes: Vec<AdtId>,
}

pub(crate) struct Pass<'a> {
    pub(crate) hir: &'a Hir,
    /// What replaces each `open` method, in every subclass.
    replaced: HashMap<FuncId, Vec<FuncId>>,
    facts: BTreeMap<Node, Facts>,
    /// Every lambda, with its function type, for calls through function
    /// values.
    pub(crate) lambdas: Vec<(Node, Ty)>,
    /// `strict`: may park other than by `waitUntil` on its own object;
    /// `any`: may park at all.
    strict: HashMap<Node, Why>,
    any: HashMap<Node, Why>,
    /// The classes whose lock a node may take, with why.
    takes: HashMap<Node, BTreeMap<AdtId, Why>>,
    /// The prelude's `locked(a, b) { ... }`.
    locked_fn: Option<FuncId>,
    /// [`param_like`] of the body being collected.
    params: BTreeSet<LocalId>,
    /// Which parameter each of its locals is.
    places: Places,
    /// The parameters each function may call.
    called: HashSet<(FuncId, usize)>,
    /// The types each type parameter is given somewhere in the program,
    /// for telling which lambdas a function value of a generic type may be.
    insts: Vec<(ParamId, Ty)>,
    shapes: Shapes,
}

/// The query `effects(fn)`: the facts of one body and of its lambdas.
#[derive(Debug, Clone)]
pub(crate) struct Collected {
    /// What else the facts were made from: the trait implementations a
    /// call may reach.
    key: u64,
    nodes: Vec<(Node, Facts)>,
    lambdas: Vec<(Node, Ty)>,
    /// The type arguments the body gives to type parameters.
    insts: Vec<(ParamId, Ty)>,
    /// The walk of the body, once made.
    walk: Option<Walked>,
}

/// The walk of one body: its lock-order edges and errors.
#[derive(Debug, Clone)]
pub(crate) struct Walked {
    /// The solution it was made under.
    solution: u64,
    /// Where the body's text started.
    start: dovy_syntax::TextSize,
    edges: Vec<Edge>,
    parked: Option<Diagnostic>,
    bad_locked: Option<Diagnostic>,
}

/// The query `lockOrder(program)`: every node's facts, solved.
#[derive(Debug, Clone)]
pub(crate) struct Solved {
    /// The facts it was solved from.
    facts: u64,
    strict: HashMap<Node, Why>,
    any: HashMap<Node, Why>,
    takes: HashMap<Node, BTreeMap<AdtId, Why>>,
}

/// Run both proofs, adding their errors to `diags`.
/// Gives what it found about parking, for the stages of distributed
/// collections (chapter 29.10).
pub(crate) fn check(hir: &Hir, incr: &mut Incr, own: &dyn Fn(usize) -> bool, diags: &mut Vec<Diagnostic>) -> Parking {
    let locked_fn = hir.funcs.iter().position(|f| f.name == "locked" && f.span.file == hir.prelude_file);
    let mut pass = Pass {
        hir,
        replaced: replaced(hir),
        facts: BTreeMap::new(),
        lambdas: Vec::new(),
        strict: HashMap::new(),
        any: HashMap::new(),
        takes: HashMap::new(),
        locked_fn: locked_fn.map(|i| FuncId(i as u32)),
        params: BTreeSet::new(),
        places: Places::default(),
        called: HashSet::new(),
        insts: Vec::new(),
        shapes: Shapes::default(),
    };
    // What a call may reach besides its callee: the implementations of
    // every trait member.
    let impls = incremental::hash(
        &hir.adts.iter().flat_map(|a| a.impls.iter().map(|i| (i.trait_ref.trait_, &i.funcs))).collect::<Vec<_>>(),
    );
    let open: Vec<bool> = hir.adts.iter().map(|a| a.open).collect();
    let mut replaced: Vec<(FuncId, FuncId)> = hir.overrides.iter().map(|(a, b)| (*a, *b)).collect();
    replaced.sort();
    let key = incremental::hash(&(impls, open, replaced, pass.locked_fn));
    let mut collected: HashMap<FuncId, Collected> = HashMap::new();
    for (i, f) in hir.funcs.iter().enumerate() {
        let Some(body) = &f.body else { continue };
        let Some(root) = body.root else { continue };
        let id = FuncId(i as u32);
        let prior = incr.prior_effects.remove(&id).filter(|c| c.key == key && incr.reused.contains(&id));
        let c = match prior {
            Some(c) => c,
            None => {
                incr.stats.effects += 1;
                let outer = std::mem::take(&mut pass.facts);
                let lambdas = pass.lambdas.len();
                let insts = pass.insts.len();
                let mut facts = Facts::default();
                pass.params = param_like(body);
                pass.places = Places::new(hir, id, body);
                pass.collect(id, body, root, &mut facts);
                for e in &body.exprs {
                    pass.note_insts(e.ty);
                }
                let mut nodes: Vec<(Node, Facts)> = std::mem::replace(&mut pass.facts, outer).into_iter().collect();
                nodes.push((Node::Func(id), facts));
                let lambdas = pass.lambdas.split_off(lambdas);
                let mut insts = pass.insts.split_off(insts);
                insts.sort();
                insts.dedup();
                Collected { key, nodes, lambdas, insts, walk: None }
            }
        };
        pass.facts.extend(c.nodes.iter().cloned());
        pass.lambdas.extend(c.lambdas.iter().copied());
        pass.insts.extend(c.insts.iter().copied());
        if incr.enabled {
            collected.insert(id, c);
        }
    }
    // A reflective member runs as one of its expansions (13.5).
    let mut late: BTreeMap<FuncId, Vec<FuncId>> = BTreeMap::new();
    for ((f, _), x) in &hir.late {
        late.entry(*f).or_default().push(*x);
    }
    for (f, mut runs) in late {
        runs.sort_by_key(|x| x.0);
        pass.facts.insert(Node::Func(f), Facts { calls: vec![(runs, Recv::SelfObj)], ..Facts::default() });
    }
    for a in &hir.adts {
        for f in &a.fields {
            pass.note_insts(f.ty);
        }
    }
    for a in &hir.adts {
        for i in &a.impls {
            let t = &hir.traits[i.trait_ref.trait_.0 as usize];
            for (p, ty) in t.generics.iter().zip(&i.trait_ref.args) {
                pass.insts.push((*p, *ty));
            }
        }
    }
    pass.shapes = Shapes::new(&pass.insts);
    // A trait's `Self` stands for every type implementing it.
    for t in &hir.traits {
        pass.shapes.values.insert(t.self_param, None);
    }
    // A function value given to what calls it is called here too.
    pass.called = handed::called(&pass.facts);
    for x in pass.facts.values_mut() {
        for (to, k, v) in &x.hands {
            if let Handed::Held(t) = v
                && to.iter().any(|g| pass.called.contains(&(*g, *k)))
            {
                x.value_calls.push(*t);
            }
        }
    }
    pass.drop_unused_lambdas();
    let facts = incremental::hash(&(&pass.facts, &pass.lambdas, &pass.shapes.values));
    match incr.prior_solved.take().filter(|s| s.facts == facts) {
        Some(s) => {
            pass.strict = s.strict.clone();
            pass.any = s.any.clone();
            pass.takes = s.takes.clone();
            incr.solved = Some(s);
        }
        None => {
            pass.solve();
            pass.solve_takes(false);
            incr.stats.lock_order_solved = true;
            if incr.enabled {
                incr.solved = Some(Solved {
                    facts,
                    strict: pass.strict.clone(),
                    any: pass.any.clone(),
                    takes: pass.takes.clone(),
                });
            }
        }
    }
    let mut edges = Vec::new();
    for (i, f) in hir.funcs.iter().enumerate() {
        let Some(body) = &f.body else { continue };
        let Some(root) = body.root else { continue };
        let id = FuncId(i as u32);
        // Where the body starts now, when its check is cached.
        let start = incr.produced.get(&id).map(|c| c.start);
        let prior = collected
            .get_mut(&id)
            .and_then(|c| c.walk.take())
            .filter(|w| w.solution == facts && incr.reused.contains(&id) && start.is_some());
        if let (Some(mut w), Some(start)) = (prior, start) {
            let delta = u32::from(start) as i64 - u32::from(w.start) as i64;
            w.start = start;
            for e in &mut w.edges {
                e.span.range = incremental::move_range(e.span.range, delta);
            }
            for d in w.parked.iter_mut().chain(w.bad_locked.iter_mut()) {
                d.range = incremental::move_range(d.range, delta);
            }
            edges.extend(w.edges.iter().cloned());
            diags.extend(w.bad_locked.clone());
            if let Some(d) = w.parked.clone()
                && !hir.parks_locked.contains(&id)
            {
                diags.push(d);
            }
            if let Some(c) = collected.get_mut(&id) {
                c.walk = Some(w);
            }
            continue;
        }
        incr.stats.walked += 1;
        let first_edge = edges.len();
        let held: Vec<(AdtId, Recv)> = match lock_of(hir, id) {
            Some(adt) => vec![(adt, Recv::SelfObj)],
            None => Vec::new(),
        };
        let params = param_like(body);
        let mut walk = Walk {
            pass: &pass,
            func: id,
            body,
            params,
            places: Places::new(hir, id, body),
            edges: &mut edges,
            parked: None,
            under: None,
            bad_locked: None,
        };
        walk.expr(root, &held);
        let bad_locked = walk.bad_locked.take();
        let parked = walk.parked.take();
        diags.extend(bad_locked.clone());
        if let Some(d) = parked.clone()
            && !hir.parks_locked.contains(&id)
        {
            diags.push(d);
        }
        if let (Some(c), Some(start)) = (collected.get_mut(&id), start) {
            let edges = edges[first_edge..].to_vec();
            c.walk = Some(Walked { solution: facts, start, edges, parked, bad_locked });
        }
    }
    incr.effects = collected;
    let kin = kin(hir);
    add_kin(&mut edges, &kin);
    cycles(hir, &edges, diags);
    for f in &hir.parks_locked {
        if lock_of(hir, *f).is_none() {
            let def = &hir.funcs[f.0 as usize];
            diags.push(Diagnostic {
                file: def.span.file,
                range: def.span.range,
                message: format!("`{}` holds no lock, so `@ParksLocked` says nothing", def.name),
                help: Some("only a method of a `shared class` with a `var` field holds its object's lock".into()),
            });
        }
    }
    let asked = REPORT.lock().unwrap().0.clone();
    if let Some(name) = asked {
        let made = match name.as_str() {
            "" => report_all(hir, &pass, own),
            SUMMARIES => summaries(hir, &pass, &edges, own),
            _ => report(hir, &pass, &name),
        };
        REPORT.lock().unwrap().1 = Some(made);
    }
    // `@NoSuspend` (chapter 34): what carries it never parks, through any
    // call it may make.
    crate::marks::check(&pass, diags);
    // A `freestanding` program (23.8) has no other task to give way to.
    let main = hir.entry.filter(|_| crate::facts::bare_main());
    if let Some(f) = main.filter(|f| pass.any.contains_key(&Node::Func(*f))) {
        let def = &hir.funcs[f.0 as usize];
        diags.push(Diagnostic {
            file: def.span.file,
            range: def.span.range,
            message: format!(
                "a `freestanding` program has no tasks, but `{}` may park: {}",
                def.name,
                pass.park_path(Node::Func(f), false)
            ),
            help: Some(
                "wait with `board.rest()`, or write `runtime = \"embedded\"` under `[profile]` to have tasks".into(),
            ),
        });
    }
    // An `@Interrupt` function (23.8) runs in the middle of any other code,
    // which may hold the lock it asks for.
    let takes = std::mem::take(&mut pass.takes);
    if !hir.interrupts.is_empty() {
        pass.solve_takes(true);
    }
    for f in hir.interrupts.values() {
        let n = Node::Func(*f);
        if pass.any.contains_key(&n) {
            continue;
        }
        if let Some(adt) = pass.takes.get(&n).and_then(|t| t.keys().next()) {
            let def = &hir.funcs[f.0 as usize];
            diags.push(Diagnostic {
                file: def.span.file,
                range: def.span.range,
                message: format!(
                    "`{}` is `@Interrupt`, but may take the lock of `{}`: {}",
                    def.name,
                    hir.adts[adt.0 as usize].name,
                    pass.take_path(n, *adt)
                ),
                help: Some(
                    "the code it interrupts may hold that lock: share a `SharedInt` of `board`, or wake a task".into(),
                ),
            });
        }
    }
    pass.takes = takes;
    let mut locks = locks_found(&pass, &edges);
    locks.kin = kin.into_iter().map(|(a, all)| (a.0, all.into_iter().map(|b| b.0).collect())).collect();
    Parking { facts: pass.facts, any: pass.any.into_keys().collect(), wide: std::cell::OnceCell::new(), locks }
}

/// The lock-order graph of the calls that are written, for the proof on the
/// lowered program, which adds those that are not. A class is its number.
/// Those of the prelude, which never run a program's code under their
/// locks, are left out.
#[derive(Debug, Clone, Default)]
pub struct Locks {
    /// The classes whose objects have a lock.
    pub names: BTreeMap<u32, String>,
    /// The locks each function may take, with how: `f → g → A.m`.
    pub takes: BTreeMap<u32, Vec<(u32, String)>>,
    /// While the first is held the second is taken, and where that is said.
    pub edges: BTreeMap<(u32, u32), String>,
    /// The classes an object of each may be of too, by inheritance, with
    /// the one lock it has.
    pub kin: BTreeMap<u32, Vec<u32>>,
}

/// The classes with a lock above or below `adt`: an object of one may be of
/// the other. Two subclasses of one class have no object in common.
fn kin(hir: &Hir) -> BTreeMap<AdtId, Vec<AdtId>> {
    let mut out: BTreeMap<AdtId, Vec<AdtId>> = BTreeMap::new();
    for i in 0..hir.adts.len() as u32 {
        let mut above = hir.adts[i as usize].parent;
        while let Some((a, _)) = above.and_then(|p| hir.adt_of(p))
            && locks(hir, a)
        {
            out.entry(AdtId(i)).or_default().push(a);
            out.entry(a).or_default().push(AdtId(i));
            above = hir.adts[a.0 as usize].parent;
        }
    }
    out
}

/// A lock taken as that of a `Base` may be that of a `Derived`: what is
/// taken after the one is taken after the other.
fn add_kin(edges: &mut Vec<Edge>, kin: &BTreeMap<AdtId, Vec<AdtId>>) {
    let more: Vec<Edge> =
        edges.iter().flat_map(|e| kin.get(&e.to).into_iter().flatten().map(|a| Edge { to: *a, ..e.clone() })).collect();
    edges.extend(more);
}

fn locks_found(pass: &Pass, edges: &[Edge]) -> Locks {
    let hir = pass.hir;
    let mut out = Locks::default();
    for (i, a) in hir.adts.iter().enumerate() {
        if locks(hir, AdtId(i as u32)) && hir.funcs[a.ctor.0 as usize].span.file != hir.prelude_file {
            out.names.insert(i as u32, a.name.clone());
        }
    }
    for (n, t) in &pass.takes {
        let Node::Func(f) = n else { continue };
        let mine: Vec<(u32, String)> =
            t.keys().filter(|a| out.names.contains_key(&a.0)).map(|a| (a.0, pass.take_path(*n, *a))).collect();
        if !mine.is_empty() {
            out.takes.insert(f.0, mine);
        }
    }
    for e in edges.iter().filter(|e| [e.from, e.to].iter().all(|a| out.names.contains_key(&a.0))) {
        out.edges.entry((e.from.0, e.to.0)).or_insert_with(|| e.text.clone());
    }
    out
}

/// The call graph's parking facts, after the pass.
pub(crate) struct Parking {
    pub(crate) locks: Locks,
    facts: BTreeMap<Node, Facts>,
    any: std::collections::HashSet<Node>,
    /// `any`, where a call on a type parameter may reach every type's
    /// method.
    wide: std::cell::OnceCell<std::collections::HashSet<Node>>,
}

impl Facts {
    /// The calls, each with the callees whose parking and locks count here.
    fn parking_calls(&self) -> impl Iterator<Item = (&[FuncId], &Recv)> {
        self.calls.iter().enumerate().map(|(i, (to, recv))| match self.bound.get(&i) {
            Some(f) => (std::slice::from_ref(f), recv),
            None => (to.as_slice(), recv),
        })
    }
}

impl Parking {
    /// Whether `f` may park other than inside the functions of `allowed`
    /// (those marked `@Idempotent`, for a distributed stage). A call
    /// through a function value that is not a parameter counts as parking
    /// when the caller may park at all.
    pub(crate) fn parks_outside(&self, f: FuncId, allowed: &std::collections::HashSet<FuncId>) -> bool {
        let mut seen = std::collections::HashSet::new();
        self.reaches(Node::Func(f), allowed, &mut seen)
    }

    fn wide(&self) -> &std::collections::HashSet<Node> {
        self.wide.get_or_init(|| {
            let mut out = self.any.clone();
            loop {
                let before = out.len();
                for (n, f) in &self.facts {
                    if !out.contains(n)
                        && (f.calls.iter().flat_map(|(to, _)| to).any(|c| out.contains(&Node::Func(*c)))
                            || f.inline.iter().any(|l| out.contains(l)))
                    {
                        out.insert(*n);
                    }
                }
                if out.len() == before {
                    return out;
                }
            }
        })
    }

    fn reaches(
        &self,
        n: Node,
        allowed: &std::collections::HashSet<FuncId>,
        seen: &mut std::collections::HashSet<Node>,
    ) -> bool {
        if let Node::Func(f) = n
            && allowed.contains(&f)
        {
            return false;
        }
        if !self.wide().contains(&n) || !seen.insert(n) {
            return false;
        }
        let Some(facts) = self.facts.get(&n) else { return true };
        if facts.parks.is_some() || facts.self_wait || !facts.value_calls.is_empty() {
            return true;
        }
        facts.calls.iter().flat_map(|(callees, _)| callees).any(|c| self.reaches(Node::Func(*c), allowed, seen))
            || facts.inline.iter().any(|l| self.reaches(*l, allowed, seen))
    }
}

/// `dovy check --effects NAME`: the name asked for, `""` for the whole
/// project, then the report.
static REPORT: std::sync::Mutex<(Option<String>, Option<Report>)> = std::sync::Mutex::new((None, None));

/// What `dovy check --effects` prints: a line for each function of the
/// project, or a few for each function of the name asked for.
#[derive(Default)]
struct Report {
    project: bool,
    of: Vec<Listed>,
    /// The text for [`SUMMARIES`], before what the list adds to it.
    summaries: Option<String>,
}

/// One function of the report. What it says of allocating and failing is
/// found once the program is lowered ([`complete_report`]).
struct Listed {
    func: FuncId,
    name: String,
    /// `@NoSuspend @NoAlloc`.
    marks: String,
    /// Before those two; `after` them.
    before: Vec<String>,
    /// How it parks in a call that is not written, for the summaries.
    parks: Option<String>,
    lowered: Vec<String>,
    after: Vec<String>,
    body: bool,
}

/// Asks the next check for what the functions called `name` (`f`,
/// `Type.f` or the end of a qualified name) may do; with no name, for a
/// line on each function of the project that has a mark or takes a function.
pub fn request_report(name: &str) {
    *REPORT.lock().unwrap() = (Some(name.to_string()), None);
}

/// What [`request_report`] is given for the summaries of a package's own
/// functions, which `dovy check --compatibility` compares (33.5).
pub const SUMMARIES: &str = "=";

/// Adds to the report what the lowered program says of allocating and
/// failing, and of parking in calls that are not written: `says` is given the functions with a body and answers for each,
/// with the paths unless the report is for the whole project, or `None`
/// for one the program holds no code of.
pub fn complete_report(says: impl Fn(&[u32], bool) -> Vec<Option<Vec<String>>>) {
    let mut report = REPORT.lock().unwrap();
    let Some(report) = &mut report.1 else { return };
    let asked: Vec<u32> = report.of.iter().filter(|l| l.body).map(|l| l.func.0).collect();
    let (project, summed) = (report.project, report.summaries.is_some());
    for (l, lines) in report.of.iter_mut().filter(|l| l.body).zip(says(&asked, !project)) {
        l.lowered = match lines {
            Some(mut lines) => {
                if lines.first().is_some_and(|line| line.starts_with("may park")) {
                    let parks = lines.remove(0);
                    match l.before.last_mut() {
                        Some(line) if !line.starts_with("may park") => *line = parks,
                        None => l.parks = parks.strip_prefix("may park: ").map(String::from),
                        _ => {}
                    }
                }
                lines
            }
            None if project || summed => Vec::new(),
            None => vec!["allocating and failing are known once the program calls it".into()],
        };
    }
}

/// Adds to the summaries, when they were asked for, what `copies` says of
/// each function.
pub(crate) fn complete_summaries(copies: impl FnOnce(&[FuncId]) -> Vec<String>) {
    let mut report = REPORT.lock().unwrap();
    let Some(report) = report.1.as_mut().filter(|r| r.summaries.is_some()) else { return };
    let funcs: Vec<FuncId> = report.of.iter().map(|l| l.func).collect();
    for (l, line) in report.of.iter_mut().zip(copies(&funcs)) {
        l.after.push(line);
    }
}

/// The report the last check made for [`request_report`].
pub fn take_report() -> Option<String> {
    let (asked, report) = &mut *REPORT.lock().unwrap();
    let report = report.take()?;
    if let Some(mut text) = report.summaries {
        for l in &report.of {
            text += &format!("{}\n", l.name);
            l.parks.iter().for_each(|path| text += &format!("parks\t{path}\n"));
            l.lowered.iter().chain(&l.after).for_each(|line| text += &format!("does\t{line}\n"));
        }
        return Some(text);
    }
    let mut out = String::new();
    for l in &report.of {
        let marks = Some(&l.marks).filter(|m| !m.is_empty());
        let lines: Vec<&str> =
            marks.into_iter().chain(&l.before).chain(&l.lowered).chain(&l.after).map(String::as_str).collect();
        if report.project {
            out += &format!("{}: {}\n", l.name, lines.join(", "));
        } else {
            out += &format!("{}\n", l.name);
            lines.iter().for_each(|line| out += &format!("  {line}\n"));
        }
    }
    Some(match (out.is_empty(), report.project) {
        (false, _) => out,
        (_, true) => "no function of this project has a mark or takes a function\n".into(),
        _ => format!("no function with a body is called `{}`\n", asked.as_deref().unwrap_or_default()),
    })
}

/// The marks each function is held to, as written.
fn marks_text(hir: &Hir) -> impl Fn(FuncId) -> String {
    let all = ["NoSuspend", "NoAlloc", "NoFail"].map(|m| (m, crate::marks::marked(hir, m)));
    move |f| {
        let mine = all.iter().filter(|(_, of)| of.contains_key(&f)).map(|(m, _)| format!("@{m}"));
        mine.collect::<Vec<_>>().join(" ")
    }
}

/// What each function called `name` may do, with the call path of each
/// effect (chapter 18.2): park, take the locks of other classes, hold its
/// own object's lock.
fn report(hir: &Hir, pass: &Pass<'_>, name: &str) -> Report {
    let mut of = Vec::new();
    let marks = crate::marks::Marks::of(pass, |f| {
        let full = &hir.funcs[f.0 as usize].name;
        full == name || full.ends_with(&format!(".{name}"))
    });
    let text = marks_text(hir);
    for (i, def) in hir.funcs.iter().enumerate() {
        let full = &def.name;
        let hit = full == name || full.ends_with(&format!(".{name}"));
        if !hit || def.body.is_none() {
            continue;
        }
        let f = FuncId(i as u32);
        let n = Node::Func(f);
        let lock = lock_of(hir, f).map(|a| format!("holds the lock of `{}`", hir.adts[a.0 as usize].name));
        let takes = pass.takes.get(&n).into_iter().flat_map(|t| t.keys()).filter(|a| lock_of(hir, f) != Some(**a));
        of.push(Listed {
            func: f,
            name: full.clone(),
            marks: text(f),
            before: lock.into_iter().chain([marks.line(f)]).collect(),
            parks: None,
            lowered: Vec::new(),
            after: takes
                .map(|a| format!("takes the lock of `{}`: {}", hir.adts[a.0 as usize].name, pass.take_path(n, *a)))
                .collect(),
            body: true,
        });
    }
    Report { project: false, of, summaries: None }
}

/// The number of a function that `--compatibility` added to the project, to
/// ask what a caller's would do (`probes.rs` of `dovy_cli`): `__probe4`.
fn probe(name: &str) -> Option<&str> {
    name.rsplit('.').next()?.strip_prefix("__probe").filter(|n| n.bytes().all(|b| b.is_ascii_digit()))
}

/// Each function of the project with a body, and after it what it may do:
/// `fun FILE START`, where START is that of its name, then `parks PATH`,
/// `as PARAM` and `lock CLASS PATH`; and `order A B HOW` for a lock taken
/// while another is held. Then, for each function, `fun FILE START` again
/// and, as `does LINE`, what `--effects` says of allocating and failing,
/// where the program holds code of it, and whether it copies a buffer. A
/// function added to ask something is `probe NUMBER` in place of `fun`. The words are separated by tabs.
fn summaries(hir: &Hir, pass: &Pass<'_>, edges: &[Edge], own: &dyn Fn(usize) -> bool) -> Report {
    let types: std::collections::HashSet<(usize, u32)> = hir
        .adts
        .iter()
        .filter_map(|a| Some(hir.funcs.get(a.ctor.0 as usize)?.span))
        .map(|s| (s.file, u32::from(s.range.start())))
        .collect();
    let asked = |f: FuncId| {
        let def = &hir.funcs[f.0 as usize];
        // What is made for a type stands at its name, as its constructor.
        let derived = !matches!(def.kind, FuncKind::Ctor { .. })
            && types.contains(&(def.span.file, u32::from(def.span.range.start())));
        own(def.span.file)
            && !derived
            && def.body.is_some()
            && !def.name.contains(['<', '$'])
            && (!def.name.contains("__") || probe(&def.name).is_some())
    };
    let marks = crate::marks::Marks::of(pass, asked);
    let class = |a: AdtId| hir.adts[a.0 as usize].name.as_str();
    // The prelude's own locks are never held while a program's code runs.
    let told = |a: AdtId| hir.funcs[hir.adts[a.0 as usize].ctor.0 as usize].span.file != hir.prelude_file;
    let mut out = String::new();
    let mut of = Vec::new();
    for (i, def) in hir.funcs.iter().enumerate() {
        let f = FuncId(i as u32);
        if !asked(f) {
            continue;
        }
        let n = Node::Func(f);
        let name = match probe(&def.name) {
            Some(n) => format!("probe\t{n}"),
            None => format!("fun\t{}\t{}", def.span.file, u32::from(def.span.range.start())),
        };
        out += &format!("{name}\n");
        of.push(Listed {
            func: f,
            name,
            marks: String::new(),
            before: Vec::new(),
            parks: None,
            lowered: Vec::new(),
            after: Vec::new(),
            body: true,
        });
        let (may, params) = marks.summary(f);
        if let Some(path) = may {
            out += &format!("parks\t{path}\n");
        }
        for p in params {
            out += &format!("as\t{p}\n");
        }
        let mut locks: BTreeMap<&str, String> = BTreeMap::new();
        for adt in pass.takes.get(&n).into_iter().flat_map(|t| t.keys()).filter(|a| told(**a)) {
            locks.insert(class(*adt), pass.take_path(n, *adt));
        }
        if let Some(adt) = lock_of(hir, f) {
            locks.insert(class(adt), format!("{} holds it", def.name));
        }
        for (class, path) in locks {
            out += &format!("lock\t{class}\t{path}\n");
        }
    }
    let orders: std::collections::BTreeSet<(&str, &str, &str)> = edges
        .iter()
        .filter(|e| own(e.span.file) && told(e.from) && told(e.to))
        .map(|e| (class(e.from), class(e.to), e.text.as_str()))
        .collect();
    for (from, to, how) in orders {
        out += &format!("order\t{from}\t{to}\t{how}\n");
    }
    Report { project: false, of, summaries: Some(out) }
}

/// One line for each function of the project that has a mark or takes a
/// function (34.6).
fn report_all(hir: &Hir, pass: &Pass<'_>, own: &dyn Fn(usize) -> bool) -> Report {
    let written = |f: FuncId| {
        let def = &hir.funcs[f.0 as usize];
        // Not what the compiler writes: expansions, hidden classes and
        // constructors.
        own(def.span.file)
            && !def.name.contains(['<', '$'])
            && !def.name.contains("__")
            && !matches!(def.kind, FuncKind::Ctor { .. })
    };
    let marks = crate::marks::Marks::of(pass, written);
    let text = marks_text(hir);
    let mut of = Vec::new();
    for (i, def) in hir.funcs.iter().enumerate() {
        let f = FuncId(i as u32);
        let mine = text(f);
        let takes = def.params.iter().any(|p| hir.fn_of(hir.inner(p.ty).unwrap_or(p.ty)).is_some());
        if !written(f) || mine.is_empty() && (!takes || def.body.is_none()) {
            continue;
        }
        // The path is for the report of one name. A trait's method without
        // a body: a duty of what implements it.
        let line = def.body.is_some().then(|| marks.line(f));
        let short = line.map(|l| l.split(": ").next().unwrap_or_default().to_string());
        of.push(Listed {
            func: f,
            name: def.name.clone(),
            marks: mine,
            before: short.into_iter().collect(),
            parks: None,
            lowered: Vec::new(),
            after: Vec::new(),
            body: def.body.is_some(),
        });
    }
    Report { project: true, of, summaries: None }
}

/// What replaces each `open` method, in its subclasses and theirs.
fn replaced(hir: &Hir) -> HashMap<FuncId, Vec<FuncId>> {
    let mut out: HashMap<FuncId, Vec<FuncId>> = HashMap::new();
    for f in hir.overrides.keys() {
        let mut at = f;
        while let Some(up) = hir.overrides.get(at) {
            out.entry(*up).or_default().push(*f);
            at = up;
        }
    }
    for v in out.values_mut() {
        v.sort_by_key(|f| f.0);
    }
    out
}

/// The class whose lock a method holds for its whole call: a method or
/// property of a `shared class` with a `var` field.
/// The functions of the prelude that park by themselves.
pub const PARKS: [&str; 5] = ["sleep", "__sleepFor", "__clockSettle", "readLine", "__fs"];

pub fn lock_of(hir: &Hir, f: FuncId) -> Option<AdtId> {
    match hir.funcs[f.0 as usize].kind {
        FuncKind::Method { adt, .. } if locks(hir, adt) && !hir.unlocked.contains(&f) => Some(adt),
        _ => None,
    }
}

fn locks(hir: &Hir, adt: AdtId) -> bool {
    let def = &hir.adts[adt.0 as usize];
    def.kind == AdtKind::Class && def.shared && def.fields.iter().any(|f| f.mutable)
}

fn locked_class(hir: &Hir, ty: Ty) -> Option<AdtId> {
    hir.adt_of(ty).map(|(a, _)| a).filter(|a| locks(hir, *a))
}

impl Pass<'_> {
    /// The functions a call may run: a trait member runs some
    /// implementation of it, that of the receiver's type when it is known.
    /// An `open` method runs what a subclass puts in its place too, unless
    /// the call is `direct`, through `super`.
    pub(crate) fn targets(&self, f: FuncId, receiver: Option<Ty>, direct: bool) -> Vec<FuncId> {
        if direct {
            return vec![f];
        }
        match self.hir.funcs[f.0 as usize].kind {
            FuncKind::Trait { trait_, index } => {
                if let Some((a, _)) = receiver.and_then(|t| self.hir.adt_of(t)) {
                    let def = &self.hir.adts[a.0 as usize];
                    let imp = def.impls.iter().find(|i| i.trait_ref.trait_ == trait_);
                    if let Some(own) = imp.and_then(|i| i.funcs.get(index)).filter(|_| !def.open) {
                        return vec![*own];
                    }
                }
                let mut out = vec![f];
                for a in &self.hir.adts {
                    for imp in a.impls.iter().filter(|i| i.trait_ref.trait_ == trait_) {
                        out.extend(imp.funcs.get(index).copied());
                    }
                }
                let below: Vec<FuncId> = out.iter().filter_map(|g| self.replaced.get(g)).flatten().copied().collect();
                out.extend(below);
                out.sort_by_key(|f| f.0);
                out.dedup();
                out
            }
            _ => {
                let mut out = vec![f];
                out.extend(self.replaced.get(&f).into_iter().flatten().copied());
                out
            }
        }
    }

    /// Whether a call of `f` is of a trait's method on a type parameter
    /// (`T : Ord`). Which method runs depends on the type `T` stands for in
    /// each use of the function, which the lowered program knows: whether
    /// that one parks is proved there, not from every type of the program.
    pub(crate) fn bound(&self, f: FuncId, receiver: Option<Ty>, direct: bool) -> bool {
        !direct
            && matches!(receiver, Some(Ty::Param(_)))
            && matches!(self.hir.funcs[f.0 as usize].kind, FuncKind::Trait { .. })
    }

    /// The receiver `e` of a call in `func`. One that holds no lock calls
    /// its own object as anything else does. For an inherited method it is
    /// the same object, as one of the superclass.
    fn recv(&self, func: FuncId, body: &Body, e: Option<ExprId>) -> Recv {
        let Some(e) = e else { return Recv::None };
        match body.expr(e).kind {
            ExprKind::Local(l) if body.local(l).is_self && self.hir.unlocked.contains(&func) => Recv::Other,
            ExprKind::Local(l) if body.local(l).is_self => Recv::SelfObj,
            ExprKind::Local(l) => Recv::Local(l),
            ExprKind::Upcast(x) => self.recv(func, body, Some(x)),
            _ => Recv::Other,
        }
    }

    /// A function value of the program is no lambda of a prelude function
    /// that the program never calls, such as the one `raceAll` starts its
    /// tasks with. What only a call that is not written reaches is counted
    /// in the lowered program.
    fn drop_unused_lambdas(&mut self) {
        let mut calls: HashMap<FuncId, BTreeSet<FuncId>> = HashMap::new();
        let mut next: Vec<FuncId> = Vec::new();
        for (n, f) in &self.facts {
            let func = node_func(*n);
            calls.entry(func).or_default().extend(f.calls.iter().flat_map(|(to, _)| to));
            if self.hir.funcs[func.0 as usize].span.file != self.hir.prelude_file {
                next.push(func);
            }
        }
        let mut reached: HashSet<FuncId> = HashSet::new();
        while let Some(f) = next.pop() {
            if reached.insert(f) {
                next.extend(calls.get(&f).into_iter().flatten());
            }
        }
        self.lambdas.retain(|(n, _)| reached.contains(&node_func(*n)));
    }

    /// Records the type arguments `ty` gives to the parameters of generic
    /// types, inside it too.
    fn note_insts(&mut self, ty: Ty) {
        match ty {
            Ty::Nullable(_) => {
                if let Some(t) = self.hir.inner(ty) {
                    self.note_insts(t);
                }
            }
            Ty::Fn(_) => {
                if let Some((ps, r)) = self.hir.fn_of(ty) {
                    let ps = ps.to_vec();
                    for p in ps {
                        self.note_insts(p);
                    }
                    self.note_insts(r);
                }
            }
            Ty::App(_) => {
                if let Some((a, args)) = self.hir.adt_of(ty) {
                    let args = args.to_vec();
                    for (p, t) in self.hir.adts[a.0 as usize].generics.iter().zip(&args) {
                        self.insts.push((*p, *t));
                    }
                    for t in args {
                        self.note_insts(t);
                    }
                }
            }
            _ => {}
        }
    }

    /// The facts of `e` and everything under it, into `facts`; lambdas get
    /// nodes of their own.
    fn collect(&mut self, func: FuncId, body: &Body, e: ExprId, facts: &mut Facts) {
        match &body.expr(e).kind {
            ExprKind::Lambda { body: inner, .. } => {
                let node = Node::Lambda(func, e);
                let mut own = Facts::default();
                self.collect(func, body, *inner, &mut own);
                self.facts.insert(node, own);
                self.lambdas.push((node, body.expr(e).ty));
                facts.inline.push(node);
                return;
            }
            ExprKind::Async(lambda) => {
                // The new fiber runs the lambda; the block that started it
                // waits for it at its end.
                if let ExprKind::Lambda { body: inner, .. } = &body.expr(*lambda).kind {
                    let node = Node::Lambda(func, *lambda);
                    let mut own = Facts::default();
                    self.collect(func, body, *inner, &mut own);
                    self.facts.insert(node, own);
                    self.lambdas.push((node, body.expr(*lambda).ty));
                }
                facts.parks.get_or_insert(Why::Here("waiting for the task it starts".into()));
                return;
            }
            ExprKind::Await(_) => {
                facts.parks.get_or_insert(Why::Here("`await`".into()));
            }
            ExprKind::Builtin(b, args) => {
                facts.self_wait |= *b == Builtin::WaitUntil;
                // What the compiler writes itself may call what it is given.
                if *b == Builtin::Intrinsic {
                    facts.param_calls.extend(self.places.functions(self.hir, body));
                }
                for a in args {
                    let mut values = Vec::new();
                    self.places.values(self.hir, body, *a, 0, &mut values);
                    for v in values {
                        match v {
                            Handed::Param(k) => facts.param_calls.push(k),
                            Handed::Held(t) => facts.value_calls.push(t),
                        }
                    }
                }
            }
            ExprKind::Call { func: f, receiver, args, defaults, targs } => {
                let name = &self.hir.funcs[f.0 as usize].name;
                let prelude = self.hir.funcs[f.0 as usize].span.file == self.hir.prelude_file;
                if prelude && PARKS.contains(&name.as_str()) {
                    facts.parks.get_or_insert(Why::Here(format!("`{name}`")));
                }
                if Some(*f) == self.locked_fn {
                    for (_, a) in args.iter().take(2) {
                        if let Some(adt) = locked_class(self.hir, body.expr(*a).ty) {
                            facts.takes.push(adt);
                        }
                    }
                }
                let generics = &self.hir.funcs[f.0 as usize].generics;
                for (p, t) in generics.iter().zip(targs) {
                    self.insts.push((*p, *t));
                }
                let recv = self.recv(func, body, *receiver);
                let direct = body.direct.contains(&e);
                let to = self.targets(*f, receiver.map(|r| body.expr(r).ty), direct);
                for (k, v) in self.places.given(self.hir, body, *receiver, args) {
                    facts.hands.push((to.clone(), k, v));
                }
                if self.bound(*f, receiver.map(|r| body.expr(r).ty), direct) {
                    facts.bound.insert(facts.calls.len(), *f);
                }
                facts.calls.push((to, recv));
                for i in defaults {
                    if let Some(d) = self.hir.funcs[f.0 as usize].params.get(*i).and_then(|p| p.default) {
                        facts.calls.push((vec![d], Recv::None));
                    }
                }
            }
            ExprKind::CallValue { callee, args } => {
                let param = matches!(body.expr(*callee).kind, ExprKind::Local(l) if self.params.contains(&l));
                facts.param_calls.extend(self.places.param(body, *callee));
                // What a function value is given it may call.
                for a in args {
                    let mut values = Vec::new();
                    self.places.values(self.hir, body, *a, 0, &mut values);
                    facts.param_calls.extend(values.iter().filter_map(|v| match v {
                        Handed::Param(k) => Some(*k),
                        Handed::Held(_) => None,
                    }));
                }
                // A value of a type marked `@NoSuspend` never parks (34.1).
                if !param && !self.hir.fn_marks(body.expr(*callee).ty).no_suspend {
                    facts.value_calls.push(body.expr(*callee).ty);
                }
            }
            ExprKind::Field { base, index } => {
                let ty = body.expr(*base).ty;
                if let Some(adt) = locked_class(self.hir, ty)
                    && self.hir.adts[adt.0 as usize].fields.get(*index).is_some_and(|f| f.mutable)
                    && self.recv(func, body, Some(*base)) != Recv::SelfObj
                {
                    facts.takes.push(adt);
                }
            }
            _ => {}
        }
        for c in children(body, e) {
            self.collect(func, body, c, facts);
        }
    }

    /// Both facts for every node, to a fixed point.
    fn solve(&mut self) {
        let nodes: Vec<Node> = self.facts.keys().copied().collect();
        loop {
            let mut changed = false;
            let lambda_parks: Vec<(Ty, Node)> =
                self.lambdas.iter().filter(|(n, _)| self.any.contains_key(n)).map(|(n, t)| (*t, *n)).collect();
            for &n in &nodes {
                let f = &self.facts[&n];
                if !self.strict.contains_key(&n) {
                    let mut why = f.parks.clone();
                    for (callees, recv) in f.parking_calls() {
                        for c in callees {
                            let table = if *recv == Recv::SelfObj { &self.strict } else { &self.any };
                            if why.is_none() && table.contains_key(&Node::Func(*c)) {
                                why = Some(Why::Via(Node::Func(*c)));
                            }
                        }
                    }
                    for l in &f.inline {
                        if why.is_none() && self.strict.contains_key(l) {
                            why = Some(Why::Via(*l));
                        }
                    }
                    for called in &f.value_calls {
                        if why.is_none()
                            && let Some((_, l)) =
                                lambda_parks.iter().find(|(t, _)| self.shapes.may_be(self.hir, *called, *t, 0))
                        {
                            why = Some(Why::Via(*l));
                        }
                    }
                    if let Some(w) = why {
                        self.strict.insert(n, w);
                        changed = true;
                    }
                }
                if !self.any.contains_key(&n) {
                    let f = &self.facts[&n];
                    let mut why = self.strict.get(&n).cloned();
                    if why.is_none() && f.self_wait {
                        why = Some(Why::Here("`waitUntil`".into()));
                    }
                    for l in &f.inline {
                        if why.is_none() && self.any.contains_key(l) {
                            why = Some(Why::Via(*l));
                        }
                    }
                    if let Some(w) = why {
                        self.any.insert(n, w);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    /// The locks each node may take, to a fixed point. Which method a call
    /// on a type parameter runs is known in the lowered program, where the
    /// order of the locks is proved for it: it counts here only when `wide`.
    fn solve_takes(&mut self, wide: bool) {
        let nodes: Vec<Node> = self.facts.keys().copied().collect();
        loop {
            let mut changed = false;
            for &n in &nodes {
                let f = &self.facts[&n];
                let mut found: Vec<(AdtId, Why)> = Vec::new();
                for adt in &f.takes {
                    found.push((*adt, Why::Here(String::new())));
                }
                let calls = f.calls.iter().zip(f.parking_calls());
                for ((all, recv), (known, _)) in calls {
                    let callees = if wide { all } else { known };
                    for c in callees {
                        if let Some(adt) = lock_of(self.hir, *c)
                            && *recv != Recv::SelfObj
                        {
                            found.push((adt, Why::Via(Node::Func(*c))));
                        }
                        if let Some(t) = self.takes.get(&Node::Func(*c)) {
                            found.extend(t.keys().map(|a| (*a, Why::Via(Node::Func(*c)))));
                        }
                    }
                }
                for l in &f.inline {
                    if let Some(t) = self.takes.get(l) {
                        found.extend(t.keys().map(|a| (*a, Why::Via(*l))));
                    }
                }
                let mine = self.takes.entry(n).or_default();
                for (adt, why) in found {
                    if let std::collections::btree_map::Entry::Vacant(v) = mine.entry(adt) {
                        v.insert(why);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    pub(crate) fn name(&self, n: Node) -> String {
        match n {
            Node::Func(f) => self.hir.funcs[f.0 as usize].name.clone(),
            Node::Lambda(f, _) => format!("a lambda in {}", self.hir.funcs[f.0 as usize].name),
        }
    }

    /// `fetch → Connection.read → \`sleep\``: how `n` comes to park.
    fn park_path(&self, n: Node, strict: bool) -> String {
        let mut out = vec![self.name(n)];
        let mut cur = n;
        let mut first = true;
        for _ in 0..12 {
            let table = if strict && first { &self.strict } else { &self.any };
            first = false;
            match table.get(&cur).or_else(|| self.any.get(&cur)) {
                Some(Why::Here(what)) => {
                    out.push(what.clone());
                    break;
                }
                Some(Why::Via(next)) => {
                    if matches!(next, Node::Func(_)) {
                        out.push(self.name(*next));
                    }
                    cur = *next;
                }
                None => break,
            }
        }
        out.dedup();
        out.join(" → ")
    }

    /// How `n` comes to take the lock of `adt`.
    fn take_path(&self, n: Node, adt: AdtId) -> String {
        let mut out = vec![self.name(n)];
        let mut cur = n;
        for _ in 0..12 {
            match self.takes.get(&cur).and_then(|t| t.get(&adt)) {
                Some(Why::Via(next)) => {
                    if matches!(next, Node::Func(_)) {
                        out.push(self.name(*next));
                    }
                    if lock_of(self.hir, node_func(*next)) == Some(adt) && matches!(next, Node::Func(_)) {
                        break;
                    }
                    cur = *next;
                }
                _ => break,
            }
        }
        out.dedup();
        out.join(" → ")
    }

    /// Whether `n` comes to take the lock of `adt` through a function that
    /// is not the prelude's.
    fn takes_outside(&self, n: Node, adt: AdtId) -> bool {
        let mut cur = n;
        for _ in 0..64 {
            if self.hir.funcs[node_func(cur).0 as usize].span.file != self.hir.prelude_file {
                return true;
            }
            match self.takes.get(&cur).and_then(|t| t.get(&adt)) {
                Some(Why::Via(next)) => cur = *next,
                _ => break,
            }
        }
        false
    }
}

fn node_func(n: Node) -> FuncId {
    match n {
        Node::Func(f) | Node::Lambda(f, _) => f,
    }
}

/// The parameters of a body and of its lambdas: a function value in one
/// of them was given by the caller, which accounts for it.
fn param_like(body: &Body) -> BTreeSet<LocalId> {
    let mut out: BTreeSet<LocalId> = body.params.iter().copied().collect();
    for e in &body.exprs {
        if let ExprKind::Lambda { params, .. } = &e.kind {
            out.extend(params.iter().copied());
        }
    }
    out
}

/// An edge of the lock-order graph: `from`'s lock is held when `to`'s is
/// taken.
#[derive(Debug, Clone)]
pub(crate) struct Edge {
    from: AdtId,
    to: AdtId,
    span: Span,
    /// `Ledger.post holds Ledger and calls Account.apply`.
    text: String,
}

struct Walk<'a, 'b> {
    pass: &'a Pass<'a>,
    func: FuncId,
    body: &'a Body,
    params: BTreeSet<LocalId>,
    places: Places,
    /// Walking a lambda given to this method, which holds this lock while
    /// it runs the lambda.
    under: Option<(FuncId, AdtId)>,
    edges: &'b mut Vec<Edge>,
    /// The first place this function parks while holding a lock.
    parked: Option<Diagnostic>,
    /// An argument of `locked` that has no lock.
    bad_locked: Option<Diagnostic>,
}

impl Walk<'_, '_> {
    fn hir(&self) -> &Hir {
        self.pass.hir
    }

    fn class(&self, adt: AdtId) -> String {
        self.hir().adts[adt.0 as usize].name.clone()
    }

    fn holder(&self, held: &[(AdtId, Recv)]) -> String {
        let names: Vec<String> = held.iter().map(|(a, _)| format!("`{}`", self.class(*a))).collect();
        let f = &self.hir().funcs[self.func.0 as usize].name;
        let which = if names.len() == 1 { "the lock of" } else { "the locks of" };
        format!("`{f}` holds {which} {}", names.join(" and "))
    }

    fn park(&mut self, held: &[(AdtId, Recv)], span: Span, what: String, path: Option<String>) {
        if held.is_empty() || self.parked.is_some() {
            return;
        }
        let path = path.map(|p| format!(" ({p})")).unwrap_or_default();
        let holder = match self.under {
            Some((m, adt)) => format!(
                "`{}` holds the lock of `{}` while it runs this lambda,",
                self.hir().funcs[m.0 as usize].name,
                self.class(adt)
            ),
            None => self.holder(held),
        };
        let message = format!("{holder} and {what} may park{path}");
        let mut help =
            "do the slow work outside the lock and call a short locked method to store the result".to_string();
        if lock_of(self.hir(), self.func).is_some() {
            help += "; or mark the method `@ParksLocked` if waiting under the lock is intended";
        }
        self.parked = Some(Diagnostic { file: span.file, range: span.range, message, help: Some(help) });
    }

    /// A function value of the type `called` runs here.
    fn value(&mut self, held: &[(AdtId, Recv)], span: Span, called: Ty, what: String) {
        let may = self
            .pass
            .lambdas
            .iter()
            .find(|(n, t)| self.pass.shapes.may_be(self.hir(), called, *t, 0) && self.pass.any.contains_key(n));
        if let Some((n, _)) = may {
            let path = self.pass.park_path(*n, false);
            self.park(held, span, what, Some(path));
        }
    }

    fn edge(&mut self, held: &[(AdtId, Recv)], to: AdtId, span: Span, how: String) {
        for (from, _) in held {
            let text = format!("{} holds {} and {how}", self.hir().funcs[self.func.0 as usize].name, self.class(*from));
            self.edges.push(Edge { from: *from, to, span, text });
        }
    }

    fn expr(&mut self, e: ExprId, held: &[(AdtId, Recv)]) {
        let span = self.body.expr(e).span;
        match &self.body.expr(e).kind {
            ExprKind::Lambda { body, .. } => {
                // It runs where it is written.
                self.expr(*body, held);
                return;
            }
            ExprKind::Async(lambda) => {
                self.park(held, span, "waiting for the task it starts".into(), None);
                if let ExprKind::Lambda { body, .. } = &self.body.expr(*lambda).kind {
                    self.expr(*body, &[]);
                }
                return;
            }
            ExprKind::Await(_) => self.park(held, span, "`await`".into(), None),
            ExprKind::Builtin(b, args) => {
                if *b == Builtin::WaitUntil {
                    // Gives back the lock of its own object only.
                    let others: Vec<(AdtId, Recv)> =
                        held.iter().filter(|(_, r)| *r != Recv::SelfObj).copied().collect();
                    self.park(&others, span, "`waitUntil`".into(), None);
                }
                for a in args {
                    let mut values = Vec::new();
                    self.places.values(self.hir(), self.body, *a, 0, &mut values);
                    for v in values {
                        if let Handed::Held(t) = v {
                            self.value(held, span, t, "a function value".into());
                        }
                    }
                }
            }
            ExprKind::Call { func: f, receiver, args, .. } => {
                let f = *f;
                let recv = self.pass.recv(self.func, self.body, *receiver);
                let held_here = held.iter().any(|(_, r)| *r == recv && recv != Recv::Other && recv != Recv::None);
                let name = self.hir().funcs[f.0 as usize].name.clone();
                if Some(f) == self.pass.locked_fn {
                    self.locked(f, args, span, held);
                    return;
                }
                let direct = self.body.direct.contains(&e);
                let on = receiver.map(|r| self.body.expr(r).ty);
                let to = self.pass.targets(f, on, direct);
                let bound = self.pass.bound(f, on, direct);
                for g in to.iter().copied().filter(|g| !bound || *g == f) {
                    let gname = self.hir().funcs[g.0 as usize].name.clone();
                    if let Some(adt) = lock_of(self.hir(), g)
                        && !held_here
                    {
                        self.edge(held, adt, span, format!("calls {gname}"));
                    }
                    if let Some(t) = self.pass.takes.get(&Node::Func(g)) {
                        // The prelude's own objects never run a program's
                        // code under their lock: a `hash` it reaches here is
                        // that of another map.
                        let prelude = self.hir().funcs[self.func.0 as usize].span.file == self.hir().prelude_file;
                        for adt in t.keys() {
                            if prelude && self.pass.takes_outside(Node::Func(g), *adt) {
                                continue;
                            }
                            let path = self.pass.take_path(Node::Func(g), *adt);
                            self.edge(held, *adt, span, format!("calls {path}"));
                        }
                    }
                    // A re-entered lock is given back by a `waitUntil` the
                    // callee makes; any other lock held stays held.
                    let only_reentered = held_here && held.len() == 1;
                    let table = if only_reentered { &self.pass.strict } else { &self.pass.any };
                    // `sleep` is reported as itself below, not through the
                    // test clock it consults.
                    let leaf = gname == "sleep" && self.hir().funcs[g.0 as usize].span.file == self.hir().prelude_file;
                    if table.contains_key(&Node::Func(g)) && !leaf {
                        let path = self.pass.park_path(Node::Func(g), only_reentered);
                        self.park(held, span, format!("`{gname}`"), Some(path));
                    }
                }
                let prelude = self.hir().funcs[f.0 as usize].span.file == self.hir().prelude_file;
                if prelude && PARKS.contains(&name.as_str()) {
                    self.park(held, span, format!("`{name}`"), None);
                }
                // A function value given to what calls it.
                if !held.is_empty() {
                    for (k, v) in self.places.given(self.hir(), self.body, *receiver, args) {
                        if let Handed::Held(t) = v
                            && to.iter().any(|g| self.pass.called.contains(&(*g, k)))
                        {
                            self.value(held, span, t, format!("a function value given to `{name}`"));
                        }
                    }
                }
                // One given to a method that calls it while it holds a lock.
                if held.is_empty()
                    && let Some(g) = to
                        .iter()
                        .copied()
                        .find(|g| lock_of(self.hir(), *g).is_some() && !self.hir().parks_locked.contains(g))
                    && let Some(adt) = lock_of(self.hir(), g)
                {
                    for (k, v) in self.places.given(self.hir(), self.body, *receiver, args) {
                        if let Handed::Held(t) = v
                            && self.pass.called.contains(&(g, k))
                        {
                            let outer = self.under.replace((g, adt));
                            self.value(&[(adt, Recv::Other)], span, t, format!("a function value given to `{name}`"));
                            self.under = outer;
                        }
                    }
                }
                // A lambda given to a method that holds a lock and calls it
                // runs under it. One that is only kept runs where a value of
                // its type is called.
                if let Some(adt) = lock_of(self.hir(), f) {
                    let mut inner = held.to_vec();
                    inner.push((adt, Recv::Other));
                    for (k, a) in args {
                        if let ExprKind::Lambda { body, .. } = &self.body.expr(*a).kind
                            && (self.hir().fn_marks(self.body.expr(*a).ty).no_suspend
                                || to.iter().any(|g| self.pass.called.contains(&(*g, *k))))
                        {
                            let body = *body;
                            let outer = self.under.replace((f, adt));
                            self.expr(body, &inner);
                            self.under = outer;
                        } else {
                            self.expr(*a, held);
                        }
                    }
                    if let Some(r) = receiver {
                        self.expr(*r, held);
                    }
                    return;
                }
            }
            ExprKind::CallValue { callee, .. } => {
                let param = matches!(self.body.expr(*callee).kind, ExprKind::Local(l) if self.params.contains(&l));
                let called = self.body.expr(*callee).ty;
                if !param && !self.hir().fn_marks(called).no_suspend {
                    self.value(held, span, called, "a function value".into());
                }
            }
            ExprKind::Field { base, index } => {
                let ty = self.body.expr(*base).ty;
                let recv = self.pass.recv(self.func, self.body, Some(*base));
                if let Some(adt) = locked_class(self.hir(), ty)
                    && self.hir().adts[adt.0 as usize].fields.get(*index).is_some_and(|f| f.mutable)
                    && recv != Recv::SelfObj
                    && !held.iter().any(|(_, r)| *r == recv && recv != Recv::Other)
                {
                    let field = self.hir().adts[adt.0 as usize].fields[*index].name.clone();
                    let class = self.class(adt);
                    self.edge(held, adt, span, format!("reads `{class}.{field}`"));
                }
            }
            _ => {}
        }
        for c in children(self.body, e) {
            self.expr(c, held);
        }
    }

    /// `locked(a, b) { ... }`: takes both locks, in a fixed order, and runs
    /// the lambda holding them.
    fn locked(&mut self, _f: FuncId, args: &[(usize, ExprId)], span: Span, held: &[(AdtId, Recv)]) {
        let mut inner = held.to_vec();
        let mut lambda = None;
        for (_, a) in args {
            let ty = self.body.expr(*a).ty;
            match &self.body.expr(*a).kind {
                ExprKind::Lambda { body, .. } => lambda = Some(*body),
                _ => {
                    self.expr(*a, held);
                    if locked_class(self.hir(), ty).is_none() && self.bad_locked.is_none() {
                        let t = self.hir().show(ty);
                        let at = self.body.expr(*a).span;
                        self.bad_locked = Some(Diagnostic {
                            file: at.file,
                            range: at.range,
                            message: format!("`locked` takes objects with a lock, and `{t}` has none"),
                            help: Some("only an instance of a `shared class` with a `var` field has a lock".into()),
                        });
                    }
                    if let Some(adt) = locked_class(self.hir(), ty) {
                        let recv = self.pass.recv(self.func, self.body, Some(*a));
                        if !held.iter().any(|(_, r)| *r == recv && recv != Recv::Other) {
                            let class = self.class(adt);
                            self.edge(held, adt, span, format!("takes `{class}` with `locked`"));
                        }
                        inner.push((adt, recv));
                    }
                }
            }
        }
        if let Some(body) = lambda {
            self.expr(body, &inner);
        }
    }
}

/// The expressions under one: few enough to need no allocation, nearly always.
pub type Children = smallvec::SmallVec<[ExprId; 8]>;

/// The expressions directly under `e`.
pub fn children(body: &Body, e: ExprId) -> Children {
    let mut out = Children::new();
    let stmt = |s: &Stmt, out: &mut Children| match s {
        Stmt::Let { init, .. } => out.extend(init.iter().copied()),
        Stmt::Expr(e) => out.push(*e),
        Stmt::Use { init, close, .. } => out.extend([*init, *close]),
        Stmt::Assign { target, value } | Stmt::CompoundAssign { target, value, .. } => out.extend([*target, *value]),
    };
    match &body.expr(e).kind {
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::SizeParam(_)
        | ExprKind::CCallback(_)
        | ExprKind::Break(_)
        | ExprKind::Continue(_)
        | ExprKind::Error => {}
        ExprKind::Lambda { body, .. } => out.push(*body),
        ExprKind::Async(x)
        | ExprKind::Await(x)
        | ExprKind::Lift(x)
        | ExprKind::ToDyn(x)
        | ExprKind::Upcast(x)
        | ExprKind::Downcast(x)
        | ExprKind::TypeTest { value: x, .. }
        | ExprKind::Cast { value: x, .. }
        | ExprKind::Matches { value: x, .. }
        | ExprKind::NonNull(x)
        | ExprKind::Try(x)
        | ExprKind::Unary(_, x) => out.push(*x),
        ExprKind::CallValue { callee, args } | ExprKind::CallC { callee, args } => {
            out.push(*callee);
            out.extend(args.iter().copied());
        }
        ExprKind::Field { base, .. } => out.push(*base),
        ExprKind::Call { receiver, args, .. } => {
            out.extend(receiver.iter().copied());
            out.extend(args.iter().map(|(_, a)| *a));
        }
        ExprKind::New { fields, .. } | ExprKind::ListLit(fields) | ExprKind::Builtin(_, fields) => {
            out.extend(fields.iter().copied())
        }
        ExprKind::Variant { fields, .. } => out.extend(fields.iter().map(|(_, f)| *f)),
        ExprKind::Match { scrutinee, arms } => {
            out.extend(scrutinee.iter().copied());
            for a in arms {
                out.extend(a.guard.iter().copied());
                out.push(a.body);
            }
        }
        ExprKind::IsNull { value, .. } => out.push(*value),
        ExprKind::Elvis { value, default } => out.extend([*value, *default]),
        ExprKind::SafeAccess { base, access, .. } => out.extend([*base, *access]),
        ExprKind::Binary(_, a, b) | ExprKind::Logic(_, a, b) => out.extend([*a, *b]),
        ExprKind::Block { stmts, tail } => {
            for s in stmts {
                stmt(s, &mut out);
            }
            out.extend(tail.iter().copied());
        }
        ExprKind::If { cond, then, els } => {
            out.extend([*cond, *then]);
            out.extend(els.iter().copied());
        }
        ExprKind::While { cond, body } => out.extend([*cond, *body]),
        ExprKind::ForEach { list, body, .. } => out.extend([*list, *body]),
        ExprKind::ForRange { start, end, body, .. } => out.extend([*start, *end, *body]),
        ExprKind::Return(v) => out.extend(v.iter().copied()),
        ExprKind::Interp(parts) => out.extend(parts.iter().filter_map(|p| match p {
            crate::InterpPart::Expr(e) => Some(*e),
            crate::InterpPart::Text(_) => None,
        })),
    }
    out
}

/// Report each cycle of the lock-order graph once, with every edge.
fn cycles(hir: &Hir, edges: &[Edge], diags: &mut Vec<Diagnostic>) {
    let mut graph: BTreeMap<AdtId, BTreeSet<AdtId>> = BTreeMap::new();
    for e in edges {
        graph.entry(e.from).or_default().insert(e.to);
    }
    let mut reported: BTreeSet<Vec<AdtId>> = BTreeSet::new();
    for &start in graph.keys() {
        // The shortest way back to `start`, by breadth-first search.
        let mut prev: BTreeMap<AdtId, AdtId> = BTreeMap::new();
        let mut queue = std::collections::VecDeque::from([start]);
        let mut found = false;
        while let Some(a) = queue.pop_front() {
            for &b in graph.get(&a).into_iter().flatten() {
                if b == start {
                    prev.insert(start, a);
                    found = true;
                    break;
                }
                if let std::collections::btree_map::Entry::Vacant(v) = prev.entry(b) {
                    v.insert(a);
                    queue.push_back(b);
                }
            }
            if found {
                break;
            }
        }
        if !found {
            continue;
        }
        let mut cycle = vec![start];
        let mut cur = prev[&start];
        while cur != start {
            cycle.push(cur);
            cur = prev[&cur];
        }
        cycle.reverse();
        cycle.rotate_right(1);
        // `cycle` is start, then each class in order. One report per cycle.
        let mut key = cycle.clone();
        let min = key.iter().enumerate().min_by_key(|(_, a)| a.0).map(|(i, _)| i).unwrap_or(0);
        key.rotate_left(min);
        if !reported.insert(key) {
            continue;
        }
        let names: Vec<String> =
            cycle.iter().chain([&start]).map(|a| format!("`{}`", hir.adts[a.0 as usize].name)).collect();
        let mut lines = Vec::new();
        let mut first = None;
        for (i, from) in cycle.iter().enumerate() {
            let to = cycle.get(i + 1).copied().unwrap_or(start);
            if let Some(e) = edges.iter().find(|e| e.from == *from && e.to == to) {
                first.get_or_insert(e.span);
                lines.push(e.text.clone());
            }
        }
        let span = first.unwrap_or(hir.funcs[0].span);
        let both = if cycle.len() == 1 {
            "two instances of one class: take both with `locked(a, b) { ... }`, which orders them"
        } else {
            "take the locks in one order everywhere, or together with `locked(a, b) { ... }`"
        };
        diags.push(Diagnostic {
            file: span.file,
            range: span.range,
            message: format!("lock-order cycle: {}", names.join(" → ")),
            help: Some(format!("{}\n{both}", lines.join("\n"))),
        });
    }
}

/// The types each type parameter is given in the program. A parameter
/// given too many, or the `Self` of a trait, may be anything.
#[derive(Default)]
struct Shapes {
    values: BTreeMap<ParamId, Option<Vec<Ty>>>,
}

impl Shapes {
    const MANY: usize = 32;

    fn new(insts: &[(ParamId, Ty)]) -> Shapes {
        let mut values: BTreeMap<ParamId, Option<Vec<Ty>>> = BTreeMap::new();
        for (p, t) in insts {
            let e = values.entry(*p).or_insert_with(|| Some(Vec::new()));
            if let Some(v) = e {
                if !v.contains(t) {
                    v.push(*t);
                }
                if v.len() > Self::MANY {
                    *e = None;
                }
            }
        }
        Shapes { values }
    }

    /// Whether a function value of type `called` may be a lambda of type
    /// `lambda`: the same shape, where a type parameter of a generic body
    /// stands for each type the program gives it.
    fn may_be(&self, hir: &Hir, called: Ty, lambda: Ty, depth: u32) -> bool {
        if called == lambda {
            return true;
        }
        match (called, lambda) {
            (Ty::Param(p), _) => {
                if depth > 6 {
                    return true;
                }
                // A parameter given no type is in code that never runs.
                match self.values.get(&p) {
                    Some(Some(vs)) => vs.iter().any(|v| *v != called && self.may_be(hir, *v, lambda, depth + 1)),
                    Some(None) => true,
                    None => false,
                }
            }
            // A lambda written in a generic body has each type the
            // program gives the parameter.
            (_, Ty::Param(p)) => {
                if depth > 6 {
                    return true;
                }
                match self.values.get(&p) {
                    Some(Some(vs)) => vs.iter().any(|v| *v != lambda && self.may_be(hir, called, *v, depth + 1)),
                    Some(None) => true,
                    None => false,
                }
            }
            (Ty::Error | Ty::Never, _) | (_, Ty::Error | Ty::Never) => true,
            // A function that takes an `any Event` is never one that takes a
            // `Paid`: a function value keeps its own types where it goes.
            (Ty::Dyn(_), Ty::Dyn(_)) => match (hir.dyn_of(called), hir.dyn_of(lambda)) {
                (Some(a), Some(b)) => {
                    a.trait_ == b.trait_
                        && a.args.len() == b.args.len()
                        && a.args.iter().zip(&b.args).all(|(x, y)| self.may_be(hir, *x, *y, depth))
                }
                _ => true,
            },
            (Ty::Nullable(_), Ty::Nullable(_)) => match (hir.inner(called), hir.inner(lambda)) {
                (Some(a), Some(b)) => self.may_be(hir, a, b, depth),
                _ => true,
            },
            (Ty::Fn(_), Ty::Fn(_)) => match (hir.fn_of(called), hir.fn_of(lambda)) {
                (Some((pa, ra)), Some((pb, rb))) => {
                    pa.len() == pb.len()
                        && pa.iter().zip(pb).all(|(a, b)| self.may_be(hir, *a, *b, depth))
                        && self.may_be(hir, ra, rb, depth)
                }
                _ => true,
            },
            (Ty::Adt(_) | Ty::App(_), Ty::Adt(_) | Ty::App(_)) => match (hir.adt_of(called), hir.adt_of(lambda)) {
                (Some((a, xs)), Some((b, ys))) => {
                    a == b && xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| self.may_be(hir, *x, *y, depth))
                }
                _ => true,
            },
            _ => false,
        }
    }
}
