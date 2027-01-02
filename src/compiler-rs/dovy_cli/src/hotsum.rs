// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What two builds of a program have in common, for live reload (chapter
//! 30.8).
//!
//! A build numbers its functions, layouts, method tables, type
//! descriptors, constants and globals in the order it meets them, so one
//! more closure or type moves every number after it. Here each has a key
//! that says what it is, the same in every build:
//!
//! - a named function: its symbol, its name with its types, and its
//!   signature. What it does is its content, which may differ.
//! - a function the compiler made (a closure, the glue that releases a
//!   type): its content, with that of the made functions it uses. There is
//!   no name two builds agree on.
//! - a type descriptor and a method table: what they hold, by key.
//! - a `lazy let`: its getter and what its initializer does, so one whose
//!   initializer changed is computed again.
//!
//! [`Running`] has those of the program that runs, with the symbol each is
//! found under; [`Running::plan`] says what a patch must hold for the
//! program to do what a new build does, or why it must start again.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Display;
use std::hash::{Hash, Hasher};

use dovy_codegen::Shared;
use dovy_mir::{Callee, Const, MTy, Operand, Program, Rvalue, Stmt, TableEntry};
use serde::ser::{self, Serialize};

type Fx = std::collections::hash_map::DefaultHasher;

fn of(v: impl Hash) -> u64 {
    let mut h = Fx::new();
    v.hash(&mut h);
    h.finish()
}

/// What a function names, in order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ref {
    Func(u32),
    VTable(u32),
    Info(u32),
    Global(u32),
    Data(u32),
}

/// A program of one build, by key.
pub(crate) struct Build {
    /// Per function: its key when it has a name of its own, what it does,
    /// what its signature is, and its symbol.
    named: Vec<Option<u64>>,
    content: Vec<u64>,
    sig: Vec<u64>,
    symbols: Vec<String>,
    names: Vec<String>,
    infos: Vec<u64>,
    vtables: Vec<u64>,
    globals: Vec<u64>,
    /// Per function, the closures it makes, in order; and per closure,
    /// what it captures: where, as what, under which name.
    closures: Vec<Vec<u32>>,
    captures: Vec<u64>,
    /// The functions that ran once, when the program started (`once`), and
    /// what they do apart from what their closures do.
    once: Vec<bool>,
    outer: Vec<u64>,
    /// Per function, the constants it uses; and how many there are.
    data: Vec<Vec<u32>>,
    constants: usize,
    /// By name, what each type, descriptor and set of tags is.
    layouts: BTreeMap<String, HashSet<u64>>,
    info_names: BTreeMap<String, HashSet<u64>>,
    tables: BTreeMap<u64, HashSet<u64>>,
    tags: BTreeMap<String, Vec<(String, i64)>>,
}

/// Why no patch brings the running program to a new build, or the patch.
pub(crate) type Planned = Result<Plan, String>;

/// A patch.
#[derive(Default)]
pub(crate) struct Plan {
    /// Per function, whether the patch defines it.
    pub held: Vec<bool>,
    /// Per function the patch defines in place of one that runs: where
    /// that one is found.
    pub replaces: Vec<(usize, String)>,
    /// Per function it only uses, the symbol it is found under.
    pub imports: HashMap<String, String>,
    /// The shared data it uses, by kind and number, and where that is; it
    /// defines what is not here.
    pub shared: HashMap<(Shared, usize), String>,
    /// Per constant, whether a function the patch defines uses it.
    pub data: Vec<bool>,
}

/// The program that runs: what it was built from and the patches it took.
#[derive(Clone, Default)]
pub(crate) struct Running {
    named: HashMap<u64, (u64, String)>,
    /// What each function that ran once did.
    outer: HashMap<u64, u64>,
    made: HashMap<u64, String>,
    infos: HashMap<u64, String>,
    vtables: HashMap<u64, String>,
    globals: HashMap<u64, String>,
    layouts: BTreeMap<String, HashSet<u64>>,
    info_names: BTreeMap<String, HashSet<u64>>,
    tables: BTreeMap<u64, HashSet<u64>>,
    tags: BTreeMap<String, Vec<(String, i64)>>,
    /// The closures of the last build, by the function that makes them.
    roots: HashMap<u64, Vec<Closure>>,
}

/// A closure of the running program.
#[derive(Clone)]
struct Closure {
    content: u64,
    shape: u64,
    symbol: String,
    inner: Vec<Closure>,
}

/// Whether the compiler made this function and numbered it: `drop$$12$$T`,
/// `f$$lambda7$$`.
fn made(symbol: &str) -> bool {
    symbol.split("$$").skip(1).any(|p| {
        let digits = p.strip_prefix("lambda").unwrap_or(p);
        !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
    })
}

/// A symbol without the number that tells it from another of its name.
fn plain(symbol: &str) -> &str {
    match symbol.rsplit_once('$') {
        Some((base, n)) if !base.ends_with('$') && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => symbol,
    }
}

impl Build {
    pub(crate) fn of(program: &Program) -> Build {
        let layouts = layout_keys(program);
        let foreign = |f: &dovy_mir::Foreign| {
            let scalar = |t: &(MTy, bool)| match t.0 {
                MTy::Agg(l) => (layouts[l.0 as usize], t.1),
                other => (of(other), t.1),
            };
            of((&f.symbol, f.params.iter().map(scalar).collect::<Vec<_>>(), f.ret.as_ref().map(scalar), f.variadic))
        };
        let foreigns = program.foreigns.iter().map(foreign).collect();
        let given = Given { data: data_keys(program), layouts, foreigns };
        let n = program.functions.len();
        let sig: Vec<u64> = program
            .functions
            .iter()
            .map(|f| {
                let mut s = Sum::new(&given);
                let params: Vec<MTy> = f.params.iter().map(|p| f.locals[p.0 as usize]).collect();
                let _ = (params, f.ret, f.abi).serialize(&mut s);
                s.h.finish()
            })
            .collect();
        // What each function does, but for what it names.
        let mut own = vec![0u64; n];
        let mut refs: Vec<Vec<Ref>> = vec![Vec::new(); n];
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
        let step = n.div_ceil(cores).max(1);
        std::thread::scope(|scope| {
            for ((fs, own), refs) in program.functions.chunks(step).zip(own.chunks_mut(step)).zip(refs.chunks_mut(step))
            {
                let given = &given;
                scope.spawn(move || {
                    for ((f, own), refs) in fs.iter().zip(own).zip(refs) {
                        let mut s = Sum::new(given);
                        let _ = f.serialize(&mut s);
                        *own = s.h.finish();
                        *refs = s.refs;
                    }
                });
            }
        });

        // Names two functions share name neither.
        let mut named: Vec<Option<u64>> = program
            .functions
            .iter()
            .zip(&sig)
            .map(|(f, sig)| (!made(&f.symbol)).then(|| of((plain(&f.symbol), &f.name, sig))))
            .collect();
        let mut seen: HashMap<u64, usize> = HashMap::new();
        for k in named.iter().flatten() {
            *seen.entry(*k).or_default() += 1;
        }
        for k in &mut named {
            if k.is_some_and(|k| seen[&k] > 1) {
                *k = None;
            }
        }

        let (getters, text) = getters(program);
        let mut b = Build {
            named,
            content: own.clone(),
            sig,
            symbols: program.functions.iter().map(|f| f.symbol.clone()).collect(),
            names: program.functions.iter().map(|f| f.name.clone()).collect(),
            infos: vec![0; program.type_infos.len()],
            vtables: vec![0; program.vtables.len()],
            globals: getters.iter().zip(&text).map(|(g, t)| of((g.map(|g| &program.functions[g].symbol), t))).collect(),
            closures: vec![Vec::new(); n],
            captures: vec![0; n],
            once: Vec::new(),
            outer: vec![0; n],
            data: refs
                .iter()
                .map(|r| {
                    let one = |r: &Ref| if let Ref::Data(d) = r { Some(*d) } else { None };
                    r.iter().filter_map(one).collect()
                })
                .collect(),
            constants: program.data.len(),
            layouts: BTreeMap::new(),
            info_names: BTreeMap::new(),
            tables: BTreeMap::new(),
            tags: BTreeMap::new(),
        };
        // The initializer is the first function a getter names.
        let inits: Vec<Option<usize>> = getters
            .iter()
            .map(|g| refs[(*g)?].iter().find_map(|r| if let Ref::Func(f) = r { Some(*f as usize) } else { None }))
            .collect();
        b.settle(program, &own, &refs, &inits);

        for (l, k) in program.layouts.iter().zip(&given.layouts) {
            b.layouts.entry(l.name.clone()).or_default().insert(*k);
        }
        for (t, k) in program.type_infos.iter().zip(&b.infos) {
            // What a closure captures, and a captured value, have no name.
            if t.name != "closure" && t.name != "cell" {
                b.info_names.entry(t.name.clone()).or_default().insert(*k);
            }
        }
        for (v, k) in program.vtables.iter().zip(&b.vtables) {
            b.tables.entry(v.type_id).or_default().insert(*k);
        }
        for t in &program.tags {
            let all = t.variants.iter().cloned().zip(t.values.iter().copied()).collect();
            b.tags.insert(t.name.clone(), all);
        }

        for (i, r) in refs.iter().enumerate() {
            let mut out: Vec<u32> = Vec::new();
            for f in r.iter().filter_map(|r| match r {
                Ref::Func(f) => Some(*f),
                _ => None,
            }) {
                if b.symbols[f as usize].contains("$$lambda") && f as usize != i && !out.contains(&f) {
                    out.push(f);
                }
            }
            b.closures[i] = out;
            if b.symbols[i].contains("$$lambda") {
                b.captures[i] = captures(program, i, &given);
            }
        }
        // What only `main` leads to ran when the program started and will
        // not again: what something else names may.
        b.once = once(program, &refs);
        for (i, r) in refs.iter().enumerate().filter(|(i, _)| b.once[*i]) {
            let mut h = Fx::new();
            own[i].hash(&mut h);
            for r in r {
                match r {
                    Ref::Func(f) => match b.named[*f as usize] {
                        Some(k) => k.hash(&mut h),
                        None => b.shape(*f as usize).hash(&mut h),
                    },
                    Ref::VTable(v) => b.vtables[*v as usize].hash(&mut h),
                    Ref::Info(t) => program.type_infos[*t as usize].name.hash(&mut h),
                    Ref::Global(_) | Ref::Data(_) => {}
                }
            }
            b.outer[i] = h.finish();
        }
        b
    }

    /// Give every function, method table, descriptor and global what it
    /// is: what it does itself and what the things it names are. A named
    /// function is named by its key; the others, having no name, by what
    /// they are in turn, so those come first. Where they go round (the
    /// glue of a type that holds itself) a group is settled together, in
    /// as many rounds as it has members: the same in every build.
    fn settle(&mut self, program: &Program, own: &[u64], refs: &[Vec<Ref>], inits: &[Option<usize>]) {
        let (nf, nv, ni) = (own.len(), self.vtables.len(), self.infos.len());
        let global = self.globals.clone();
        // A node per function, table, descriptor and global, in that order.
        let named = &self.named;
        let func = |f: dovy_mir::FuncId| Item::new(named, f.0 as usize);
        let node = |r: &Ref| match r {
            Ref::Func(f) => Some(func(dovy_mir::FuncId(*f))),
            Ref::VTable(v) => Some(Item::Node(nf + *v as usize)),
            Ref::Info(t) => Some(Item::Node(nf + nv + *t as usize)),
            Ref::Global(g) => Some(Item::Node(nf + nv + ni + *g as usize)),
            Ref::Data(_) => None,
        };
        let mut items: Vec<(u64, Vec<Item>)> =
            own.iter().zip(refs).map(|(o, r)| (*o, r.iter().filter_map(node).collect())).collect();
        for v in &program.vtables {
            items.push((of((v.type_id, v.obj_offset)), v.funcs.iter().map(|f| func(*f)).collect()));
        }
        for t in &program.type_infos {
            let whole = of((&t.name, t.cyclic, t.shallow, t.seen, t.methods.len(), t.parent.is_some()));
            let whole = of((whole, t.drop.is_some(), t.trace.is_some(), t.close.is_some()));
            let mut uses: Vec<Item> = [t.drop, t.trace, t.close].into_iter().flatten().map(func).collect();
            uses.extend(t.methods.iter().map(|m| match m {
                TableEntry::Func(f) => func(*f),
                TableEntry::VTable(v) => Item::Node(nf + v.0 as usize),
            }));
            uses.extend(t.parent.map(|p| Item::Node(nf + nv + p.0 as usize)));
            items.push((whole, uses));
        }
        // A global whose initializer does something else is another one.
        for (k, init) in global.iter().zip(inits) {
            items.push((*k, init.iter().map(|f| Item::Node(*f)).collect()));
        }

        let mut value = vec![0u64; items.len()];
        for group in groups(&items) {
            let alone = group.len() == 1 && !items[group[0]].1.contains(&Item::Node(group[0]));
            for _ in 0..if alone { 1 } else { group.len().min(64) + 1 } {
                let next: Vec<u64> = group
                    .iter()
                    .map(|i| {
                        let mut h = Fx::new();
                        items[*i].0.hash(&mut h);
                        for u in &items[*i].1 {
                            match u {
                                Item::Key(k) => k.hash(&mut h),
                                Item::Node(n) => value[*n].hash(&mut h),
                            }
                        }
                        h.finish()
                    })
                    .collect();
                for (i, v) in group.iter().zip(next) {
                    value[*i] = v;
                }
            }
        }
        self.globals = value.split_off(nf + nv + ni);
        self.infos = value.split_off(nf + nv);
        self.vtables = value.split_off(nf);
        self.content = value;
    }

    fn closures_of(&self, f: usize, symbol: &dyn Fn(usize) -> String, above: &mut Vec<usize>) -> Vec<Closure> {
        let mut out = Vec::new();
        for c in &self.closures[f] {
            let c = *c as usize;
            if above.contains(&c) {
                continue;
            }
            above.push(c);
            let inner = self.closures_of(c, symbol, above);
            above.pop();
            out.push(Closure { content: self.content[c], shape: self.shape(c), symbol: symbol(c), inner });
        }
        out
    }

    /// What must be the same for one closure to run in place of another:
    /// how it is called and what it captures.
    fn shape(&self, f: usize) -> u64 {
        of((self.sig[f], self.captures[f]))
    }
}

/// What a function or a descriptor names: one of those with a name, by its
/// key, or another to settle first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Item {
    Key(u64),
    Node(usize),
}

impl Item {
    fn new(named: &[Option<u64>], f: usize) -> Item {
        named[f].map_or(Item::Node(f), Item::Key)
    }
}

/// The items in groups that name one another, each after those it names
/// (Tarjan's strongly connected components, without recursion).
fn groups(items: &[(u64, Vec<Item>)]) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let (mut index, mut low) = (vec![usize::MAX; items.len()], vec![0; items.len()]);
    let mut on = vec![false; items.len()];
    let (mut stack, mut next) = (Vec::new(), 0);
    for root in 0..items.len() {
        if index[root] != usize::MAX {
            continue;
        }
        let mut calls = vec![(root, 0)];
        while let Some((i, at)) = calls.pop() {
            if at == 0 {
                (index[i], low[i]) = (next, next);
                next += 1;
                stack.push(i);
                on[i] = true;
            }
            match items[i].1.get(at) {
                Some(Item::Node(n)) if index[*n] == usize::MAX => {
                    calls.push((i, at + 1));
                    calls.push((*n, 0));
                }
                Some(Item::Node(n)) => {
                    if on[*n] {
                        low[i] = low[i].min(index[*n]);
                    }
                    calls.push((i, at + 1));
                }
                Some(Item::Key(_)) => calls.push((i, at + 1)),
                None => {
                    if let Some((above, _)) = calls.last() {
                        low[*above] = low[*above].min(low[i]);
                    }
                    if low[i] == index[i] {
                        let from = stack.iter().rposition(|n| *n == i).unwrap_or(0);
                        let group = stack.split_off(from);
                        group.iter().for_each(|n| on[*n] = false);
                        out.push(group);
                    }
                }
            }
        }
    }
    out
}

/// What may not change while the program runs, `what` it is, by name.
fn replaced<K: Ord + Display>(
    old: &BTreeMap<K, HashSet<u64>>,
    new: &BTreeMap<K, HashSet<u64>>,
    what: &str,
) -> Result<(), String> {
    for (name, now) in new {
        if let Some(was) = old.get(name)
            && !now.is_subset(was)
            && !was.is_subset(now)
        {
            return Err(what.replace("{}", &name.to_string()));
        }
    }
    Ok(())
}

impl Running {
    /// A program started from this build.
    pub(crate) fn started(b: &Build) -> Running {
        let mut r = Running::default();
        r.take(b, &|f| b.symbols[f].clone(), &|kind, i| dovy_codegen::shared_symbol(kind, i));
        r
    }

    /// The program once it has taken patch `n`, `plan`.
    pub(crate) fn patched(&self, b: &Build, plan: &Plan, n: u32) -> Running {
        let mut r = self.clone();
        let replaces: HashMap<usize, &String> = plan.replaces.iter().map(|(f, s)| (*f, s)).collect();
        // A closure that is called through to another does no longer what
        // it did.
        let gone: HashSet<&String> = plan.replaces.iter().map(|(_, s)| s).collect();
        r.made.retain(|_, s| !gone.contains(s));
        r.take(
            b,
            &|f| match replaces.get(&f) {
                Some(now) => (*now).clone(),
                None if plan.held[f] => dovy_codegen::hot_symbol(&b.symbols[f], n),
                None => plan.imports[&b.symbols[f]].clone(),
            },
            &|kind, i| match plan.shared.get(&(kind, i)) {
                Some(s) => s.clone(),
                None => dovy_codegen::hot_symbol(&dovy_codegen::shared_symbol(kind, i), n),
            },
        );
        r
    }

    fn take(&mut self, b: &Build, func: &dyn Fn(usize) -> String, shared: &dyn Fn(Shared, usize) -> String) {
        self.roots.clear();
        for f in 0..b.content.len() {
            match b.named[f] {
                Some(k) => {
                    self.named.insert(k, (b.content[f], func(f)));
                    if b.once[f] {
                        self.outer.insert(k, b.outer[f]);
                    }
                    let closures = b.closures_of(f, func, &mut vec![f]);
                    if !closures.is_empty() {
                        self.roots.insert(k, closures);
                    }
                }
                None => {
                    self.made.insert(b.content[f], func(f));
                }
            }
        }
        for (i, k) in b.infos.iter().enumerate() {
            self.infos.insert(*k, shared(Shared::TypeInfo, i));
        }
        for (i, k) in b.vtables.iter().enumerate() {
            self.vtables.insert(*k, shared(Shared::VTable, i));
        }
        for (i, k) in b.globals.iter().enumerate() {
            self.globals.insert(*k, shared(Shared::Global, i));
        }
        for (name, k) in &b.layouts {
            self.layouts.entry(name.clone()).or_default().extend(k);
        }
        for (name, k) in &b.info_names {
            self.info_names.entry(name.clone()).or_default().extend(k);
        }
        for (id, k) in &b.tables {
            self.tables.entry(*id).or_default().extend(k);
        }
        self.tags.extend(b.tags.clone());
    }

    /// Whether a patch's data would hold the address of data of the
    /// running program, which the linker of Microsoft cannot write.
    pub(crate) fn binds_data(program: &Program, plan: &Plan) -> bool {
        program.type_infos.iter().enumerate().any(|(i, t)| {
            let parts = t.methods.iter().filter_map(|m| match m {
                TableEntry::VTable(v) => Some((Shared::VTable, v.0 as usize)),
                TableEntry::Func(_) => None,
            });
            let mut parts = parts.chain(t.parent.map(|p| (Shared::TypeInfo, p.0 as usize)));
            !plan.shared.contains_key(&(Shared::TypeInfo, i)) && parts.any(|p| plan.shared.contains_key(&p))
        })
    }

    /// What a patch must hold for this program to do what `b` does.
    pub(crate) fn plan(&self, b: &Build) -> Planned {
        replaced(&self.layouts, &b.layouts, "the type `{}` changed")?;
        replaced(&self.info_names, &b.info_names, "the type `{}` changed")?;
        replaced(&self.tables, &b.tables, "a trait, or what a type does for one, changed")?;
        for (name, now) in &b.tags {
            if let Some(was) = self.tags.get(name)
                && !now.starts_with(was)
                && !was.starts_with(now)
            {
                return Err(format!("the enum `{name}` changed"));
            }
        }
        for f in (0..b.content.len()).filter(|f| b.once[*f]) {
            if let Some(k) = b.named[f]
                && self.outer.get(&k).is_some_and(|was| *was != b.outer[f])
            {
                return Err(format!("`{}` changed, which runs once, when the program starts", b.names[f]));
            }
        }
        let mut plan = Plan { held: vec![false; b.content.len()], ..Plan::default() };
        for f in 0..b.content.len() {
            let found = match b.named[f] {
                Some(k) => match self.named.get(&k) {
                    Some((content, symbol)) if *content == b.content[f] => Some(symbol),
                    Some((_, symbol)) => {
                        plan.replaces.push((f, symbol.clone()));
                        None
                    }
                    None => None,
                },
                None => self.made.get(&b.content[f]),
            };
            match found {
                Some(symbol) => {
                    plan.imports.insert(b.symbols[f].clone(), symbol.clone());
                }
                None => plan.held[f] = true,
            }
        }
        // What the patch uses as it is must stay what it is.
        let kept: HashSet<String> = plan.imports.values().cloned().collect();
        // The closures that live already, in a window or a list of things
        // to do, go on as what they became, where that is known.
        let mut lost = Vec::new();
        for f in 0..b.content.len() {
            if let Some(k) = b.named[f]
                && plan.held[f]
                && let Some(old) = self.roots.get(&k)
            {
                self.pair(b, old, f, b.once[f], &kept, &mut plan, &mut lost, &mut vec![f]);
            }
        }
        if let Some(f) = lost.first() {
            return Err(format!("what a closure of `{}` captures changed, which runs once", b.names[*f]));
        }
        plan.data = vec![false; b.constants];
        for d in (0..b.data.len()).filter(|f| plan.held[*f]).flat_map(|f| &b.data[f]) {
            plan.data[*d as usize] = true;
        }
        let kinds = [
            (Shared::TypeInfo, &b.infos, &self.infos),
            (Shared::VTable, &b.vtables, &self.vtables),
            (Shared::Global, &b.globals, &self.globals),
        ];
        for (kind, now, was) in kinds {
            for (i, k) in now.iter().enumerate() {
                if let Some(s) = was.get(k) {
                    plan.shared.insert((kind, i), s.clone());
                }
            }
        }
        Ok(plan)
    }

    /// Pair the closures function `f` makes with those it made, `old`. One
    /// that is the same needs nothing. The others are paired in order when
    /// as many are left of both; a pair that captures the same things is
    /// replaced. Those a component makes are made again when it runs, so
    /// one without a pair matters only where the code ran `once`.
    #[allow(clippy::too_many_arguments)]
    fn pair(
        &self,
        b: &Build,
        old: &[Closure],
        f: usize,
        once: bool,
        kept: &HashSet<String>,
        plan: &mut Plan,
        lost: &mut Vec<usize>,
        above: &mut Vec<usize>,
    ) {
        let now: Vec<usize> = b.closures[f].iter().map(|c| *c as usize).filter(|c| !above.contains(c)).collect();
        let mut was: Vec<&Closure> = old.iter().collect();
        let mut left = Vec::new();
        for c in now {
            match was.iter().position(|o| o.content == b.content[c]) {
                Some(i) => {
                    was.remove(i);
                }
                None => left.push(c),
            }
        }
        let paired = was.len() == left.len();
        for (i, c) in left.iter().enumerate() {
            let same = |o: &&&Closure| o.shape == b.shape(*c) && !kept.contains(&o.symbol);
            let pair = was.get(i).filter(|_| paired && plan.held[*c]).filter(same);
            match pair {
                Some(o) => {
                    if !plan.replaces.iter().any(|(g, s)| g == c || *s == o.symbol) {
                        plan.replaces.push((*c, o.symbol.clone()));
                    }
                    above.push(*c);
                    self.pair(b, &o.inner, *c, false, kept, plan, lost, above);
                    above.pop();
                }
                None if once => lost.push(f),
                None => {}
            }
        }
    }
}

/// Per function, whether it is `main` or only what `main` runs leads to
/// it.
fn once(program: &Program, refs: &[Vec<Ref>]) -> Vec<bool> {
    let n = program.functions.len();
    let mut direct = vec![false; n];
    let Some(main) = program.entry.map(|e| e.0 as usize) else { return direct };
    // Called from it, not only named, as a closure is.
    let mut next = vec![main];
    while let Some(f) = next.pop() {
        if std::mem::replace(&mut direct[f], true) {
            continue;
        }
        for s in program.functions[f].blocks.iter().flat_map(|b| &b.stmts) {
            if let Stmt::Call { callee: Callee::Func(g), .. } = &s.kind {
                next.push(g.0 as usize);
            }
        }
    }
    let mut again: Vec<usize> = Vec::new();
    for v in &program.vtables {
        again.extend(v.funcs.iter().map(|f| f.0 as usize));
    }
    for t in &program.type_infos {
        let methods = t.methods.iter().filter_map(|m| if let TableEntry::Func(f) = m { Some(*f) } else { None });
        again.extend([t.drop, t.trace, t.close].into_iter().flatten().chain(methods).map(|f| f.0 as usize));
    }
    again.extend((0..n).filter(|f| !direct[*f]));
    let mut seen = vec![false; n];
    while let Some(f) = again.pop() {
        if f == main || std::mem::replace(&mut seen[f], true) {
            continue;
        }
        direct[f] = false;
        again.extend(refs[f].iter().filter_map(|r| if let Ref::Func(g) = r { Some(*g as usize) } else { None }));
    }
    direct
}

/// Per global, the function that computes it once and the text it is
/// named by there.
fn getters(program: &Program) -> (Vec<Option<usize>>, Vec<u64>) {
    let mut found = vec![None; program.globals as usize];
    let mut text = vec![0; program.globals as usize];
    for (i, f) in program.functions.iter().enumerate() {
        for s in f.blocks.iter().flat_map(|b| &b.stmts) {
            let Stmt::Call { callee: Callee::Runtime(_), args, .. } = &s.kind else { continue };
            let [Operand::Const(Const::Global(g)), Operand::Const(Const::Data(d)), ..] = args[..] else { continue };
            let Some(slot) = found.get_mut(g as usize) else { continue };
            // A copy in a caller is not the getter: its symbol is longer.
            let shorter = slot.is_none_or(|o: usize| {
                let (new, old) = (&f.symbol, &program.functions[o].symbol);
                (new.len(), new) < (old.len(), old)
            });
            if shorter {
                *slot = Some(i);
                text[g as usize] = of(&program.data[d.0 as usize]);
            }
        }
    }
    (found, text)
}

/// What closure `f` captures: what it reads from its environment, its
/// last parameter, and the names and types of the variables that holds.
fn captures(program: &Program, f: usize, given: &Given) -> u64 {
    let func = &program.functions[f];
    let Some(env) = func.params.last() else { return 0 };
    let mut out: Vec<(u32, u64, String)> = Vec::new();
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        let (to, from) = match &s.kind {
            Stmt::Assign(to, Rvalue::Use(Operand::Copy(from) | Operand::Addr(from))) => (to, from),
            Stmt::Copy { dst, src } => (dst, src),
            _ => continue,
        };
        if from.base != dovy_mir::Base::Deref(*env) {
            continue;
        }
        let mut sum = Sum::new(given);
        let _ = from.ty.serialize(&mut sum);
        let var = func.vars.iter().find(|v| to.base == dovy_mir::Base::Local(v.local));
        let name = var.map_or(String::new(), |v| {
            let ty = match v.ty {
                dovy_mir::DbgTy::Value(l) | dovy_mir::DbgTy::Class(l) => program.layout(l).name.clone(),
                other => format!("{other:?}"),
            };
            format!("{}: {ty}{}", v.name, if v.by_ref { "&" } else { "" })
        });
        out.push((from.offset, sum.h.finish(), name));
    }
    out.sort();
    out.dedup();
    of(out)
}

/// What each constant is: its bytes, or, for a place in the source (a
/// check's, `file:line`, or an error's, after a function's name), the file
/// alone, as a line added above it changes nothing it does.
fn data_keys(program: &Program) -> Vec<u64> {
    let files: HashSet<&[u8]> = program.files.iter().map(|f| f.display.as_bytes()).collect();
    let key = |bytes: &Vec<u8>| {
        let text = bytes.strip_suffix(&[0]).unwrap_or(bytes);
        let digits = text.iter().rev().take_while(|b| b.is_ascii_digit()).count();
        let place = text[..text.len() - digits].strip_suffix(b":").filter(|_| digits > 0);
        match place {
            Some(p) if files.contains(p.rsplit(|b| *b == b'\t').next().unwrap_or(p)) => of((0u8, p)),
            _ => of((1u8, bytes)),
        }
    };
    program.data.iter().map(key).collect()
}

/// What each layout is: where its parts are, by name, and what they are.
fn layout_keys(program: &Program) -> Vec<u64> {
    let own = |l: &dovy_mir::Layout| {
        let fields = |fs: &[dovy_mir::LayoutField]| {
            fs.iter()
                .map(|f| {
                    let ty = match f.ty {
                        dovy_mir::DbgTy::Value(l) | dovy_mir::DbgTy::Class(l) => program.layout(l).name.clone(),
                        dovy_mir::DbgTy::Tag(t) => program.tags[t as usize].name.clone(),
                        other => format!("{other:?}"),
                    };
                    (f.name.clone(), f.offset, ty)
                })
                .collect::<Vec<_>>()
        };
        let variants: Vec<_> = l.variants.iter().map(|(n, fs)| (n, fields(fs))).collect();
        let refs: Vec<_> = l
            .refs
            .iter()
            .map(|r| (r.offset, r.kind, r.guards.iter().map(|g| (g.offset, g.test)).collect::<Vec<_>>()))
            .collect();
        of((l.size, l.align, &l.name, l.class, fields(&l.fields), variants, refs))
    };
    program.layouts.iter().map(own).collect()
}

/// What the numbers of a program's constants, layouts and C functions
/// stand for.
struct Given {
    data: Vec<u64>,
    layouts: Vec<u64>,
    foreigns: Vec<u64>,
}

/// Hashes what it is given to serialize: constants by their bytes, layouts
/// by what they are, without what two builds number or place apart (where
/// the source is, debug variables, symbols). What else is numbered is left
/// out and told in `refs`.
struct Sum<'a> {
    h: Fx,
    refs: Vec<Ref>,
    data: &'a [u64],
    layouts: &'a [u64],
    foreigns: &'a [u64],
    /// What the next number stands for.
    next: Option<Kind>,
}

#[derive(Clone, Copy)]
enum Kind {
    Func,
    VTable,
    Info,
    Global,
    Data,
    Layout,
    Foreign,
}

impl<'a> Sum<'a> {
    fn new(given: &'a Given) -> Sum<'a> {
        let Given { data, layouts, foreigns } = given;
        Sum { h: Fx::new(), refs: Vec::new(), data, layouts, foreigns, next: None }
    }
}

#[derive(Debug)]
pub(crate) struct Never;

impl Display for Never {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a value cannot be summed up")
    }
}

impl std::error::Error for Never {}

impl ser::Error for Never {
    fn custom<T: Display>(_: T) -> Never {
        Never
    }
}

/// The fields of a function, a block and a statement two builds may differ
/// in while they do the same.
const SKIPPED: [&str; 5] = ["name", "symbol", "loc", "term_loc", "vars"];

macro_rules! hashed {
    ($($f:ident $t:ty),*) => { $(fn $f(self, v: $t) -> Result<(), Never> { v.hash(&mut self.h); Ok(()) })* };
}

impl ser::Serializer for &mut Sum<'_> {
    type Ok = ();
    type Error = Never;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    hashed!(serialize_bool bool, serialize_i8 i8, serialize_i16 i16, serialize_i32 i32, serialize_i64 i64,
        serialize_u8 u8, serialize_u16 u16, serialize_u64 u64, serialize_char char, serialize_str &str,
        serialize_bytes &[u8]);

    fn serialize_u32(self, v: u32) -> Result<(), Never> {
        let at = |of: &[u64]| of.get(v as usize).copied().unwrap_or(u64::MAX);
        match self.next.take() {
            None => v.hash(&mut self.h),
            Some(Kind::Data) => {
                at(self.data).hash(&mut self.h);
                // A check that is proved has no place.
                if (v as usize) < self.data.len() {
                    self.refs.push(Ref::Data(v));
                }
            }
            Some(Kind::Layout) => at(self.layouts).hash(&mut self.h),
            Some(Kind::Foreign) => at(self.foreigns).hash(&mut self.h),
            Some(Kind::Func) => self.refs.push(Ref::Func(v)),
            Some(Kind::VTable) => self.refs.push(Ref::VTable(v)),
            Some(Kind::Info) => self.refs.push(Ref::Info(v)),
            Some(Kind::Global) => self.refs.push(Ref::Global(v)),
        }
        Ok(())
    }

    fn serialize_f32(self, v: f32) -> Result<(), Never> {
        v.to_bits().hash(&mut self.h);
        Ok(())
    }

    fn serialize_f64(self, v: f64) -> Result<(), Never> {
        v.to_bits().hash(&mut self.h);
        Ok(())
    }

    fn serialize_none(self) -> Result<(), Never> {
        0u8.hash(&mut self.h);
        Ok(())
    }

    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), Never> {
        1u8.hash(&mut self.h);
        v.serialize(self)
    }

    fn serialize_unit(self) -> Result<(), Never> {
        Ok(())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Never> {
        Ok(())
    }

    fn serialize_unit_variant(self, _: &'static str, i: u32, _: &'static str) -> Result<(), Never> {
        i.hash(&mut self.h);
        Ok(())
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(self, name: &'static str, v: &T) -> Result<(), Never> {
        self.next = match name {
            "FuncId" => Some(Kind::Func),
            "VTableId" => Some(Kind::VTable),
            "TypeInfoId" => Some(Kind::Info),
            "DataId" => Some(Kind::Data),
            "ForeignId" => Some(Kind::Foreign),
            "LayoutId" => Some(Kind::Layout),
            _ => None,
        };
        v.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        i: u32,
        variant: &'static str,
        v: &T,
    ) -> Result<(), Never> {
        i.hash(&mut self.h);
        if name == "Const" && variant == "Global" {
            self.next = Some(Kind::Global);
        }
        v.serialize(self)
    }

    fn serialize_seq(self, n: Option<usize>) -> Result<Self, Never> {
        n.hash(&mut self.h);
        Ok(self)
    }

    fn serialize_tuple(self, _: usize) -> Result<Self, Never> {
        Ok(self)
    }

    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, Never> {
        Ok(self)
    }

    fn serialize_tuple_variant(self, _: &'static str, i: u32, _: &'static str, _: usize) -> Result<Self, Never> {
        i.hash(&mut self.h);
        Ok(self)
    }

    fn serialize_map(self, n: Option<usize>) -> Result<Self, Never> {
        n.hash(&mut self.h);
        Ok(self)
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, Never> {
        Ok(self)
    }

    fn serialize_struct_variant(self, _: &'static str, i: u32, _: &'static str, _: usize) -> Result<Self, Never> {
        i.hash(&mut self.h);
        Ok(self)
    }
}

macro_rules! items {
    ($($t:ident $f:ident),*) => { $(impl ser::$t for &mut Sum<'_> {
        type Ok = ();
        type Error = Never;

        fn $f<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), Never> {
            v.serialize(&mut **self)
        }

        fn end(self) -> Result<(), Never> {
            Ok(())
        }
    })* };
}

items!(SerializeSeq serialize_element, SerializeTuple serialize_element, SerializeTupleStruct serialize_field,
    SerializeTupleVariant serialize_field);

macro_rules! fields {
    ($($t:ident),*) => { $(impl ser::$t for &mut Sum<'_> {
        type Ok = ();
        type Error = Never;

        fn serialize_field<T: ?Sized + Serialize>(&mut self, name: &'static str, v: &T) -> Result<(), Never> {
            if SKIPPED.contains(&name) { Ok(()) } else { v.serialize(&mut **self) }
        }

        fn end(self) -> Result<(), Never> {
            Ok(())
        }
    })* };
}

fields!(SerializeStruct, SerializeStructVariant);

impl ser::SerializeMap for &mut Sum<'_> {
    type Ok = ();
    type Error = Never;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), Never> {
        v.serialize(&mut **self)
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), Never> {
        v.serialize(&mut **self)
    }

    fn end(self) -> Result<(), Never> {
        Ok(())
    }
}
