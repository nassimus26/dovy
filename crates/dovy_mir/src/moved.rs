// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The last use of a variable moves its references (spec chapter 10.15).
//!
//! [`crate::opt::moves`] cancels a retain with the release that follows it
//! in the same block. Here the two may be in different blocks, as when a
//! variable is stored in one branch of an `if`, or returned before the end
//! of its block: where nothing reads the variable after its value was
//! copied to a new owner, on any path, the copy takes the reference with
//! it. The variable is emptied instead of its reference being counted
//! again, so whatever path releases it later releases nothing. A variable
//! that holds several references, such as a `Map`, moves them together,
//! and so does one whose value says which it holds, such as a `Result`:
//! the tests that count them go with them.

use std::collections::{HashMap, HashSet};

use crate::{
    Base, BinOp, Block, BlockId, Callee, Const, Function, Loc, LocalId, MTy, Operand, Place, Program, RcKind,
    RuntimeFn, Rvalue, Statement, Stmt, Terminator,
};

pub fn last_uses(program: &Program, func: &mut Function) {
    let retains = |b: &Block| b.stmts.iter().any(|s| retained(&s.kind).is_some());
    if !func.blocks.iter().any(retains) {
        return;
    }
    let seen = Seen::of(func);
    for b in 0..func.blocks.len() {
        let mut i = 0;
        while i <= func.blocks[b].stmts.len() {
            if !moved(program, func, &seen, (b, i)) {
                i += 1;
            }
        }
    }
}

/// Whether what is counted from `at` on, if anything is, became a move.
fn moved(program: &Program, func: &mut Function, seen: &Seen, at: (usize, usize)) -> bool {
    let Some(l) = first(&func.blocks[at.0], at.1) else { return false };
    if seen.addressed.contains(&l)
        || (func.params.contains(&l) && !func.given.contains(&l))
        || func.ret_local == Some(l)
        || func.exn == Some(l)
    {
        return false;
    }
    let held = held(program, func, l);
    if held.is_empty() || !held.iter().all(|h| seen.owns.contains(&h.at)) {
        return false;
    }
    let Some(group) = group(func, &held, at, false) else { return false };
    let (to, from) = group.end;
    let Some(k) = copied(&func.blocks[to], from, l, &held) else { return false };
    if again(func, seen, (to, k + 1), l, &held)
        || aliases(func, l, (to, k)).into_iter().any(|a| read_after(func, seen, (to, k + 1), a, &[]).is_some())
    {
        return false;
    }
    let loc = func.blocks[to].stmts[k].loc;
    let mut emptied: Vec<Place> = Vec::new();
    for h in &held {
        // A trait value with no table holds nothing.
        for p in [Some(h.at), h.table].into_iter().flatten() {
            if !emptied.contains(&p) {
                emptied.push(p);
            }
        }
    }
    let empty = emptied.into_iter().map(|p| {
        let kind = Stmt::Assign(p, Rvalue::Use(Operand::Const(Const::Int(0, MTy::Ptr))));
        Statement { kind, loc, unwind: None }
    });
    func.blocks[to].stmts.splice(k + 1..k + 1, empty);
    if to == at.0 {
        func.blocks[to].stmts.drain(at.1..from);
        return true;
    }
    func.blocks[to].stmts.drain(..from);
    func.blocks[at.0].stmts.truncate(at.1);
    func.blocks[at.0].term = Terminator::Goto(BlockId(to as u32));
    for b in group.inside {
        func.blocks[b].stmts.clear();
        func.blocks[b].term = Terminator::Unreachable;
    }
    true
}

/// The local whose references may be counted from statement `i` on: the
/// one it retains, or tests to know which it holds.
fn first(block: &Block, i: usize) -> Option<LocalId> {
    let place = match block.stmts.get(i) {
        Some(s) => retained(&s.kind).or_else(|| tested(block, i).map(|(p, _)| p)),
        None => tested(block, i).map(|(p, _)| p),
    }?;
    match place.base {
        Base::Local(l) => Some(l),
        Base::Deref(_) => None,
    }
}

/// What the end of a block tests from statement `i` on, when it does
/// nothing else, and where it goes: the flag of a `T?`, or the tag of an
/// enum compared with the number of a variant.
fn tested(block: &Block, i: usize) -> Option<(Place, (BlockId, BlockId))> {
    let Terminator::Branch { cond: Operand::Copy(cond), then, els } = &block.term else { return None };
    let place = match &block.stmts[i..] {
        [] => *cond,
        [
            Statement {
                kind: Stmt::Assign(d, Rvalue::Bin(BinOp::Eq, _, Operand::Copy(p), Operand::Const(_), _)), ..
            },
        ] if d == cond => *p,
        _ => return None,
    };
    Some((place, (*then, *els)))
}

/// Statements that count what a local holds, or let go of it.
struct Group {
    /// The first statement after them.
    end: (usize, usize),
    /// The blocks that hold nothing else.
    inside: Vec<usize>,
}

/// The statements from `at` on that retain, or release, each of `held`.
fn group(func: &Function, held: &[Held], at: (usize, usize), release: bool) -> Option<Group> {
    let l = base(&held.first()?.at);
    let (mut b, mut i) = at;
    let mut left = held.iter();
    let mut inside = Vec::new();
    // Where each test that holds joins the path on which it does not.
    let mut joins: Vec<usize> = Vec::new();
    loop {
        if joins.is_empty() && left.len() == 0 {
            return Some(Group { end: (b, i), inside });
        }
        let block = &func.blocks[b];
        if let Some(s) = block.stmts.get(i)
            && let Some(p) = if release { released(&s.kind) } else { retained(&s.kind) }
        {
            if left.next()?.at != p {
                return None;
            }
            i += 1;
            continue;
        }
        let next = if i == block.stmts.len()
            && let Terminator::Goto(t) = block.term
            && joins.last() == Some(&(t.0 as usize))
        {
            joins.pop()?
        } else {
            let (p, (then, els)) = tested(block, i)?;
            if p.base != Base::Local(l) {
                return None;
            }
            joins.push(els.0 as usize);
            then.0 as usize
        };
        if b != at.0 {
            inside.push(b);
        }
        (b, i) = (next, 0);
        if b == at.0 || inside.contains(&b) {
            return None;
        }
    }
}

/// Whether `l` is read again after `at`, noting where for the error of
/// `@NoCount`.
fn again(func: &mut Function, seen: &Seen, at: (usize, usize), l: LocalId, held: &[Held]) -> bool {
    let read = read_after(func, seen, at, l, held);
    if let Some(kept) = func.marks.kept.get_mut(&l) {
        kept.again = read;
    }
    read.is_some()
}

/// The place a statement retains.
fn retained(s: &Stmt) -> Option<Place> {
    match s {
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain | RuntimeFn::RetainStr), args } => {
            match args.as_slice() {
                [Operand::Copy(p)] => Some(*p),
                _ => None,
            }
        }
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::RetainDyn), args } => data(args),
        _ => None,
    }
}

/// The data of the trait value whose two words `args` are.
fn data(args: &[Operand]) -> Option<Place> {
    match args {
        [Operand::Copy(p), Operand::Copy(_)] => Some(*p),
        _ => None,
    }
}

/// The place a statement releases.
fn released(s: &Stmt) -> Option<Place> {
    match s {
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Release | RuntimeFn::ReleaseStr), args } => {
            match args.as_slice() {
                [Operand::Copy(p)] => Some(*p),
                _ => None,
            }
        }
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::ReleaseDyn), args } => data(args),
        _ => None,
    }
}

/// What is known of the locals of a function as a whole.
struct Seen {
    /// The places released somewhere: their locals own what they hold.
    owns: Vec<Place>,
    /// The locals whose address is kept in another.
    addressed: HashSet<LocalId>,
    /// The locals that are only ever set and released.
    dying: HashSet<LocalId>,
}

impl Seen {
    fn of(func: &Function) -> Seen {
        let mut seen = Seen { owns: Vec::new(), addressed: HashSet::new(), dying: HashSet::new() };
        let mut read: HashSet<LocalId> = func.params.iter().copied().chain(func.ret_local).chain(func.exn).collect();
        let mut let_go = HashSet::new();
        for b in &func.blocks {
            for s in &b.stmts {
                if let Some(p) = released(&s.kind) {
                    seen.owns.push(p);
                    match p.base {
                        Base::Local(l) => let_go.insert(l),
                        Base::Deref(l) => read.insert(l),
                    };
                    continue;
                }
                if let Stmt::Assign(_, rv) = &s.kind {
                    for o in operands(rv) {
                        if let Operand::Addr(Place { base: Base::Local(l), .. }) = o {
                            seen.addressed.insert(*l);
                        }
                    }
                }
                reads(&s.kind, &mut |l| {
                    read.insert(l);
                });
            }
            if let Terminator::Branch { cond: o, .. } | Terminator::Fail { message: o, .. } = &b.term {
                read.extend(local(o));
            }
        }
        seen.dying = let_go.difference(&read).copied().collect();
        seen
    }
}

fn operands(rv: &Rvalue) -> Vec<&Operand> {
    match rv {
        Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => vec![o],
        Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => vec![a, b],
        Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => vec![a, b, c],
    }
}

fn base(p: &Place) -> LocalId {
    match p.base {
        Base::Local(l) | Base::Deref(l) => l,
    }
}

fn local(o: &Operand) -> Option<LocalId> {
    match o {
        Operand::Copy(p) | Operand::Addr(p) => Some(base(p)),
        Operand::Const(_) => None,
    }
}

/// The locals a statement reads: those it only sets are not among them.
fn reads(s: &Stmt, f: &mut impl FnMut(LocalId)) {
    let set = |p: &Place, f: &mut dyn FnMut(LocalId)| {
        if let Base::Deref(l) = p.base {
            f(l);
        }
    };
    match s {
        Stmt::Assign(dst, rv) => {
            set(dst, f);
            operands(rv).into_iter().filter_map(local).for_each(&mut *f);
        }
        Stmt::Copy { dst, src } => {
            set(dst, f);
            f(base(src));
        }
        Stmt::Call { dest, callee, args } => {
            if let Some(d) = dest {
                set(d, f);
            }
            if let Some(p) = callee.place() {
                f(base(p));
            }
            args.iter().filter_map(local).for_each(&mut *f);
        }
    }
}

/// A place of a local that holds a reference, always or for some values,
/// and that of its method table when it is a trait value.
struct Held {
    at: Place,
    table: Option<Place>,
}

/// The references the local `l` may hold, in the order they are counted.
fn held(program: &Program, func: &Function, l: LocalId) -> Vec<Held> {
    match func.locals[l.0 as usize] {
        MTy::Ptr => vec![Held { at: Place::local(l, MTy::Ptr), table: None }],
        MTy::Agg(layout) => {
            let place = |offset| Place { base: Base::Local(l), offset, ty: MTy::Ptr };
            let refs = program.layout(layout).refs.iter();
            refs.map(|r| Held {
                at: place(r.offset),
                table: (r.kind == RcKind::Dyn).then(|| place(r.offset + program.ptr_bytes)),
            })
            .collect()
        }
        _ => Vec::new(),
    }
}

/// The statement of the block that copies what `l` holds, retained just
/// before `i`, to its new owner, when nothing before it can fail or
/// touches `l`.
fn copied(block: &Block, i: usize, l: LocalId, held: &[Held]) -> Option<usize> {
    for (k, s) in block.stmts.iter().enumerate().skip(i) {
        if s.unwind.is_some() {
            return None;
        }
        let whole = |dst: &Place, src: &Place| {
            src.base == Base::Local(l)
                && base(dst) != l
                && src.offset == 0
                && (src.ty.is_agg() || matches!(held, [h] if h.at == *src))
        };
        match &s.kind {
            Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src))) if whole(dst, src) => return Some(k),
            Stmt::Copy { dst, src } if whole(dst, src) => return Some(k),
            _ => {}
        }
        if mentions(&s.kind, l) {
            return None;
        }
    }
    None
}

fn mentions(s: &Stmt, l: LocalId) -> bool {
    let mut found = match s {
        Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => base(dst) == l,
        Stmt::Call { dest, .. } => dest.is_some_and(|d| base(&d) == l),
    };
    reads(s, &mut |x| found |= x == l);
    found
}

/// The locals that may point to what `l` holds without a reference of
/// their own: copied from it, or read through it. The copy at `but` is the
/// new owner.
fn aliases(func: &Function, l: LocalId, but: (usize, usize)) -> HashSet<LocalId> {
    let mut edges: HashMap<LocalId, Vec<LocalId>> = HashMap::new();
    for (b, block) in func.blocks.iter().enumerate() {
        for (k, s) in block.stmts.iter().enumerate() {
            let (dst, from): (&Place, Vec<LocalId>) = match &s.kind {
                Stmt::Assign(dst, rv) if dst.ty == MTy::Ptr || dst.ty.is_agg() => {
                    (dst, operands(rv).into_iter().filter_map(local).collect())
                }
                Stmt::Copy { dst, src } => (dst, vec![base(src)]),
                _ => continue,
            };
            let Base::Local(d) = dst.base else { continue };
            // A copy counted just before has a reference of its own.
            let counted = k > 0
                && matches!((&s.kind, retained(&block.stmts[k - 1].kind)),
                    (Stmt::Assign(_, Rvalue::Use(Operand::Copy(src))) | Stmt::Copy { src, .. }, Some(p))
                        if p.base == src.base && p.offset >= src.offset && (src.ty.is_agg() || p.offset == src.offset));
            if (b, k) == but || counted {
                continue;
            }
            for x in from {
                edges.entry(x).or_default().push(d);
            }
        }
    }
    let mut out = HashSet::new();
    let mut queue = vec![l];
    while let Some(x) = queue.pop() {
        for d in edges.get(&x).into_iter().flatten() {
            if *d != l && out.insert(*d) {
                queue.push(*d);
            }
        }
    }
    out
}

/// Where `l` may be read from statement `at` on before it is set again.
/// Letting go of `own`, which it holds, does not count, nor does moving it
/// to a local that only does that: both do nothing once it is empty.
fn read_after(func: &Function, seen: &Seen, at: (usize, usize), l: LocalId, own: &[Held]) -> Option<Loc> {
    let whole = func.locals[l.0 as usize];
    let mut queue = vec![at];
    let mut entered: HashSet<usize> = HashSet::new();
    let go = |to: Option<BlockId>, queue: &mut Vec<(usize, usize)>, entered: &mut HashSet<usize>| {
        if let Some(b) = to
            && entered.insert(b.0 as usize)
        {
            queue.push((b.0 as usize, 0));
        }
    };
    'paths: while let Some((b, from)) = queue.pop() {
        let block = &func.blocks[b];
        for (i, s) in block.stmts.iter().enumerate().skip(from) {
            if let Some(end) = lets_go(func, own, (b, i)) {
                queue.push(end);
                continue 'paths;
            }
            let empty = !own.is_empty()
                && (released(&s.kind).is_some_and(|p| own.iter().any(|h| h.at == p))
                    || match &s.kind {
                        Stmt::Assign(Place { base: Base::Local(t), .. }, Rvalue::Use(Operand::Copy(src)))
                        | Stmt::Copy { dst: Place { base: Base::Local(t), .. }, src } => {
                            src.base == Base::Local(l) && seen.dying.contains(t)
                        }
                        _ => false,
                    });
            if !empty {
                let mut read = false;
                reads(&s.kind, &mut |x| read |= x == l);
                if read {
                    return Some(s.loc);
                }
            }
            go(s.unwind, &mut queue, &mut entered);
            let set = match &s.kind {
                Stmt::Assign(dst, _) | Stmt::Copy { dst, .. } => Some(*dst),
                Stmt::Call { dest, .. } => *dest,
            };
            if set.is_some_and(|d| d.base == Base::Local(l) && d.offset == 0 && d.ty == whole) {
                continue 'paths;
            }
        }
        go(block.unwind, &mut queue, &mut entered);
        if let Some(end) = lets_go(func, own, (b, block.stmts.len())) {
            queue.push(end);
            continue;
        }
        match &block.term {
            Terminator::Goto(t) => go(Some(*t), &mut queue, &mut entered),
            Terminator::Branch { cond, then, els } => {
                if local(cond) == Some(l) {
                    return Some(block.term_loc);
                }
                go(Some(*then), &mut queue, &mut entered);
                go(Some(*els), &mut queue, &mut entered);
            }
            Terminator::Return if func.ret_local == Some(l) => return Some(block.term_loc),
            Terminator::Fail { message, .. } if local(message) == Some(l) => return Some(block.term_loc),
            _ => {}
        }
    }
    None
}

/// The end of the statements from `at` on that test which of `own` is held
/// and let go of it, when they do.
fn lets_go(func: &Function, own: &[Held], at: (usize, usize)) -> Option<(usize, usize)> {
    let l = base(&own.first()?.at);
    let (place, _) = tested(&func.blocks[at.0], at.1)?;
    (place.base == Base::Local(l)).then(|| group(func, own, at, true))?.map(|g| g.end)
}
