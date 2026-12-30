// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `@NoAlloc` and `@NoFail` (chapter 11.6), and `@NoCount` (chapter
//! 10.15), proved on the lowered program.
//!
//! A function marked `@NoAlloc` must not allocate on Dovy's heap, through
//! any call it may make; one marked `@NoFail` must not fail. Both are
//! inferred over the MIR, after lowering, because that is where what a
//! function does is explicit: an allocation is a call of a runtime
//! function that makes a block (a string, a list's room, an instance, a
//! closure, a fiber), and a failure is a `fail`, a failed check (an
//! overflow, a division by zero, an index out of range, a lossy
//! conversion, a requirement or an assertion) or a runtime function that
//! raises one. Checks the lowering proved away (indices proven in range,
//! sums of elements proven not to overflow) are not in the MIR, so they
//! do not count.
//!
//! The rule is that of chapter 34, as `dovy_hir`'s `marks.rs` has it for
//! `@NoSuspend`. A call of something marked counts for nothing. A call
//! through a method table may run each method the program has there. A
//! function value counts as what it is where the function names it, and
//! may do anything otherwise. One a parameter gives is known where the
//! function is called: `apply { it + 1 }` does what that lambda does. A C function
//! neither allocates on Dovy's heap nor fails; giving up a reference
//! frees memory and allocates nothing.
//!
//! A `@NoCount` function must not raise a reference count. The counts are
//! in the MIR too: lowering lends and moves where it can, in every
//! function, and what is left is a call of a runtime function that counts.
//! Making a list's block unshared copies it when something else holds it,
//! and the copy counts the elements that are references: that is refused
//! unless the list is one the function made itself, or the function is
//! `@NoCopy`, which the checker proves. No function type has this mark.
//!
//! The error names the path, as `@NoSuspend`'s does:
//! `` `mix` is `@NoFail`, but may fail: mix → scale → an integer overflow (main.dovy:12) ``.
//!
//! The compiler written in Dovy has the same pass (`compiler/src/mir/effects.dovy`).

use std::collections::{BTreeMap, BTreeSet};

use crate::Loc;
use crate::fast::{HashMap, HashSet};
use crate::letgo::LetGo;
use crate::{
    Base, BinOp, Callee, Const, FuncId, LocalId, Num, Operand, Place, Program, RuntimeFn, Rvalue, Stmt, Terminator,
    TrapKind, UnOp,
};

/// The effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Effect {
    Alloc,
    Fail,
    Count,
    /// `@NoSuspend` and the object locks (chapter 11.6): the proof on the
    /// checked program (`dovy_hir`'s `effects.rs` and `marks.rs`) reads the
    /// calls that are written. This one finds those that are not:
    /// `show()`, reading a `lazy let`, and `close()` when an object is let
    /// go of.
    Park,
    /// No mark: what runs what, whatever is promised, for the order of the
    /// locks (chapter 11.6). Taking a lock is not parking.
    Lock,
}

impl Effect {
    pub fn annotation(self) -> &'static str {
        match self {
            Effect::Alloc => "NoAlloc",
            Effect::Fail => "NoFail",
            Effect::Count => "NoCount",
            Effect::Park => "NoSuspend",
            Effect::Lock => "",
        }
    }

    fn verb(self) -> &'static str {
        match self {
            Effect::Alloc => "allocate",
            Effect::Fail => "fail",
            Effect::Count => "count a reference",
            Effect::Park => "park",
            Effect::Lock => "take a lock",
        }
    }
}

/// A function that breaks its mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Breach {
    pub func: FuncId,
    pub effect: Effect,
    /// `` `f` is `@NoAlloc`, but may allocate: f → g → ... ``
    pub message: String,
    pub help: String,
    /// Where, when that is not the function's name.
    pub at: Option<Loc>,
    /// Only what may be, as it goes through a function value or a method
    /// that may be another: a warning.
    pub possible: bool,
}

/// What a function is held to, and what lowering knows of the function
/// values and methods it calls.
#[derive(Debug, Clone, Default)]
pub struct Marks {
    pub no_alloc: Option<Held>,
    pub no_fail: Option<Held>,
    pub no_suspend: Option<Held>,
    /// The class whose lock the function takes, by its type arguments.
    pub locked: Option<u32>,
    /// The name of a function of the prelude that parks by itself.
    pub parks: Option<String>,
    /// The lock held for the whole call.
    pub lock: Option<Lock>,
    /// The classes of the two objects whose locks `locked` holds while it
    /// runs its third parameter.
    pub both: Vec<Option<u32>>,
    /// The class with a lock whose method this is, or is written in.
    pub object: Option<u32>,
    /// The number of a lambda's type, whatever is written before it.
    pub lambda: Option<u32>,
    /// What each reference let go of was to, by where it is: a number of
    /// [`crate::Program::let_go`].
    pub releases: Vec<(Base, u32, u32)>,
    /// Where the block of each function value let go of was.
    pub values: Vec<(Base, u32)>,
    /// The locals that point to an object whose field at this offset holds
    /// a function value, and the class the field is written in.
    pub objects: Vec<(LocalId, u32, u32)>,
    /// `@NoCount` (chapter 10.15), only ever written on it.
    pub no_count: Option<Held>,
    /// `@NoCopy` (chapter 33.1): the checker proved that it copies the
    /// buffer of no collection, so what makes one unshared counts nothing.
    pub no_copy: bool,
    /// In a program with a `@NoCount` function: what the references that
    /// are counted are in the source, for its error.
    pub kept: BTreeMap<LocalId, Kept>,
    /// The locals that hold an object read without a count, and counted
    /// for the call of a method on it ([`crate::lent`]).
    pub peeked: Vec<LocalId>,
    /// Its number in the checked program, for one written there.
    pub of: Option<u32>,
    /// By the place that holds the address called, or the function value.
    pub known: Vec<Known>,
    /// The variables that may be assigned again: what one holds is not
    /// known where it is called.
    pub vars: Vec<LocalId>,
    /// What an operation of the prelude's `List` does with the elements.
    pub list: Option<ListOp>,
    /// For an operation of the prelude that only moves the elements: what
    /// it lets go of for good, by the numbers of
    /// [`crate::Program::let_go`]. All else it lets go of is held still.
    pub ends: Option<Vec<u32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListOp {
    /// Gives the element at an index, which the list keeps.
    Get,
    /// Puts one at an index, in place of another.
    Set,
    /// Puts its last argument in: the list holds that and all it held.
    Adds,
    /// Puts in what the list it is given holds.
    AddsAll,
    /// Holds all it held.
    Moves,
    /// Gives an element, which the list has no more.
    Takes,
    /// Gives a new list of some of the elements, or of the keys or the
    /// values of a map.
    Part,
    /// Changes their order only. What it is given to compare them with is
    /// not one of them.
    Sorts,
}

/// The lock of its object that a method of a `shared class` holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lock {
    pub class: String,
    /// `@ParksLocked`: it may park all the same.
    pub parks: bool,
}

/// What a local that is counted holds, as the source writes it, and where
/// it is read again when that is why it cannot move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub text: String,
    pub again: Option<crate::Loc>,
}

/// Why a function is held to a mark.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Held {
    /// It is written on it.
    Own,
    /// On this method, which it implements or replaces.
    As(String),
    /// In this type, which the lambda is given as.
    Type(String),
}

/// What is known of the function at a place.
#[derive(Debug, Clone)]
pub struct Known {
    pub base: Base,
    pub offset: u32,
    /// What its type, or the method called, is marked with.
    pub marks: dovy_hir::FnMarks,
    pub what: What,
}

#[derive(Debug, Clone)]
pub enum What {
    /// A function value, by the name of what holds it, and the number of
    /// its type ([`Marks::lambda`]).
    Value(Option<String>, Option<u32>),
    /// A member of the method table of the trait type with this key.
    Trait(u32),
    /// One of these methods of the checked program.
    Class(Vec<u32>),
}

impl Marks {
    fn held(&self, effect: Effect) -> Option<&Held> {
        match effect {
            Effect::Alloc => self.no_alloc.as_ref(),
            Effect::Fail => self.no_fail.as_ref(),
            Effect::Count => self.no_count.as_ref(),
            Effect::Park => self.no_suspend.as_ref(),
            Effect::Lock => None,
        }
    }

    fn at(&self, p: &Place) -> impl Iterator<Item = &Known> {
        let (base, offset) = (p.base, p.offset);
        self.known.iter().filter(move |k| k.base == base && k.offset == offset)
    }

    /// Whether what is at `p` is marked.
    fn free(&self, p: &Place, effect: Effect) -> bool {
        let mark: fn(&dovy_hir::FnMarks) -> bool = match effect {
            Effect::Alloc => |marks| marks.no_alloc,
            Effect::Fail => |marks| marks.no_fail,
            Effect::Park => |marks| marks.no_suspend,
            Effect::Count | Effect::Lock => return false,
        };
        self.at(p).any(|k| mark(&k.marks))
    }
}

/// Why a function may have an effect: the first thing found.
#[derive(Debug, Clone)]
enum Why {
    Here(String),
    Via(FuncId),
    /// A call of the function, which calls a function value it is given:
    /// what that one is is not known here.
    Open(FuncId),
}

/// Where a function value comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum From {
    Func(FuncId),
    /// This parameter of this function, by its place among them.
    Param(FuncId, usize),
    /// What this lambda captured, by its offset in the block.
    Capture(FuncId, u32),
    /// Its type has the mark, or it is null.
    Free,
    /// What a local of this function that is not assigned again got from a
    /// call or read from a place: any value, but one that is told from
    /// others ([`Effect::Lock`], for whose lock is taken).
    Local(FuncId, LocalId),
    Any,
}

/// Some of these, sorted: most often one, which takes no memory apart.
#[derive(Debug, Clone, Default)]
pub(crate) enum Froms {
    #[default]
    None,
    One(From),
    Many(Vec<From>),
}

impl Froms {
    fn all(&self) -> &[From] {
        match self {
            Froms::None => &[],
            Froms::One(one) => std::slice::from_ref(one),
            Froms::Many(all) => all,
        }
    }

    pub(crate) fn iter(&self) -> std::slice::Iter<'_, From> {
        self.all().iter()
    }

    fn insert(&mut self, from: From) {
        let Err(at) = self.all().binary_search(&from) else { return };
        match self {
            Froms::None => *self = Froms::One(from),
            Froms::One(one) => *self = Froms::Many(if at == 0 { vec![from, *one] } else { vec![*one, from] }),
            Froms::Many(all) => all.insert(at, from),
        }
    }

    fn remove(&mut self, from: From) {
        match self {
            Froms::One(one) if *one == from => *self = Froms::None,
            Froms::Many(all) => all.retain(|f| *f != from),
            _ => {}
        }
    }
}

impl std::convert::From<[From; 1]> for Froms {
    fn from([one]: [From; 1]) -> Froms {
        Froms::One(one)
    }
}

impl Extend<From> for Froms {
    fn extend<I: IntoIterator<Item = From>>(&mut self, more: I) {
        more.into_iter().for_each(|f| self.insert(f));
    }
}

impl<'a> IntoIterator for &'a Froms {
    type Item = &'a From;
    type IntoIter = std::slice::Iter<'a, From>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The function values a function may call that are given to it: the
/// parameters, its own or those of the function whose lambda it is, each
/// with the first such call.
type Open = HashMap<FuncId, BTreeMap<(FuncId, usize), Why>>;

/// What was found for one effect.
pub(crate) struct Found {
    why: HashMap<FuncId, Why>,
    open: Open,
    /// The type of each of those parameters, for
    /// [`Effect::Park`] and [`Effect::Lock`].
    types: HashMap<(FuncId, usize), u32>,
}

impl Found {
    /// The parameters `f` may call: its own, or those of the function whose
    /// lambda it is.
    pub(crate) fn calls(&self, f: FuncId) -> impl Iterator<Item = (FuncId, usize)> {
        self.open.get(&f).into_iter().flat_map(|o| o.keys().copied())
    }

    /// The type of such a parameter.
    pub(crate) fn ty(&self, param: (FuncId, usize)) -> Option<u32> {
        self.types.get(&param).copied()
    }
}

/// The breaches of the program's marked functions, one per function and
/// effect, in the order of the functions. Instances of one generic
/// function share its position and are reported once. With `bare`, the
/// program has no heap (`freestanding`, chapter 23.8): its `main` is held
/// to `@NoAlloc` too, and has no task to give way to. The order in which
/// `locked` takes two locks is settled here, once those of the whole
/// program are known.
pub fn check(program: &mut Program, bare: bool) -> Vec<Breach> {
    let (out, firsts) = proved(program, bare);
    // The text of a program does not say what each lock guards, so a pass
    // that reads one cannot settle the order: the tests of the passes ask
    // for `locked` as it is written.
    if std::env::var_os("DOVY_MIR_LOCKS").is_none_or(|v| v != "written") {
        crate::lockorder::settle(program, &firsts);
    }
    out
}

fn proved(program: &Program, bare: bool) -> (Vec<Breach>, crate::lockorder::Firsts) {
    let mut out = Vec::new();
    let mut firsts = crate::lockorder::Firsts::new();
    // A program shown as it was lowered, for a test of the passes: its
    // references were not moved, and what a function gives back is still
    // retained and let go of there. No program is built from it.
    if std::env::var_os("DOVY_MIR_RAW").is_some_and(|v| v == "1") {
        return (out, firsts);
    }
    let takes = |f: &crate::Function| {
        f.marks.lock.is_some() || !f.marks.both.is_empty() || crate::lockorder::lock_of(program, f).is_some()
    };
    let locks = program.functions.iter().any(takes);
    let held = [Effect::Alloc, Effect::Fail, Effect::Count, Effect::Park];
    if !bare && !locks && !program.functions.iter().any(|f| held.iter().any(|e| f.marks.held(*e).is_some())) {
        return (out, firsts);
    }
    let mut ends = LetGo::new(program);
    ends.bare = bare;
    ends.lambdas = crate::lambdas::ends(program, &ends);
    for effect in held {
        let bare_main = |f: FuncId| matches!(effect, Effect::Alloc | Effect::Park) && bare && program.entry == Some(f);
        let marked: Vec<FuncId> = (0..program.functions.len() as u32)
            .map(FuncId)
            .filter(|f| program.functions[f.0 as usize].marks.held(effect).is_some() || bare_main(*f))
            .collect();
        if marked.is_empty() && !(locks && effect == Effect::Park) {
            continue;
        }
        // What a `@NoCopy` function runs copies no buffer, so there making a
        // list's block unshared counts nothing.
        let once = (effect == Effect::Count).then(|| solve(program, &ends, effect, false, None, None));
        let all = if effect == Effect::Park && locks {
            // One reading for what parks at all and for what parks under a
            // lock of its own object.
            let (steps, found, waiting) = read(program, &ends, effect, true, None, false);
            let strict = Found { why: waiting, open: found.open.clone(), types: found.types.clone() };
            let all = settle(program, effect, &steps, found, None);
            out.extend(under_locks(program, &ends, &all, &mut firsts, steps, strict));
            all
        } else {
            solve(program, &ends, effect, true, once.as_ref(), None)
        };
        out.extend(marked.into_iter().filter_map(|f| {
            let found = once.as_ref().filter(|_| program.functions[f.0 as usize].marks.no_copy).unwrap_or(&all);
            breach(program, found, effect, f)
        }));
    }
    out.sort_by_key(|b| (b.func.0, b.effect));
    // Instances of one generic function: one breach for each place.
    let mut seen = HashSet::default();
    out.retain(|b| {
        let loc = program.functions[b.func.0 as usize].loc;
        seen.insert((loc.file, loc.line, loc.col, b.effect, b.at.is_some()))
    });
    (out, firsts)
}

fn breach(program: &Program, found: &Found, effect: Effect, f: FuncId) -> Option<Breach> {
    let path = path(program, found, f)?;
    let func = &program.functions[f.0 as usize];
    let (name, mark, verb) = (&func.name, effect.annotation(), effect.verb());
    let fix = match effect {
        Effect::Alloc => "move what allocates out of it",
        Effect::Fail => "handle the case that fails (or use `wrappingAdd` and the like for arithmetic)",
        Effect::Count => "make the object where it is kept, or give it away at its last use",
        Effect::Park | Effect::Lock => "move the call that parks out of it",
    };
    let Some(held) = func.marks.held(effect) else {
        if effect == Effect::Park {
            return Some(Breach {
                func: f,
                effect,
                message: format!("a `freestanding` program has no tasks, but `{name}` may park: {path}"),
                help: "wait with `board.rest()`, or write `runtime = \"embedded\"` under `[profile]` to have tasks"
                    .to_string(),
                at: None,
                possible: false,
            });
        }
        return Some(Breach {
            func: f,
            effect,
            message: format!("a `freestanding` program has no heap, but `{name}` may allocate: {path}"),
            help: "move what allocates out of it, or write `runtime = \"embedded\"` under `[profile]` to have a heap"
                .to_string(),
            at: None,
            possible: false,
        });
    };
    // What is counted in the function itself says it all.
    let path = match effect {
        Effect::Count => path.strip_prefix(&format!("{name} → it ")).map_or(path.clone(), |p| format!("it {p}")),
        _ => path,
    };
    // A copy of a list, or code not known, only may count.
    let may = if path.contains("it gives ") || path.contains("it keeps ") { "must" } else { "may" };
    let message = match held {
        Held::Own => format!("`{name}` is `@{mark}`, but {may} {verb}: {path}"),
        Held::As(owner) => format!("`{name}` is `@{mark}` as `{owner}` is, but may {verb}: {path}"),
        Held::Type(ty) => format!("this function is given as `{ty}`, but may {verb}: {path}"),
    };
    let own = found.open.get(&f).and_then(|o| o.keys().find(|(g, _)| *g == f));
    let help = match (held, own) {
        (Held::Type(_), _) => format!("{fix}, or take `@{mark}` out of the type"),
        (_, Some((_, k))) if effect != Effect::Count && !found.why.contains_key(&f) => {
            format!("write `@{mark}` before the function type of `{}`, or remove it from `{name}`", param(func, *k))
        }
        (Held::As(owner), _) => format!("{fix}, or remove `@{mark}` from `{owner}`"),
        _ => format!("{fix}, or remove `@{mark}`"),
    };
    Some(Breach { func: f, effect, message, help, at: None, possible: false })
}

/// The name of the parameter at `k`.
fn param(f: &crate::Function, k: usize) -> &str {
    let local = f.params.get(k);
    f.vars.iter().find(|v| Some(&v.local) == local).map_or("self", |v| v.name.as_str())
}

/// What `dovy check --effects` says of allocating and failing for each of
/// `asked`, functions of the checked program: `may allocate: f → g → what`,
/// without the path unless `paths`. Before them `may park: …` for one that
/// may, also in calls that are not written. `None` for a function the program has
/// no code of: a generic one that nothing calls.
pub fn says(program: &Program, asked: &[u32], paths: bool) -> Vec<Option<Vec<String>>> {
    let mut out: Vec<Option<Vec<String>>> = vec![None; asked.len()];
    if asked.is_empty() {
        return out;
    }
    let mut ends = LetGo::new(program);
    ends.lambdas = crate::lambdas::ends(program, &ends);
    for effect in [Effect::Park, Effect::Alloc, Effect::Fail] {
        let found = solve(program, &ends, effect, true, None, None);
        let does = if effect == Effect::Alloc { "allocates" } else { "fails" };
        for (of, lines) in asked.iter().zip(&mut out) {
            let instances: Vec<FuncId> = (0..program.functions.len() as u32)
                .map(FuncId)
                .filter(|f| program.functions[f.0 as usize].marks.of == Some(*of))
                .collect();
            let Some(first) = instances.first() else { continue };
            let line = if let Some(f) = instances.iter().find(|f| found.why.contains_key(f)) {
                let path = path(program, &found, *f).filter(|_| paths);
                format!("may {}{}", effect.verb(), path.map_or(String::new(), |p| format!(": {p}")))
            } else if effect == Effect::Park {
                // What the checked program says holds.
                lines.get_or_insert_default();
                continue;
            } else if let Some(open) = instances.iter().find_map(|f| found.open.get(f)) {
                let func = &program.functions[first.0 as usize];
                let names: Vec<String> = open.keys().map(|(_, k)| format!("`{}`", param(func, *k))).collect();
                format!("{does} as {} {}", names.join(" and "), if names.len() == 1 { "does" } else { "do" })
            } else {
                format!("never {does}")
            };
            lines.get_or_insert_default().push(line);
        }
    }
    out
}

/// `f → g → what`, or `None` when `f` is free of the effect. Lambdas have
/// no name to show.
fn path(program: &Program, found: &Found, f: FuncId) -> Option<String> {
    let mut parts = Vec::new();
    let mut at = f;
    let mut given = !found.why.contains_key(&f);
    let mut seen = HashSet::default();
    loop {
        let name = &program.functions[at.0 as usize].name;
        // Nor have the functions the compiler makes for what is let go of,
        // `close T` and `drop T`, and a `lazy let` says it all.
        let made = name.starts_with("close ") || name.starts_with("drop ");
        let again = name.strip_suffix(".init").is_some_and(|n| parts.last().is_some_and(|p| p == n));
        // One that parks by itself is named by what it does.
        let itself = matches!(found.why.get(&at), Some(Why::Here(w)) if program.functions[at.0 as usize].marks.parks.as_ref().is_some_and(|p| *w == format!("`{p}`")));
        if !name.contains(".<lambda:") && !made && !again && !itself {
            parts.push(name.clone());
        }
        if !seen.insert((at, given)) {
            break;
        }
        match if given { found.open.get(&at)?.values().next()? } else { found.why.get(&at)? } {
            Why::Here(what) => {
                parts.push(what.clone());
                break;
            }
            Why::Via(g) => at = *g,
            Why::Open(g) => (at, given) = (*g, true),
        }
    }
    Some(parts.join(" → "))
}

/// Where the function that each function gives back comes from, when all it
/// may give back is seen there: lambdas it makes, or what it is given. One in
/// a tuple or a `value` has its offset there.
type Returned = HashMap<(FuncId, u32), Froms>;

fn returned(program: &Program, effect: Effect) -> Returned {
    let mut out = Returned::default();
    let mut more = effect == Effect::Lock;
    // One is read again only when more is known of a function it calls.
    let mut news = crate::lockorder::News::new(program.functions.len());
    while more {
        more = false;
        for (i, f) in program.functions.iter().enumerate() {
            let me = FuncId(i as u32);
            let (Some(crate::MTy::Agg(_)), Some(r)) = (f.ret, f.ret_local) else { continue };
            let places: Vec<u32> = std::iter::once(0)
                .chain(functions_in(program, f.locals[r.0 as usize]))
                .filter(|o| !out.contains_key(&(me, *o)))
                .collect();
            if places.is_empty() {
                continue;
            }
            let last = news.look(i);
            let called = |s: &crate::Statement| matches!(&s.kind, Stmt::Call { callee: Callee::Func(g), .. } if news.since(*g, last));
            if last > 0 && !f.blocks.iter().flat_map(|b| &b.stmts).any(called) {
                continue;
            }
            let held = held(program, me, effect, &out);
            for o in places {
                let Some(l) = held.slot(r, o) else { continue };
                let all = &held.froms[l.0 as usize];
                let seen =
                    |x: &From| matches!(x, From::Func(_) | From::Free) || matches!(x, From::Param(o, _) if *o == me);
                if all.iter().all(seen) && all.iter().any(|x| *x != From::Free) {
                    out.insert((me, o), all.clone());
                    news.of(i);
                    more = true;
                }
            }
        }
    }
    out
}

/// Where a value of the type `ty`, a tuple or a `value`, has a function after
/// its first word: before the reference to what that captured.
fn functions_in(program: &Program, ty: crate::MTy) -> Vec<u32> {
    let crate::MTy::Agg(layout) = ty else { return Vec::new() };
    let refs = &program.layouts[layout.0 as usize].refs;
    let refs = refs.iter().filter(|r| r.kind == crate::RcKind::Strong && r.guards.is_empty());
    refs.filter_map(|r| r.offset.checked_sub(program.ptr_bytes)).filter(|o| *o > 0).collect()
}

/// Where the functions a function holds come from.
struct Holds {
    /// By local, nothing for one that is not known; then what its lists
    /// hold, and what is inside a tuple or a `value`.
    froms: Vec<Froms>,
    inside: HashMap<(LocalId, u32), LocalId>,
}

impl Holds {
    /// Which of them has what is in the local `l` at `offset`.
    fn slot(&self, l: LocalId, offset: u32) -> Option<LocalId> {
        if offset == 0 { Some(l) } else { self.inside.get(&(l, offset)).copied() }
    }

    /// Where the function value at `p` of `f` comes from.
    fn at(&self, f: &crate::Function, me: FuncId, p: &Place, effect: Effect) -> Froms {
        match source(f, me, p, effect) {
            Ok(from) => match p.base {
                Base::Local(l) if from == From::Any => {
                    self.slot(l, p.offset).map_or(Froms::One(from), |l| known(&self.froms, l))
                }
                _ => Froms::One(from),
            },
            Err(l) => known(&self.froms, l),
        }
    }
}

/// What is in the locals of `f` after their first word, and is read there or
/// given back: each has a number after `next`, and where it comes from, seen
/// at each place that writes it.
fn inside(
    program: &Program,
    me: FuncId,
    effect: Effect,
    returned: &Returned,
    out: &mut Vec<Froms>,
    copies: &mut Vec<(LocalId, LocalId)>,
) -> HashMap<(LocalId, u32), LocalId> {
    let f = &program.functions[me.0 as usize];
    let mut slots: HashMap<(LocalId, u32), LocalId> = HashMap::default();
    let mut todo: Vec<(LocalId, u32)> = Vec::new();
    let mut want = |out: &mut Vec<Froms>, todo: &mut Vec<(LocalId, u32)>, l: LocalId, offset: u32| -> LocalId {
        if offset == 0 {
            return l;
        }
        *slots.entry((l, offset)).or_insert_with(|| {
            out.push(Froms::None);
            todo.push((l, offset));
            LocalId(out.len() as u32 - 1)
        })
    };
    if let Some(r) = f.ret_local {
        for o in functions_in(program, f.locals[r.0 as usize]) {
            want(out, &mut todo, r, o);
        }
    }
    let mut read = |p: &Place| {
        let Base::Local(l) = p.base else { return };
        if p.offset > 0 {
            want(out, &mut todo, l, p.offset);
        }
        for o in functions_in(program, p.ty) {
            want(out, &mut todo, l, p.offset + o);
        }
    };
    for s in f.blocks.iter().flat_map(|b| &b.stmts) {
        match &s.kind {
            // What is written to a local is asked for where that is read.
            Stmt::Copy { dst, src } if dst.offset == 0 || matches!(dst.base, Base::Deref(_)) => read(src),
            Stmt::Call { callee, args, .. } => {
                if let Callee::Indirect(p) = callee {
                    read(p);
                }
                for a in args {
                    if let Operand::Addr(p) | Operand::Copy(p) = a
                        && p.ty.is_agg()
                    {
                        read(p);
                    }
                }
            }
            _ => {}
        }
    }
    while let Some((l, offset)) = todo.pop() {
        let own = want(out, &mut todo, l, offset);
        let covers = |p: &Place| {
            let size = program.size_of(p.ty);
            (p.base == Base::Local(l) && (p.offset..p.offset + size).contains(&offset)).then(|| offset - p.offset)
        };
        let mut froms = Froms::None;
        if f.params.contains(&l) || f.marks.vars.contains(&l) {
            froms.insert(From::Any);
        }
        for s in f.blocks.iter().flat_map(|b| &b.stmts) {
            let mut moved = |froms: &mut Froms, from: Place| match (from.base, source(f, me, &from, effect)) {
                (_, Ok(from)) if from != From::Any => froms.insert(from),
                (Base::Local(m), _) => copies.push((own, want(out, &mut todo, m, from.offset))),
                _ => froms.insert(From::Any),
            };
            match &s.kind {
                Stmt::Assign(p, rv) => {
                    if covers(p).is_some() {
                        match rv {
                            Rvalue::Use(Operand::Const(Const::FuncAddr(g))) => froms.insert(From::Func(*g)),
                            Rvalue::Use(Operand::Const(Const::Int(0, _))) => froms.insert(From::Free),
                            Rvalue::Use(Operand::Copy(q)) => moved(&mut froms, *q),
                            _ => froms.insert(From::Any),
                        }
                    }
                    if crate::moved::operands(rv).any(|o| matches!(o, Operand::Addr(q) if q.base == Base::Local(l))) {
                        froms.insert(From::Any);
                    }
                }
                Stmt::Copy { dst, src } => {
                    if let Some(at) = covers(dst) {
                        moved(&mut froms, Place { offset: src.offset + at, ..*src });
                    }
                }
                Stmt::Call { dest, callee, args } => {
                    if let Some(at) = dest.as_ref().and_then(covers) {
                        let known = if let Callee::Func(g) = callee { returned.get(&(*g, at)) } else { None };
                        for from in known.unwrap_or(&Froms::One(From::Any)) {
                            let From::Param(_, k) = from else {
                                froms.insert(*from);
                                continue;
                            };
                            match args.get(*k) {
                                Some(Operand::Const(Const::FuncAddr(g))) => froms.insert(From::Func(*g)),
                                Some(Operand::Copy(p) | Operand::Addr(p)) => moved(&mut froms, *p),
                                _ => froms.insert(From::Any),
                            }
                        }
                    }
                    for (i, a) in args.iter().enumerate() {
                        if matches!(a, Operand::Addr(q) if q.base == Base::Local(l) && !gives_copy(program, f, callee, i))
                        {
                            froms.insert(From::Any);
                        }
                    }
                }
            }
        }
        // Written nowhere that is seen.
        if froms.iter().len() == 0 && !copies.iter().any(|(to, _)| *to == own) {
            froms.insert(From::Any);
        }
        out[own.0 as usize].extend(froms.iter().copied());
    }
    slots
}

/// Whether what a call is given the address of as its argument `i` is copied:
/// a function copies an aggregate it is given, unless the parameter is the
/// caller's storage.
fn gives_copy(program: &Program, f: &crate::Function, callee: &Callee, i: usize) -> bool {
    match callee {
        Callee::Func(g) => {
            let g = &program.functions[g.0 as usize];
            g.params.get(i).is_some_and(|p| !g.by_ref.contains_key(p))
        }
        // A function value takes no storage.
        Callee::Indirect(p) => f.marks.at(p).any(|k| matches!(k.what, What::Value(..))),
        _ => false,
    }
}

/// Where what `f` holds in each local whose first word is the address of a
/// function comes from: nothing for one that is not known.
fn held(program: &Program, me: FuncId, effect: Effect, returned: &Returned) -> Holds {
    let f = &program.functions[me.0 as usize];
    // What a list holds is as a local of its own, after those of `f`.
    let lists = if effect == Effect::Lock { crate::listed::lists(f) } else { Vec::new() };
    let mut out = vec![Froms::None; f.locals.len() + lists.len()];
    // Copies between locals, and from one to the other.
    let mut copies: Vec<(LocalId, LocalId)> = Vec::new();
    for (i, p) in f.params.iter().enumerate() {
        out[p.0 as usize].insert(if f.by_ref.contains_key(p) { From::Any } else { From::Param(me, i) });
    }
    for l in &f.marks.vars {
        out[l.0 as usize].insert(From::Any);
    }
    let mut listed: HashMap<LocalId, LocalId> = HashMap::default();
    for (i, list) in lists.iter().enumerate() {
        let l = LocalId((f.locals.len() + i) as u32);
        // Of a list that stays empty nothing is called.
        if list.stored.is_empty() {
            out[l.0 as usize].insert(From::Free);
        }
        listed.extend(list.elements.iter().map(|e| (*e, l)));
        copies.extend(list.stored.iter().map(|s| (l, *s)));
    }
    let mut put = |p: &Place, from: From| {
        if let Base::Local(l) = p.base {
            out[l.0 as usize].insert(from);
        }
    };
    // Those that come from inside another local.
    let mut later: Vec<(LocalId, Place)> = Vec::new();
    // Read from a place or given back by a call, in one place only.
    let mut once: HashSet<LocalId> = HashSet::default();
    let mut got = |p: &Place| match p.base {
        Base::Local(l) if effect == Effect::Lock && p.offset == 0 && once.insert(l) => From::Local(me, l),
        _ => From::Any,
    };
    for s in f.blocks.iter().flat_map(|b| &b.stmts) {
        match &s.kind {
            Stmt::Assign(p, rv) => {
                if p.offset == 0 {
                    match rv {
                        Rvalue::Use(Operand::Const(Const::FuncAddr(g))) => put(p, From::Func(*g)),
                        Rvalue::Use(Operand::Const(Const::Int(0, _))) => put(p, From::Free),
                        Rvalue::Use(Operand::Copy(q)) => match (p.base, source(f, me, q, effect)) {
                            (Base::Local(l), Err(from)) => copies.push((l, from)),
                            (_, Ok(From::Any)) => put(p, got(p)),
                            (_, Ok(from)) => put(p, from),
                            _ => {}
                        },
                        _ => put(p, From::Any),
                    }
                }
                if let Rvalue::Use(Operand::Addr(q)) = rv {
                    put(q, From::Any);
                }
            }
            Stmt::Copy {
                dst: Place { base: Base::Local(l), offset: 0, .. },
                src: Place { base: Base::Deref(e), .. },
            } if listed.contains_key(e) => {
                copies.push((*l, listed[e]));
            }
            Stmt::Copy { dst, src } => match (dst.base, source(f, me, src, effect)) {
                (Base::Local(l), Err(from)) if dst.offset == 0 => copies.push((l, from)),
                (Base::Local(l), Ok(From::Any)) if dst.offset == 0 => later.push((l, *src)),
                (_, Ok(from)) if dst.offset == 0 => put(dst, from),
                _ => {}
            },
            Stmt::Call { dest, callee, args } => {
                let known = if let Callee::Func(g) = callee { returned.get(&(*g, 0)) } else { None };
                match (dest, known) {
                    (Some(d @ Place { base: Base::Local(to), offset: 0, .. }), Some(all)) => {
                        for from in all {
                            let From::Param(_, k) = from else {
                                put(d, *from);
                                continue;
                            };
                            match args.get(*k) {
                                Some(Operand::Const(Const::FuncAddr(g))) => put(d, From::Func(*g)),
                                Some(Operand::Copy(p) | Operand::Addr(p)) => match source(f, me, p, effect) {
                                    Ok(From::Any) => later.push((*to, *p)),
                                    Ok(from) => put(d, from),
                                    Err(l) => copies.push((*to, l)),
                                },
                                _ => put(d, From::Any),
                            }
                        }
                    }
                    (Some(d), _) => put(d, got(d)),
                    _ => {}
                }
                for (i, a) in args.iter().enumerate() {
                    let Operand::Addr(q) = a else { continue };
                    if !gives_copy(program, f, callee, i) {
                        put(q, From::Any);
                    }
                }
            }
        }
    }
    let inside = match effect {
        Effect::Lock => inside(program, me, effect, returned, &mut out, &mut copies),
        _ => HashMap::default(),
    };
    for (l, p) in later {
        match p.base {
            Base::Local(from) if inside.contains_key(&(from, p.offset)) => copies.push((l, inside[&(from, p.offset)])),
            _ => out[l.0 as usize].insert(From::Any),
        }
    }
    let filled: HashSet<LocalId> = copies.iter().map(|(to, _)| *to).collect();
    // A copy is made again only when what it copies has grown since.
    let mut grown: Vec<usize> = vec![1; if copies.is_empty() { 0 } else { out.len() }];
    let mut made: Vec<usize> = vec![0; copies.len()];
    let mut now = 1;
    loop {
        let mut changed = false;
        for ((to, from), made) in copies.iter().zip(&mut made) {
            if grown[from.0 as usize] <= *made {
                continue;
            }
            *made = now;
            // What this one, a list or a tuple holds is not known yet:
            // later, in another turn.
            if (from.0 as usize >= f.locals.len() || filled.contains(from)) && out[from.0 as usize].iter().len() == 0 {
                continue;
            }
            let all = known(&out, *from);
            let slot = to.0 as usize;
            let to = &mut out[slot];
            let before = to.iter().len();
            to.extend(all.iter().copied());
            if to.iter().len() != before {
                changed = true;
                now += 1;
                grown[slot] = now;
            }
        }
        if !changed {
            return Holds { froms: out, inside };
        }
    }
}

/// Where what `l` holds comes from, as [`held`] found.
fn known(held: &[Froms], l: LocalId) -> Froms {
    match &held[l.0 as usize] {
        Froms::None => Froms::One(From::Any),
        all => all.clone(),
    }
}

/// Where the function value at `p` comes from, or the local to ask.
fn source(f: &crate::Function, me: FuncId, p: &Place, effect: Effect) -> Result<From, LocalId> {
    if f.marks.free(p, effect) {
        return Ok(From::Free);
    }
    match p.base {
        Base::Local(l) if p.offset == 0 => Err(l),
        // A lambda's first parameter is the block of what it captured.
        Base::Deref(l) if f.params.first() == Some(&l) => Ok(From::Capture(me, p.offset)),
        _ => Ok(From::Any),
    }
}

/// One thing a function does that may have the effect.
pub(crate) enum Step {
    /// Calls this function, giving it what each argument holds. Not `sure`
    /// when it is one of several that the method called may be.
    Call(FuncId, Vec<Froms>, bool),
    /// Calls a function value, of the type with this number.
    Value(Froms, Vec<Froms>, String, Option<u32>),
    /// Lets go of a reference, which may run this. Not `sure` when what the
    /// reference is to may be of several types.
    LetGo(FuncId, bool),
}

/// Every function that may have the effect, with why, to a fixed point
/// over the calls. With `copies`, making a list's block unshared may copy
/// it, except in what `once` answers for: the `@NoCopy` functions. With
/// `any`, what parks at all, a `waitUntil` on the object whose method waits
/// does not count between the methods of one class: it gives the lock back.
fn solve(
    program: &Program,
    ends: &LetGo,
    effect: Effect,
    copies: bool,
    once: Option<&Found>,
    any: Option<&Found>,
) -> Found {
    let (steps, found, _) = read(program, ends, effect, copies, once, any.is_some());
    settle(program, effect, &steps, found, any)
}

/// What each function does, in the order it is written, each with where.
pub(crate) type Steps = Vec<Vec<(Step, Loc)>>;

/// What reading one function gives: its steps, what it does by itself,
/// the same when a wait on its own object counts, and what the lambdas it
/// makes captured.
type Read = (Vec<(Step, Loc)>, Option<Why>, Option<Why>, Vec<((FuncId, u32), Froms)>);

/// The steps of every function, and what each does by itself. For
/// [`Effect::Park`] without `own_waits`, also what each does by itself
/// with it: the steps are the same.
fn read(
    program: &Program,
    ends: &LetGo,
    effect: Effect,
    copies: bool,
    once: Option<&Found>,
    own_waits: bool,
) -> (Steps, Found, HashMap<FuncId, Why>) {
    let count = program.functions.len();
    // What letting go of a value runs when it may be of several types.
    let several: HashSet<FuncId> = match effect {
        Effect::Lock => program.let_go_several.iter().copied().collect(),
        _ => HashSet::default(),
    };
    let returned = returned(program, effect);
    // Each function is read by itself, so they are read on several
    // threads, and what was read is put together in their order.
    let one = |i: usize| -> Read {
        let f = &program.functions[i];
        let me = FuncId(i as u32);
        // What each lambda captured, by its offset.
        let mut captured: Vec<((FuncId, u32), Froms)> = Vec::new();
        if f.marks.no_copy && once.is_some() {
            return (Vec::new(), None, None, captured);
        }
        let held = held(program, me, effect, &returned);
        let from = |p: &Place| held.at(f, me, p, effect);
        for (lambda, env) in closures(f) {
            for s in f.blocks.iter().flat_map(|b| &b.stmts) {
                if let Stmt::Copy { dst: Place { base: Base::Deref(e), offset, .. }, src } = &s.kind
                    && *e == env
                {
                    captured.push(((lambda, *offset), from(src)));
                    if effect == Effect::Lock {
                        for o in functions_in(program, src.ty) {
                            let inner = Place { offset: src.offset + o, ..*src };
                            captured.push(((lambda, offset + o), from(&inner)));
                        }
                    }
                }
                // A reference, for whose lock is taken.
                if effect == Effect::Lock
                    && let Stmt::Assign(Place { base: Base::Deref(e), offset, .. }, rv) = &s.kind
                    && *e == env
                {
                    let held = match rv {
                        Rvalue::Use(Operand::Copy(src)) => from(src),
                        _ => [From::Any].into(),
                    };
                    captured.push(((lambda, *offset), held));
                }
            }
        }
        let given = |args: &[Operand]| -> Vec<Froms> {
            let one = |a: &Operand| match a {
                Operand::Const(Const::FuncAddr(g)) => [From::Func(*g)].into(),
                Operand::Addr(p) | Operand::Copy(p) => from(p),
                _ => [From::Any].into(),
            };
            args.iter().map(one).collect()
        };
        let mut mine: Vec<(Step, Loc)> = Vec::new();
        let released = |at: (usize, usize), args: &[Operand]| -> Vec<FuncId> {
            let Some(Operand::Copy(p)) = args.first() else { return Vec::new() };
            if effect == Effect::Fail || !ends.may_end(me, at, p) {
                return Vec::new();
            }
            let mut runs: Vec<FuncId> = Vec::new();
            for (_, _, k) in f.marks.releases.iter().filter(|(b, o, _)| *b == p.base && *o == p.offset) {
                runs.extend(program.let_go.get(*k as usize).into_iter().flatten());
            }
            if let Some(kinds) = &f.marks.ends {
                let own = |g: &FuncId| kinds.iter().any(|k| program.let_go[*k as usize].contains(g));
                runs.retain(own);
            }
            runs.dedup();
            runs
        };
        let mut here: Option<String> = None;
        // With `own_waits`, when it was not asked for.
        let mut waits: Option<String> = None;
        // What parks by itself is known by its name, not by what it does.
        if effect == Effect::Park
            && let Some(name) = &f.marks.parks
        {
            let why = Why::Here(format!("`{name}`"));
            return (mine, Some(why.clone()), Some(why), captured);
        }
        let doomed = if effect == Effect::Alloc { failing_blocks(f, ends.bare) } else { Vec::new() };
        let counted = if effect == Effect::Fail { counted_steps(f) } else { HashSet::default() };
        for (b, block) in f.blocks.iter().enumerate() {
            // The text of a failure is made once the function has failed,
            // so it says nothing of what the function does. A program with
            // no heap has a place for it, for the texts of [`brief`].
            let text_only = doomed.get(b).copied().unwrap_or(false);
            for (k, s) in block.stmts.iter().enumerate() {
                let at = || at(program, s.loc);
                if effect != Effect::Fail {
                    let locked = effect == Effect::Park && f.marks.lock.as_ref().is_some_and(|l| !l.parks);
                    let own = (locked || effect == Effect::Lock || f.marks.held(effect).is_some())
                        .then_some(&ends.lambdas.promised);
                    let mut all: Vec<FuncId> = Vec::new();
                    for from in [Some(&ends.lambdas.all), own].into_iter().flatten() {
                        for g in from.get(i).and_then(|l| l.get(&(b, k))).into_iter().flatten() {
                            if !all.contains(g) {
                                all.push(*g);
                            }
                        }
                    }
                    mine.extend(all.into_iter().map(|g| (Step::LetGo(g, !several.contains(&g)), s.loc)));
                }
                match &s.kind {
                    Stmt::Call { callee, args, .. } => match callee {
                        // What a marked function does is its own affair.
                        // It may take a lock all the same.
                        Callee::Func(g)
                            if effect != Effect::Park
                                && program.functions[g.0 as usize].marks.held(effect).is_some() => {}
                        // The element this one replaces is held still.
                        Callee::Func(g)
                            if matches!(effect, Effect::Park | Effect::Lock)
                                && f.marks.ends.is_some()
                                && program.functions[g.0 as usize].marks.list == Some(ListOp::Set) => {}
                        Callee::Func(g) => mine.push((Step::Call(*g, given(args), true), s.loc)),
                        // A cleanup on the way of a failure raises it again:
                        // what failed is counted already.
                        Callee::Runtime(RuntimeFn::Rethrow) if matches!(args[..], [Operand::Copy(Place { base: Base::Local(l), .. })] if Some(l) == f.exn) =>
                            {}
                        Callee::Runtime(rt) => {
                            // A `close()` that fails is reported, and the
                            // code that let go of the object goes on.
                            if matches!(rt, RuntimeFn::Release | RuntimeFn::ReleaseInto | RuntimeFn::ReleaseDyn) {
                                mine.extend(
                                    released((b, k), args)
                                        .into_iter()
                                        .map(|g| (Step::LetGo(g, !several.contains(&g)), s.loc)),
                                );
                            }
                            if *rt == RuntimeFn::ReleaseExact
                                && effect != Effect::Fail
                                && let Some(Operand::Const(Const::FuncAddr(g))) = args.get(3)
                            {
                                mine.push((Step::LetGo(*g, true), s.loc));
                            }
                            if effect == Effect::Park
                                && !own_waits
                                && waits.is_none()
                                && let Some(what) = parking(*rt, f.marks.object.is_some())
                            {
                                waits = Some(what.to_string());
                            }
                            if here.is_none()
                                && let Some(what) = match effect {
                                    Effect::Lock => None,
                                    Effect::Count => counts(f, *rt, args, block.stmts.get(k + 1), copies),
                                    Effect::Park => {
                                        parking(*rt, own_waits && f.marks.object.is_some()).map(str::to_string)
                                    }
                                    _ => runtime(*rt, effect)
                                        .filter(|what| {
                                            !(text_only && *what == "a new string" && (!ends.bare || brief(*rt)))
                                        })
                                        .map(str::to_string),
                                }
                            {
                                here = Some(if effect == Effect::Park { what } else { format!("{what} ({})", at()) });
                            }
                        }
                        Callee::Indirect(p)
                            if f.marks.free(p, effect)
                                && !(effect == Effect::Park
                                    && matches!(
                                        f.marks.at(p).next().map(|k| &k.what),
                                        Some(What::Trait(_) | What::Class(_))
                                    )) => {}
                        Callee::Indirect(p) => match f.marks.at(p).next().map(|k| &k.what) {
                            Some(What::Trait(_) | What::Class(_)) => {
                                let what = f.marks.at(p).next().map(|k| &k.what);
                                let to = methods(program, what, p.offset);
                                let args = given(args);
                                let sure = to.len() == 1;
                                mine.extend(to.into_iter().map(|g| (Step::Call(g, args.clone(), sure), s.loc)));
                            }
                            what => {
                                let name = match what {
                                    Some(What::Value(Some(name), _)) => format!("`{name}`"),
                                    _ => "a function value".to_string(),
                                };
                                let text = match effect {
                                    Effect::Count => {
                                        format!("a call through {name}, whose code is not known here ({})", at())
                                    }
                                    _ => {
                                        let mark = effect.annotation();
                                        format!("a call through {name}, whose type is not `@{mark}` ({})", at())
                                    }
                                };
                                let ty = match what {
                                    Some(What::Value(_, ty)) => *ty,
                                    _ => None,
                                };
                                mine.push((Step::Value(from(p), given(args), text, ty), s.loc));
                            }
                        },
                        Callee::IndirectC(_) | Callee::Foreign(_) | Callee::ForeignPtr(..) => {}
                    },
                    Stmt::Assign(_, rv) if effect == Effect::Fail && here.is_none() && !counted.contains(&(b, k)) => {
                        if let Some(what) = failing(rv) {
                            here = Some(format!("{what} ({})", at()));
                        }
                    }
                    _ => {}
                }
            }
            if effect == Effect::Fail && here.is_none() {
                match &block.term {
                    Terminator::Fail { .. } => here = Some(format!("`fail` ({})", at(program, block.term_loc))),
                    Terminator::Trap { kind, .. } => {
                        here = Some(format!("{} ({})", trap(*kind), at(program, block.term_loc)))
                    }
                    _ => {}
                }
            }
        }
        (mine, here.map(Why::Here), waits.map(Why::Here), captured)
    };
    let mut why: HashMap<FuncId, Why> = HashMap::default();
    let mut open: Open = HashMap::default();
    let mut steps: Steps = Vec::with_capacity(count);
    // What each lambda captured, by its offset, over the places that make it.
    let mut captured: HashMap<(FuncId, u32), Froms> = HashMap::default();
    let mut waiting: HashMap<FuncId, Why> = HashMap::default();
    for (i, (mine, here, waits, caught)) in crate::each::in_order(count, one).into_iter().enumerate() {
        let me = FuncId(i as u32);
        if program.functions[i].marks.no_copy
            && let Some(once) = once
        {
            why.extend(once.why.get(&me).map(|w| (me, w.clone())));
            open.extend(once.open.get(&me).map(|o| (me, o.clone())));
        }
        why.extend(here.map(|w| (me, w)));
        waiting.extend(waits.map(|w| (me, w)));
        for (k, froms) in caught {
            captured.entry(k).or_default().extend(froms.iter().copied());
        }
        steps.push(mine);
    }
    let mut types: HashMap<(FuncId, usize), u32> = HashMap::default();
    for (s, _) in steps.iter_mut().flatten() {
        let (Step::Call(_, args, _) | Step::Value(_, args, ..)) = s else { continue };
        args.iter_mut().for_each(|a| uncapture(&captured, a));
        if let Step::Value(what, ..) = s {
            uncapture(&captured, what);
        }
        if let Step::Value(what, _, _, Some(ty)) = s {
            for w in what.iter() {
                if let From::Param(f, k) = w {
                    types.insert((*f, *k), *ty);
                }
            }
        }
    }
    (steps, Found { why, open, types }, waiting)
}
/// The lambdas of the program, by the number of their type.
fn lambdas(program: &Program) -> HashMap<u32, Vec<FuncId>> {
    let mut out: HashMap<u32, Vec<FuncId>> = HashMap::default();
    for (i, f) in program.functions.iter().enumerate() {
        if let Some(ty) = f.marks.lambda {
            out.entry(ty).or_default().push(FuncId(i as u32));
        }
    }
    out
}

/// What the steps make each function do, to a fixed point.
fn settle(program: &Program, effect: Effect, steps: &Steps, mut found: Found, any: Option<&Found>) -> Found {
    let lambdas = if effect == Effect::Park { lambdas(program) } else { HashMap::default() };
    loop {
        let mut opened: Vec<(FuncId, (FuncId, usize), Why)> = Vec::new();
        let mut typed: Vec<((FuncId, usize), u32)> = Vec::new();
        let mut may: Vec<(FuncId, Why)> = Vec::new();
        for (i, mine) in steps.iter().enumerate() {
            let me = FuncId(i as u32);
            let mut run = Run {
                program,
                effect,
                found: &found,
                any,
                lambdas: &lambdas,
                me,
                opens: Vec::new(),
                typed: Vec::new(),
                why: None,
            };
            for (s, _) in mine {
                run.step(s);
            }
            typed.extend(run.typed.drain(..).filter(|(k, _)| !found.types.contains_key(k)));
            let known = found.open.get(&run.me);
            let mut news: BTreeSet<(FuncId, usize)> = BTreeSet::new();
            for (k, w) in run.opens {
                if known.is_none_or(|o| !o.contains_key(&k)) && news.insert(k) {
                    opened.push((run.me, k, w));
                }
            }
            if let Some(w) = run.why
                && !found.why.contains_key(&run.me)
            {
                may.push((run.me, w));
            }
        }
        if opened.is_empty() && may.is_empty() && typed.is_empty() {
            return found;
        }
        for (f, k, w) in opened {
            found.open.entry(f).or_default().insert(k, w);
        }
        found.types.extend(typed);
        found.why.extend(may);
    }
}

/// What the calls of one function make it do, from what is found so far.
struct Run<'a> {
    program: &'a Program,
    effect: Effect,
    found: &'a Found,
    /// See [`solve`].
    any: Option<&'a Found>,
    /// The lambdas a function value of each type may be, for
    /// [`Effect::Park`].
    lambdas: &'a HashMap<u32, Vec<FuncId>>,
    me: FuncId,
    opens: Vec<((FuncId, usize), Why)>,
    /// The types of those given on to a function that calls them.
    typed: Vec<((FuncId, usize), u32)>,
    why: Option<Why>,
}

impl<'a> Run<'a> {
    fn may(&mut self, why: Why) {
        self.why.get_or_insert(why);
    }

    fn step(&mut self, s: &Step) {
        match s {
            Step::LetGo(g, _) => self.call(*g, None),
            Step::Call(g, args, _) => self.call(*g, Some(args)),
            Step::Value(what, args, text, ty) => {
                // What a function not known here is given it may call; for
                // the other effects, it may do anything already.
                let hidden = what.iter().any(|w| !matches!(w, From::Func(_) | From::Free));
                if hidden && matches!(self.effect, Effect::Park | Effect::Lock) {
                    for from in args.iter().flatten() {
                        if let From::Param(f, k) = from {
                            self.opens.push(((*f, *k), Why::Here(text.clone())));
                        }
                    }
                }
                for w in what {
                    match w {
                        From::Func(g) => self.call(*g, Some(args)),
                        From::Param(f, k) => self.opens.push(((*f, *k), Why::Here(text.clone()))),
                        From::Free => {}
                        From::Any | From::Local(..) | From::Capture(..) => {
                            self.unknown(*ty, Why::Here(text.clone()));
                        }
                    }
                }
            }
        }
    }

    /// A function value of the type `ty`, not known here, is called. The
    /// proof on the checked program said what its type allows; what is left
    /// is the calls that are not written, in any lambda it may be.
    fn unknown(&mut self, ty: Option<u32>, why: Why) {
        match self.effect {
            Effect::Park => {}
            // Which lambdas it may be is asked where a lock is held.
            Effect::Lock => return,
            _ => return self.may(why),
        }
        let lambdas = self.lambdas;
        for l in ty.and_then(|t| lambdas.get(&t)).into_iter().flatten() {
            if self.table(*l).why.contains_key(l) && self.held(*l).is_none() {
                self.may(Why::Via(*l));
            }
        }
    }

    fn held(&self, g: FuncId) -> Option<&Held> {
        self.program.functions[g.0 as usize].marks.held(self.effect)
    }

    /// What is known of `g`, as this function calls it.
    fn table(&self, g: FuncId) -> &'a Found {
        let object = |f: FuncId| self.program.functions[f.0 as usize].marks.object;
        match self.any {
            Some(any) if object(g).is_none() || object(g) != object(self.me) => any,
            _ => self.found,
        }
    }

    /// A call of `g` with these arguments; without them, one that a
    /// function `g` is given to makes.
    fn call(&mut self, g: FuncId, args: Option<&[Froms]>) {
        if self.held(g).is_some() {
            return;
        }
        let table = self.table(g);
        if table.why.contains_key(&g) {
            self.may(Why::Via(g));
        }
        let Some(open) = table.open.get(&g) else { return };
        for (owner, k) in open.keys() {
            // A lambda calls what the function that wrote it was given.
            if *owner != g {
                self.opens.push(((*owner, *k), Why::Open(g)));
                continue;
            }
            let Some(given) = args.and_then(|a| a.get(*k)) else {
                self.unknown(table.types.get(&(*owner, *k)).copied(), Why::Open(g));
                continue;
            };
            for from in given {
                match from {
                    From::Func(l) => self.call(*l, None),
                    From::Param(f, i) => {
                        self.opens.push(((*f, *i), Why::Open(g)));
                        self.typed.extend(table.types.get(&(*owner, *k)).map(|t| ((*f, *i), *t)));
                    }
                    From::Free => {}
                    From::Any | From::Local(..) | From::Capture(..) => {
                        self.unknown(table.types.get(&(*owner, *k)).copied(), Why::Open(g));
                    }
                }
            }
        }
    }
}

/// The lambdas `f` makes, each with the local that points to the block of
/// what it captures.
pub(crate) fn closures(f: &crate::Function) -> Vec<(FuncId, LocalId)> {
    let mut code: HashMap<LocalId, FuncId> = HashMap::default();
    let mut out = Vec::new();
    for s in f.blocks.iter().flat_map(|b| &b.stmts) {
        match &s.kind {
            Stmt::Assign(
                Place { base: Base::Local(l), offset: 0, .. },
                Rvalue::Use(Operand::Const(Const::FuncAddr(g))),
            ) => {
                code.insert(*l, *g);
            }
            Stmt::Assign(
                Place { base: Base::Local(l), .. },
                Rvalue::Use(Operand::Copy(Place { base: Base::Local(env), offset: 0, .. })),
            ) => out.extend(code.get(l).map(|g| (*g, *env))),
            _ => {}
        }
    }
    out
}

/// What lambdas captured, in place of the captures.
fn uncapture(captured: &HashMap<(FuncId, u32), Froms>, froms: &mut Froms) {
    let mut seen: BTreeSet<From> = BTreeSet::new();
    while let Some(c) = froms.iter().find(|x| matches!(x, From::Capture(..))).copied() {
        froms.remove(c);
        let From::Capture(f, at) = c else { continue };
        if !seen.insert(c) {
            continue;
        }
        match captured.get(&(f, at)) {
            Some(all) => froms.extend(all.iter().filter(|x| !seen.contains(x)).copied()),
            None => {
                froms.insert(From::Any);
            }
        }
    }
}

/// The functions a call through a method table may run: those the tables
/// of the program have at `offset`.
pub(crate) fn methods(program: &Program, what: Option<&What>, offset: u32) -> Vec<FuncId> {
    let word = offset / program.ptr_bytes;
    let mut out: Vec<FuncId> = match what {
        Some(What::Trait(key)) => {
            let slot = (word - crate::VTABLE_HEADER_WORDS) as usize;
            let tables = program.vtables.iter().filter(|t| t.dyn_key == *key);
            tables.filter_map(|t| t.funcs.get(slot).copied()).collect()
        }
        Some(What::Class(of)) => {
            let slot = (word - crate::TYPE_INFO_WORDS) as usize;
            let entries = program.type_infos.iter().filter_map(|t| t.methods.get(slot));
            let funcs = entries.filter_map(|e| match e {
                crate::TableEntry::Func(f) => Some(*f),
                crate::TableEntry::VTable(_) => None,
            });
            funcs.filter(|f| program.functions[f.0 as usize].marks.of.is_some_and(|m| of.contains(&m))).collect()
        }
        _ => Vec::new(),
    };
    out.sort_by_key(|f| f.0);
    out.dedup();
    out
}

/// What a runtime function called in `f` with `args` counts, or `None` when
/// it counts nothing; `next` is the statement after it. `copies`: see
/// [`solve`].
fn counts(
    f: &crate::Function,
    rt: RuntimeFn,
    args: &[Operand],
    next: Option<&crate::Statement>,
    copies: bool,
) -> Option<String> {
    use RuntimeFn::*;
    match rt {
        Retain | RetainStr | RetainDyn => {
            let l = match args.first() {
                Some(Operand::Copy(p) | Operand::Addr(p)) => match p.base {
                    Base::Local(l) | Base::Deref(l) => Some(l),
                },
                _ => None,
            };
            let given = matches!(next.map(|s| &s.kind),
                Some(Stmt::Assign(d, _) | Stmt::Copy { dst: d, .. }) if f.ret_local.is_some_and(|r| d.base == Base::Local(r)));
            let verb = if given { "gives" } else { "keeps" };
            Some(match l.and_then(|l| f.marks.kept.get(&l)) {
                Some(Kept { text, again: Some(loc) }) => {
                    format!("it {verb} `{text}`, which is read again on line {}", loc.line)
                }
                Some(Kept { text, again: None }) => {
                    format!("it {verb} `{text}`, which something else still holds")
                }
                None => format!("it {verb} a reference that something else still holds"),
            })
        }
        // The function that counts the elements is null when they hold none.
        ListReserve if matches!(args.get(3), Some(Operand::Const(Const::Int(..)))) => None,
        ListReserve if !copies => None,
        ListReserve => {
            let own = matches!(args.first(), Some(Operand::Addr(Place { base: Base::Local(l), offset: 0, .. })) if made_here(f, *l));
            (!own).then(|| "it changes a list that something else may hold, whose copy counts its elements".to_string())
        }
        WeakLoad => Some("it reads a `weak` reference".to_string()),
        WeakRetain => Some("it keeps a `weak` reference".to_string()),
        FiberStart | HandOver | ContextGet | ContextSwap | FiberScopeGet | FiberScopeSwap | BufferHold | TaskWait
        | FiberWait | FiberJoin | TaskFailed | TaskFailure | OnceFailure | WordOf | WordRef => {
            Some("it shares a reference with another fiber or the runtime".to_string())
        }
        // The rest count nothing. A string added to in place has two
        // holders only until the one it replaces is let go.
        _ => None,
    }
}

/// Whether nothing else holds the block of the list `l`: a local that only
/// takes lists made here, whose address nothing but the runtime is given.
/// A second holder would have been counted, and is found where it is.
fn made_here(f: &crate::Function, l: LocalId) -> bool {
    let mut seen = HashSet::from_iter([l]);
    let mut queue = vec![l];
    while let Some(l) = queue.pop() {
        if f.params.contains(&l) || f.locals[l.0 as usize] != crate::MTy::Ptr {
            return false;
        }
        for s in f.blocks.iter().flat_map(|b| &b.stmts) {
            let ours = |p: &Place| p.base == Base::Local(l);
            match &s.kind {
                Stmt::Assign(d, rv) => {
                    if let Rvalue::Use(Operand::Addr(p)) = rv
                        && ours(p)
                    {
                        return false;
                    }
                    if !ours(d) {
                        continue;
                    }
                    match rv {
                        Rvalue::Use(Operand::Const(_)) => {}
                        Rvalue::Use(Operand::Copy(Place { base: Base::Local(m), offset: 0, .. })) => {
                            if seen.insert(*m) {
                                queue.push(*m);
                            }
                        }
                        _ => return false,
                    }
                }
                Stmt::Copy { dst, .. } if ours(dst) => return false,
                Stmt::Copy { .. } => {}
                Stmt::Call { dest, callee, args } => {
                    let made = matches!(callee, Callee::Runtime(RuntimeFn::Alloc));
                    if dest.as_ref().is_some_and(ours) && !made {
                        return false;
                    }
                    let lent = args.iter().any(|a| matches!(a, Operand::Addr(p) if ours(p)));
                    if lent && !matches!(callee, Callee::Runtime(_)) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// `file:line` of a position.
fn at(program: &Program, loc: crate::Loc) -> String {
    let file = program.files.get(loc.file as usize).map_or("?", |f| f.display.as_str());
    format!("{file}:{}", loc.line)
}

fn trap(kind: TrapKind) -> &'static str {
    match kind {
        TrapKind::Overflow => "an integer overflow",
        TrapKind::DivideByZero => "a division by zero",
        TrapKind::ShiftOutOfRange => "a shift out of range",
        TrapKind::LossyConversion => "a lossy conversion",
        TrapKind::NegativeExponent => "a negative exponent",
        TrapKind::Requirement => "a failed `require`",
        TrapKind::Assertion => "a failed `assert`",
        TrapKind::IndexOutOfRange => "an index out of range",
    }
}

/// What an operation that may fail is.
fn failing(rv: &Rvalue) -> Option<&'static str> {
    match rv {
        // Proved not to (32.10).
        Rvalue::Bin(.., site) | Rvalue::Un(.., site) | Rvalue::Cast { site, .. } if *site == crate::PROVED => None,
        Rvalue::Bin(op, Num::Int { .. }, ..) => match op {
            BinOp::Add | BinOp::Sub | BinOp::Mul => Some("an integer overflow"),
            // A constant divisor other than 0 and -1 cannot fail, nor a
            // constant shift below the width.
            BinOp::Div | BinOp::Rem => match rv {
                Rvalue::Bin(_, _, _, Operand::Const(Const::Int(d, _)), _) if *d != 0 && *d != -1 => None,
                _ => Some("a division by zero or overflow"),
            },
            BinOp::Shl | BinOp::Shr => match rv {
                Rvalue::Bin(_, Num::Int { bits, .. }, _, Operand::Const(Const::Int(n, _)), _)
                    if *n >= 0 && *n < i64::from(*bits) =>
                {
                    None
                }
                _ => Some("a shift out of range"),
            },
            _ => None,
        },
        Rvalue::Un(UnOp::Neg, Num::Int { signed: true, .. }, ..) => Some("an integer overflow"),
        Rvalue::Cast { from, to, .. } => (!holds(*from, *to)).then_some("a lossy conversion"),
        _ => None,
    }
}

/// Whether every value of `from` converts to `to` without failing.
fn holds(from: Num, to: Num) -> bool {
    match (from, to) {
        (Num::Int { bits: fb, signed: fs }, Num::Int { bits: tb, signed: ts }) => {
            (fs == ts && tb >= fb) || (!fs && ts && tb > fb)
        }
        // An integer of up to 64 bits is never too large for a float of
        // 32 bits or more; a float only for a float at least as wide.
        (Num::Int { .. }, Num::Float { .. }) => true,
        (Num::Float { bits: fb }, Num::Float { bits: tb }) => tb >= fb,
        (Num::Half { .. }, Num::Float { .. }) => true,
        (Num::Half { brain: a }, Num::Half { brain: b }) => a == b,
        _ => false,
    }
}

/// The blocks that make the text of a `fail`: every way out of them leads to
/// it, and they neither print nor call a function, which may use a text for
/// something else. Where there is a heap, all that the last one does counts.
fn failing_blocks(f: &crate::Function, bare: bool) -> Vec<bool> {
    let only_text = |b: &crate::Block| {
        b.stmts.iter().all(|s| match &s.kind {
            Stmt::Call { callee: Callee::Runtime(rt), .. } => *rt != RuntimeFn::Print,
            Stmt::Call { .. } => false,
            _ => true,
        })
    };
    let only: Vec<bool> = f.blocks.iter().map(only_text).collect();
    let mut out: Vec<bool> =
        f.blocks.iter().zip(&only).map(|(b, o)| matches!(b.term, Terminator::Fail { .. }) && (*o || !bare)).collect();
    loop {
        let mut changed = false;
        for (i, b) in f.blocks.iter().enumerate() {
            let fails = match &b.term {
                Terminator::Goto(to) => out[to.0 as usize],
                Terminator::Branch { then, els, .. } => out[then.0 as usize] && out[els.0 as usize],
                _ => false,
            };
            changed |= fails && only[i] && !std::mem::replace(&mut out[i], true);
        }
        if !changed {
            return out;
        }
    }
}

/// Whether a program with no heap can make this part of the text of a
/// failure: the functions of `dovy_runtime_web`'s `brief.rs`.
fn brief(rt: RuntimeFn) -> bool {
    use RuntimeFn::*;
    matches!(rt, Concat | Concat3 | Concat4 | FmtI64 | FmtU64 | FmtF64 | FmtF32 | FmtBool | FmtChar)
}

/// What a runtime function does that has the effect, or `None` when it
/// cannot. Functions not known to be free of it count as having it.
fn runtime(rt: RuntimeFn, effect: Effect) -> Option<&'static str> {
    use RuntimeFn::*;
    match effect {
        Effect::Alloc => match rt {
            Print | FmtI64In | FmtU64In | FfiCall | FfiRecorded | CMark | BufferHold | BufferRelease
            | DedicatedEnter | DedicatedLeave | CRelease | CallbackEnter | CallbackLeave | CallbackFailed
            | F16ToF32 | Bf16ToF32 | F32ToF16 | F32ToBf16 | F64ToF16 | F64ToBf16 | StrEq | StrCmp | StrCount
            | StrFind | StrAsciiState | SortStrs | CompareBytes | AppendWords | AddBytes | Crc32c | Prefetch
            | OrderStrs | StrCuts | StrHasAt | SplitInto | Rehash | StrToFloat | CopyBytes | TurnBytes | QuoteBytes | IntBytes | RemF64 | RemF32 | Retain
            | Release | ReleaseInto | ReleaseExact | RetainStr | ReleaseStr | RetainDyn | ReleaseDyn | HashMix
            | HashStr | HashF64 | HashSeed | HashFinish | WeakRelease | WeakLoad | WeakPeek | CatchEnter
            | CatchLeave | TasksFailing | Shield | MonitorEnter | MonitorExit | MonitorEnterPair | MonitorEnterOrder | MonitorExitPair
            | Rethrow | CheckCancelled | IsTimeout | Now | WallNow | CpuNow | ArgCount | SetExitStatus | PrintError
            | ErrStart | ErrPass | FsStatus | ContextGet | FiberScopeGet | IsA | Poll | MainEnd | UseCycles | Cover
            | AtomicLoad | AtomicStore | AtomicSwap | AtomicCas | AtomicAdd | EpochEnter | EpochLeave | Stripe
            // The report of a `close()` that failed.
            | OnceBegin | OnceDone | OnceFailed | OnceValue | CloseFailed => None,
            Concat | ConcatGrow | ConcatGrow4 | Concat3 | Concat4 | FmtI64 | FmtU64 | FmtHex | FmtF64 | FmtF32
            | FmtF16 | FmtBf16 | FmtBool | FmtChar | StrSlice | StrJoin | StrFromBytes | StrAsciiCase | ToC | FromC => {
                Some("a new string")
            }
            Alloc => Some("a new block"),
            ListReserve | AppendBytes => Some("a list's room growing"),
            FiberStart => Some("a new task"),
            _ => Some("a runtime function that allocates"),
        },
        // The runtime functions that raise a failure: a failure raised
        // again, and a cancellation seen while parked.
        Effect::Fail => match rt {
            Rethrow => Some("a failure raised again"),
            _ if rt.raises() => Some("a cancellation"),
            _ => None,
        },
        // See `counts` and `parking`.
        Effect::Count | Effect::Park | Effect::Lock => None,
    }
}

/// What parks the fiber, as the program knows it. With `own_waits`, a
/// `waitUntil` does not count.
fn parking(rt: RuntimeFn, own_waits: bool) -> Option<&'static str> {
    match rt {
        RuntimeFn::Sleep => Some("`sleep`"),
        RuntimeFn::FiberWait => Some("`await`"),
        RuntimeFn::FiberJoin | RuntimeFn::TaskWait => Some("waiting for a task"),
        RuntimeFn::MonitorWait | RuntimeFn::MonitorRewait if !own_waits => Some("`waitUntil`"),
        _ => None,
    }
}

/// The parameters of each function that run under a lock, by their places,
/// each with what holds it: those a locked method calls, and those that a
/// function hands on to one.
fn run_under_locks(
    program: &Program,
    steps: &[Vec<(Step, Loc)>],
    any: &Found,
    pairs: &HashSet<FuncId>,
) -> HashMap<FuncId, BTreeMap<usize, String>> {
    let mut under: HashMap<FuncId, BTreeMap<usize, String>> = HashMap::default();
    for (i, f) in program.functions.iter().enumerate() {
        let me = FuncId(i as u32);
        if f.marks.no_suspend.is_some() {
            continue;
        }
        let who = match &f.marks.lock {
            Some(l) if !l.parks => format!("`{}` holds the lock of `{}` while it runs this lambda,", f.name, l.class),
            None if pairs.contains(&me) => format!("`{}` holds two locks while it runs this lambda,", f.name),
            _ => continue,
        };
        for (owner, k) in any.open.get(&me).into_iter().flat_map(|open| open.keys()) {
            if *owner == me {
                under.entry(me).or_default().insert(*k, who.clone());
            }
        }
    }
    let mut more = !under.is_empty();
    while more {
        more = false;
        for (i, f) in program.functions.iter().enumerate() {
            if f.marks.no_suspend.is_some() {
                continue;
            }
            for (s, _) in &steps[i] {
                let Step::Call(g, args, _) = s else { continue };
                let Some(runs) = under.get(g).cloned() else { continue };
                for (k, who) in runs {
                    for from in args.get(k).into_iter().flatten() {
                        // A lambda calls what the function that wrote it
                        // was given.
                        let given: Vec<(FuncId, usize)> = match from {
                            From::Param(owner, j) => vec![(*owner, *j)],
                            From::Func(l) => {
                                let calls = any.open.get(l).into_iter().flat_map(|o| o.keys());
                                calls.filter(|(owner, _)| owner != l).copied().collect()
                            }
                            _ => continue,
                        };
                        for (owner, j) in given {
                            let mine = under.entry(owner).or_default();
                            if let std::collections::btree_map::Entry::Vacant(v) = mine.entry(j) {
                                v.insert(who.clone());
                                more = true;
                            }
                        }
                    }
                }
            }
        }
    }
    under
}

/// The errors of what may park while it holds the lock of an object
/// (chapter 11.6), in calls that are not written: one for each function.
fn under_locks(
    program: &Program,
    ends: &LetGo,
    any: &Found,
    firsts: &mut crate::lockorder::Firsts,
    steps: Steps,
    found: Found,
) -> Vec<Breach> {
    let strict = settle(program, Effect::Park, &steps, found, Some(any));
    let lambdas = lambdas(program);
    // `locked(a, b) { ... }`.
    let both = |f: &crate::Function| f.marks.both.len() == 2 && f.name.starts_with("locked");
    let pairs: HashSet<FuncId> =
        program.functions.iter().enumerate().filter(|(_, f)| both(f)).map(|(i, _)| FuncId(i as u32)).collect();
    let under = run_under_locks(program, &steps, any, &pairs);
    let mut out = Vec::new();
    for (i, f) in program.functions.iter().enumerate() {
        let me = FuncId(i as u32);
        let own = f.marks.lock.as_ref().filter(|l| !l.parks);
        let run = |any| Run {
            program,
            effect: Effect::Park,
            found: &strict,
            any: Some(any),
            lambdas: &lambdas,
            me,
            opens: Vec::new(),
            typed: Vec::new(),
            why: None,
        };
        let breach = steps[i].iter().find_map(|(s, at)| {
            if let Some(lock) = own {
                let mut run = run(any);
                run.step(s);
                if let Some(Why::Via(g)) = run.why {
                    let path = path(program, run.table(g), g)?;
                    let who = format!("`{}` holds the lock of `{}`", f.name, lock.class);
                    return Some((who, path, matches!(s, Step::LetGo(..)), *at));
                }
            }
            // A lambda given to what holds a lock runs under it.
            let Step::Call(g, args, _) = s else { return None };
            under.get(g)?.iter().find_map(|(k, who)| {
                let mut lambdas =
                    args.get(*k)?.iter().filter_map(|x| if let From::Func(l) = x { Some(*l) } else { None });
                let l = lambdas.find(|l| any.why.contains_key(l))?;
                Some((who.clone(), path(program, any, l)?, false, *at))
            })
        });
        let Some((who, path, let_go, at)) = breach else { continue };
        let first = path.split(" → ").next().unwrap_or_default();
        let what = match (let_go, path.contains(" → ")) {
            (_, false) => format!("{who} and {}{path} parks", if let_go { "letting go of an object, " } else { "" }),
            (true, _) => format!("{who} and `{first}`, which letting go of an object runs, may park ({path})"),
            _ => format!("{who} and `{first}` may park ({path})"),
        };
        let mut help =
            "do the slow work outside the lock and call a short locked method to store the result".to_string();
        if own.is_some() {
            help += "; or mark the method `@ParksLocked` if waiting under the lock is intended";
        }
        out.push(Breach { func: me, effect: Effect::Park, message: what, help, at: Some(at), possible: false });
    }
    if !program.locks.names.is_empty() {
        let (steps, found, _) = read(program, ends, Effect::Lock, true, None, false);
        let calls = settle(program, Effect::Lock, &steps, found, None);
        let (cycles, order) = crate::lockorder::cycles(program, &steps, &calls, &lambdas);
        out.extend(cycles);
        *firsts = order;
    }
    out
}

/// The statements of `f` that add one to a counter just tested to be
/// below something, `i = i + 1` after `i < n` held, on the same type:
/// the sum is at most the largest value, so the check cannot fail. The
/// loops the compiler writes over ranges, lists and strings step so.
///
/// Facts `i < something` flow forward over the blocks, kept where every
/// path into a block has them; an assignment to `i` ends its fact. Only
/// locals whose address is never taken qualify, so nothing else writes
/// them. A block a failure enters starts with no facts.
fn counted_steps(f: &crate::Function) -> HashSet<(usize, usize)> {
    type Facts = Vec<(LocalId, Num)>;
    let scalar = |p: &Place| match p.base {
        Base::Local(l) if p.offset == 0 => Some(l),
        _ => None,
    };
    let mut taken: HashSet<LocalId> = HashSet::default();
    let mut note = |o: &Operand| {
        if let Operand::Addr(p) = o
            && let Base::Local(l) = p.base
        {
            taken.insert(l);
        }
    };
    let mut handlers: HashSet<usize> = HashSet::default();
    for block in &f.blocks {
        handlers.extend(block.unwind.map(|b| b.0 as usize));
        for s in &block.stmts {
            handlers.extend(s.unwind.map(|b| b.0 as usize));
            match &s.kind {
                Stmt::Assign(_, rv) => match rv {
                    Rvalue::Use(a) | Rvalue::Splat(a) | Rvalue::Un(_, _, a, _) | Rvalue::Cast { value: a, .. } => {
                        note(a)
                    }
                    Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => {
                        note(a);
                        note(b);
                    }
                    Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                        note(a);
                        note(b);
                        note(c);
                    }
                },
                Stmt::Call { args, .. } => args.iter().for_each(&mut note),
                Stmt::Copy { .. } => {}
            }
        }
        if let Terminator::Branch { cond, .. } = &block.term {
            note(cond);
        }
    }
    // A step `i = i + 1` on `num`: the counter.
    let step = |s: &Stmt| match s {
        Stmt::Assign(
            dst,
            Rvalue::Bin(BinOp::Add, num @ Num::Int { .. }, Operand::Copy(a), Operand::Const(Const::Int(1, _)), _),
        ) if scalar(dst).is_some() && scalar(dst) == scalar(a) => scalar(dst).map(|l| (l, *num)),
        _ => None,
    };
    // The block's statements under the facts at its start: the steps
    // proven, and the facts at its end with the condition the branch
    // tests, when it is a test `i < n` made in the block.
    let walk = |b: usize, mut facts: Facts, proven: &mut Vec<usize>| -> (Facts, Option<(LocalId, Num)>) {
        let mut tests: Vec<(LocalId, (LocalId, Num))> = Vec::new();
        for (k, s) in f.blocks[b].stmts.iter().enumerate() {
            if let Some(fact) = step(&s.kind)
                && facts.contains(&fact)
            {
                proven.push(k);
            }
            let written = match &s.kind {
                Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => Some(dst.base),
                Stmt::Call { dest, .. } => dest.map(|d| d.base),
            };
            if let Some(Base::Local(l)) = written {
                facts.retain(|(i, _)| *i != l);
                tests.retain(|(c, (i, _))| *c != l && *i != l);
            }
            if let Stmt::Assign(dst, Rvalue::Bin(BinOp::Lt, num @ Num::Int { .. }, Operand::Copy(a), _, _)) = &s.kind
                && let (Some(c), Some(i)) = (scalar(dst), scalar(a))
                && !taken.contains(&i)
            {
                tests.push((c, (i, *num)));
            }
        }
        let tested = match &f.blocks[b].term {
            Terminator::Branch { cond: Operand::Copy(p), .. } => {
                scalar(p).and_then(|c| tests.iter().find(|(t, _)| *t == c).map(|(_, fact)| *fact))
            }
            _ => None,
        };
        (facts, tested)
    };
    let n = f.blocks.len();
    let mut at_start: Vec<Option<Facts>> = vec![None; n];
    if n > 0 {
        at_start[0] = Some(Vec::new());
    }
    for h in &handlers {
        if *h < n {
            at_start[*h] = Some(Vec::new());
        }
    }
    let mut queue: Vec<usize> = (0..n).filter(|b| at_start[*b].is_some()).collect();
    while let Some(b) = queue.pop() {
        let Some(facts) = at_start[b].clone() else { continue };
        let (out, tested) = walk(b, facts, &mut Vec::new());
        let mut edges: Vec<(usize, Facts)> = Vec::new();
        match &f.blocks[b].term {
            Terminator::Goto(t) => edges.push((t.0 as usize, out)),
            Terminator::Branch { then, els, .. } => {
                let mut yes = out.clone();
                if let Some(fact) = tested
                    && !yes.contains(&fact)
                {
                    yes.push(fact);
                }
                edges.push((then.0 as usize, yes));
                edges.push((els.0 as usize, out));
            }
            _ => {}
        }
        for (t, facts) in edges {
            if t >= n || handlers.contains(&t) {
                continue;
            }
            let merged = match &at_start[t] {
                None => facts,
                Some(old) => old.iter().filter(|x| facts.contains(x)).copied().collect(),
            };
            if at_start[t].as_ref().is_none_or(|old| old.len() != merged.len()) {
                at_start[t] = Some(merged);
                queue.push(t);
            }
        }
    }
    let mut out = HashSet::default();
    for (b, facts) in at_start.into_iter().enumerate() {
        let Some(facts) = facts else { continue };
        let mut proven = Vec::new();
        walk(b, facts, &mut proven);
        out.extend(proven.into_iter().map(|k| (b, k)));
    }
    out
}
