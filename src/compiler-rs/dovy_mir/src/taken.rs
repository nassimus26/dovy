// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What is taken out of a field takes the field's reference with it
//! (chapter 27.4).
//!
//! ```text
//! let first = task.input     // counts what `task.input` holds
//! task.input = first.link    // and lets go of what it held: the same thing
//! ```
//!
//! Lowering counts the object once more for `first`, and the assignment
//! gives back the reference the field had. Where nothing between the two
//! can see the count or change the field, both go: the reference the field
//! had is `first`'s from the assignment on.
//!
//! Between the two there is no call, no release, nothing that can fail, and
//! no write to memory other than of the same object: so the field holds
//! the object, and keeps it alive, until it is written. A branch on the
//! way may leave to somewhere the field is not written: the count is taken
//! there instead, at the start of that way.
//!
//! The compiler written in Dovy has the same (`src/compiler/src/mir/taken.dovy`).

use std::collections::{HashMap, HashSet};

use crate::lower::unwind::may_raise;
use crate::{
    Base, Block, BlockId, Callee, Function, LocalId, MTy, Operand, Place, RuntimeFn, Rvalue, Statement, Stmt,
    Terminator,
};

/// How many blocks a value is followed through, from the count on.
const FAR: usize = 6;

/// A field: the local its object was first in, and the offset.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Field {
    object: LocalId,
    offset: u32,
}

/// What is known on the way from the count.
#[derive(Clone)]
struct Way<'a> {
    /// The locals written once, with a parameter that is never written.
    stable: &'a HashMap<LocalId, LocalId>,
    /// The local each pointer local is a copy of.
    roots: HashMap<LocalId, LocalId>,
    /// The locals that hold what the field holds.
    holders: Vec<LocalId>,
    /// The ways left on which the field is not written: the block left
    /// and the one gone to.
    left: Vec<(usize, BlockId)>,
    blocks: Vec<usize>,
}

impl Way<'_> {
    fn root(&self, l: LocalId) -> LocalId {
        self.roots.get(&l).or_else(|| self.stable.get(&l)).copied().unwrap_or(l)
    }

    /// The local `l` is written.
    fn forget(&mut self, l: LocalId) {
        self.roots.retain(|k, v| *k != l && *v != l);
        self.holders.retain(|h| *h != l);
    }

    fn is(&self, p: &Place, field: Field) -> bool {
        matches!(p.base, Base::Deref(q) if self.root(q) == field.object) && p.offset == field.offset && p.ty == MTy::Ptr
    }
}

/// The pair found: the count, the release, the field, and where the count
/// goes instead.
struct Found {
    retain: (usize, usize),
    release: (usize, usize),
    field: Field,
    left: Vec<(usize, BlockId)>,
}

/// Remove the count of what a field holds and the release of what the
/// field held, where the field is written before anything could tell.
pub fn taken(func: &mut Function) {
    if !func.blocks.iter().any(|b| b.stmts.iter().any(|s| counts(&s.kind).is_some())) {
        return;
    }
    let addressed: HashSet<LocalId> = crate::opt::addressed_locals(func).into_iter().collect();
    let (mut before, mut stable) = (before(func), stable(func, &addressed));
    let mut bi = 0;
    while bi < func.blocks.len() {
        let mut i = 0;
        while i < func.blocks[bi].stmts.len() {
            match find(func, bi, i, &addressed, &before, &stable) {
                Some(found) => {
                    apply(func, found, &before);
                    (before, stable) = (self::before(func), self::stable(func, &addressed));
                }
                None => i += 1,
            }
        }
        bi += 1;
    }
}

/// The locals that are a parameter under another name: written once, with
/// a parameter that nothing writes.
fn stable(func: &Function, addressed: &HashSet<LocalId>) -> HashMap<LocalId, LocalId> {
    let mut writes = vec![0u32; func.locals.len()];
    let mut copies = Vec::new();
    for s in func.blocks.iter().flat_map(|b| &b.stmts) {
        let to = match &s.kind {
            Stmt::Assign(to, _) | Stmt::Copy { dst: to, .. } | Stmt::Call { dest: Some(to), .. } => to,
            Stmt::Call { dest: None, .. } => continue,
        };
        let Base::Local(x) = to.base else { continue };
        writes[x.0 as usize] += 1;
        if let Stmt::Assign(_, Rvalue::Use(Operand::Copy(Place { base: Base::Local(y), offset: 0, ty: MTy::Ptr }))) =
            &s.kind
            && *to == Place::local(x, MTy::Ptr)
        {
            copies.push((x, *y));
        }
    }
    let fixed = |l: LocalId| writes[l.0 as usize] == 0 && func.params.contains(&l) && !addressed.contains(&l);
    copies.into_iter().filter(|(x, y)| writes[x.0 as usize] == 1 && !addressed.contains(x) && fixed(*y)).collect()
}

/// The place a statement counts once more.
fn counts(s: &Stmt) -> Option<Place> {
    match s {
        Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain), args } => match args.as_slice() {
            [Operand::Copy(p)] if p.ty == MTy::Ptr => Some(*p),
            _ => None,
        },
        _ => None,
    }
}

/// How many blocks go on to each block, among those that are reached; two
/// for one a failure goes to.
fn before(func: &Function) -> Vec<u32> {
    let mut n = vec![0u32; func.blocks.len()];
    let mut reached = vec![false; func.blocks.len()];
    let mut todo = vec![0usize];
    n[0] += 1;
    while let Some(at) = todo.pop() {
        if std::mem::replace(&mut reached[at], true) {
            continue;
        }
        let b = &func.blocks[at];
        match &b.term {
            Terminator::Goto(to) => {
                n[to.0 as usize] += 1;
                todo.push(to.0 as usize);
            }
            Terminator::Branch { then, els, .. } => {
                n[then.0 as usize] += 1;
                n[els.0 as usize] += 1;
                todo.extend([then.0 as usize, els.0 as usize]);
            }
            _ => {}
        }
        for h in b.stmts.iter().filter_map(|s| s.unwind).chain(b.unwind) {
            n[h.0 as usize] += 2;
            todo.push(h.0 as usize);
        }
    }
    n
}

fn find(
    func: &Function,
    bi: usize,
    i: usize,
    addressed: &HashSet<LocalId>,
    before: &[u32],
    stable: &HashMap<LocalId, LocalId>,
) -> Option<Found> {
    let stmts = &func.blocks[bi].stmts;
    let counted = counts(&stmts[i].kind)?;
    let mut way = Way { stable, roots: HashMap::new(), holders: Vec::new(), left: Vec::new(), blocks: vec![bi] };
    // The copies of pointers made in the block so far.
    let upto = match counted.base {
        Base::Deref(_) => i,
        Base::Local(_) => i.checked_sub(1)?,
    };
    for s in &stmts[..upto] {
        match &s.kind {
            Stmt::Assign(to, rv) => {
                let Base::Local(x) = to.base else { continue };
                way.forget(x);
                if let Rvalue::Use(Operand::Copy(Place { base: Base::Local(y), offset: 0, ty: MTy::Ptr })) = rv
                    && to.offset == 0
                    && to.ty == MTy::Ptr
                    && *y != x
                {
                    let r = way.root(*y);
                    way.roots.insert(x, r);
                }
            }
            Stmt::Copy { dst: Place { base: Base::Local(x), .. }, .. }
            | Stmt::Call { dest: Some(Place { base: Base::Local(x), .. }), .. } => way.forget(*x),
            _ => {}
        }
    }
    let field = match counted.base {
        Base::Deref(p) => Field { object: way.root(p), offset: counted.offset },
        // `l = *p; retain(l)`.
        Base::Local(l) => {
            if counted.offset != 0 || addressed.contains(&l) {
                return None;
            }
            let Stmt::Assign(to, Rvalue::Use(Operand::Copy(from))) = &stmts[upto].kind else { return None };
            let Base::Deref(p) = from.base else { return None };
            if *to != Place::local(l, MTy::Ptr) || from.ty != MTy::Ptr || p == l {
                return None;
            }
            way.holders.push(l);
            Field { object: way.root(p), offset: from.offset }
        }
    };
    if addressed.contains(&field.object) {
        return None;
    }
    let (release, way) = follow(func, bi, i + 1, field, way, addressed, before)?;
    Some(Found { retain: (bi, i), release, field, left: way.left })
}

/// Go on from the statement `k` of the block `b` to where the field is
/// written and what it held released: that release, and the way to it.
fn follow<'a>(
    func: &Function,
    b: usize,
    k: usize,
    field: Field,
    mut way: Way<'a>,
    addressed: &HashSet<LocalId>,
    before: &[u32],
) -> Option<((usize, usize), Way<'a>)> {
    let block = &func.blocks[b];
    for (k, s) in block.stmts.iter().enumerate().skip(k) {
        match &s.kind {
            // A count stores nothing and frees nothing.
            Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain | RuntimeFn::RetainStr), .. } => {}
            Stmt::Call { .. } | Stmt::Copy { .. } => return None,
            Stmt::Assign(to, rv) => {
                if may_raise(&s.kind) {
                    return None;
                }
                let same = |way: &Way| match rv {
                    Rvalue::Use(Operand::Copy(from)) => {
                        way.is(from, field)
                            || matches!(from, Place { base: Base::Local(y), offset: 0, ty: MTy::Ptr } if way.holders.contains(y))
                    }
                    _ => false,
                };
                match to.base {
                    Base::Deref(_) => {
                        // Only the same object is written to memory: the
                        // field holds it whatever that wrote to.
                        if to.ty != MTy::Ptr || !same(&way) {
                            return None;
                        }
                    }
                    Base::Local(x) => {
                        if x == field.object || addressed.contains(&x) {
                            return None;
                        }
                        let whole = to.offset == 0 && to.ty == MTy::Ptr;
                        let holds = whole && same(&way);
                        // `x = *field; *field = ...; release(x)`.
                        if whole
                            && matches!(rv, Rvalue::Use(Operand::Copy(from)) if way.is(from, field))
                            && let [write, release, ..] = &block.stmts[k + 1..]
                            && let Stmt::Assign(at, new) = &write.kind
                            && way.is(at, field)
                            && !may_raise(&write.kind)
                            && !reads(new, x)
                            && let Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Release), args } =
                                &release.kind
                            && args.as_slice() == [Operand::Copy(Place::local(x, MTy::Ptr))]
                        {
                            return Some(((b, k + 2), way));
                        }
                        let copied = match rv {
                            Rvalue::Use(Operand::Copy(Place { base: Base::Local(y), offset: 0, ty: MTy::Ptr }))
                                if whole && *y != x =>
                            {
                                Some(way.root(*y))
                            }
                            _ => None,
                        };
                        way.forget(x);
                        if let Some(r) = copied {
                            way.roots.insert(x, r);
                        }
                        if holds {
                            way.holders.push(x);
                        }
                    }
                }
            }
        }
    }
    if way.blocks.len() >= FAR {
        return None;
    }
    let alone = |to: BlockId| before[to.0 as usize] == 1 && !way.blocks.contains(&(to.0 as usize));
    match &block.term {
        Terminator::Goto(to) if alone(*to) => {
            way.blocks.push(to.0 as usize);
            follow(func, to.0 as usize, 0, field, way, addressed, before)
        }
        Terminator::Branch { then, els, .. } if then != els => {
            // The other way has the count again.
            for (to, other) in [(*then, *els), (*els, *then)] {
                if !alone(to) {
                    continue;
                }
                let mut on = way.clone();
                on.blocks.push(to.0 as usize);
                on.left.push((b, other));
                if let Some(found) = follow(func, to.0 as usize, 0, field, on, addressed, before) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

/// Whether the value read is in the local `x`.
fn reads(rv: &Rvalue, x: LocalId) -> bool {
    crate::moved::operands(rv)
        .any(|o| matches!(o, Operand::Copy(p) | Operand::Addr(p) if matches!(p.base, Base::Local(l) | Base::Deref(l) if l == x)))
}

fn apply(func: &mut Function, found: Found, before: &[u32]) {
    let Found { retain, release, field, left } = found;
    let loc = func.blocks[retain.0].stmts[retain.1].loc;
    func.blocks[release.0].stmts.remove(release.1);
    func.blocks[retain.0].stmts.remove(retain.1);
    for (from, to) in left {
        // The count of what the field holds, there as it was here. It is
        // read through a local of its own: the locals that hold the object
        // on the other way are not seen as lent it (`crate::letgo`).
        let object = LocalId(func.locals.len() as u32);
        func.locals.push(MTy::Ptr);
        let place = Place { base: Base::Deref(object), offset: field.offset, ty: MTy::Ptr };
        let count = [
            Stmt::Assign(
                Place::local(object, MTy::Ptr),
                Rvalue::Use(Operand::Copy(Place::local(field.object, MTy::Ptr))),
            ),
            Stmt::Call { dest: None, callee: Callee::Runtime(RuntimeFn::Retain), args: vec![Operand::Copy(place)] },
        ]
        .map(|kind| Statement { kind, loc, unwind: None });
        if before[to.0 as usize] == 1 {
            func.blocks[to.0 as usize].stmts.splice(0..0, count);
            continue;
        }
        // A block of its own on the way there.
        let between = BlockId(func.blocks.len() as u32);
        let term_loc = func.blocks[from].term_loc;
        func.blocks.push(Block { stmts: count.into(), term: Terminator::Goto(to), term_loc, unwind: None });
        if let Terminator::Branch { then, els, .. } = &mut func.blocks[from].term {
            if *then == to {
                *then = between;
            } else {
                *els = between;
            }
        }
    }
}
