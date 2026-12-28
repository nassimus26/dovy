// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What letting go of a function value runs (chapter 34.9): a lambda holds
//! what it captured, and gives it back when the last reference to it goes.
//! Its type does not say what that is, `() -> Unit` being the type of many
//! lambdas that have nothing in common, so this follows which lambda a
//! value is: through variables, parameters, results, what other lambdas
//! captured, and the fields of classes. A lambda that went through a
//! collection, or through a call of a function value, is not followed.
//!
//! The compiler written in Dovy has the same
//! (`compiler/src/mir/lambdas.dovy`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::effects::{What, closures, methods};
use crate::letgo::LetGo;
use crate::{Base, Callee, Const, FuncId, LocalId, Operand, Place, Program, RuntimeFn, Rvalue, Stmt};

/// The functions each call of a function runs because it lets go of a
/// lambda, by the block and the statement.
pub(crate) type Ends = Vec<HashMap<(usize, usize), Vec<FuncId>>>;

/// Where the function value at a place comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Origin {
    /// A lambda this function makes.
    Lambda(FuncId),
    /// One that a function it calls made.
    Given(FuncId),
    /// This parameter of this function, at this offset in it.
    Param(FuncId, usize, u32),
    /// What this lambda captured, by its offset in the block.
    Capture(FuncId, u32),
    /// The field of this class at this offset.
    Field(u32, u32),
}

type Origins = BTreeSet<Origin>;

/// What is written to a place.
#[derive(Clone, Copy)]
enum From<'a> {
    Code(FuncId),
    Place(Place),
    /// The result of this function, given these.
    Call(FuncId, &'a [Operand]),
}

/// One write: at which offset, of how many bytes.
type Write<'a> = (u32, u32, From<'a>);

struct Flow<'a> {
    program: &'a Program,
    /// What is written to each local of each function.
    locals: Vec<HashMap<LocalId, Vec<Write<'a>>>>,
    /// And to the block of each lambda, and to the fields of each class,
    /// with the function that does.
    captured: HashMap<FuncId, Vec<(FuncId, Write<'a>)>>,
    fields: HashMap<u32, Vec<(FuncId, Write<'a>)>>,
    /// The functions that let go of what each lambda captured.
    drops: HashMap<FuncId, Vec<FuncId>>,
    /// The calls of each function: who calls, and with what.
    calls: HashMap<FuncId, Vec<(FuncId, &'a [Operand])>>,
    results: HashMap<(FuncId, u32), Origins>,
}

/// What a lambda's block holds.
#[derive(Default)]
struct Block {
    /// At this offset, what may run these when it ends.
    objects: Vec<(u32, Vec<FuncId>)>,
    /// The offsets of the function values.
    values: Vec<u32>,
}

/// What the block of each lambda holds, for those that hold something that
/// may come to one of `closes`, or a function value.
fn blocks(program: &Program, flow: &Flow, closes: &HashSet<FuncId>) -> BTreeMap<FuncId, Block> {
    let mut known: HashMap<FuncId, bool> = HashMap::new();
    let mut runs = |k: u32| -> Vec<FuncId> {
        let all = program.let_go.get(k as usize).into_iter().flatten().copied();
        all.filter(|g| *known.entry(*g).or_insert_with(|| comes_to(program, *g, closes))).collect()
    };
    let mut out: BTreeMap<FuncId, Block> = BTreeMap::new();
    for (lambda, writes) in &flow.captured {
        let mut block = Block::default();
        let drops: BTreeSet<FuncId> = flow.drops.get(lambda).into_iter().flatten().copied().collect();
        for drop in &drops {
            let marks = &program.functions[drop.0 as usize].marks;
            block.objects.extend(marks.releases.iter().map(|(_, at, k)| (*at, runs(*k))));
            block.values.extend(marks.values.iter().map(|(_, at)| at - program.ptr_bytes));
        }
        // The cell of a captured `var` is let go of where it is declared
        // too, and it is known there what it holds.
        for (maker, (at, _, from)) in writes {
            let From::Place(p) = from else { continue };
            if block.objects.iter().any(|(o, _)| o == at) {
                continue;
            }
            let marks = &program.functions[maker.0 as usize].marks;
            for (_, _, k) in marks.releases.iter().filter(|(b, o, _)| *b == p.base && *o == p.offset) {
                block.objects.push((*at, runs(*k)));
            }
        }
        block.objects.retain(|(_, runs)| !runs.is_empty());
        if !block.objects.is_empty() || !block.values.is_empty() {
            out.insert(*lambda, block);
        }
    }
    out
}

/// Whether what `f` lets go of may come to one of `closes`.
fn comes_to(program: &Program, f: FuncId, closes: &HashSet<FuncId>) -> bool {
    let mut seen = HashSet::from([f]);
    let mut todo = vec![f];
    while let Some(g) = todo.pop() {
        if closes.contains(&g) {
            return true;
        }
        let f = &program.functions[g.0 as usize];
        let runs = f.marks.releases.iter().filter_map(|(_, _, k)| program.let_go.get(*k as usize)).flatten().copied();
        // A class known exactly names what lets go of its fields.
        let exact = f.blocks.iter().flat_map(|b| &b.stmts).filter_map(|s| match &s.kind {
            Stmt::Call { callee: Callee::Runtime(RuntimeFn::ReleaseExact), args, .. } => match args.get(3) {
                Some(Operand::Const(Const::FuncAddr(h))) => Some(*h),
                _ => None,
            },
            _ => None,
        });
        todo.extend(runs.chain(exact).filter(|h| seen.insert(*h)));
    }
    false
}

/// The functions a call of `f` through `callee` may run, as far as known.
fn called(program: &Program, f: &crate::Function, callee: &Callee) -> Vec<FuncId> {
    match callee {
        Callee::Func(g) => vec![*g],
        Callee::Indirect(p) => {
            let what = f.marks.known.iter().find(|k| k.base == p.base && k.offset == p.offset).map(|k| &k.what);
            match what {
                Some(What::Trait(_) | What::Class(_)) => methods(program, what, p.offset),
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

impl<'a> Flow<'a> {
    fn new(program: &'a Program) -> Flow<'a> {
        let mut out = Flow {
            program,
            locals: Vec::with_capacity(program.functions.len()),
            captured: HashMap::new(),
            fields: HashMap::new(),
            drops: HashMap::new(),
            calls: HashMap::new(),
            results: HashMap::new(),
        };
        for (i, f) in program.functions.iter().enumerate() {
            let me = FuncId(i as u32);
            let envs: HashMap<LocalId, FuncId> = closures(f).into_iter().map(|(l, env)| (env, l)).collect();
            let mut locals: HashMap<LocalId, Vec<Write>> = HashMap::new();
            for s in f.blocks.iter().flat_map(|b| &b.stmts) {
                if let Stmt::Assign(
                    Place { base: Base::Deref(e), offset: 8, .. },
                    Rvalue::Use(Operand::Const(Const::TypeInfo(i))),
                ) = &s.kind
                    && let Some(lambda) = envs.get(e)
                    && let Some(drop) = program.type_infos[i.0 as usize].drop
                {
                    out.drops.entry(*lambda).or_default().push(drop);
                }
                let (to, from) = match &s.kind {
                    Stmt::Assign(to, Rvalue::Use(Operand::Const(Const::FuncAddr(g)))) => (to, From::Code(*g)),
                    Stmt::Assign(to, Rvalue::Use(Operand::Copy(p))) => (to, From::Place(*p)),
                    Stmt::Copy { dst, src } => (dst, From::Place(*src)),
                    Stmt::Call { dest, callee, args } => {
                        for g in called(program, f, callee) {
                            out.calls.entry(g).or_default().push((me, args));
                        }
                        match (dest, callee) {
                            (Some(to), Callee::Func(g)) => (to, From::Call(*g, args)),
                            _ => continue,
                        }
                    }
                    _ => continue,
                };
                let write = (to.offset, program.size_of(to.ty), from);
                match to.base {
                    Base::Local(l) => locals.entry(l).or_default().push(write),
                    Base::Deref(l) => {
                        if let Some(lambda) = envs.get(&l) {
                            out.captured.entry(*lambda).or_default().push((me, write));
                        } else if let Some(class) = class_at(f, l, to.offset) {
                            out.fields.entry(class).or_default().push((me, write));
                        }
                    }
                }
            }
            out.locals.push(locals);
        }
        out
    }

    /// Where the function value whose code is at `offset` of `base`, in
    /// `f`, comes from. `within` are the functions whose results are being
    /// looked for.
    fn origins(&mut self, f: FuncId, base: Base, offset: u32, within: &mut Vec<FuncId>) -> Origins {
        let mut out = Origins::new();
        let mut seen = HashSet::from([(base, offset)]);
        let mut todo = vec![(base, offset)];
        while let Some((base, offset)) = todo.pop() {
            let func = &self.program.functions[f.0 as usize];
            let l = match base {
                Base::Local(l) => l,
                Base::Deref(l) => {
                    if let Some(class) = class_at(func, l, offset) {
                        out.insert(Origin::Field(class, offset));
                    } else if func.marks.lambda.is_some() && func.params.first() == Some(&l) {
                        // A lambda's first parameter is the block of what
                        // it captured.
                        out.insert(Origin::Capture(f, offset));
                    }
                    continue;
                }
            };
            if let Some(k) = func.params.iter().position(|p| *p == l)
                && !func.by_ref.contains_key(&l)
            {
                out.insert(Origin::Param(f, k, offset));
            }
            let writes = self.locals[f.0 as usize].get(&l).cloned().unwrap_or_default();
            for (at, size, from) in writes {
                if offset < at || offset >= at + size {
                    continue;
                }
                match from {
                    From::Code(g) => {
                        out.insert(Origin::Lambda(g));
                    }
                    From::Place(p) => {
                        let next = (p.base, p.offset + offset - at);
                        if seen.insert(next) {
                            todo.push(next);
                        }
                    }
                    From::Call(g, args) => {
                        for o in self.result(g, offset - at, within) {
                            match o {
                                Origin::Param(h, k, inside) if h == g => {
                                    if let Some(Operand::Copy(p) | Operand::Addr(p)) = args.get(k) {
                                        let next = (p.base, p.offset + inside);
                                        if seen.insert(next) {
                                            todo.push(next);
                                        }
                                    }
                                }
                                Origin::Lambda(l) => {
                                    out.insert(Origin::Given(l));
                                }
                                _ => {
                                    out.insert(o);
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// Where the function value at `offset` of what `g` returns comes from.
    fn result(&mut self, g: FuncId, offset: u32, within: &mut Vec<FuncId>) -> Origins {
        if let Some(known) = self.results.get(&(g, offset)) {
            return known.clone();
        }
        let Some(ret) = self.program.functions[g.0 as usize].ret_local.filter(|_| !within.contains(&g)) else {
            return Origins::new();
        };
        within.push(g);
        let out = self.origins(g, Base::Local(ret), offset, within);
        within.pop();
        // Within another, what that one gives is not all here yet.
        if within.is_empty() {
            self.results.insert((g, offset), out.clone());
        }
        out
    }

    /// The lambdas what comes from there may be, whoever calls.
    fn lambdas(&mut self, from: Origin) -> BTreeSet<FuncId> {
        let mut out = BTreeSet::new();
        let mut seen = HashSet::from([from]);
        let mut todo = vec![from];
        while let Some(o) = todo.pop() {
            let mut next = Origins::new();
            let (writes, offset) = match o {
                Origin::Lambda(l) | Origin::Given(l) => {
                    out.insert(l);
                    continue;
                }
                Origin::Param(f, k, offset) => {
                    for (caller, args) in self.calls.get(&f).cloned().unwrap_or_default() {
                        if let Some(Operand::Copy(p) | Operand::Addr(p)) = args.get(k) {
                            next.extend(self.origins(caller, p.base, p.offset + offset, &mut Vec::new()));
                        }
                    }
                    (Vec::new(), 0)
                }
                Origin::Capture(l, offset) => (self.captured.get(&l).cloned().unwrap_or_default(), offset),
                Origin::Field(class, offset) => (self.fields.get(&class).cloned().unwrap_or_default(), offset),
            };
            for (f, (at, size, from)) in writes {
                if offset < at || offset >= at + size {
                    continue;
                }
                match from {
                    From::Code(g) => {
                        next.insert(Origin::Lambda(g));
                    }
                    From::Place(p) => next.extend(self.origins(f, p.base, p.offset + offset - at, &mut Vec::new())),
                    // A result is a local's first.
                    From::Call(..) => {}
                }
            }
            todo.extend(next.into_iter().filter(|o| seen.insert(*o)));
        }
        out
    }
}

/// The class whose field `offset` of what `l` points to is in.
fn class_at(f: &crate::Function, l: LocalId, offset: u32) -> Option<u32> {
    let all = f.marks.objects.iter().filter(|(o, at, _)| *o == l && *at <= offset);
    all.max_by_key(|(_, at, _)| *at).map(|(_, _, class)| *class)
}

/// What the program runs as it lets go of its lambdas.
pub(crate) fn ends(program: &Program, last: &LetGo) -> Ends {
    let closes: HashSet<FuncId> = program.type_infos.iter().filter_map(|t| t.close).collect();
    if closes.is_empty() {
        return Vec::new();
    }
    let mut flow = Flow::new(program);
    let blocks = blocks(program, &flow, &closes);
    if blocks.values().all(|b| b.objects.is_empty()) {
        return Vec::new();
    }
    // What each lambda lets go of, with the lambdas it captured.
    let mut holds: BTreeMap<FuncId, BTreeSet<FuncId>> = BTreeMap::new();
    let mut inner: Vec<(FuncId, FuncId)> = Vec::new();
    for (l, block) in &blocks {
        holds.insert(*l, block.objects.iter().flat_map(|(_, runs)| runs).copied().collect());
        for at in &block.values {
            inner.extend(flow.lambdas(Origin::Capture(*l, *at)).into_iter().map(|m| (*l, m)));
        }
    }
    loop {
        let mut changed = false;
        for (l, m) in &inner {
            let more = holds.get(m).cloned().unwrap_or_default();
            let mine = holds.entry(*l).or_default();
            let before = mine.len();
            mine.extend(more);
            changed |= mine.len() != before;
        }
        if !changed {
            break;
        }
    }
    // In the function that makes it, what it holds and something else holds
    // too does not end with it.
    let own = |flow: &mut Flow, f: FuncId, l: FuncId| -> BTreeSet<FuncId> {
        let mut out = BTreeSet::new();
        let Some(block) = blocks.get(&l) else { return out };
        let writes = flow.captured.get(&l).cloned().unwrap_or_default();
        let ends = |at: u32| {
            writes.iter().any(|(maker, (start, size, from))| {
                *maker == f
                    && (*start..start + size).contains(&at)
                    && !matches!(from, From::Place(p)
                        if last.borrowed(f, &Place { offset: p.offset + at - start, ..*p }))
            })
        };
        for (_, runs) in block.objects.iter().filter(|(at, _)| ends(*at)) {
            out.extend(runs);
        }
        for at in block.values.iter().filter(|at| ends(**at + program.ptr_bytes)) {
            for m in flow.lambdas(Origin::Capture(l, *at)) {
                out.extend(holds.get(&m).into_iter().flatten());
            }
        }
        out
    };
    let word = program.ptr_bytes;
    let mut out: Ends = vec![HashMap::new(); program.functions.len()];
    // The parameters each function lets go of, by the offset of the value.
    let mut given: Vec<BTreeSet<(usize, u32)>> = vec![BTreeSet::new(); program.functions.len()];
    let mut add = |flow: &mut Flow, given: &mut Vec<BTreeSet<(usize, u32)>>, f: FuncId, at, base, offset| {
        for o in flow.origins(f, base, offset, &mut Vec::new()) {
            if let Origin::Param(_, k, inside) = o {
                given[f.0 as usize].insert((k, inside));
                continue;
            }
            let runs: BTreeSet<FuncId> = match o {
                Origin::Lambda(l) => own(flow, f, l),
                _ => flow.lambdas(o).iter().filter_map(|l| holds.get(l)).flatten().copied().collect(),
            };
            for g in runs {
                let all: &mut Vec<FuncId> = out[f.0 as usize].entry(at).or_default();
                if !all.contains(&g) {
                    all.push(g);
                }
            }
        }
    };
    for (i, f) in program.functions.iter().enumerate() {
        let me = FuncId(i as u32);
        for (b, block) in f.blocks.iter().enumerate() {
            for (k, s) in block.stmts.iter().enumerate() {
                if let Stmt::Call { callee: Callee::Runtime(RuntimeFn::Release | RuntimeFn::ReleaseInto), args, .. } =
                    &s.kind
                    && let Some(Operand::Copy(p)) = args.first()
                    && f.marks.values.contains(&(p.base, p.offset))
                    && last.may_end(me, (b, k), p)
                {
                    add(&mut flow, &mut given, me, (b, k), p.base, p.offset - word);
                }
            }
        }
    }
    // Who gives a function what that one lets go of.
    loop {
        let before: usize = given.iter().map(BTreeSet::len).sum();
        for (i, f) in program.functions.iter().enumerate() {
            let me = FuncId(i as u32);
            for (b, block) in f.blocks.iter().enumerate() {
                for (k, s) in block.stmts.iter().enumerate() {
                    let Stmt::Call { callee, args, .. } = &s.kind else { continue };
                    for g in called(program, f, callee) {
                        for (n, inside) in given[g.0 as usize].clone() {
                            let Some(Operand::Copy(p) | Operand::Addr(p)) = args.get(n) else { continue };
                            let block = Place { offset: p.offset + inside + word, ..*p };
                            if last.may_end(me, (b, k), &block) {
                                add(&mut flow, &mut given, me, (b, k), p.base, p.offset + inside);
                            }
                        }
                    }
                }
            }
        }
        if given.iter().map(BTreeSet::len).sum::<usize>() == before {
            return out;
        }
    }
}
