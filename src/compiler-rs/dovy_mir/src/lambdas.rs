// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What letting go of a function value runs (chapter 34.9): a lambda holds
//! what it captured, and gives it back when the last reference to it goes.
//! Its type does not say what that is, `() -> Unit` being the type of many
//! lambdas that have nothing in common, so this follows which lambda a
//! value is: through variables, parameters, results, what other lambdas
//! captured, the fields of classes, and collections. One in a collection
//! may be any that was put in it: which one is not told apart, but which
//! collection is.
//!
//! The compiler written in Dovy has the same
//! (`src/compiler/src/mir/lambdas.dovy`).

use std::collections::{BTreeMap, BTreeSet};

use crate::effects::{What, closures, methods};
use crate::fast::{HashMap, HashSet};
use crate::letgo::LetGo;
use crate::{Base, Callee, Const, FuncId, LocalId, Operand, Place, Program, RuntimeFn, Rvalue, Stmt};

/// The functions each call of a function runs because it lets go of a
/// lambda, by the block and the statement.
pub(crate) type Ends = Vec<HashMap<(usize, usize), Vec<FuncId>>>;

/// [`Ends`], and what a function that promises something runs as it lets go
/// of a lambda that a caller gave it. That is the caller's too, by what it
/// gives, so it counts only for what the function itself promises.
#[derive(Default)]
pub(crate) struct Found {
    pub(crate) all: Ends,
    pub(crate) promised: Ends,
}

/// What a function lets go of that it was given: the parameter, and the
/// offset and the length there.
type Given = (usize, u32, u32);

/// Where the function value at a place comes from. With a length, every
/// function value in that many bytes there, and in the blocks they point
/// to: those of a collection or of a captured `var`, not of an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Origin {
    /// A lambda this function makes.
    Lambda(FuncId),
    /// One that a function it calls made.
    Given(FuncId),
    /// This parameter of this function, at this offset in it.
    Param(FuncId, usize, u32, u32),
    /// What this lambda captured, by its offset in the block.
    Capture(FuncId, u32, u32),
    /// The field of this class at this offset.
    Field(u32, u32, u32),
    /// What this call of a function value gives back, at this offset.
    Made(u32, u32, u32),
}

/// A place, and the length of what is asked about there.
type Slot = (Base, u32, u32);

type Origins = BTreeSet<Origin>;

/// What is written to a place.
#[derive(Clone, Copy)]
enum From<'a> {
    Code(FuncId),
    Place(Place),
    /// The result of this function, given these.
    Call(FuncId, &'a [Operand]),
    /// The result of this call of a function value.
    Made(u32),
    /// An address in the block this one points to.
    Inside(Place),
}

/// One write: at which offset, of how many bytes.
type Write<'a> = (u32, u32, From<'a>);

/// What is put in a block: a value written there, or what a function puts
/// in the block it is given the place of, by its parameter.
#[derive(Clone, Copy)]
enum Put<'a> {
    Write(u32, From<'a>),
    By(FuncId, usize, &'a [Operand]),
    /// What this lambda puts in the block it captured at this offset.
    Captured(FuncId, u32),
}

/// What a function puts in one block, and where it has that block from:
/// its own locals, and what it was given.
#[derive(Clone)]
struct Store<'a> {
    slots: Vec<(LocalId, u32, u32)>,
    given: Origins,
    put: Put<'a>,
}

/// What is asked of a function.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Ask {
    /// What is in this place.
    At(FuncId, Slot),
    /// What it returns, at this offset.
    Result(FuncId, u32, u32),
    /// What it puts in the block of this parameter.
    Stored(FuncId, usize),
    /// What this lambda puts in the block it captured at this offset.
    Captured(FuncId, u32),
}

struct Flow<'a> {
    program: &'a Program,
    /// What is written to each local of each function, in the order of the
    /// locals.
    locals: Vec<Vec<(LocalId, Write<'a>)>>,
    /// And to the block of each lambda, and to the fields of each class,
    /// with the function that does.
    captured: HashMap<FuncId, Vec<(FuncId, Write<'a>)>>,
    fields: HashMap<u32, Vec<(FuncId, Write<'a>)>>,
    /// The functions that let go of what each lambda captured.
    drops: HashMap<FuncId, Vec<FuncId>>,
    /// The calls of each function: who calls, and with what.
    calls: HashMap<FuncId, Vec<(FuncId, &'a [Operand])>>,
    /// The answers, and those that may still grow: functions that call
    /// each other are asked again until nothing changes.
    known: HashMap<Ask, Origins>,
    open: Vec<Ask>,
    /// The lambdas each origin may be.
    reached: HashMap<Origin, BTreeSet<FuncId>>,
    /// The local that points to the block of each lambda a function makes.
    envs: Vec<HashMap<LocalId, FuncId>>,
    /// The calls of function values, and which of them call one of each
    /// type ([`crate::effects::Marks::lambda`]), or of one not known.
    by_type: HashMap<Option<u32>, Vec<u32>>,
    sites: Vec<(FuncId, Place, &'a [Operand])>,
    /// What each function puts in blocks, once asked for.
    stores: HashMap<FuncId, std::rc::Rc<Vec<Store<'a>>>>,
    /// The functions that read or write the fields of each class.
    users: HashMap<u32, Vec<FuncId>>,
}

/// What a lambda's block holds.
#[derive(Default)]
struct Block {
    /// At this offset, what may run these when it ends.
    objects: Vec<(u32, Vec<FuncId>)>,
    /// The offsets of the function values, and of what may hold some, with
    /// the length of that.
    values: Vec<(u32, u32)>,
}

/// What the block of each lambda holds, for those that hold something that
/// may come to one of `closes`, or a function value.
fn blocks(program: &Program, flow: &Flow, closes: &HashSet<FuncId>) -> BTreeMap<FuncId, Block> {
    let mut known: HashMap<FuncId, bool> = HashMap::default();
    let mut runs = |k: u32| -> Vec<FuncId> {
        let all = program.let_go.get(k as usize).into_iter().flatten().copied();
        all.filter(|g| *known.entry(*g).or_insert_with(|| comes_to(program, *g, closes))).collect()
    };
    let mut has: HashMap<FuncId, bool> = HashMap::default();
    let mut holds = |k: u32| {
        let all = program.let_go.get(k as usize).into_iter().flatten();
        all.fold(false, |any, g| any | *has.entry(*g).or_insert_with(|| has_values(program, *g)))
    };
    let word = program.ptr_bytes;
    let mut out: BTreeMap<FuncId, Block> = BTreeMap::new();
    for (lambda, writes) in &flow.captured {
        let mut block = Block::default();
        let drops: BTreeSet<FuncId> = flow.drops.get(lambda).into_iter().flatten().copied().collect();
        for drop in &drops {
            let marks = &program.functions[drop.0 as usize].marks;
            block.objects.extend(marks.releases.iter().map(|(_, at, k)| (*at, runs(*k))));
            block.values.extend(marks.values.iter().map(|(_, at)| (at - word, 0)));
            block.values.extend(marks.releases.iter().filter(|(_, _, k)| holds(*k)).map(|(_, at, _)| (*at, word)));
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
                if holds(*k) && !block.values.contains(&(*at, word)) {
                    block.values.push((*at, word));
                }
            }
        }
        block.objects.retain(|(_, runs)| !runs.is_empty());
        if !block.objects.is_empty() || !block.values.is_empty() {
            out.insert(*lambda, block);
        }
    }
    out
}

/// Whether `f`, or what it lets go of, lets go of a function value.
fn has_values(program: &Program, f: FuncId) -> bool {
    let mut seen = HashSet::from_iter([f]);
    let mut todo = vec![f];
    while let Some(g) = todo.pop() {
        let marks = &program.functions[g.0 as usize].marks;
        if !marks.values.is_empty() {
            return true;
        }
        let runs = marks.releases.iter().filter_map(|(_, _, k)| program.let_go.get(*k as usize)).flatten().copied();
        todo.extend(runs.filter(|h| seen.insert(*h)));
    }
    false
}

/// Whether what `f` lets go of may come to one of `closes`.
fn comes_to(program: &Program, f: FuncId, closes: &HashSet<FuncId>) -> bool {
    let mut seen = HashSet::from_iter([f]);
    let mut todo = vec![f];
    while let Some(g) = todo.pop() {
        if closes.contains(&g) {
            return true;
        }
        let f = &program.functions[g.0 as usize];
        let runs = f.marks.releases.iter().filter_map(|(_, _, k)| program.let_go.get(*k as usize)).flatten().copied();
        // A class known exactly names what lets go of its fields.
        let exact = f.blocks.iter().flat_map(|b| &b.stmts).filter_map(|s| match &s.kind {
            // But for one the marks know: `runs` has what it runs.
            Stmt::Call { callee: Callee::Runtime(RuntimeFn::ReleaseExact), args, .. }
                if !matches!(args.first(), Some(Operand::Copy(p)) if f.marks.releases.iter().any(|(at, o, _)| *at == p.base && *o == p.offset)) =>
            {
                match args.get(3) {
                    Some(Operand::Const(Const::FuncAddr(h))) => Some(*h),
                    _ => None,
                }
            }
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
            captured: HashMap::default(),
            fields: HashMap::default(),
            drops: HashMap::default(),
            calls: HashMap::default(),
            known: HashMap::default(),
            open: Vec::new(),
            reached: HashMap::default(),
            envs: Vec::with_capacity(program.functions.len()),
            by_type: HashMap::default(),
            sites: Vec::new(),
            stores: HashMap::default(),
            users: HashMap::default(),
        };
        for (i, f) in program.functions.iter().enumerate() {
            let me = FuncId(i as u32);
            let envs: HashMap<LocalId, FuncId> = closures(f).into_iter().map(|(l, env)| (env, l)).collect();
            let mut locals: Vec<(LocalId, Write)> = Vec::new();
            for (_, _, class) in &f.marks.objects {
                let users = out.users.entry(*class).or_default();
                if users.last() != Some(&me) {
                    users.push(me);
                }
            }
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
                    Stmt::Assign(
                        to,
                        Rvalue::Offset(Operand::Copy(p), ..) | Rvalue::Bin(crate::BinOp::Add, _, Operand::Copy(p), ..),
                    ) if to.ty == crate::MTy::Ptr => (to, From::Inside(*p)),
                    Stmt::Call { dest, callee, args } => {
                        let all = called(program, f, callee);
                        for g in &all {
                            out.calls.entry(*g).or_default().push((me, args));
                        }
                        if let (Callee::Indirect(p), true) = (callee, all.is_empty()) {
                            let what = f.marks.known.iter().find(|k| k.base == p.base && k.offset == p.offset);
                            let ty = what.and_then(|k| if let What::Value(_, ty) = k.what { ty } else { None });
                            out.by_type.entry(ty).or_default().push(out.sites.len() as u32);
                            out.sites.push((me, *p, args));
                        }
                        // A result is a local's first.
                        let Some(to) = dest else { continue };
                        if let (Base::Local(l), [first, more @ ..]) = (to.base, &all[..]) {
                            let size = program.size_of(to.ty);
                            let more = more.iter().map(|g| (l, (to.offset, size, From::Call(*g, args))));
                            locals.extend(more);
                            (to, From::Call(*first, args))
                        } else if let Callee::Indirect(_) = callee {
                            (to, From::Made(out.sites.len() as u32 - 1))
                        } else {
                            continue;
                        }
                    }
                    _ => continue,
                };
                let write = (to.offset, program.size_of(to.ty), from);
                match to.base {
                    Base::Local(l) => locals.push((l, write)),
                    Base::Deref(l) => {
                        if let Some(lambda) = envs.get(&l) {
                            out.captured.entry(*lambda).or_default().push((me, write));
                        } else if let Some(class) = class_at(f, l, to.offset) {
                            out.fields.entry(class).or_default().push((me, write));
                        }
                    }
                }
            }
            // Those to one local stay in their order.
            locals.sort_by_key(|(l, _)| *l);
            out.locals.push(locals);
            out.envs.push(envs);
        }
        out
    }

    /// Where what is written to `l` is in [`Flow::locals`].
    fn writes(&self, f: FuncId, l: LocalId) -> std::ops::Range<usize> {
        let all = &self.locals[f.0 as usize];
        let start = all.partition_point(|w| w.0 < l);
        start..start + all[start..].iter().take_while(|w| w.0 == l).count()
    }

    /// Where a function has the block of `l` from, other than from an
    /// object: what it was given, or a local, which is to be looked at.
    fn behind(&self, f: FuncId, l: LocalId, offset: u32, len: u32) -> Result<Slot, Option<Origin>> {
        let func = &self.program.functions[f.0 as usize];
        if let Some(class) = class_at(func, l, offset) {
            Err(Some(Origin::Field(class, offset, len)))
        } else if func.marks.lambda.is_some() && func.params.first() == Some(&l) {
            // A lambda's first parameter is the block of what it captured.
            Err(Some(Origin::Capture(f, offset, len)))
        } else if self.envs[f.0 as usize].contains_key(&l) {
            Err(None)
        } else {
            Ok((Base::Local(l), 0, self.program.ptr_bytes))
        }
    }

    /// What the caller gave, with `args`, for what is at `offset` of the
    /// parameter `k` of `g`.
    fn argument(&self, g: FuncId, k: usize, offset: u32, len: u32, args: &[Operand]) -> Option<Slot> {
        let func = &self.program.functions[g.0 as usize];
        match args.get(k)? {
            // The place itself is given, and all of it may be meant.
            Operand::Addr(p) if len > 0 && func.by_ref.contains_key(func.params.get(k)?) => {
                Some((p.base, p.offset, self.program.size_of(p.ty)))
            }
            Operand::Copy(p) | Operand::Addr(p) => Some((p.base, p.offset + offset, len)),
            Operand::Const(_) => None,
        }
    }

    /// Where the function value whose code is at `offset` of `base`, in
    /// `f`, comes from, or with a length those that are there.
    fn origins(&mut self, f: FuncId, from: Slot) -> Origins {
        self.ask(Ask::At(f, from))
    }

    fn ask(&mut self, ask: Ask) -> Origins {
        if let Some(known) = self.known.get(&ask) {
            return known.clone();
        }
        let first = self.open.is_empty();
        self.open.push(ask);
        self.known.insert(ask, Origins::new());
        let mut out = self.answer(ask);
        self.known.insert(ask, out.clone());
        if first {
            loop {
                let mut changed = false;
                let mut i = 0;
                while i < self.open.len() {
                    let ask = self.open[i];
                    let now = self.answer(ask);
                    if now.len() > self.known[&ask].len() {
                        self.known.insert(ask, now);
                        changed = true;
                    }
                    i += 1;
                }
                if !changed {
                    break;
                }
            }
            self.open.clear();
            out = self.known[&ask].clone();
        }
        out
    }

    fn answer(&mut self, ask: Ask) -> Origins {
        match ask {
            Ask::At(f, from) => self.look(f, from),
            Ask::Result(g, offset, len) => match self.program.functions[g.0 as usize].ret_local {
                Some(ret) => self.look(g, (Base::Local(ret), offset, len)),
                None => Origins::new(),
            },
            Ask::Stored(g, k) => {
                let own = |o: &Origin| matches!(o, Origin::Param(h, n, ..) if *h == g && *n == k);
                let mut out = Origins::new();
                for store in self.stores(g).iter() {
                    if store.given.iter().any(own) {
                        out.extend(self.put_from(g, store.put));
                    }
                }
                // What was there before is there already.
                out.retain(|o| !own(o));
                out
            }
            Ask::Captured(l, at) => {
                let end = at + self.program.ptr_bytes;
                let same = |o: &Origin| matches!(o, Origin::Capture(_, o, len) if *o < end && at < o + len);
                let mut out = Origins::new();
                for store in self.stores(l).iter() {
                    if store.given.iter().any(same) {
                        out.extend(self.put_from(l, store.put));
                    }
                }
                out
            }
        }
    }

    fn look(&mut self, f: FuncId, from: Slot) -> Origins {
        let mut out = Origins::new();
        let mut seen = HashSet::from_iter([from]);
        let mut todo = vec![from];
        while let Some((base, offset, len)) = todo.pop() {
            let l = match base {
                Base::Local(l) => l,
                Base::Deref(l) => {
                    match self.behind(f, l, offset, len) {
                        Ok(next) => {
                            if seen.insert(next) {
                                todo.push(next);
                            }
                        }
                        Err(origin) => out.extend(origin),
                    }
                    continue;
                }
            };
            let func = &self.program.functions[f.0 as usize];
            if let Some(k) = func.params.iter().position(|p| *p == l)
                && (len > 0 || !func.by_ref.contains_key(&l))
            {
                out.insert(Origin::Param(f, k, offset, len));
            }
            let end = offset + len.max(1);
            let mut next: Vec<Slot> = Vec::new();
            for w in self.writes(f, l) {
                let (at, size, from) = self.locals[f.0 as usize][w].1;
                if end <= at || offset >= at + size {
                    continue;
                }
                let (start, stop) = (offset.max(at), end.min(at + size));
                let part = if len == 0 { 0 } else { stop - start };
                self.read(from, start - at, part, &mut next, &mut out);
            }
            if len > 0 {
                for store in self.stores(f).iter() {
                    if store.slots.iter().any(|(m, at, size)| *m == l && offset < at + size && *at < end) {
                        self.put(store.put, &mut next, &mut out);
                    }
                }
            }
            todo.extend(next.into_iter().filter(|n| seen.insert(*n)));
        }
        out
    }

    /// What `from`, written in `f`, has at `offset`: more places to look
    /// at, or where it comes from.
    #[allow(clippy::too_many_arguments)]
    fn read(&mut self, from: From<'a>, offset: u32, len: u32, next: &mut Vec<Slot>, out: &mut Origins) {
        match from {
            From::Code(g) => {
                out.insert(Origin::Lambda(g));
            }
            From::Place(p) => next.push((p.base, p.offset + offset, len)),
            From::Inside(p) if len > 0 => next.push((p.base, p.offset, self.program.ptr_bytes)),
            From::Inside(_) => {}
            From::Made(n) => {
                out.insert(Origin::Made(n, offset, len));
            }
            From::Call(g, args) => {
                let all = self.ask(Ask::Result(g, offset, len));
                self.translate(g, args, all, next, out);
            }
        }
    }

    /// What `g` says of its parameters, for a call in `f` with `args`.
    fn translate(&self, g: FuncId, args: &[Operand], all: Origins, next: &mut Vec<Slot>, out: &mut Origins) {
        for o in all {
            match o {
                Origin::Param(h, k, at, len) if h == g => next.extend(self.argument(g, k, at, len, args)),
                Origin::Lambda(l) => {
                    out.insert(Origin::Given(l));
                }
                _ => {
                    out.insert(o);
                }
            }
        }
    }

    /// The same for what is put in a block.
    fn put(&mut self, put: Put<'a>, next: &mut Vec<Slot>, out: &mut Origins) {
        match put {
            Put::Write(size, from) => self.read(from, 0, size, next, out),
            Put::By(g, k, args) => {
                let all = self.ask(Ask::Stored(g, k));
                self.translate(g, args, all, next, out);
            }
            Put::Captured(l, at) => out.extend(self.ask(Ask::Captured(l, at))),
        }
    }

    /// Where what `f` puts in a block comes from.
    fn put_from(&mut self, f: FuncId, put: Put<'a>) -> Origins {
        let (mut next, mut out) = (Vec::new(), Origins::new());
        self.put(put, &mut next, &mut out);
        for slot in next {
            out.extend(self.origins(f, slot));
        }
        out
    }

    /// What `f` puts in blocks other than those of its objects and lambdas.
    fn stores(&mut self, f: FuncId) -> std::rc::Rc<Vec<Store<'a>>> {
        if let Some(known) = self.stores.get(&f) {
            return known.clone();
        }
        let program = self.program;
        let func = &program.functions[f.0 as usize];
        let mut out: Vec<Store> = Vec::new();
        let envs: HashMap<LocalId, FuncId> = closures(func).into_iter().map(|(l, env)| (env, l)).collect();
        for s in func.blocks.iter().flat_map(|b| &b.stmts) {
            let (to, from) = match &s.kind {
                Stmt::Assign(to, Rvalue::Use(Operand::Const(Const::FuncAddr(g)))) => (to, From::Code(*g)),
                Stmt::Assign(to, Rvalue::Use(Operand::Copy(p))) => (to, From::Place(*p)),
                Stmt::Copy { dst, src } => (dst, From::Place(*src)),
                Stmt::Call { callee: Callee::Runtime(RuntimeFn::CopyBytes), args, .. } => {
                    if let [Operand::Copy(to), Operand::Copy(from), ..] = &args[..] {
                        self.store(f, *to, Put::Write(program.ptr_bytes, From::Place(*from)), &mut out);
                    }
                    continue;
                }
                Stmt::Call { dest, callee, args } => {
                    for g in called(program, func, callee) {
                        let target = &program.functions[g.0 as usize];
                        for (k, arg) in args.iter().enumerate() {
                            if let Operand::Addr(p) = arg
                                && target.params.get(k).is_some_and(|l| target.by_ref.contains_key(l))
                            {
                                self.store(f, *p, Put::By(g, k, args), &mut out);
                            }
                        }
                    }
                    match (dest, callee) {
                        (Some(to), Callee::Func(g)) => (to, From::Call(*g, args)),
                        _ => continue,
                    }
                }
                _ => continue,
            };
            let Base::Deref(l) = to.base else { continue };
            if let Some(lambda) = envs.get(&l) {
                if let From::Place(p) = from
                    && to.ty == crate::MTy::Ptr
                {
                    self.store(f, p, Put::Captured(*lambda, to.offset), &mut out);
                }
            } else {
                self.store(f, *to, Put::Write(program.size_of(to.ty), from), &mut out);
            }
        }
        let out = std::rc::Rc::new(out);
        self.stores.insert(f, out.clone());
        out
    }

    /// Notes what is put at `to`, unless that is a field written as such.
    fn store(&self, f: FuncId, to: Place, put: Put<'a>, out: &mut Vec<Store<'a>>) {
        let first = (to.base, to.offset, self.program.size_of(to.ty));
        let mut store = Store { slots: Vec::new(), given: Origins::new(), put };
        let mut seen = HashSet::from_iter([first]);
        let mut todo = vec![first];
        while let Some((base, offset, len)) = todo.pop() {
            let l = match base {
                Base::Local(l) => l,
                Base::Deref(l) => {
                    match self.behind(f, l, offset, len) {
                        Ok(next) => todo.extend(Some(next).filter(|n| seen.insert(*n))),
                        Err(origin) => store.given.extend(origin),
                    }
                    continue;
                }
            };
            store.slots.push((l, offset, len));
            if let Some(k) = self.program.functions[f.0 as usize].params.iter().position(|p| *p == l) {
                store.given.insert(Origin::Param(f, k, offset, len));
            }
            for (_, (at, size, from)) in &self.locals[f.0 as usize][self.writes(f, l)] {
                let (From::Place(p) | From::Inside(p)) = from else { continue };
                if offset + len <= *at || offset >= at + size {
                    continue;
                }
                let inside = if let From::Inside(_) = from { 0 } else { offset.max(*at) - at };
                let next = (p.base, p.offset + inside, len.min(*size));
                if seen.insert(next) {
                    todo.push(next);
                }
            }
        }
        out.push(store);
    }

    /// The lambdas what comes from there may be, whoever calls.
    fn lambdas(&mut self, from: Origin) -> BTreeSet<FuncId> {
        if let Some(known) = self.reached.get(&from) {
            return known.clone();
        }
        let mut all = vec![from];
        let mut ids = HashMap::from_iter([(from, 0)]);
        // The lambdas of each, and those whose lambdas are also theirs.
        let mut sets: Vec<BTreeSet<FuncId>> = Vec::new();
        let mut into: Vec<BTreeSet<usize>> = vec![BTreeSet::new()];
        // The calls of a function value that each depends on, with one place
        // the function value comes from.
        let mut calls: Vec<(usize, usize, u32)> = Vec::new();
        let mut asked: HashSet<(usize, FuncId, u32)> = HashSet::default();
        let mut node = |o: Origin, all: &mut Vec<Origin>, into: &mut Vec<BTreeSet<usize>>| {
            *ids.entry(o).or_insert_with(|| {
                all.push(o);
                into.push(BTreeSet::new());
                all.len() - 1
            })
        };
        loop {
            let mut todo: Vec<usize> = Vec::new();
            while sets.len() < all.len() {
                let (n, o) = (sets.len(), all[sets.len()]);
                let known = self.reached.get(&o).cloned();
                todo.push(n);
                match o {
                    Origin::Lambda(l) | Origin::Given(l) => sets.push(BTreeSet::from([l])),
                    _ if known.is_some() => sets.push(known.unwrap_or_default()),
                    Origin::Made(site, ..) => {
                        sets.push(BTreeSet::new());
                        let (f, p, _) = self.sites[site as usize];
                        for o in self.origins(f, (p.base, p.offset, 0)) {
                            calls.push((n, node(o, &mut all, &mut into), site));
                        }
                    }
                    _ => {
                        sets.push(BTreeSet::new());
                        // Any call of its type may call a lambda.
                        if let Origin::Param(l, ..) = o
                            && let ty @ Some(_) = self.program.functions[l.0 as usize].marks.lambda
                        {
                            for site in [ty, None]
                                .iter()
                                .filter_map(|t| self.by_type.get(t))
                                .flatten()
                                .copied()
                                .collect::<Vec<_>>()
                            {
                                let (f, p, _) = self.sites[site as usize];
                                for o in self.origins(f, (p.base, p.offset, 0)) {
                                    calls.push((n, node(o, &mut all, &mut into), site));
                                }
                            }
                        }
                        for o in self.before(o) {
                            let k = node(o, &mut all, &mut into);
                            into[k].insert(n);
                            todo.push(k);
                        }
                    }
                }
            }
            todo.extend(0..all.len());
            while let Some(n) = todo.pop() {
                if n >= sets.len() || sets[n].is_empty() {
                    continue;
                }
                for k in into[n].clone() {
                    let had = sets[k].len();
                    let more = sets[n].clone();
                    sets[k].extend(more);
                    if sets[k].len() > had {
                        todo.push(k);
                    }
                }
            }
            // What the lambdas found so far give back, or are given.
            let mut found = false;
            for (n, from, site) in calls.clone() {
                for l in sets[from].clone() {
                    if !asked.insert((n, l, site)) {
                        continue;
                    }
                    let more = match all[n] {
                        Origin::Made(_, offset, len) => self.gives(l, site, offset, len),
                        Origin::Param(m, k, offset, len) if m == l => {
                            let (f, _, args) = self.sites[site as usize];
                            let slot = self.argument(l, k, offset, len, args);
                            slot.map(|slot| self.origins(f, slot)).unwrap_or_default()
                        }
                        _ => continue,
                    };
                    for o in more {
                        let k = node(o, &mut all, &mut into);
                        found |= into[k].insert(n);
                    }
                }
            }
            if !found {
                break;
            }
        }
        let out = sets[0].clone();
        self.reached.extend(all.into_iter().zip(sets));
        out
    }

    /// Where what the lambda `l` gives back comes from, called at `site`.
    fn gives(&mut self, l: FuncId, site: u32, offset: u32, len: u32) -> Origins {
        let (f, _, args) = self.sites[site as usize];
        let all = self.ask(Ask::Result(l, offset, len));
        let (mut next, mut out) = (Vec::new(), Origins::new());
        self.translate(l, args, all, &mut next, &mut out);
        for slot in next {
            out.extend(self.origins(f, slot));
        }
        out
    }

    /// Where what comes from there comes from in turn: what the callers
    /// give, or what is written in the block or the field.
    fn before(&mut self, o: Origin) -> Origins {
        let mut next = Origins::new();
        let (writes, users, offset, len) = match o {
            Origin::Lambda(_) | Origin::Given(_) | Origin::Made(..) => return next,
            Origin::Param(f, k, offset, len) => {
                for (caller, args) in self.calls.get(&f).cloned().unwrap_or_default() {
                    if let Some(slot) = self.argument(f, k, offset, len, args) {
                        next.extend(self.origins(caller, slot));
                    }
                }
                (Vec::new(), Vec::new(), 0, 0)
            }
            Origin::Capture(l, offset, len) => {
                (self.captured.get(&l).cloned().unwrap_or_default(), vec![l], offset, len)
            }
            Origin::Field(class, offset, len) => (
                self.fields.get(&class).cloned().unwrap_or_default(),
                self.users.get(&class).cloned().unwrap_or_default(),
                offset,
                len,
            ),
        };
        let end = offset + len.max(1);
        for (f, (at, size, from)) in writes {
            if end <= at || offset >= at + size {
                continue;
            }
            let start = offset.max(at);
            let part = if len == 0 { 0 } else { end.min(at + size) - start };
            match from {
                From::Code(g) => {
                    next.insert(Origin::Lambda(g));
                }
                From::Place(p) => {
                    next.extend(self.origins(f, (p.base, p.offset + start - at, part)));
                }
                // A result is a local's first.
                From::Call(..) | From::Made(_) | From::Inside(_) => {}
            }
        }
        // And what is put in the block it points to.
        if len > 0 {
            let same = |g: &Origin| match (g, &o) {
                (Origin::Field(a, at, size), Origin::Field(b, ..)) if a == b => offset < at + size && *at < end,
                (Origin::Capture(a, at, size), Origin::Capture(b, ..)) if a == b => offset < at + size && *at < end,
                _ => false,
            };
            for f in users {
                for store in self.stores(f).iter() {
                    if store.given.iter().any(same) {
                        next.extend(self.put_from(f, store.put));
                    }
                }
            }
        }
        next
    }
}

/// The class whose field `offset` of what `l` points to is in.
fn class_at(f: &crate::Function, l: LocalId, offset: u32) -> Option<u32> {
    let all = f.marks.objects.iter().filter(|(o, at, _)| *o == l && *at <= offset);
    all.max_by_key(|(_, at, _)| *at).map(|(_, _, class)| *class)
}

/// What the program runs as it lets go of its lambdas.
pub(crate) fn ends(program: &Program, last: &LetGo) -> Found {
    let closes: HashSet<FuncId> = program.type_infos.iter().filter_map(|t| t.close).collect();
    if closes.is_empty() {
        return Found::default();
    }
    let mut flow = Flow::new(program);
    let blocks = blocks(program, &flow, &closes);
    if blocks.values().all(|b| b.objects.is_empty()) {
        return Found::default();
    }
    // What each lambda lets go of, with the lambdas it captured.
    let mut holds: BTreeMap<FuncId, BTreeSet<FuncId>> = BTreeMap::new();
    let mut inner: Vec<(FuncId, FuncId)> = Vec::new();
    for (l, block) in &blocks {
        holds.insert(*l, block.objects.iter().flat_map(|(_, runs)| runs).copied().collect());
        for (at, len) in &block.values {
            inner.extend(flow.lambdas(Origin::Capture(*l, *at, *len)).into_iter().map(|m| (*l, m)));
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
        let word = program.ptr_bytes;
        for (at, len) in block.values.iter().filter(|(at, len)| ends(if *len > 0 { *at } else { *at + word })) {
            for m in flow.lambdas(Origin::Capture(l, *at, *len)) {
                out.extend(holds.get(&m).into_iter().flatten());
            }
        }
        out
    };
    let runs = |flow: &mut Flow, f: FuncId, o: Origin| -> BTreeSet<FuncId> {
        match o {
            Origin::Lambda(l) => own(flow, f, l),
            _ => flow.lambdas(o).iter().filter_map(|l| holds.get(l)).flatten().copied().collect(),
        }
    };
    let word = program.ptr_bytes;
    let mut out: Ends = vec![HashMap::default(); program.functions.len()];
    // The parameters each function lets go of, by the offset of the value.
    let mut given: Vec<BTreeSet<Given>> = vec![BTreeSet::new(); program.functions.len()];
    // Where each does.
    let mut places: Vec<BTreeSet<((usize, usize), Given)>> = vec![BTreeSet::new(); program.functions.len()];
    // Those that let go of what a block holds: nothing holds that block.
    let drops: HashSet<FuncId> = program.type_infos.iter().filter_map(|t| t.drop).collect();
    let mut add = |flow: &mut Flow, given: &mut Vec<BTreeSet<Given>>, f: FuncId, at, slot: Slot| {
        for o in flow.origins(f, slot) {
            if let Origin::Param(g, k, inside, len) = o
                && g == f
            {
                // Who called holds what it only lent until the call is over.
                let me = &program.functions[f.0 as usize];
                let lent = |l: &LocalId| !me.given.contains(l) && !me.by_ref.iter().any(|(r, _)| r == l);
                if !drops.contains(&f) && me.params.get(k).is_some_and(lent) {
                    continue;
                }
                given[f.0 as usize].insert((k, inside, len));
                places[f.0 as usize].insert((at, (k, inside, len)));
                continue;
            }
            for g in runs(flow, f, o) {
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
                    add(&mut flow, &mut given, me, (b, k), (p.base, p.offset - word, 0));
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
                    for g in run_by(program, f, callee, args) {
                        for (n, inside, len) in given[g.0 as usize].clone() {
                            let Some(slot) = flow.argument(g, n, inside, len, args) else { continue };
                            let Some(Operand::Copy(p) | Operand::Addr(p)) = args.get(n) else { continue };
                            if values_at(program, slot, p).iter().any(|p| last.may_end(me, (b, k), p)) {
                                add(&mut flow, &mut given, me, (b, k), slot);
                            }
                        }
                    }
                }
            }
        }
        if given.iter().map(BTreeSet::len).sum::<usize>() == before {
            break;
        }
    }
    // What the callers give those that promise something.
    let mut promised: Ends = vec![HashMap::default(); program.functions.len()];
    let mut callers: HashMap<FuncId, Vec<(FuncId, (usize, usize), &[Operand])>> = HashMap::default();
    if program.functions.iter().zip(&given).any(|(f, given)| promises(f) && !given.is_empty()) {
        for (i, f) in program.functions.iter().enumerate() {
            for (b, block) in f.blocks.iter().enumerate() {
                for (k, s) in block.stmts.iter().enumerate() {
                    let Stmt::Call { callee, args, .. } = &s.kind else { continue };
                    for g in run_by(program, f, callee, args) {
                        if !given[g.0 as usize].is_empty() {
                            callers.entry(g).or_default().push((FuncId(i as u32), (b, k), args));
                        }
                    }
                }
            }
        }
    }
    for (i, _) in program.functions.iter().enumerate().filter(|(_, f)| promises(f)) {
        for one in &given[i] {
            let mut all: BTreeSet<FuncId> = BTreeSet::new();
            let first = (FuncId(i as u32), *one);
            let mut seen = HashSet::from_iter([first]);
            let mut todo = vec![first];
            while let Some((g, (n, inside, len))) = todo.pop() {
                for (me, at, args) in callers.get(&g).into_iter().flatten() {
                    let Some(slot) = flow.argument(g, n, inside, len, args) else { continue };
                    let Some(Operand::Copy(p) | Operand::Addr(p)) = args.get(n) else { continue };
                    if !values_at(program, slot, p).iter().any(|p| last.may_end(*me, *at, p)) {
                        continue;
                    }
                    for o in flow.origins(*me, slot) {
                        match o {
                            Origin::Param(h, k, inside, len) if h == *me => {
                                todo.extend(Some((h, (k, inside, len))).filter(|x| seen.insert(*x)));
                            }
                            _ => all.extend(runs(&mut flow, *me, o)),
                        }
                    }
                }
            }
            for (at, _) in places[i].iter().filter(|(_, x)| x == one) {
                let mine: &mut Vec<FuncId> = promised[i].entry(*at).or_default();
                mine.extend(all.iter().filter(|g| !mine.contains(g)).copied().collect::<Vec<_>>());
            }
        }
    }
    Found { all: out, promised }
}

/// Whether `f` is held to something that a `close()` it runs may break.
fn promises(f: &crate::Function) -> bool {
    let marks = &f.marks;
    marks.no_suspend.is_some() || marks.no_alloc.is_some() || marks.lock.as_ref().is_some_and(|l| !l.parks)
}

/// The place of the block of the function value at `slot`, near `p`, or of
/// what holds some: each reference of a whole value, as an enum has it after
/// the number of its case.
fn values_at(program: &Program, (base, offset, len): Slot, p: &Place) -> Vec<Place> {
    if let crate::MTy::Agg(layout) = p.ty
        && (base, offset, len) == (p.base, p.offset, program.size_of(p.ty))
    {
        let refs = program.layouts[layout.0 as usize].refs.iter().filter(|r| r.kind != crate::RcKind::Str);
        return refs.map(|r| Place { offset: offset + r.offset, ..*p }).collect();
    }
    vec![Place { base, offset: if len > 0 { offset } else { offset + program.ptr_bytes }, ..*p }]
}

/// The functions a call in `f` runs. What a collection holds is let go of by
/// its type's drop function, which is given its block.
fn run_by(program: &Program, f: &crate::Function, callee: &Callee, args: &[Operand]) -> Vec<FuncId> {
    match (callee, args.first()) {
        (
            Callee::Runtime(RuntimeFn::Release | RuntimeFn::ReleaseInto | RuntimeFn::ReleaseExact),
            Some(Operand::Copy(p)),
        ) => {
            let all = f.marks.releases.iter().filter(|(base, at, _)| *base == p.base && *at == p.offset);
            all.filter_map(|(_, _, k)| program.let_go.get(*k as usize)).flatten().copied().collect()
        }
        _ => called(program, f, callee),
    }
}
