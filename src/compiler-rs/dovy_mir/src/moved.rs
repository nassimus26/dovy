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
//! the tests that count them go with them. What a `match`, a `?` or a `??`
//! takes out of such a variable moves alone, when the rest is only let go
//! of, and so does a field of an object made here, when nothing else of
//! the object is read again. What is taken out may itself be a `T?`, whose
//! flag says whether there is anything to count.
//!
//! What a variable was emptied of is then not released either, where it is
//! empty on every way there ([`empty`]).

use crate::fast::{Before, HashMap, HashSet};
use crate::{
    Base, BinOp, Block, BlockId, Callee, Const, FuncId, Function, Loc, LocalId, MTy, Operand, Place, Program, RcKind,
    RuntimeFn, Rvalue, Statement, Stmt, Terminator,
};

/// The locals released somewhere, which own what they hold. They are noted
/// before [`crate::opt::moves`], which cancels releases: after it, a local
/// whose reference went to a new owner would look like a mere name of the
/// local it was copied from.
pub(crate) fn owners(func: &Function) -> HashSet<LocalId> {
    let places = func.blocks.iter().flat_map(|b| &b.stmts).filter_map(|s| released(&s.kind));
    places.filter(|p| matches!(p.base, Base::Local(_))).map(|p| base(&p)).collect()
}

/// `owners` are the locals that owned what they held before any release
/// was cancelled.
pub(crate) fn last_uses(program: &Program, func: &mut Function, owners: HashSet<LocalId>) {
    nulls(func);
    let retains = |b: &Block| b.stmts.iter().any(|s| retained(&s.kind).is_some());
    if !func.blocks.iter().any(retains) {
        return;
    }
    settle(func);
    let seen = Seen::of(func, owners);
    for b in 0..func.blocks.len() {
        let mut i = 0;
        while i <= func.blocks[b].stmts.len() {
            if moved(program, func, &seen, (b, i)) {
                continue;
            }
            match taken(program, func, &seen, (b, i), &mut |_, _| false) {
                Some(field) => take(func, (b, i), field),
                None => i += 1,
            }
        }
    }
}

/// The same for the fields of objects that were given to calls: once every
/// function is lowered, what each does with what it is given is known.
pub(crate) fn fields_taken(program: &mut Program) {
    let mut looks = HashMap::default();
    for f in 0..program.functions.len() {
        let func = &program.functions[f];
        let read = |s: &Statement| matches!(retained(&s.kind), Some(Place { base: Base::Deref(_), .. }));
        if !func.blocks.iter().any(|b| b.stmts.iter().any(read)) {
            continue;
        }
        // `taken` asks for no owner.
        let seen = Seen::of(func, HashSet::default());
        if !seen.makes {
            continue;
        }
        for b in 0..program.functions[f].blocks.len() {
            let mut i = 0;
            while i < program.functions[f].blocks[b].stmts.len() {
                let func = &program.functions[f];
                match taken(program, func, &seen, (b, i), &mut |g, k| only_looks(program, g, k, &mut looks)) {
                    Some(field) => take(&mut program.functions[f], (b, i), field),
                    None => i += 1,
                }
            }
        }
    }
}

/// Whether the function `g` only looks at the object given as its argument
/// `k`, and so does every function it gives it to: when it returns, nothing
/// new refers to the object.
fn only_looks(program: &Program, g: FuncId, k: usize, known: &mut HashMap<(FuncId, usize), bool>) -> bool {
    if let Some(r) = known.get(&(g, k)) {
        return *r;
    }
    let mut met = HashSet::from_iter([(g, k)]);
    let mut queue = vec![(g, k)];
    while let Some(at) = queue.pop() {
        let next = match known.get(&at) {
            Some(true) => continue,
            Some(false) => None,
            None => given_on(&program.functions[at.0.0 as usize], at.1),
        };
        let Some(next) = next else {
            known.insert((g, k), false);
            return false;
        };
        for to in next {
            if met.insert(to) {
                queue.push(to);
            }
        }
    }
    known.extend(met.into_iter().map(|at| (at, true)));
    true
}

/// The calls that `func` gives its argument `k` to, when it keeps that
/// object in its own locals only; none when it may keep it elsewhere. The
/// counts of those locals end with the function.
fn given_on(func: &Function, k: usize) -> Option<Vec<(FuncId, usize)>> {
    let names = names_of(func, *func.params.get(k)?);
    if func.ret_local.iter().chain(&func.exn).any(|l| names.contains(l)) {
        return None;
    }
    let named = |p: &Place| matches!(p.base, Base::Local(l) if names.contains(&l));
    let inside = |p: &Place| matches!(p.base, Base::Deref(l) if names.contains(&l));
    let mut out = Vec::new();
    for s in func.blocks.iter().zip(reached(func)).filter(|(_, r)| *r).flat_map(|(b, _)| &b.stmts) {
        match &s.kind {
            Stmt::Assign(d, rv) => {
                let copied = matches!(rv, Rvalue::Use(Operand::Copy(p)) if named(p));
                if copied && !named(d) {
                    return None;
                }
                let tested = matches!(rv, Rvalue::Bin(BinOp::Eq | BinOp::Ne, ..));
                for o in operands(rv) {
                    match o {
                        Operand::Copy(p) if named(p) && !copied && !tested => return None,
                        Operand::Addr(p) if named(p) || inside(p) => return None,
                        _ => {}
                    }
                }
            }
            Stmt::Copy { dst, src } => {
                if named(dst) || named(src) {
                    return None;
                }
            }
            Stmt::Call { callee, args, .. } => {
                if callee.place().is_some_and(named) {
                    return None;
                }
                for (i, o) in args.iter().enumerate() {
                    match (o, callee) {
                        (Operand::Copy(p), Callee::Func(h)) if named(p) => out.push((*h, i)),
                        (
                            Operand::Copy(p),
                            Callee::Runtime(
                                RuntimeFn::Retain | RuntimeFn::Release | RuntimeFn::IsA | RuntimeFn::Identity,
                            ),
                        ) if named(p) => {}
                        // The address of a field is lent for the call.
                        (Operand::Addr(p), Callee::Func(_) | Callee::Runtime(_)) if inside(p) => {}
                        (Operand::Copy(p), _) if named(p) => return None,
                        (Operand::Addr(p), _) if named(p) || inside(p) => return None,
                        _ => {}
                    }
                }
            }
        }
    }
    Some(out)
}

/// Neither count nor release what a local was emptied of, where nothing was
/// written there since on any way to the statement: what a variable gave
/// away ([`last_uses`]), and what it holds before it is given a value.
pub(crate) fn empty(program: &Program, func: &mut Function) {
    // A trait value with no table holds nothing.
    let counted = |s: &Statement| match &s.kind {
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::RetainDyn | RuntimeFn::ReleaseDyn), args } => {
            match args[..] {
                [_, Operand::Copy(table)] => Some(table),
                _ => None,
            }
        }
        _ => retained(&s.kind).or_else(|| released(&s.kind)),
    };
    let null = |s: &Statement| match &s.kind {
        Stmt::Assign(d @ Place { base: Base::Local(_), .. }, Rvalue::Use(Operand::Const(Const::Int(0, _)))) => Some(*d),
        _ => None,
    };
    // The places followed: those counted or released, and written null.
    let mut slots: Vec<(LocalId, u32)> = Vec::new();
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        if let Some(p @ Place { base: Base::Local(l), .. }) = counted(s) {
            slots.push((l, p.offset));
        }
    }
    slots.sort_unstable();
    slots.dedup();
    let mut kept = vec![false; slots.len()];
    let of = |slots: &[(LocalId, u32)], l: LocalId| {
        let first = slots.partition_point(|s| s.0 < l);
        first..first + slots[first..].partition_point(|s| s.0 == l)
    };
    for d in func.blocks.iter().flat_map(|b| &b.stmts).filter_map(null) {
        for k in of(&slots, base(&d)) {
            kept[k] |= d.offset <= slots[k].1 && slots[k].1 + program.ptr_bytes <= d.offset + program.size_of(d.ty);
        }
    }
    let addressed: HashSet<LocalId> = crate::opt::addressed_locals(func).into_iter().collect();
    let mut k = 0;
    slots.retain(|s| {
        k += 1;
        kept[k - 1] && !addressed.contains(&s.0)
    });
    if slots.is_empty() {
        return;
    }
    // What a statement does to the places that are empty.
    let step = |s: &Statement, at: &mut [bool]| {
        let dst = match &s.kind {
            Stmt::Assign(d, _) | Stmt::Copy { dst: d, .. } => *d,
            Stmt::Call { dest: Some(d), .. } => *d,
            Stmt::Call { .. } => return,
        };
        let Base::Local(l) = dst.base else { return };
        let (start, end) = (dst.offset, dst.offset + program.size_of(dst.ty));
        let nulls = null(s).is_some();
        for k in of(&slots, l) {
            let (from, to) = (slots[k].1, slots[k].1 + program.ptr_bytes);
            if from < end && start < to {
                at[k] = nulls && start <= from && to <= end;
            }
        }
    };
    let n = slots.len();
    let mut known: Vec<Option<Vec<bool>>> = vec![None; func.blocks.len()];
    known[0] = Some(vec![false; n]);
    let mut queue = vec![0];
    while let Some(b) = queue.pop() {
        let mut at = known[b].clone().unwrap_or_default();
        let mut go = |to: BlockId, at: &[bool]| match &mut known[to.0 as usize] {
            Some(was) => {
                let mut less = false;
                for (w, a) in was.iter_mut().zip(at) {
                    less |= *w && !*a;
                    *w &= *a;
                }
                if less {
                    queue.push(to.0 as usize);
                }
            }
            new => {
                *new = Some(at.to_vec());
                queue.push(to.0 as usize);
            }
        };
        let block = &func.blocks[b];
        for s in &block.stmts {
            // A call that fails may have written its result or not.
            let before = (s.unwind.is_some() || block.unwind.is_some()).then(|| at.clone());
            step(s, &mut at);
            if let Some(before) = before {
                let both: Vec<bool> = before.iter().zip(&at).map(|(x, y)| *x && *y).collect();
                for to in s.unwind.iter().chain(&block.unwind) {
                    go(*to, &both);
                }
            }
        }
        if let Some(to) = block.unwind {
            go(to, &at);
        }
        match block.term {
            Terminator::Goto(t) => go(t, &at),
            Terminator::Branch { then, els, .. } => {
                go(then, &at);
                go(els, &at);
            }
            _ => {}
        }
    }
    for (b, block) in func.blocks.iter_mut().enumerate() {
        let Some(mut at) = known[b].take() else { continue };
        block.stmts.retain(|s| {
            let nothing = counted(s).is_some_and(
                |p| matches!(p.base, Base::Local(l) if slots.binary_search(&(l, p.offset)).is_ok_and(|k| at[k])),
            );
            step(s, &mut at);
            !nothing
        });
    }
}

/// Count nothing where the block itself wrote `null`, as in a `weak` field
/// that starts with none.
fn nulls(func: &mut Function) {
    let null = |o: &Operand| matches!(o, Operand::Const(Const::Int(0, _)));
    for block in &mut func.blocks {
        let mut i = 0;
        while i < block.stmts.len() {
            let empty = match &block.stmts[i].kind {
                Stmt::Call {
                    dest: None,
                    callee: Callee::Runtime(RuntimeFn::Retain | RuntimeFn::RetainStr | RuntimeFn::WeakRetain),
                    args,
                } => match &args[..] {
                    [Operand::Copy(p)] if matches!(p.base, Base::Local(_)) => {
                        let last = block.stmts[..i].iter().rev().find(|s| mentions(&s.kind, base(p)));
                        matches!(last.map(|s| &s.kind), Some(Stmt::Assign(d, Rvalue::Use(o))) if d == p && null(o))
                    }
                    [o] => null(o),
                    _ => false,
                },
                _ => false,
            };
            if empty {
                block.stmts.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

/// Settle each test of a flag that its own block wrote, as in a `T?` made
/// from `null`, which holds nothing to count.
fn settle(func: &mut Function) {
    let mut settled = false;
    for block in &mut func.blocks {
        let Terminator::Branch { cond: Operand::Copy(cond), then, els } = &block.term else { continue };
        let Base::Local(l) = cond.base else { continue };
        let last = block.stmts.iter().rev().find(|s| mentions(&s.kind, l));
        if let Some(Stmt::Assign(d, Rvalue::Use(Operand::Const(Const::Int(v, _))))) = last.map(|s| &s.kind)
            && d == cond
        {
            block.term = Terminator::Goto(if *v == 0 { *els } else { *then });
            settled = true;
        }
    }
    if !settled {
        return;
    }
    // What only the other answer led to counts nothing.
    let reached = reached(func);
    for (block, _) in func.blocks.iter_mut().zip(reached).filter(|(_, r)| !r) {
        block.stmts.clear();
        block.term = Terminator::Unreachable;
    }
}

/// The blocks that some path from the start of the function goes through.
/// What follows a `return` is in none.
pub(crate) fn reached(func: &Function) -> Vec<bool> {
    let mut reached = vec![false; func.blocks.len()];
    let mut queue = vec![BlockId(0)];
    while let Some(b) = queue.pop() {
        if std::mem::replace(&mut reached[b.0 as usize], true) {
            continue;
        }
        let block = &func.blocks[b.0 as usize];
        queue.extend(block.unwind);
        queue.extend(block.stmts.iter().filter_map(|s| s.unwind));
        match block.term {
            Terminator::Goto(t) => queue.push(t),
            Terminator::Branch { then, els, .. } => queue.extend([then, els]),
            _ => {}
        }
    }
    reached
}

/// Whether what is counted from `at` on, if anything is, became a move.
fn moved(program: &Program, func: &mut Function, seen: &Seen, at: (usize, usize)) -> bool {
    let Some(named) = first(&func.blocks[at.0], at.1) else { return false };
    let from = seen.owner(func, named, at);
    let l = base(&from);
    if seen.addressed.contains(&l)
        || (func.params.contains(&l) && !func.given.contains(&l))
        || func.ret_local == Some(l)
        || func.exn == Some(l)
    {
        return false;
    }
    let held = held(program, func, l);
    if held.is_empty() || !held.iter().all(|h| seen.owned(&h.at)) {
        return false;
    }
    let whole = if named == l { group(func, &held, at, false) } else { None };
    let whole = whole.and_then(|g| {
        let whole = |dst: &Place, src: &Place| {
            src.base == Base::Local(l)
                && base(dst) != l
                && src.offset == 0
                && (src.ty.is_agg() || matches!(&held[..], [h] if h.at == *src))
        };
        let k = copied(&func.blocks[g.end.0], g.end.1, l, whole)?;
        Some((g, k, held.iter().collect()))
    });
    let found = whole
        .or_else(|| part(program, func, &held, named, from, at))
        .or_else(|| if named == l { choice(program, func, &held, at) } else { None });
    let Some((group, k, gone)) = found else { return false };
    let (to, from) = group.end;
    if again(func, seen, (to, k + 1), (named, l), &held)
        || aliases(func, l, (to, k)).into_iter().any(|a| read_after(func, seen, (to, k + 1), a, &[]).is_some())
    {
        return false;
    }
    let loc = func.blocks[to].stmts[k].loc;
    let mut emptied: Vec<Place> = Vec::new();
    for h in gone {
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

/// Where the header of an object has the address of its type.
const TYPE_INFO: u32 = 8;

/// The field whose value is counted at `(b, i)`, when it can move out of its
/// object instead: one that was made here, that nothing but locals ever
/// held, and of which nothing is read any more, as in `return Box(t).t`.
/// `looks` says whether a call only looks at what it is given as an
/// argument.
fn taken(
    program: &Program,
    func: &Function,
    seen: &Seen,
    (b, i): (usize, usize),
    looks: &mut dyn FnMut(FuncId, usize) -> bool,
) -> Option<Place> {
    let stmts = &func.blocks[b].stmts;
    let s = stmts.get(i)?;
    // A trait value has a second word, which says how to let go of it.
    let dynamic = matches!(&s.kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::RetainDyn), .. });
    let Some(at @ Place { base: Base::Deref(object), .. }) = retained(&s.kind).filter(|_| !dynamic) else {
        return None;
    };
    if !seen.made.contains(&object) {
        return None;
    }
    let (dst, src) = match stmts.get(i + 1) {
        Some(Statement { kind: Stmt::Assign(d, Rvalue::Use(Operand::Copy(s))), unwind: None, .. })
        | Some(Statement { kind: Stmt::Copy { dst: d, src: s }, unwind: None, .. }) => (*d, *s),
        _ => return None,
    };
    let one = match src.ty {
        MTy::Agg(l) => program.layout(l).refs.len() == 1,
        _ => src.offset == at.offset,
    };
    let inside = at.offset >= src.offset && at.offset + program.ptr_bytes <= src.offset + program.size_of(src.ty);
    if src.base != at.base || !one || !inside {
        return None;
    }
    let names = own_object(program, func, object, looks)?;
    if names.contains(&base(&dst)) {
        return None;
    }
    let after = (b, i + 2);
    for &n in &names {
        let own = [Held { at: Place::local(n, MTy::Ptr), table: None }];
        if read_after(func, seen, after, n, &own).is_some()
            || aliases(func, n, (b, i + 1))
                .into_iter()
                .any(|a| !names.contains(&a) && read_after(func, seen, after, a, &[]).is_some())
        {
            return None;
        }
    }
    Some(Place { ty: MTy::Ptr, ..at })
}

/// Move what is counted at `(b, i)` out of `field`: it is emptied, and the
/// object lets go of nothing there when it ends.
fn take(func: &mut Function, (b, i): (usize, usize), field: Place) {
    let loc = func.blocks[b].stmts[i + 1].loc;
    let empty = Stmt::Assign(field, Rvalue::Use(Operand::Const(Const::Int(0, MTy::Ptr))));
    func.blocks[b].stmts.insert(i + 2, Statement { kind: empty, loc, unwind: None });
    func.blocks[b].stmts.remove(i);
}

/// Adds to `out` the locals given a new object, and those these are copied
/// to; whether there are any.
fn made(func: &Function, out: &mut Locals) -> bool {
    let mut any = false;
    loop {
        let mut more = false;
        for s in func.blocks.iter().flat_map(|b| &b.stmts) {
            match &s.kind {
                Stmt::Call { dest: Some(d), callee: Callee::Runtime(RuntimeFn::Alloc), .. } => {
                    more |= out.insert(base(d));
                }
                Stmt::Assign(d, Rvalue::Use(Operand::Copy(Place { base: Base::Local(s), .. }))) if out.contains(s) => {
                    more |= out.insert(base(d));
                }
                _ => {}
            }
        }
        any |= more;
        if !more {
            return any;
        }
    }
}

/// The locals that may name the object in `x`: those it is copied to or
/// from.
fn names_of(func: &Function, x: LocalId) -> HashSet<LocalId> {
    let word = |p: &Place| matches!(p, Place { base: Base::Local(_), offset: 0, ty: MTy::Ptr });
    let mut names = HashSet::from_iter([x]);
    loop {
        let before = names.len();
        for s in func.blocks.iter().flat_map(|b| &b.stmts) {
            if let Stmt::Assign(d, Rvalue::Use(Operand::Copy(s))) = &s.kind
                && word(d)
                && word(s)
                && (names.contains(&base(d)) || names.contains(&base(s)))
            {
                names.extend([base(d), base(s)]);
            }
        }
        if names.len() == before {
            return names;
        }
    }
}

/// The locals that name the object in `x`, when it was made in this
/// function, runs no `close()`, and nothing but these locals ever held it:
/// its end is where they let go of it.
fn own_object(
    program: &Program,
    func: &Function,
    x: LocalId,
    looks: &mut dyn FnMut(FuncId, usize) -> bool,
) -> Option<HashSet<LocalId>> {
    let names = names_of(func, x);
    if func.params.iter().chain(&func.ret_local).chain(&func.exn).any(|l| names.contains(l)) {
        return None;
    }
    let named = |p: &Place| matches!(p.base, Base::Local(l) if names.contains(&l));
    let reached = |p: &Place| matches!(p.base, Base::Deref(l) if names.contains(&l));
    let mut made = 0;
    let mut typed = false;
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        match &s.kind {
            Stmt::Assign(d, rv) => {
                let null = matches!(rv, Rvalue::Use(Operand::Const(Const::Int(0, _))));
                let copied = matches!(rv, Rvalue::Use(Operand::Copy(p)) if named(p));
                // Given something else, or kept somewhere else.
                if named(d) && !null && !copied || copied && !named(d) {
                    return None;
                }
                let tested = matches!(rv, Rvalue::Bin(BinOp::Eq | BinOp::Ne, ..));
                for o in operands(rv) {
                    match o {
                        Operand::Copy(p) if named(p) && !copied && !tested => return None,
                        Operand::Addr(p) if named(p) || reached(p) => return None,
                        _ => {}
                    }
                }
                if reached(d)
                    && d.offset == TYPE_INFO
                    && let Rvalue::Use(Operand::Const(Const::TypeInfo(t))) = rv
                {
                    let mut at = Some(*t);
                    while let Some(t) = at {
                        let info = &program.type_infos[t.0 as usize];
                        if info.close.is_some() {
                            return None;
                        }
                        at = info.parent;
                    }
                    typed = true;
                }
            }
            Stmt::Copy { dst, src } => {
                if named(dst) || named(src) {
                    return None;
                }
            }
            Stmt::Call { dest, callee, args } => {
                if dest.is_some_and(|d| named(&d)) {
                    if !matches!(callee, Callee::Runtime(RuntimeFn::Alloc)) {
                        return None;
                    }
                    made += 1;
                }
                let ends = matches!(callee, Callee::Runtime(RuntimeFn::Release));
                let kept = |(k, o): (usize, &Operand)| match (o, callee) {
                    (Operand::Copy(p), Callee::Func(g)) => named(p) && !looks(*g, k),
                    (Operand::Copy(p), _) => named(p) && !ends,
                    (Operand::Addr(p), _) => named(p),
                    (Operand::Const(_), _) => false,
                };
                if args.iter().enumerate().any(kept) || callee.place().is_some_and(|p| named(p) || reached(p)) {
                    return None;
                }
            }
        }
    }
    let tests = |t: &Terminator| matches!(t, Terminator::Branch { cond: Operand::Copy(p), .. } if named(p));
    (made == 1 && typed && !func.blocks.iter().any(|b| tests(&b.term))).then_some(names)
}

/// Some of what an owner holds, retained from `at` on and then copied to a
/// new owner: the statements that retain it, the one that copies it and
/// the references that go. `named` is the owner, or a local that was given
/// what is at `from` in it.
fn part<'a>(
    program: &Program,
    func: &Function,
    held: &'a [Held],
    named: LocalId,
    from: Place,
    at: (usize, usize),
) -> Option<(Group, usize, Vec<&'a Held>)> {
    let stmts = &func.blocks[at.0].stmts;
    let mut end = at.1;
    let mut gone = Vec::new();
    let mut offsets = Vec::new();
    while let Some(p) = stmts.get(end).and_then(|s| retained(&s.kind))
        && p.base == Base::Local(named)
    {
        let owner = Place { offset: p.offset + from.offset, ..from };
        // Another variant may hold something else at the same place.
        let dynamic = matches!(&stmts[end].kind, Stmt::Call { callee: Callee::Runtime(RuntimeFn::RetainDyn), .. });
        gone.push(held.iter().find(|h| h.at.offset == owner.offset && h.table.is_some() == dynamic)?);
        offsets.push(p.offset);
        end += 1;
    }
    if gone.is_empty() {
        return None;
    }
    let covers = |src: &Place| {
        let size = program.size_of(src.ty);
        src.base == Base::Local(named)
            && offsets.iter().all(|o| *o >= src.offset && o + program.ptr_bytes <= src.offset + size)
    };
    for (k, s) in stmts.iter().enumerate().skip(end) {
        if s.unwind.is_some() {
            return None;
        }
        if let Stmt::Assign(dst, Rvalue::Use(Operand::Copy(src))) | Stmt::Copy { dst, src } = &s.kind
            && covers(src)
            && base(dst) != named
            && base(dst) != base(&from)
        {
            return Some((Group { end: (at.0, end), ..Group::default() }, k, gone));
        }
        if mentions(&s.kind, named) || mentions(&s.kind, base(&from)) {
            return None;
        }
    }
    None
}

/// The same for a part that says itself what it holds, such as the `T?` of
/// a `Result<T?, E>`: `group` counts it, and the part is all that the
/// tests look at, so what is emptied after the copy is of the part alone.
fn choice<'a>(
    program: &Program,
    func: &Function,
    held: &'a [Held],
    at: (usize, usize),
) -> Option<(Group, usize, Vec<&'a Held>)> {
    let l = base(&held.first()?.at);
    // The first reference counted, past the tests before it.
    let (mut b, mut i) = at;
    let mut far = 0;
    let place = loop {
        if let Some(p) = func.blocks[b].stmts.get(i).and_then(|s| retained(&s.kind)) {
            break p;
        }
        far += 1;
        let (p, (then, _)) = tested(&func.blocks[b], i).filter(|_| far <= held.len())?;
        if p.base != Base::Local(l) {
            return None;
        }
        (b, i) = (then.0 as usize, 0);
    };
    for first in (0..held.len()).filter(|k| held[*k].at == place) {
        for end in first + 1..=held.len() {
            let some = &held[first..end];
            let Some(group) = group(func, some, at, false) else { continue };
            let size = |p: &Place| program.size_of(p.ty);
            let part = |dst: &Place, src: &Place| {
                let within = |p: &Place| p.offset >= src.offset && p.offset + size(p) <= src.offset + size(src);
                let inside = |k: usize| within(&held[k].at);
                src.base == Base::Local(l)
                    && base(dst) != l
                    && group.tests.iter().all(within)
                    && (0..held.len()).all(|k| inside(k) == (first..end).contains(&k))
            };
            if let Some(k) = copied(&func.blocks[group.end.0], group.end.1, l, part) {
                return Some((group, k, some.iter().collect()));
            }
        }
    }
    None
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
#[derive(Default)]
struct Group {
    /// The first statement after them.
    end: (usize, usize),
    /// The blocks that hold nothing else.
    inside: Vec<usize>,
    /// What says whether there is anything to count.
    tests: Vec<Place>,
}

/// The statements from `at` on that retain, or release, each of `held`.
fn group(func: &Function, held: &[Held], at: (usize, usize), release: bool) -> Option<Group> {
    let l = base(&held.first()?.at);
    let (mut b, mut i) = at;
    let mut left = held.iter();
    let mut inside = Vec::new();
    let mut tests = Vec::new();
    // Where each test that holds joins the path on which it does not.
    let mut joins: Vec<usize> = Vec::new();
    loop {
        if joins.is_empty() && left.len() == 0 {
            return Some(Group { end: (b, i), inside, tests });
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
            tests.push(p);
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
/// `@NoCount`, which is about `named`.
fn again(func: &mut Function, seen: &Seen, at: (usize, usize), (named, l): (LocalId, LocalId), held: &[Held]) -> bool {
    let read = read_after(func, seen, at, l, held);
    if let Some(kept) = func.marks.kept.get_mut(&named) {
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
    /// The places released somewhere: their locals own what they hold. In
    /// the order of the locals.
    owns: Vec<Place>,
    /// The locals that owned what they held as lowering left the function.
    owners: HashSet<LocalId>,
    /// The locals whose address is kept in another.
    addressed: Locals,
    /// The locals that are only ever set and released.
    dying: Locals,
    /// The locals given a part of another local, in one place only, and the
    /// block where they are. In the order of the locals.
    bound: Vec<(LocalId, Place, usize)>,
    /// The locals that may name an object made here.
    made: Locals,
    /// Whether there are any of these.
    makes: bool,
    /// The blocks that go to each block.
    before: Before,
}

impl Seen {
    fn of(func: &Function, owners: HashSet<LocalId>) -> Seen {
        let mut seen = Seen {
            owns: Vec::new(),
            owners,
            addressed: Locals::of(func),
            dying: Locals::of(func),
            bound: Vec::new(),
            made: Locals::of(func),
            makes: false,
            before: Before::of(func, |_| true),
        };
        seen.makes = made(func, &mut seen.made);
        seen.bind(func);
        let mut read = Locals::of(func);
        for l in func.params.iter().copied().chain(func.ret_local).chain(func.exn) {
            read.insert(l);
        }
        for b in &func.blocks {
            for s in &b.stmts {
                if let Some(p) = released(&s.kind) {
                    match p.base {
                        Base::Local(_) => seen.owns.push(p),
                        Base::Deref(l) => _ = read.insert(l),
                    }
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
            if let Terminator::Branch { cond: o, .. } | Terminator::Fail { message: o, .. } = &b.term
                && let Some(l) = local(o)
            {
                read.insert(l);
            }
        }
        for p in seen.owns.iter().map(base).filter(|l| !read.contains(l)) {
            seen.dying.insert(p);
        }
        seen.owns.sort_by_key(base);
        seen
    }

    /// Whether the place `p` of a local is released somewhere.
    fn owned(&self, p: &Place) -> bool {
        let first = self.owns.partition_point(|o| base(o) < base(p));
        self.owns[first..].iter().take_while(|o| base(o) == base(p)).any(|o| o == p)
    }

    /// Find the names a part of a local has.
    fn bind(&mut self, func: &Function) {
        let mut set = vec![0usize; func.locals.len()];
        for (b, block) in func.blocks.iter().enumerate() {
            for s in &block.stmts {
                let (dst, src) = match &s.kind {
                    // Emptied, as before it is first given a value.
                    Stmt::Assign(_, Rvalue::Use(Operand::Const(_))) => continue,
                    Stmt::Assign(d, Rvalue::Use(Operand::Copy(s))) | Stmt::Copy { dst: d, src: s } => {
                        (Some(*d), Some(*s))
                    }
                    Stmt::Assign(d, _) => (Some(*d), None),
                    Stmt::Call { dest, .. } => (*dest, None),
                };
                let Some(Place { base: Base::Local(x), offset, ty }) = dst else { continue };
                set[x.0 as usize] += 1;
                if let Some(src) = src
                    && offset == 0
                    && ty == func.locals[x.0 as usize]
                    && matches!(src.base, Base::Local(l) if l != x)
                {
                    self.bound.push((x, src, b));
                }
            }
        }
        self.bound.retain(|(x, ..)| set[x.0 as usize] == 1 && !func.params.contains(x));
        self.bound.sort_unstable_by_key(|(x, ..)| *x);
    }

    /// Where the references that `x` names are owned: in the local it was
    /// given a part of on every path to `at`, when it owns none itself.
    fn owner(&self, func: &Function, x: LocalId, at: (usize, usize)) -> Place {
        let own = Place::local(x, func.locals[x.0 as usize]);
        if self.owners.contains(&x) {
            return own;
        }
        let Ok(k) = self.bound.binary_search_by_key(&x, |(x, ..)| *x) else { return own };
        let (_, from, block) = self.bound[k];
        let sets = |s: &Statement, l: LocalId| {
            let dst = match &s.kind {
                Stmt::Assign(d, _) | Stmt::Copy { dst: d, .. } => Some(d),
                Stmt::Call { dest, .. } => dest.as_ref(),
            };
            dst.is_some_and(|d| d.base == Base::Local(l))
        };
        let (mut b, mut end) = at;
        // A loop is entered from two blocks at least.
        loop {
            for s in func.blocks[b].stmts[..end].iter().rev() {
                if sets(s, x) {
                    return if b == block { from } else { own };
                }
                // The owner has another value since.
                if sets(s, base(&from)) {
                    return own;
                }
            }
            let [only] = self.before[b][..] else { return own };
            if only == at.0 {
                return own;
            }
            (b, end) = (only, func.blocks[only].stmts.len());
        }
    }
}

pub(crate) fn operands(rv: &Rvalue) -> impl Iterator<Item = &Operand> {
    let all = match rv {
        Rvalue::Use(o) | Rvalue::Splat(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => {
            [Some(o), None, None]
        }
        Rvalue::Bin(_, _, a, b, _) | Rvalue::Offset(a, b, _) => [Some(a), Some(b), None],
        Rvalue::Fma(_, a, b, c) | Rvalue::Select(_, a, b, c) => [Some(a), Some(b), Some(c)],
    };
    all.into_iter().flatten()
}

/// A set of the locals of one function.
#[derive(Default)]
struct Locals(Vec<bool>);

impl Locals {
    fn of(func: &Function) -> Locals {
        Locals(vec![false; func.locals.len()])
    }

    fn contains(&self, l: &LocalId) -> bool {
        self.0.get(l.0 as usize).is_some_and(|x| *x)
    }

    /// Whether `l` was not in the set yet.
    fn insert(&mut self, l: LocalId) -> bool {
        !std::mem::replace(&mut self.0[l.0 as usize], true)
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
            operands(rv).filter_map(local).for_each(&mut *f);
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
/// touches `l`. `whole` says whether a copy is that one.
fn copied(block: &Block, i: usize, l: LocalId, whole: impl Fn(&Place, &Place) -> bool) -> Option<usize> {
    for (k, s) in block.stmts.iter().enumerate().skip(i) {
        if s.unwind.is_some() {
            return None;
        }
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
fn aliases(func: &Function, l: LocalId, but: (usize, usize)) -> Vec<LocalId> {
    const NONE: usize = usize::MAX;
    // What is copied from each local: the last of its edges, each with the
    // local copied to and the edge before it.
    let mut last = vec![NONE; func.locals.len()];
    let mut edges: Vec<(LocalId, usize)> = Vec::new();
    for (b, block) in func.blocks.iter().enumerate() {
        for (k, s) in block.stmts.iter().enumerate() {
            let dst = match &s.kind {
                Stmt::Assign(dst, _) if dst.ty == MTy::Ptr || dst.ty.is_agg() => dst,
                Stmt::Copy { dst, .. } => dst,
                _ => continue,
            };
            let Base::Local(d) = dst.base else { continue };
            // A copy counted just before has a reference of its own.
            let counted = || {
                k > 0
                    && matches!((&s.kind, retained(&block.stmts[k - 1].kind)),
                        (Stmt::Assign(_, Rvalue::Use(Operand::Copy(src))) | Stmt::Copy { src, .. }, Some(p))
                            if p.base == src.base && p.offset >= src.offset && (src.ty.is_agg() || p.offset == src.offset))
            };
            let mut edge = |x: LocalId| {
                let before = std::mem::replace(&mut last[x.0 as usize], edges.len());
                edges.push((d, before));
            };
            if (b, k) == but || counted() {
                continue;
            }
            match &s.kind {
                Stmt::Assign(_, rv) => operands(rv).filter_map(local).for_each(edge),
                Stmt::Copy { src, .. } => edge(base(src)),
                Stmt::Call { .. } => {}
            }
        }
    }
    if last[l.0 as usize] == NONE {
        return Vec::new();
    }
    let mut met = Locals::of(func);
    met.insert(l);
    let mut out = vec![l];
    let mut next = 0;
    while next < out.len() {
        let mut e = last[out[next].0 as usize];
        while e != NONE {
            let (d, before) = edges[e];
            if met.insert(d) {
                out.push(d);
            }
            e = before;
        }
        next += 1;
    }
    out.remove(0);
    out
}

/// Where `l` may be read from statement `at` on before it is set again.
/// Letting go of `own`, which it holds, does not count, nor does moving it
/// to a local that only does that: both do nothing once it is empty.
fn read_after(func: &Function, seen: &Seen, at: (usize, usize), l: LocalId, own: &[Held]) -> Option<Loc> {
    let whole = func.locals[l.0 as usize];
    let mut queue = vec![at];
    let mut entered = vec![false; func.blocks.len()];
    let go = |to: Option<BlockId>, queue: &mut Vec<(usize, usize)>, entered: &mut Vec<bool>| {
        if let Some(b) = to
            && !std::mem::replace(&mut entered[b.0 as usize], true)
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
