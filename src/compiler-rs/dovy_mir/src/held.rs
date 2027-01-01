// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The releases of a function that end nothing, because it holds another
//! reference to the same thing: two elements or two fields swapped by hand.
//!
//! ```text
//! let t = xs[i]
//! xs[i] = xs[j]    // `t` holds what this lets go of
//! xs[j] = t        // and `xs[i]` this
//! ```
//!
//! Each block is read from its start, and goes on from the one before it
//! when that is the only one that leads to it. Every value has a number,
//! and so has every address that is computed; `slots` says what is known to
//! be where, and `count` how many references to a thing there are at least.
//! What a call may have changed is forgotten.
//!
//! The one that is left ends the thing instead, if it is let go of: those in
//! a local are `Safe::owners`, which [`crate::letgo`] does not take to be
//! lent by the place that was written.
//!
//! The compiler written in Dovy has the same (`src/compiler/src/mir/held.dovy`).

use crate::effects::ListOp;
use crate::fast::{HashMap, HashSet};
use crate::{
    Base, BinOp, Callee, Const, FuncId, Function, LocalId, MTy, Operand, Place, Program, RcKind, RuntimeFn, Rvalue,
    Stmt, Terminator,
};

/// Where the elements of a list start in its block.
const ELEMS: u32 = 32;

/// An address: in a local, or in what a number points to.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum At {
    Local(u32, u32),
    Memory(u32, u32),
}

/// What gives an equal number each time.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Same {
    Int(i64),
    /// The address of a function.
    Code(FuncId),
    Bin(BinOp, u32, u32),
    /// The address of an element: of the list, its index, and its size.
    Element(u32, u32, u32),
}

#[derive(Default)]
pub(crate) struct Safe {
    /// The statements, by block, that let go of nothing for good: with a
    /// place, of nothing that is there.
    ends_nothing: HashMap<(usize, usize), Option<(Base, u32)>>,
    /// The locals, and where in them, that held what such a one let go of.
    pub(crate) owners: HashSet<(LocalId, u32)>,
}

impl Safe {
    pub(crate) fn has(&self, at: (usize, usize), p: &Place) -> bool {
        self.ends_nothing.get(&at).is_some_and(|only| only.is_none_or(|o| o == (p.base, p.offset)))
    }
}

#[derive(Default, Clone)]
struct State {
    next: u32,
    slots: HashMap<At, u32>,
    /// Below 1 for what is not known to be held.
    count: HashMap<u32, i32>,
    same: HashMap<Same, u32>,
    /// The numbers that are constants: two of them differ.
    ints: HashSet<u32>,
    elements: HashMap<u32, (u32, u32, u32)>,
    /// Those that lose a reference once what was replaced is let go of.
    late: Vec<u32>,
    /// The locals that hold a list for a whole loop, and its place.
    cached: Vec<(LocalId, Place)>,
    /// The locals whose address is kept: anything may write to them.
    shown: HashSet<u32>,
    owners: HashSet<(LocalId, u32)>,
    /// The lists whose elements another list has too, and that list.
    within: HashMap<u32, u32>,
    /// The numbers that are the address of a function.
    code: HashMap<u32, FuncId>,
}

/// What `f` lets go of and holds another reference to.
pub(crate) fn safe(program: &Program, f: &Function, failing: &[bool]) -> Safe {
    let mut out = Safe::default();
    let list = |c: &Callee| match c {
        Callee::Func(g) => program.functions[g.0 as usize].marks.list,
        _ => None,
    };
    // Most functions replace nothing they have just read, and change no list.
    let changes = |s: &crate::Statement| match &s.kind {
        Stmt::Call { callee, .. } => list(callee).is_some_and(|l| l != ListOp::Get),
        _ => false,
    };
    let replaced = |two: &[crate::Statement]| {
        let (Stmt::Assign(to, Rvalue::Use(Operand::Copy(from))) | Stmt::Copy { dst: to, src: from }) = &two[0].kind
        else {
            return false;
        };
        matches!((to.base, from.base), (Base::Local(_), Base::Deref(_)))
            && crate::letgo::replaces(&two[1].kind, from)
            && reference(program, from.ty).is_some()
    };
    if !f.blocks.iter().any(|b| b.stmts.iter().any(changes) || b.stmts.windows(2).any(replaced)) {
        return out;
    }
    let (cached, shown) = whole(f);
    let from = crate::letgo::came_from(f, failing);
    // How the blocks end that another goes on from alone.
    let mut ended: HashMap<usize, State> = HashMap::default();
    let mut todo: Vec<usize> = (0..f.blocks.len()).rev().filter(|b| !failing[*b] && from[*b].len() != 1).collect();
    while let Some(b) = todo.pop() {
        let mut state = match from[b][..] {
            [one] => ended.get(&one).cloned().unwrap_or_default(),
            _ => {
                let mut new = State { cached: cached.clone(), shown: shown.clone(), ..State::default() };
                new.name_lists();
                new
            }
        };
        for (k, s) in f.blocks[b].stmts.iter().enumerate() {
            if state.step(program, &s.kind) {
                let only = match &s.kind {
                    Stmt::Call { callee, args, .. } if list(callee) == Some(ListOp::Sorts) => match args.first() {
                        Some(Operand::Addr(p) | Operand::Copy(p)) => Some((p.base, p.offset)),
                        _ => continue,
                    },
                    _ => None,
                };
                out.ends_nothing.insert((b, k), only);
            }
        }
        out.owners.extend(state.owners.iter().copied());
        let next: Vec<usize> = match &f.blocks[b].term {
            Terminator::Goto(to) => vec![to.0 as usize],
            Terminator::Branch { then, els, .. } => vec![then.0 as usize, els.0 as usize],
            _ => Vec::new(),
        };
        let next: Vec<usize> = next.into_iter().filter(|n| from[*n].len() == 1).collect();
        if !next.is_empty() {
            ended.insert(b, state);
            todo.extend(next);
        }
    }
    out
}

/// The locals that hold the list at a place for a whole loop, which made it
/// its block's only user first; and those whose address is kept.
fn whole(f: &Function) -> (Vec<(LocalId, Place)>, HashSet<u32>) {
    let mut written: HashMap<LocalId, u32> = HashMap::default();
    let mut shown = HashSet::default();
    let mut cached = Vec::new();
    for block in &f.blocks {
        let mut unique: Option<Place> = None;
        for s in &block.stmts {
            match &s.kind {
                Stmt::Assign(to, rv) => {
                    if let Base::Local(l) = to.base {
                        *written.entry(l).or_default() += 1;
                        if let (Rvalue::Use(Operand::Copy(p)), Some(u)) = (rv, unique)
                            && (p.base, p.offset) == (u.base, u.offset)
                        {
                            cached.push((l, Place { ty: MTy::Ptr, ..*p }));
                        }
                    }
                    for o in crate::moved::operands(rv) {
                        if let Operand::Addr(Place { base: Base::Local(l), .. }) = o {
                            shown.insert(l.0);
                        }
                    }
                    unique = None;
                }
                Stmt::Call { callee: Callee::Runtime(RuntimeFn::ListReserve), args, .. } => {
                    unique = match args.first() {
                        Some(Operand::Addr(p)) => Some(*p),
                        _ => None,
                    };
                }
                Stmt::Call { dest, .. } => {
                    if let Some(Place { base: Base::Local(l), .. }) = dest {
                        *written.entry(*l).or_default() += 1;
                    }
                    unique = None;
                }
                Stmt::Copy { .. } => unique = None,
            }
        }
    }
    cached.retain(|(l, _)| written.get(l) == Some(&1) && !shown.contains(&l.0));
    (cached, shown)
}

/// Where the one reference in a value of the type `ty` is, other than to a
/// string.
fn reference(program: &Program, ty: MTy) -> Option<u32> {
    match ty {
        MTy::Ptr => Some(0),
        MTy::Agg(l) => match program.layouts[l.0 as usize].refs.as_slice() {
            [one] if one.guards.is_empty() && one.kind != RcKind::Str => Some(one.offset),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `g` changes nothing that its caller can see, by what it does and
/// what it calls, `deep` calls down.
fn quiet(program: &Program, g: &Function, deep: u32) -> bool {
    use RuntimeFn::{
        MonitorEnter, MonitorExit, Poll, Retain, RetainDyn, RetainStr, ShortEnter, ShortExit, StrCmp, StrEq,
    };
    g.blocks.iter().flat_map(|b| &b.stmts).all(|s| match &s.kind {
        Stmt::Assign(to, _) | Stmt::Copy { dst: to, .. } => matches!(to.base, Base::Local(_)),
        Stmt::Call { dest, callee, .. } => {
            dest.is_none_or(|d| matches!(d.base, Base::Local(_)))
                && match callee {
                    Callee::Func(h) => deep > 0 && quiet(program, &program.functions[h.0 as usize], deep - 1),
                    Callee::Runtime(rt) => {
                        matches!(
                            rt,
                            MonitorEnter
                                | MonitorExit
                                | ShortEnter
                                | ShortExit
                                | Poll
                                | Retain
                                | RetainDyn
                                | RetainStr
                                | StrCmp
                                | StrEq
                        )
                    }
                    _ => false,
                }
        }
    })
}

impl State {
    fn fresh(&mut self) -> u32 {
        self.next += 1;
        self.count.insert(self.next, 1);
        self.next
    }

    fn numbered(&mut self, same: Same) -> u32 {
        if let Some(n) = self.same.get(&same) {
            return *n;
        }
        let n = self.fresh();
        match same {
            Same::Int(_) => {
                self.ints.insert(n);
            }
            Same::Element(list, index, size) => {
                self.elements.insert(n, (list, index, size));
            }
            Same::Code(g) => {
                self.code.insert(n, g);
            }
            Same::Bin(..) => {}
        }
        self.same.insert(same, n);
        n
    }

    fn address(&mut self, base: Base, offset: u32) -> At {
        match base {
            Base::Local(l) => At::Local(l.0, offset),
            Base::Deref(l) => At::Memory(self.read(At::Local(l.0, 0)), offset),
        }
    }

    fn read(&mut self, at: At) -> u32 {
        if let At::Local(l, _) = at
            && self.shown.contains(&l)
        {
            return self.fresh();
        }
        if let Some(n) = self.slots.get(&at) {
            return *n;
        }
        let n = self.fresh();
        self.slots.insert(at, n);
        n
    }

    fn operand(&mut self, o: &Operand) -> u32 {
        match o {
            Operand::Copy(p) => {
                let at = self.address(p.base, p.offset);
                self.read(at)
            }
            Operand::Const(Const::Int(n, _)) => self.numbered(Same::Int(*n)),
            Operand::Const(Const::FuncAddr(g)) => self.numbered(Same::Code(*g)),
            _ => self.fresh(),
        }
    }

    /// Whether two addresses in memory may be the same one.
    fn may_be(&self, a: At, b: At) -> bool {
        let (At::Memory(a, i), At::Memory(b, j)) = (a, b) else { return false };
        if a == b {
            return i == j;
        }
        match (self.elements.get(&a), self.elements.get(&b)) {
            (Some((list, at, size)), Some((other, to, step))) if size == step => {
                let apart = list == other && self.ints.contains(at) && self.ints.contains(to);
                i == j && !apart
            }
            _ => true,
        }
    }

    /// Writes `n` to `at`, whose reference went with who read it. What may
    /// be at the same address has what it had, or `n`: one place fewer is
    /// known to hold that, once what was replaced is let go of.
    fn write(&mut self, at: At, n: u32) {
        self.slots.remove(&at);
        let others: Vec<At> =
            self.slots.iter().filter(|(o, m)| **m != n && self.may_be(at, **o)).map(|(o, _)| *o).collect();
        for other in others {
            self.late.extend(self.slots.remove(&other));
        }
        self.slots.insert(at, n);
    }

    fn settle(&mut self) {
        for n in std::mem::take(&mut self.late) {
            *self.count.entry(n).or_default() -= 1;
        }
    }

    /// Something else ran: only what the function holds itself is known.
    fn ran(&mut self) {
        let (late, count) = (&mut self.late, &mut self.count);
        late.clear();
        self.slots.retain(|at, n| {
            let mine = matches!(at, At::Local(..));
            if !mine {
                *count.entry(*n).or_default() -= 1;
            }
            mine
        });
        self.name_lists();
    }

    /// A list that a loop holds in a local is the one at its place, whatever
    /// runs in the loop.
    fn name_lists(&mut self) {
        for (l, p) in self.cached.clone() {
            let n = self.read(At::Local(l.0, 0));
            let at = self.address(p.base, p.offset);
            self.slots.insert(at, n);
        }
    }

    /// The bytes of a local are written, so what was there is not known.
    fn cover(&mut self, to: &Place, size: u32) {
        if let Base::Local(l) = to.base {
            let bytes = to.offset..to.offset + size;
            self.slots.retain(|at, _| !matches!(at, At::Local(m, o) if *m == l.0 && bytes.contains(o)));
        }
    }

    /// What `s` does; whether it lets go of something that is held still.
    fn step(&mut self, program: &Program, s: &Stmt) -> bool {
        let release =
            matches!(s, Stmt::Call { callee: Callee::Runtime(RuntimeFn::Release | RuntimeFn::ReleaseDyn), .. });
        if !release {
            self.settle();
        }
        match s {
            Stmt::Assign(to, rv) => {
                let n = match rv {
                    Rvalue::Use(o) => self.operand(o),
                    Rvalue::Bin(op, _, a, b, _) => {
                        let (a, b) = (self.operand(a), self.operand(b));
                        match op {
                            BinOp::Add | BinOp::AddWrap | BinOp::Sub | BinOp::SubWrap | BinOp::Mul => {
                                self.numbered(Same::Bin(*op, a, b))
                            }
                            _ => self.fresh(),
                        }
                    }
                    Rvalue::Offset(list, index, size) => {
                        let (list, index) = (self.operand(list), self.operand(index));
                        self.numbered(Same::Element(list, index, *size))
                    }
                    _ => self.fresh(),
                };
                let at = self.address(to.base, to.offset);
                self.cover(to, program.size_of(to.ty));
                // An element, or the number of them.
                if let At::Memory(a, _) = at
                    && (reference(program, to.ty).is_some()
                        || self.elements.contains_key(&a)
                        || self.within.values().any(|all| *all == a))
                {
                    self.within.clear();
                }
                self.write(at, n);
                false
            }
            Stmt::Copy { dst, src } => {
                let size = program.size_of(dst.ty);
                if matches!(dst.base, Base::Deref(_)) {
                    self.within.clear();
                }
                // What is in a larger value is not followed.
                let words: Vec<u32> =
                    if size > 64 { Vec::new() } else { (0..size).step_by(program.ptr_bytes as usize).collect() };
                let mut read = Vec::new();
                for o in &words {
                    let at = self.address(src.base, src.offset + o);
                    read.push(self.read(at));
                }
                let to: Vec<At> = words.iter().map(|o| self.address(dst.base, dst.offset + o)).collect();
                self.cover(dst, size);
                if words.is_empty() && matches!(dst.base, Base::Deref(_)) {
                    self.ran();
                }
                for (at, n) in to.into_iter().zip(read) {
                    self.write(at, n);
                }
                false
            }
            Stmt::Call { dest, callee, args } => {
                let (safe, gives) = self.call(program, dest.as_ref(), callee, args);
                if let Some(to) = dest {
                    let at = self.address(to.base, to.offset);
                    self.cover(to, program.size_of(to.ty));
                    if let At::Memory(..) = at {
                        self.ran();
                    }
                    if let (Some(n), Some(inside)) = (gives, reference(program, to.ty)) {
                        let at = self.address(to.base, to.offset + inside);
                        self.write(at, n);
                    }
                }
                if release {
                    self.settle();
                }
                safe
            }
        }
    }

    /// Whether this call lets go of something that is held still, and what
    /// it gives.
    fn call(
        &mut self,
        program: &Program,
        dest: Option<&Place>,
        callee: &Callee,
        args: &[Operand],
    ) -> (bool, Option<u32>) {
        let g = match callee {
            Callee::Runtime(RuntimeFn::Retain | RuntimeFn::RetainDyn) => {
                let n = self.operand(&args[0]);
                *self.count.entry(n).or_default() += 1;
                return (false, None);
            }
            Callee::Runtime(RuntimeFn::RetainStr | RuntimeFn::ReleaseStr | RuntimeFn::Alloc) => return (false, None),
            Callee::Runtime(RuntimeFn::Release | RuntimeFn::ReleaseDyn) => {
                let n = self.operand(&args[0]);
                return (self.lets_go(n), None);
            }
            Callee::Func(g) => Some(&program.functions[g.0 as usize]),
            _ => None,
        };
        match (g.and_then(|g| g.marks.list), args) {
            (Some(ListOp::Get), [list @ Operand::Copy(_), index, ..]) => {
                let Some((ty, inside)) = dest.and_then(|d| Some((d.ty, reference(program, d.ty)?))) else {
                    return (false, None);
                };
                let (list, index) = (self.operand(list), self.operand(index));
                let element = self.numbered(Same::Element(list, index, program.size_of(ty)));
                let n = self.read(At::Memory(element, ELEMS + inside));
                *self.count.entry(n).or_default() += 1;
                (false, Some(n))
            }
            (Some(ListOp::Set), [Operand::Addr(list), index, Operand::Addr(v) | Operand::Copy(v)])
                if reference(program, v.ty).is_some() =>
            {
                let inside = reference(program, v.ty).unwrap_or_default();
                let size = program.size_of(v.ty);
                let place = self.address(list.base, list.offset);
                let (block, index) = (self.read(place), self.operand(index));
                let element = self.numbered(Same::Element(block, index, size));
                let was = self.read(At::Memory(element, ELEMS + inside));
                let from = self.address(v.base, v.offset + inside);
                let n = self.read(from);
                if !g.is_some_and(|g| g.params.get(2).is_some_and(|p| g.given.contains(p))) {
                    *self.count.entry(n).or_default() += 1;
                }
                let safe = self.lets_go(was);
                self.write(At::Memory(element, ELEMS + inside), n);
                self.settle();
                self.copied(place, block);
                (safe, None)
            }
            // The list holds the element now.
            (Some(ListOp::Adds), [Operand::Addr(list), .., v @ Operand::Copy(p)])
                if reference(program, p.ty).is_some() =>
            {
                let n = self.operand(v);
                self.ran();
                self.show(&[Operand::Addr(*list)]);
                if !g.is_some_and(|g| g.params.last().is_some_and(|p| g.given.contains(p))) {
                    *self.count.entry(n).or_default() += 1;
                }
                let element = self.fresh();
                self.slots.insert(At::Memory(element, ELEMS), n);
                (true, None)
            }
            (Some(ListOp::AddsAll), [Operand::Addr(list), more @ Operand::Copy(_)]) => {
                let more = self.operand(more);
                self.ran();
                self.show(&[Operand::Addr(*list)]);
                let place = self.address(list.base, list.offset);
                let all = self.read(place);
                self.within.insert(more, all);
                (true, None)
            }
            // What the new list holds, the other one does.
            (Some(ListOp::Part), [list @ (Operand::Copy(_) | Operand::Addr(_)), rest @ ..]) => {
                let all = match list {
                    // A map, whose entries are its first field.
                    Operand::Addr(p) => {
                        let at = self.address(p.base, p.offset);
                        self.read(at)
                    }
                    _ => self.operand(list),
                };
                if g.is_some_and(|g| g.params.first().is_some_and(|p| g.given.contains(p))) {
                    *self.count.entry(all).or_default() -= 1;
                }
                for a in rest {
                    let Operand::Addr(p) = a else { continue };
                    let at = self.address(p.base, p.offset);
                    let n = self.read(at);
                    let same = self.code.get(&n).is_some_and(|g| quiet(program, &program.functions[g.0 as usize], 3));
                    if !same {
                        self.ran();
                    }
                }
                let part = self.fresh();
                self.within.insert(part, all);
                (false, Some(part))
            }
            // What the list held is in it still.
            (Some(ListOp::Adds | ListOp::AddsAll | ListOp::Moves | ListOp::Sorts), _) => {
                self.ran();
                self.show(args);
                (true, None)
            }
            _ => {
                if let Some(g) = g {
                    for (a, p) in args.iter().zip(&g.params) {
                        if matches!(a, Operand::Copy(_)) && g.given.contains(p) {
                            let n = self.operand(a);
                            *self.count.entry(n).or_default() -= 1;
                        }
                    }
                }
                if self.within.is_empty() || !g.is_some_and(|g| quiet(program, g, 3)) {
                    self.ran();
                }
                self.show(args);
                (false, None)
            }
        }
    }

    /// The list at `place` may have a block of its own now, no longer
    /// `block`: with the same elements, that it holds.
    fn copied(&mut self, place: At, block: u32) {
        let new = self.fresh();
        let old: Vec<(At, u32)> = self.slots.iter().map(|(at, n)| (*at, *n)).collect();
        for (at, n) in old {
            if let At::Memory(e, o) = at
                && let Some((list, index, size)) = self.elements.get(&e).copied()
                && list == block
            {
                self.slots.remove(&at);
                let element = self.numbered(Same::Element(new, index, size));
                self.slots.insert(At::Memory(element, o), n);
            }
        }
        self.slots.insert(place, new);
    }

    /// What was given the address of a local may have written to it.
    fn show(&mut self, args: &[Operand]) {
        for a in args {
            if let Operand::Addr(Place { base: Base::Local(l), .. }) = a {
                let count = &mut self.count;
                self.slots.retain(|at, n| {
                    let shown = matches!(at, At::Local(m, _) if *m == l.0);
                    if shown {
                        *count.entry(*n).or_default() -= 1;
                    }
                    !shown
                });
            }
        }
    }

    /// A reference to `n` is let go of: whether another one is left.
    fn lets_go(&mut self, n: u32) -> bool {
        // Null.
        if self.same.get(&Same::Int(0)) == Some(&n) {
            return true;
        }
        let count = self.count.entry(n).or_default();
        *count -= 1;
        if *count < 1 {
            // A list ends, and all it has is in one that is held.
            let mut part = n;
            for _ in 0..self.within.len() {
                let Some(all) = self.within.get(&part) else { break };
                if self.count.get(all).is_some_and(|c| *c > 0) && self.slots.values().any(|m| m == all) {
                    return true;
                }
                part = *all;
            }
            self.ran();
            return false;
        }
        for (at, m) in &self.slots {
            if let At::Local(l, o) = at
                && *m == n
            {
                self.owners.insert((LocalId(*l), *o));
            }
        }
        true
    }
}
