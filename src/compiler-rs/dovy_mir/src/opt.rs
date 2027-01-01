// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Reference-count optimizations on lowered functions (chapter 27.4).
//!
//! Lowering keeps ownership simple: storing a variable's value somewhere
//! retains it, and the variable is released when its scope ends. When the
//! store is the variable's last use, the pair cancels: the reference moves
//! to its new holder. [`moves`] finds such pairs inside a block.

use std::collections::HashMap;

use crate::lower::unwind::may_raise;
use crate::{Base, BlockId, Callee, Const, Function, LocalId, MTy, Operand, Place, RuntimeFn, Rvalue, Statement, Stmt};

/// Remove each `retain(x)` followed in the same block by `release(x)` when,
/// in between, `x`'s local is neither changed nor read except by at most
/// one copy to another place: that copy is the new owner. The count is
/// then exactly the number of owners at every point, so calls in between
/// observe the same counts as before, less the one the dead variable held.
///
/// A statement in between may raise a failure, whose handler releases
/// both `x` and its new owner. Before the copy, the pair cannot cancel:
/// the retained reference has no owner yet. After it, the statement gets a
/// handler of its own that releases `x` once less (the MIR verifier found
/// the double release this prevents, on the failure path of a call that
/// followed a move).
///
/// A value that is moved into what it holds, as in `a.next = a`, keeps its
/// pair: once only a cycle names it, that release is what tells the
/// collector of it (chapter 10.12).
pub fn moves(func: &mut Function) {
    let addressed = addressed_locals(func);
    let mut lighter: HashMap<(BlockId, String), BlockId> = HashMap::new();
    for bi in 0..func.blocks.len() {
        let mut i = 0;
        // The statements before `passed` are followed already.
        let (mut origins, mut passed) = (Origins::default(), 0);
        while i < func.blocks[bi].stmts.len() {
            if let Some((place, release)) = retained(&func.blocks[bi].stmts[i].kind)
                && let Base::Local(l) = place.base
                && let Some((j, raising)) = {
                    let rest = &func.blocks[bi].stmts[i + 1..];
                    if addressed.contains(&l) {
                        next_release(rest, place, release)
                    } else {
                        matching_release(rest, place, l, release, &addressed)
                    }
                    .or_else(|| among_moves(rest, place, release))
                }
                && !(release == RuntimeFn::Release && {
                    let stmts = &func.blocks[bi].stmts;
                    stmts[passed..i].iter().for_each(|s| origins.pass(&s.kind));
                    passed = i;
                    origins.stores_in_itself(&stmts[i + 1..i + 1 + j], l)
                })
            {
                let mut retarget = Vec::new();
                for k in raising {
                    let h = func.blocks[bi].stmts[i + 1 + k].unwind.expect("a raising statement with a handler");
                    match lighter_handler(func, h, place, release, &mut lighter) {
                        Some(h2) => retarget.push((i + 1 + k, h2)),
                        None => break,
                    }
                }
                let n = func.blocks[bi].stmts[i + 1..i + 1 + j].iter().filter(|s| raises_to_handler(s)).count();
                if retarget.len() == n {
                    let block = &mut func.blocks[bi];
                    for (k, h2) in retarget {
                        block.stmts[k].unwind = Some(h2);
                    }
                    block.stmts.remove(i + 1 + j);
                    block.stmts.remove(i);
                    continue;
                }
            }
            i += 1;
        }
    }
}

/// Where the values of the locals of a block come from: each is a number,
/// with the value it was copied or read from, and whether it is that value
/// or a part of what it holds.
#[derive(Default)]
struct Origins {
    now: HashMap<LocalId, usize>,
    values: Vec<Option<(usize, bool)>>,
}

impl Origins {
    fn value(&mut self, l: LocalId) -> usize {
        *self.now.entry(l).or_insert_with(|| {
            self.values.push(None);
            self.values.len() - 1
        })
    }

    /// Follows what the statement writes.
    fn pass(&mut self, s: &Stmt) {
        let (dst, src) = match s {
            Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src))) => (dst, Some(src)),
            Stmt::Copy { dst, src } => (dst, Some(src)),
            Stmt::Assign(dst, _) | Stmt::Call { dest: Some(dst), .. } => (dst, None),
            Stmt::Call { dest: None, .. } => return,
        };
        let Base::Local(to) = dst.base else { return };
        let from = src.map(|p| match p.base {
            Base::Local(l) => (self.value(l), p.offset == 0 && p.ty == dst.ty),
            Base::Deref(l) => (self.value(l), false),
        });
        self.values.push(from);
        self.now.insert(to, self.values.len() - 1);
    }

    /// The first value that `v` is a copy of.
    fn first(&self, mut v: usize) -> usize {
        while let Some((of, true)) = self.values[v] {
            v = of;
        }
        v
    }

    /// Whether `stmts`, which move the value of `l` to a new owner, write
    /// to what that value holds, or give a part of it to a call.
    fn stores_in_itself(&mut self, stmts: &[Statement], l: LocalId) -> bool {
        let of = self.value(l);
        let of = self.first(of);
        // What the locals written in `stmts` were before.
        let mut before: Vec<(LocalId, Option<usize>)> = Vec::new();
        let mut found = false;
        for s in stmts {
            let used: Vec<LocalId> = match &s.kind {
                Stmt::Assign(Place { base: Base::Deref(x), .. }, _)
                | Stmt::Copy { dst: Place { base: Base::Deref(x), .. }, .. } => vec![*x],
                // A count that is taken or given back stores nothing.
                Stmt::Call { callee: Callee::Runtime(RuntimeFn::Retain | RuntimeFn::Release), .. } => Vec::new(),
                Stmt::Call { args, .. } => args
                    .iter()
                    .filter_map(|a| match a {
                        Operand::Copy(Place { base: Base::Local(x) | Base::Deref(x), .. }) => Some(*x),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            found = used.into_iter().any(|x| {
                let mut v = self.now.get(&x).copied();
                while let Some(at) = v {
                    if self.first(at) == of {
                        return true;
                    }
                    v = self.values[at].map(|(from, _)| from);
                }
                false
            });
            if found {
                break;
            }
            let (Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } | Stmt::Call { dest: Some(dst), .. }) = &s.kind else {
                continue;
            };
            if let Base::Local(to) = dst.base {
                before.push((to, self.now.get(&to).copied()));
                let moved = match &s.kind {
                    Stmt::Assign(_, Rvalue::Use(Operand::Copy(src))) | Stmt::Copy { src, .. } => {
                        src.base == Base::Local(l)
                    }
                    _ => false,
                };
                if moved {
                    // The new owner.
                    self.values.push(None);
                    self.now.insert(to, self.values.len() - 1);
                } else {
                    self.pass(&s.kind);
                }
            }
        }
        for (l, v) in before.into_iter().rev() {
            match v {
                Some(v) => self.now.insert(l, v),
                None => self.now.remove(&l),
            };
        }
        found
    }
}

/// The place a statement retains, and the function that releases it.
fn retained(s: &Stmt) -> Option<(Place, RuntimeFn)> {
    match s {
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain), args } => match args.as_slice() {
            [Operand::Copy(p)] => Some((*p, RuntimeFn::Release)),
            _ => None,
        },
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::RetainStr), args } => match args.as_slice() {
            [Operand::Copy(p)] => Some((*p, RuntimeFn::ReleaseStr)),
            _ => None,
        },
        _ => None,
    }
}

fn raises_to_handler(s: &Statement) -> bool {
    s.unwind.is_some() && may_raise(&s.kind)
}

/// A copy of the handler `h` without its release of `place`, made once.
fn lighter_handler(
    func: &mut Function,
    h: BlockId,
    place: Place,
    release: RuntimeFn,
    made: &mut HashMap<(BlockId, String), BlockId>,
) -> Option<BlockId> {
    let key = (h, format!("{place}{release:?}"));
    if let Some(b) = made.get(&key) {
        return Some(*b);
    }
    let mut block = func.blocks[h.0 as usize].clone();
    let at = block.stmts.iter().position(|s| {
        matches!(&s.kind, Stmt::Call { dest: None, callee: Callee::Runtime(f), args }
            if *f == release && args.as_slice() == [Operand::Copy(place)])
    })?;
    block.stmts.remove(at);
    func.blocks.push(block);
    let b = BlockId(func.blocks.len() as u32 - 1);
    made.insert(key, b);
    Some(b)
}

/// The index of the release of `place` that ends the variable's ownership,
/// if nothing between needs the variable to keep its own reference, with
/// the statements after the copy that may raise to a handler.
///
/// The variable may also hand its value over to a temporary before it is
/// reassigned, as `x = y` does (`t = x; x = y; release(t)`): after the
/// move to its new owner, the release of that temporary ends the old
/// value's ownership just the same, as long as nothing in between can
/// raise or touch the temporary.
fn matching_release(
    rest: &[Statement],
    place: Place,
    l: LocalId,
    release: RuntimeFn,
    addressed: &[LocalId],
) -> Option<(usize, Vec<usize>)> {
    let mut copies = 0;
    let mut raising = Vec::new();
    // After a hand-over: the temporary holding the value.
    let mut handed: Option<(Place, LocalId)> = None;
    for (j, s) in rest.iter().enumerate() {
        if raises_to_handler(s) {
            if copies == 0 || handed.is_some() {
                return None;
            }
            raising.push(j);
        }
        let (now, nl) = handed.unwrap_or((place, l));
        match &s.kind {
            Stmt::Call { dest: None, callee: Callee::Runtime(f), args }
                if *f == release && args.as_slice() == [Operand::Copy(now)] =>
            {
                return Some((j, raising));
            }
            _ if handed.is_some() => {
                if reads_or_writes(&s.kind, nl) {
                    return None;
                }
            }
            // The hand-over, once the value has its new owner.
            Stmt::Assign(dst @ Place { base: Base::Local(t), offset: 0, .. }, Rvalue::Use(Operand::Copy(src)))
                if *src == place && copies == 1 && *t != l && !addressed.contains(t) && dst.ty == place.ty =>
            {
                handed = Some((*dst, *t));
            }
            // The move: the value goes to another place.
            Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src))) if *src == place && !uses(dst, l) => copies += 1,
            Stmt::Copy { dst, src } if src.base == Base::Local(l) && covers(src, &place) && !uses(dst, l) => {
                copies += 1;
            }
            k if reads_or_writes(k, l) => return None,
            _ => {}
        }
        if copies > 1 {
            return None;
        }
    }
    None
}

/// For a variable whose address was taken, which a call could reach: the
/// release of `place` that comes right after its one copy to a new owner,
/// as in `return out`. Nothing runs between the retain and the release
/// but that copy, so nothing can see the count they would have held.
fn next_release(rest: &[Statement], place: Place, release: RuntimeFn) -> Option<(usize, Vec<usize>)> {
    let [first, second, ..] = rest else { return None };
    let moved = matches!(&first.kind, Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src)))
        if *src == place && dst.base != place.base && matches!(dst.base, Base::Local(_)));
    let released = matches!(&second.kind, Stmt::Call { dest: None, callee: Callee::Runtime(f), args }
        if *f == release && args.as_slice() == [Operand::Copy(place)]);
    (moved && released).then(|| (1, Vec::new()))
}

/// The release of the value `place` held when it was retained, when only
/// moves between locals and other retains come between the two, as in a
/// swap (`t = a; a = b; b = t`, which retains `a` and `b` and releases
/// the values they held, each through a temporary). The value is followed
/// through the locals it is copied to and overwritten in. No code runs
/// between the retain and the release that could read a count or reach a
/// local through its address, so the pair cancels whether or not the
/// address of a local was taken, and nothing in between can raise.
///
/// A local that is itself counted in between keeps the reference it holds:
/// in `m = l; return m` the count taken from `m` goes with the release of
/// `m`, and the one taken from `l` belongs to `m` until then. Without it,
/// `m` would name an object that only `l` holds, and what moves out of `m`
/// later (`moved.rs`) would leave with a reference that `l` still releases.
fn among_moves(rest: &[Statement], place: Place, release: RuntimeFn) -> Option<(usize, Vec<usize>)> {
    let local = |p: &Place| match p.base {
        Base::Local(l) if p.offset == 0 && p.ty == place.ty => Some(l),
        _ => None,
    };
    let mut holders = vec![local(&place)?];
    for (j, s) in rest.iter().enumerate() {
        match &s.kind {
            Stmt::Call { dest: None, callee: Callee::Runtime(f), args } if *f == release => match args.as_slice() {
                [Operand::Copy(p)] if local(p).is_some_and(|l| holders.contains(&l)) => return Some((j, Vec::new())),
                _ => return None,
            },
            Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain | RuntimeFn::RetainStr), args }
                if counts_another(args, &holders) => {}
            Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src))) => {
                let (d, from) = (local(dst)?, local(src)?);
                let holds = holders.contains(&from);
                holders.retain(|l| *l != d);
                if holds {
                    holders.push(d);
                }
                if holders.is_empty() {
                    return None;
                }
            }
            Stmt::Assign(dst, Rvalue::Use(Operand::Const(_))) => {
                let d = local(dst)?;
                holders.retain(|l| *l != d);
                if holders.is_empty() {
                    return None;
                }
            }
            _ => return None,
        }
    }
    None
}

/// Whether what a retain is given, `args`, is none of the locals `holders`.
fn counts_another(args: &[Operand], holders: &[LocalId]) -> bool {
    match args {
        [Operand::Copy(p)] => !holders.iter().any(|l| uses(p, *l)),
        _ => false,
    }
}

/// Whether the aggregate copied from `src` includes `place`.
fn covers(src: &Place, place: &Place) -> bool {
    let size = match src.ty {
        crate::MTy::Agg(_) => u32::MAX,
        _ => 0,
    };
    place.offset >= src.offset && place.offset - src.offset < size.max(1)
}

fn uses(p: &Place, l: LocalId) -> bool {
    matches!(p.base, Base::Local(x) | Base::Deref(x) if x == l)
}

fn op_uses(o: &Operand, l: LocalId) -> bool {
    match o {
        Operand::Copy(p) | Operand::Addr(p) => uses(p, l),
        Operand::Const(_) => false,
    }
}

fn reads_or_writes(s: &Stmt, l: LocalId) -> bool {
    match s {
        Stmt::Assign(dst, rv) => {
            uses(dst, l)
                || match rv {
                    Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => {
                        op_uses(o, l)
                    }
                    Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => op_uses(a, l) || op_uses(b, l),
                    Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => {
                        op_uses(a, l) || op_uses(b, l) || op_uses(c, l)
                    }
                }
        }
        Stmt::Copy { dst, src } => uses(dst, l) || uses(src, l),
        Stmt::Call { dest, callee, args } => {
            dest.as_ref().is_some_and(|d| uses(d, l))
                || callee.place().is_some_and(|p| uses(p, l))
                || args.iter().any(|a| op_uses(a, l))
        }
    }
}

/// Locals whose address is taken: they can change behind the statements'
/// backs.
pub(crate) fn addressed_locals(func: &Function) -> Vec<LocalId> {
    let mut out = Vec::new();
    let mut note = |o: &Operand| {
        if let Operand::Addr(Place { base: Base::Local(l), .. }) = o
            && !out.contains(l)
        {
            out.push(*l);
        }
    };
    for b in &func.blocks {
        for s in &b.stmts {
            match &s.kind {
                Stmt::Assign(
                    _,
                    Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. },
                ) => note(o),
                Stmt::Assign(_, Rvalue::Bin(_, _, a, c, _) | Rvalue::Offset(a, c, _)) => {
                    note(a);
                    note(c);
                }
                Stmt::Assign(_, Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c)) => {
                    note(a);
                    note(b);
                    note(c);
                }
                Stmt::Call { args, .. } => args.iter().for_each(&mut note),
                Stmt::Copy { .. } => {}
            }
        }
        if let crate::Terminator::Branch { cond, .. } = &b.term {
            note(cond);
        }
    }
    out
}

/// Leave out the runtime components the program cannot reach, even
/// where the runtime's start-up would name them (chapter 23.7).
///
/// - Preemption polls, when nothing can run beside `main`: no fiber is
///   started, and no C thread calls in. One fiber never needs to yield,
///   and without the polls the scheduler's slow paths are not linked.
/// - The cycle collector, unless a type can be part of a cycle: the
///   runtime reaches it only through a hook that the entry point sets
///   with [`RuntimeFn::UseCycles`].
///
/// A C library (no entry point) keeps both: its callers are C threads.
pub fn components(program: &mut crate::Program) {
    let Some(entry) = program.entry else { return };
    let reach = crate::reach::reach(program);
    let uses = |r: RuntimeFn| reach.runtime.contains_key(r.symbol());
    let alone = !uses(RuntimeFn::FiberStart)
        && !uses(RuntimeFn::RunForeign)
        && !uses(RuntimeFn::CallbackEnter)
        && program.exports.is_empty();
    if alone {
        for f in &mut program.functions {
            for b in &mut f.blocks {
                b.stmts.retain(|s| !matches!(&s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::Poll), .. }));
            }
        }
    }
    if reach.type_infos.iter().any(|t| program.type_infos[t.0 as usize].cyclic) {
        let f = &mut program.functions[entry.0 as usize];
        let loc = f.loc;
        let call = Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::UseCycles), args: Vec::new() };
        f.blocks[0].stmts.insert(0, crate::Statement { kind: call, loc, unwind: None });
    }
}

/// The most statements, terminators included, of a function that takes a
/// lambda and is inlined however often it is called.
const LAMBDA_SHORT: usize = 200;
/// The most statements all the copies of a longer one may come to.
const LAMBDA_COPIES: usize = 20_000;

/// Whether each function that takes a lambda is inlined at every call: a
/// short one is, and a long one (a sort, whose comparison is then compiled
/// into it) while its copies stay few. Past that the backend decides: a
/// program that called one of 1,100 statements 100 times took five minutes
/// to build, all of it in the `main` they were copied into. For a
/// microcontroller, whose flash is small, the backend decides for each.
pub fn lambda_inline(program: &mut crate::Program) {
    let small = dovy_hir::facts::os() == "none";
    let mut calls = vec![0usize; program.functions.len()];
    for f in &program.functions {
        for s in f.blocks.iter().flat_map(|b| &b.stmts) {
            if let Stmt::Call { callee: Callee::Func(id), .. } = &s.kind {
                calls[id.0 as usize] += 1;
            }
        }
    }
    for (func, calls) in program.functions.iter_mut().zip(calls) {
        if func.inline == crate::Inline::Lambda {
            let size: usize = func.blocks.iter().map(|b| b.stmts.len() + 1).sum();
            let few = !small && (size <= LAMBDA_SHORT || size * calls <= LAMBDA_COPIES);
            func.inline = if few { crate::Inline::Always } else { crate::Inline::Default };
        }
    }
}

/// The most statements that run from the entry of a function without a poll
/// to its end, with those of what it calls and without the turns of loops,
/// which poll. A counted loop may make [`POLL_CHUNK`] calls of such a
/// function between two polls: a fraction of a time slice.
pub const ENTRY_WORK: usize = 256;

/// Leave out the polls at the entry of functions that bound nothing. A
/// fiber runs unbounded only round a loop, whose turns poll, or round a
/// cycle of calls: a function that can be on one keeps its poll. So does
/// one that calls through a pointer or calls foreign code, which may run
/// code it is given (a parallel loop does): every cycle that is not of
/// direct calls goes through one of them. And so does one that code without a poll of its own calls: the glue that closes
/// a dying object, which the runtime runs once an object of a chain.
///
/// What is left is a function that runs to its end in a bounded time. Where
/// that is more than [`ENTRY_WORK`] statements it keeps its poll too. For a
/// microcontroller each poll is 14 bytes of a small flash: there only the
/// unbounded ones stay.
///
/// A small function that a loop calls is inlined there, and its poll was a
/// load, a branch and, past the branch, a call the optimizer cannot see
/// through: every turn read the fields of the objects it uses again. A
/// parser had five for each byte.
pub fn entry_polls(program: &mut crate::Program) {
    let small = dovy_hir::facts::os() == "none";
    let most = if small { usize::MAX } else { ENTRY_WORK };
    let count = program.functions.len();
    let mut calls: Vec<Vec<usize>> = vec![Vec::new(); count];
    let mut keep = vec![false; count];
    let mut work = vec![0usize; count];
    for (i, f) in program.functions.iter().enumerate() {
        let polls = entry_poll(f).is_some();
        for b in &f.blocks {
            work[i] += b.stmts.len() + 1;
            for s in &b.stmts {
                match &s.kind {
                    Stmt::Call { callee: Callee::Func(id), .. } => {
                        calls[i].push(id.0 as usize);
                        keep[id.0 as usize] |= !polls;
                    }
                    Stmt::Call { callee: Callee::Indirect(_), .. } => keep[i] = true,
                    Stmt::Call {
                        callee:
                            Callee::IndirectC(_)
                            | Callee::Foreign(_)
                            | Callee::ForeignPtr(..)
                            | Callee::Runtime(RuntimeFn::RunForeign | RuntimeFn::FfiCall | RuntimeFn::FfiRecorded),
                        ..
                    } => keep[i] |= !small,
                    _ => {}
                }
            }
        }
    }
    // Take away, again and again, the functions that call none of those
    // left: what stays calls a cycle or is on one.
    let mut left: Vec<usize> = calls.iter().map(Vec::len).collect();
    let mut callers: Vec<Vec<usize>> = vec![Vec::new(); count];
    for (i, to) in calls.iter().enumerate() {
        to.iter().for_each(|&t| callers[t].push(i));
    }
    // A function inlined at every call gives up its poll (`inlined_polls`):
    // its callers keep theirs for it.
    let inlined = |i: usize| program.functions[i].inline == crate::Inline::Always;
    let mut given: Vec<usize> = (0..count).filter(|&i| keep[i] && inlined(i)).collect();
    while let Some(i) = given.pop() {
        for &c in &callers[i] {
            if !std::mem::replace(&mut keep[c], true) && inlined(c) {
                given.push(c);
            }
        }
    }
    let mut done: Vec<usize> = (0..count).filter(|&i| left[i] == 0).collect();
    while let Some(i) = done.pop() {
        for &c in &callers[i] {
            work[c] = work[c].saturating_add(work[i]);
            left[c] -= 1;
            if left[c] == 0 {
                done.push(c);
            }
        }
    }
    for (i, f) in program.functions.iter_mut().enumerate() {
        if left[i] == 0 && !keep[i] && work[i] <= most {
            without_entry_poll(f);
        }
    }
}

/// Keep a call the one call of a function with a loop, where the program
/// runs it once at most: from its start, or from another such function,
/// outside every loop. Inlined, the values of its loop share their
/// registers with all of the caller's, and no register for a float or a
/// vector keeps its value over a call: LLVM then leaves some in memory
/// for the whole loop because of calls before it. One call costs nothing
/// beside a loop.
///
/// Only for a function that is given numbers alone: what the caller knows
/// of a list, such as how long it made it, is worth more than a register.
pub fn own_frames(program: &mut crate::Program) {
    let Some(entry) = program.entry else { return };
    // How often each function is named, as more than the callee of a call too.
    let mut named = vec![0u32; program.functions.len()];
    let mut count = |id: crate::FuncId| named[id.0 as usize] += 1;
    for e in &program.exports {
        count(e.func);
    }
    for f in &program.functions {
        for b in &f.blocks {
            for s in &b.stmts {
                match &s.kind {
                    Stmt::Call { callee, args, .. } => {
                        if let Callee::Func(id) = callee {
                            count(*id);
                        }
                        args.iter().filter_map(function_of).for_each(&mut count);
                    }
                    Stmt::Assign(_, rv) => {
                        crate::moved::operands(rv).filter_map(function_of).for_each(&mut count);
                    }
                    Stmt::Copy { .. } => {}
                }
            }
        }
    }
    for t in &program.vtables {
        t.funcs.iter().for_each(|f| count(*f));
    }
    let mut once = vec![entry];
    while let Some(id) = once.pop() {
        let f = &program.functions[id.0 as usize];
        let turns = in_loops(f);
        let mut found = Vec::new();
        for (b, _) in f.blocks.iter().zip(&turns).filter(|(_, t)| !**t) {
            for s in &b.stmts {
                if let Stmt::Call { callee: Callee::Func(to), .. } = s.kind
                    && to != entry
                    && named[to.0 as usize] == 1
                {
                    found.push(to);
                }
            }
        }
        for to in found {
            let f = &program.functions[to.0 as usize];
            let numbers = f.params.iter().all(|p| match f.locals[p.0 as usize] {
                MTy::Ptr => false,
                MTy::Agg(id) => program.layout(id).refs.is_empty(),
                _ => true,
            });
            let f = &mut program.functions[to.0 as usize];
            if numbers && f.inline == crate::Inline::Default && in_loops(f).contains(&true) {
                f.inline = crate::Inline::Never;
            }
            once.push(to);
        }
    }
}

/// The function an operand names.
fn function_of(o: &Operand) -> Option<crate::FuncId> {
    match o {
        Operand::Const(Const::FuncAddr(id)) => Some(*id),
        _ => None,
    }
}

/// Where a block may go next, a failure's handlers included.
fn goes_to(b: &crate::Block) -> Vec<usize> {
    let mut to: Vec<usize> = Vec::new();
    match &b.term {
        crate::Terminator::Goto(t) => to.push(t.0 as usize),
        crate::Terminator::Branch { then, els, .. } => to.extend([then.0 as usize, els.0 as usize]),
        _ => {}
    }
    to.extend(b.stmts.iter().filter_map(|s| s.unwind).chain(b.unwind).map(|u| u.0 as usize));
    to
}

/// Whether each block of `f` can run again after itself: the blocks that
/// reach each other are found in one walk (Tarjan).
fn in_loops(f: &Function) -> Vec<bool> {
    let n = f.blocks.len();
    let next: Vec<Vec<usize>> = f.blocks.iter().map(goes_to).collect();
    let mut turns = vec![false; n];
    // The order a block was met in, from 1, and the first it reaches.
    let (mut met, mut low, mut open) = (vec![0; n], vec![0; n], vec![false; n]);
    let (mut count, mut held, mut walk) = (0, Vec::new(), Vec::new());
    for root in 0..n {
        if met[root] == 0 {
            walk.push((root, 0));
        }
        while let Some((b, k)) = walk.pop() {
            if k == 0 {
                count += 1;
                (met[b], low[b], open[b]) = (count, count, true);
                held.push(b);
            } else if open[next[b][k - 1]] {
                low[b] = low[b].min(low[next[b][k - 1]]);
            }
            let Some(&to) = next[b].get(k) else {
                if low[b] == met[b] {
                    let at = held.iter().rposition(|&h| h == b).expect("held until here");
                    let alone = held.len() == at + 1 && !next[b].contains(&b);
                    for h in held.drain(at..) {
                        open[h] = false;
                        turns[h] = !alone;
                    }
                }
                continue;
            };
            walk.push((b, k + 1));
            if met[to] == 0 {
                walk.push((to, 0));
            }
        }
    }
    turns
}

/// Leave out the poll at the entry of a function that is inlined at
/// every call (`@Inline`, the members of `Simd`): its statements run in
/// its caller, which polls at its own entry and at every turn of its
/// loops, and the function's own loops keep theirs. Each one left in was
/// a load and a branch in the caller's loop for every vector it read: a
/// dot product's loop had seven for four multiply-adds.
pub fn inlined_polls(func: &mut Function) {
    if func.inline == crate::Inline::Always {
        without_entry_poll(func);
    }
}

/// The place of the poll in the first block of `func`.
fn entry_poll(func: &Function) -> Option<usize> {
    let is_poll = |s: &Statement| matches!(&s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::Poll), .. });
    func.blocks.first()?.stmts.iter().position(is_poll)
}

fn without_entry_poll(func: &mut Function) {
    if let Some(at) = entry_poll(func) {
        func.blocks[0].stmts.remove(at);
    }
}

/// How many turns of a counted loop run between two preemption polls.
pub const POLL_CHUNK: i64 = 1024;

/// Whether counted loops keep their poll at every turn. The reference
/// interpreter asks for it: its fibers change hands only at polls, so a
/// program run there takes turns as finely as the specification's model.
static EVERY_TURN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Keep the poll of every turn in the programs lowered from now on.
pub fn poll_every_turn() {
    EVERY_TURN.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Whether [`chunk_polls`] is to run on the functions of a program.
pub fn chunks_polls() -> bool {
    !EVERY_TURN.load(std::sync::atomic::Ordering::Relaxed)
}

/// Poll once every [`POLL_CHUNK`] turns of a counted loop instead of at
/// every turn (chapter 11.1, 27.5). A poll in a loop's body is a branch
/// and a call the optimizer cannot see through, so a loop that would be
/// vector instructions stays one element at a time as soon as the program
/// starts a fiber. The loops `for i in a..<b` and `for x in list` are
/// lowered as
///
/// ```text
/// head:  go = i < n;  branch go, body, exit
/// body:  ...; poll; ...
/// step:  i = i + 1;   goto head
/// ```
///
/// and become two loops, the inner one without a poll:
///
/// ```text
/// head:  go = i < n;  branch go, chunk, exit
/// chunk: poll; end = min(n, i + POLL_CHUNK)
/// turn:  more = i < end;  branch more, body, head
/// body:  ...
/// step:  i = i + 1;   goto turn
/// ```
///
/// A fiber still yields within a bounded number of turns, and the turns
/// themselves are bounded: a call in them runs a bounded time or polls at
/// its own entry ([`entry_polls`]) and a loop in them polls for itself. It runs after [`components`], so a
/// program that never starts a fiber, whose polls are gone, keeps its
/// loops as they were.
pub fn chunk_polls(func: &mut Function) {
    use crate::{BinOp, Block, Num, Terminator};
    let is_poll = |s: &Statement| matches!(&s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::Poll), .. });
    if !func.blocks.iter().any(|b| b.stmts.iter().any(is_poll)) {
        return;
    }
    let addressed = addressed_locals(func);
    let n = func.blocks.len();
    for head in 0..n {
        // head: `go = i < bound`, then a branch on it.
        let [test] = func.blocks[head].stmts.as_slice() else { continue };
        let Stmt::Assign(go, Rvalue::Bin(BinOp::Lt, num @ Num::Int { bits, .. }, Operand::Copy(i), bound, _)) =
            test.kind.clone()
        else {
            continue;
        };
        let Terminator::Branch { cond: Operand::Copy(cond), then: body, els: exit } = func.blocks[head].term.clone()
        else {
            continue;
        };
        let Base::Local(il) = i.base else { continue };
        if cond != go || i.offset != 0 || addressed.contains(&il) || body.0 as usize == head {
            continue;
        }
        let bound_local = match bound {
            Operand::Const(Const::Int(..)) => None,
            Operand::Copy(Place { base: Base::Local(l), .. }) if !addressed.contains(&l) && l != il => Some(l),
            _ => continue,
        };
        // The poll opens the body, after at most plain assignments (the
        // element of `for x in list`): what the function owns where the
        // poll is, it owns before the body, where the poll moves to.
        let stmts = &func.blocks[body.0 as usize].stmts;
        let Some(poll_at) = stmts.iter().position(is_poll) else { continue };
        if !stmts[..poll_at]
            .iter()
            .all(|s| matches!(s.kind, Stmt::Assign(..)) && !crate::lower::unwind::may_raise(&s.kind))
        {
            continue;
        }
        // The loop: the blocks that reach `head` again without leaving it.
        let mut preds: Vec<Vec<usize>> = vec![Vec::new(); func.blocks.len()];
        for (b, block) in func.blocks.iter().enumerate() {
            let mut to = |t: BlockId| preds[t.0 as usize].push(b);
            match &block.term {
                Terminator::Goto(t) => to(*t),
                Terminator::Branch { then, els, .. } => {
                    to(*then);
                    to(*els);
                }
                _ => {}
            }
            block.stmts.iter().filter_map(|s| s.unwind).for_each(&mut to);
            block.unwind.into_iter().for_each(&mut to);
        }
        // Its one way back: a block that ends in `i = i + 1; goto head`.
        let steps: Vec<usize> = preds[head]
            .iter()
            .copied()
            .filter(|&b| {
                matches!(func.blocks[b].term, Terminator::Goto(t) if t.0 as usize == head)
                    && matches!(func.blocks[b].stmts.last().map(|s| &s.kind),
                        Some(Stmt::Assign(dst, Rvalue::Bin(BinOp::Add, m, Operand::Copy(a), Operand::Const(Const::Int(1, _)), _)))
                            if *dst == i && *a == i && *m == num)
            })
            .collect();
        let [step] = steps.as_slice() else { continue };
        let step = *step;
        let mut inside = vec![false; func.blocks.len()];
        inside[head] = true;
        let mut work = vec![step];
        while let Some(b) = work.pop() {
            if !inside[b] {
                inside[b] = true;
                work.extend(preds[b].iter().copied());
            }
        }
        // Entered at `head` only, which only `step` goes back to; `i`
        // changes only in `step` and the bound not at all.
        let entered = (0..func.blocks.len()).all(|b| !inside[b] || b == head || preds[b].iter().all(|p| inside[*p]));
        let back = preds[head].iter().filter(|p| inside[**p]).count() == 1;
        let writes = |s: &Stmt, l: LocalId| match s {
            Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => dst.base == Base::Local(l),
            Stmt::Call { dest, .. } => dest.is_some_and(|d| d.base == Base::Local(l)),
        };
        let last = func.blocks[step].stmts.len() - 1;
        let steady = (0..func.blocks.len()).filter(|b| inside[*b]).all(|b| {
            func.blocks[b].stmts.iter().enumerate().all(|(si, s)| {
                (!writes(&s.kind, il) || (b == step && si == last)) && bound_local.is_none_or(|l| !writes(&s.kind, l))
            })
        });
        if !entered || !back || !steady || !inside[body.0 as usize] || step == head {
            continue;
        }
        let mty = num.mty();
        let poll = func.blocks[body.0 as usize].stmts.remove(poll_at);
        let loc = poll.loc;
        let unsigned = Num::Int { bits, signed: false };
        let site = match &func.blocks[step].stmts[last].kind {
            Stmt::Assign(_, Rvalue::Bin(.., site)) => *site,
            _ => unreachable!(),
        };
        let mut local = |ty: MTy| {
            func.locals.push(ty);
            Place::local(LocalId(func.locals.len() as u32 - 1), ty)
        };
        let (left, far, end, more) = (local(mty), local(MTy::I8), local(mty), local(MTy::I8));
        let first = func.blocks.len() as u32;
        let (chunk, whole, rest, turn) = (BlockId(first), BlockId(first + 1), BlockId(first + 2), BlockId(first + 3));
        // Wrapping arithmetic and comparisons: nothing here can fail.
        let stmt = |kind: Stmt| Statement { kind, loc, unwind: None };
        let size = Operand::Const(Const::Int(POLL_CHUNK, mty));
        let block = |stmts: Vec<Statement>, term: Terminator| Block { stmts, term, term_loc: loc, unwind: None };
        let blocks = [
            block(
                vec![
                    poll,
                    stmt(Stmt::Assign(left, Rvalue::Bin(BinOp::SubWrap, unsigned, bound, Operand::Copy(i), site))),
                    stmt(Stmt::Assign(far, Rvalue::Bin(BinOp::Gt, unsigned, Operand::Copy(left), size, site))),
                ],
                Terminator::Branch { cond: Operand::Copy(far), then: whole, els: rest },
            ),
            block(
                vec![stmt(Stmt::Assign(end, Rvalue::Bin(BinOp::AddWrap, unsigned, Operand::Copy(i), size, site)))],
                Terminator::Goto(turn),
            ),
            block(vec![stmt(Stmt::Assign(end, Rvalue::Use(bound)))], Terminator::Goto(turn)),
            block(
                vec![stmt(Stmt::Assign(more, Rvalue::Bin(BinOp::Lt, num, Operand::Copy(i), Operand::Copy(end), site)))],
                Terminator::Branch { cond: Operand::Copy(more), then: body, els: BlockId(head as u32) },
            ),
        ];
        func.blocks.extend(blocks);
        func.blocks[head].term = Terminator::Branch { cond: Operand::Copy(cond), then: chunk, els: exit };
        func.blocks[step].term = Terminator::Goto(turn);
    }
}

/// Line coverage for `dovy test --coverage`: a call to the runtime's
/// `dovy_rt_cover` before the first statement of each source line in each
/// block, for the files `measured` selects. The key is the file's index in
/// [`crate::Program::files`] in the high 32 bits and the line in the low.
/// A block that ends on a line of its own (a `return` with nothing before
/// it) records that line too.
pub fn cover(program: &mut crate::Program, measured: &dyn Fn(u32) -> bool) {
    let mark = |loc: crate::Loc| crate::Statement {
        kind: Stmt::Call {
            dest: None,
            callee: Callee::Runtime(RuntimeFn::Cover),
            args: vec![crate::Operand::Const(crate::Const::Int(
                ((loc.file as i64) << 32) | loc.line as i64,
                crate::MTy::I64,
            ))],
        },
        loc,
        unwind: None,
    };
    for f in &mut program.functions {
        for b in &mut f.blocks {
            let mut out = Vec::with_capacity(b.stmts.len() * 2);
            let mut last = (u32::MAX, 0);
            for st in b.stmts.drain(..) {
                let at = (st.loc.file, st.loc.line);
                if st.loc.line != 0 && at != last && measured(st.loc.file) {
                    out.push(mark(st.loc));
                    last = at;
                }
                out.push(st);
            }
            let end = (b.term_loc.file, b.term_loc.line);
            if b.term_loc.line != 0 && end != last && measured(b.term_loc.file) {
                out.push(mark(b.term_loc));
            }
            b.stmts = out;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Callee, Loc, RuntimeFn, Stmt};

    fn program(src: &str) -> crate::Program {
        let parse = dovy_syntax::parse(src);
        let (hir, diags) = dovy_hir::check_package(&[parse]);
        assert!(diags.is_empty(), "{diags:?}");
        let files = ["t.dovy", "<prelude>"].map(|n| crate::SourceFile { display: n.into(), path: n.into() }).to_vec();
        crate::lower::lower(&hir, &["t"], 8, files, &|s| Loc { file: s.file as u32, line: 1, col: 1 })
    }

    fn rc_calls(src: &str, func: &str) -> (usize, usize) {
        let program = program(src);
        let f = program.functions.iter().find(|f| f.name == func).unwrap();
        let count = |which: RuntimeFn| {
            f.blocks
                .iter()
                .flat_map(|b| &b.stmts)
                .filter(|s| matches!(&s.kind, Stmt::Call { callee: Callee::Runtime(r), .. } if *r == which))
                .count()
        };
        (count(RuntimeFn::Retain), count(RuntimeFn::Release))
    }

    #[test]
    fn last_use_moves() {
        let src = "class Node(next: Node?)\nfun build(n: Int): Node {\n    var head = Node(null)\n    var i = 0\n    while i < n {\n        let node = Node(head)\n        head = node\n        i += 1\n    }\n    return head\n}\nfun main() {\n    let h = build(3)\n}\n";
        let (retains, _) = rc_calls(src, "build");
        assert_eq!(retains, 0, "storing `node` into `head` and returning `head` move their references");
    }

    const TREE: &str = "class Node(pub let left: Node?, pub let right: Node?)\n\
        fun make(d: Int): Node = if d == 0 { Node(null, null) } else { Node(make(d - 1), make(d - 1)) }\n\
        fun check(n: Node): Int {\n    var c = 1\n    let l = n.left\n    if l != null {\n        c += check(l)\n    }\n    return c\n}\n\
        class Link(pub var next: Link?)\n\
        open class Base(pub let x: Int)\n\
        class Held(pub let base: Base)\n\
        fun main() {\n    print(check(make(3)))\n    let k = Link(null)\n    k.next = k\n    let h = Held(Base(1))\n    print(h.base.x)\n}\n";

    /// A plain constructor is built in place: the results of `make` move
    /// into the new node's fields, with nothing retained or released.
    #[test]
    fn plain_constructors_move_owned_arguments() {
        // The one release is on the failure path: the first child, when
        // the second call fails.
        assert_eq!(rc_calls(TREE, "make"), (0, 1));
    }

    /// `let l = n.left` borrows: `n` is a parameter and `left` a `let`.
    #[test]
    fn let_fields_of_parameters_are_borrowed() {
        assert_eq!(rc_calls(TREE, "check"), (0, 0));
    }

    /// Only references stored after construction close a cycle (10.5).
    #[test]
    fn classes_whose_self_references_are_let_are_acyclic() {
        let program = program(TREE);
        let cyclic = |name: &str| program.type_infos.iter().find(|t| t.name == name).map(|t| t.cyclic);
        assert_eq!(cyclic("Node"), Some(false));
        assert_eq!(cyclic("Link"), Some(true));
        // A subclass of `Base` may add a `var` field back to `Held`.
        assert_eq!(cyclic("Held"), Some(true));
    }

    /// A closure is on a cycle only through a `var`, or through a value that
    /// can hold a function.
    #[test]
    fn closures_that_hold_no_function_are_acyclic() {
        let source = |held: &str, field: &str| {
            format!(
                "class Box(pub var kept: {held})\nfun use(f: () -> Int): Int = f()\n\
                 fun main() {{\n    let b = Box({field})\n    \
                 let f: () -> Int = {{ if b.kept == null {{ 1 }} else {{ 2 }} }}\n    print(use(f))\n}}\n"
            )
        };
        let cyclic = |text: &str| {
            let program = program(text);
            program.type_infos.iter().filter(|t| t.name == "cell" || t.name == "closure").any(|t| t.cyclic)
        };
        assert!(!cyclic(&source("Box?", "null")));
        assert!(cyclic(&source("(() -> Int)?", "null")));
    }
    const SAXPY: &str = "fun saxpy(a: Float, xs: List<Float>, ys: inout List<Float>) {\n    for i in 0..<xs.count {\n        ys[i] = a * xs[i] + ys[i]\n    }\n}\n\
        fun total(xs: List<Int>): Int {\n    var t = 0\n    for x in xs {\n        t = t ^ x\n    }\n    return t\n}\n\
        fun spin(n: Int): Int {\n    var i = 0\n    while i < n {\n        i += 1\n    }\n    return i\n}\n\
        fun one(): Int = 1\n";

    /// The blocks of `func` that poll, and those that add the chunk to a
    /// counter.
    fn polls_and_chunks(program: &crate::Program, func: &str) -> (usize, usize) {
        let f = program.functions.iter().find(|f| f.name == func).unwrap();
        let polls = f
            .blocks
            .iter()
            .filter(|b| {
                b.stmts.iter().any(|s| matches!(&s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::Poll), .. }))
            })
            .count();
        let chunks = f
            .blocks
            .iter()
            .flat_map(|b| &b.stmts)
            .filter(|s| {
                matches!(&s.kind, Stmt::Assign(_, crate::Rvalue::Bin(crate::BinOp::AddWrap, _, _,
                    crate::Operand::Const(crate::Const::Int(k, _)), _)) if *k == super::POLL_CHUNK)
            })
            .count();
        (polls, chunks)
    }

    /// With a fiber in the program, a counted loop polls once a chunk: the
    /// poll is outside the turns, in the chunk's head, and the functions,
    /// which run a bounded time but for their loops, have none at their
    /// entry. `saxpy` indexes two lists, so its loop is there twice,
    /// without the checks and with them, each with a chunk's head of its
    /// own. A `while` loop keeps its poll at every turn.
    #[test]
    fn counted_loops_poll_once_a_chunk() {
        let src = format!(
            "{SAXPY}fun main() {{\n    let t = async {{ one() }}\n    print(await t)\n    var ys = [1.0]\n    saxpy(2.0, [1.0], &ys)\n    print(total([1]) + spin(3))\n}}\n"
        );
        let program = program(&src);
        assert_eq!(polls_and_chunks(&program, "saxpy"), (2, 2));
        assert_eq!(polls_and_chunks(&program, "total"), (1, 1));
        assert_eq!(polls_and_chunks(&program, "spin"), (1, 0));
        let report = crate::verify::verify(&program, "opt::chunk_polls");
        assert!(report.is_ok(), "{:?}", report.errors);
    }

    /// A function on a cycle of calls keeps the poll at its entry, whatever
    /// the cycle goes through: itself, another function, a lambda given to
    /// one that is inlined. One that calls none of those has no poll, unless
    /// it runs more than [`super::ENTRY_WORK`] statements.
    #[test]
    fn what_may_run_on_polls_at_its_entry() {
        let long = (0..300).fold(String::new(), |s, _| s + "    t = t ^ n\n    t = t * 3 % 1000\n");
        let src = format!(
            "fun small(n: Int): Int = n % 7\n\
             fun calls(n: Int): Int = small(n) + small(n + 1)\n\
             fun down(n: Int): Int = if n <= 0 {{ 1 }} else {{ (down(n - 1) + down(n - 2)) % 7 }}\n\
             fun ping(n: Int): Int = if n <= 0 {{ 1 }} else {{ pong(n - 1) }}\n\
             fun pong(n: Int): Int = ping(n - 1)\n\
             fun with(n: Int, f: (Int) -> Int): Int = f(n)\n\
             fun around(n: Int): Int = if n <= 0 {{ 1 }} else {{ with(n) {{ m -> around(m - 1) }} }}\n\
             fun long(n: Int): Int {{\n    var t = 0\n{long}    return t\n}}\n\
             fun main() {{\n    let t = async {{ calls(1) }}\n    print(await t)\n    \
             print(calls(2) + down(3) + ping(4) + around(5) + long(6))\n}}\n"
        );
        let program = program(&src);
        for (name, polls) in
            [("small", 0), ("calls", 0), ("down", 1), ("ping", 1), ("pong", 1), ("around", 1), ("long", 1)]
        {
            assert_eq!(polls_and_chunks(&program, name), (polls, 0), "{name}");
        }
    }

    /// Alone, a program has no polls, and its loops stay as lowered.
    #[test]
    fn programs_without_fibers_keep_their_loops() {
        let src = format!(
            "{SAXPY}fun main() {{\n    var ys = [1.0]\n    saxpy(2.0, [1.0], &ys)\n    print(total([1]) + spin(3) + one())\n}}\n"
        );
        let program = program(&src);
        assert_eq!(polls_and_chunks(&program, "saxpy"), (0, 0));
        assert_eq!(polls_and_chunks(&program, "total"), (0, 0));
    }
}
