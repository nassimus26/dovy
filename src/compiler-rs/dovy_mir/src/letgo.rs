// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Which releases of a lowered program may be of the last reference to an
//! object, and so run its `close()` (chapter 10.12): what the proofs of
//! [`crate::effects`] count as calls.
//!
//! A reference that was only added to one that something else holds ends
//! nothing when it is given back: what lets go of the other one is where
//! the object may end. So a local counts when what it holds is new, was
//! moved out of a field, or is the result of a call that gives such a one.
//! A call gives a borrowed one when the function returns only references it
//! added to: a getter, `List.get`. Blocks reached only when something
//! failed do not count.
//!
//! The compiler written in Dovy has the same (`src/compiler/src/mir/letgo.dovy`).

use std::sync::OnceLock;

use crate::effects::ListOp;
use crate::fast::{Before, HashSet};
use crate::held::Safe;
use crate::{
    Base, BinOp, Callee, Const, FuncId, Function, LocalId, Operand, Place, Program, RuntimeFn, Rvalue, Stmt, Terminator,
};

/// What a local is given.
#[derive(Clone, Copy)]
enum From {
    /// What this place holds.
    Place(Place),
    /// What this place held, which is written right after: its reference
    /// goes with it.
    Moved,
    /// The result of this function.
    Call(FuncId),
    /// A reference the fiber holds too.
    Held,
    New,
}

/// The fiber was given the object of the local to hold.
const HELD: u8 = 1;
/// Null is written to the local, as a `T?` made from `null`.
const EMPTIED: u8 = 2;
/// The address of the local is given away: something else may write to it.
const SHOWN: u8 = 4;
/// The caller keeps the reference of this parameter.
const LENT: u8 = 8;

/// One function, as far as references are concerned.
struct Body {
    /// The blocks reached only when something failed.
    failing: Vec<bool>,
    /// The blocks each block comes from, found when first asked for.
    from: OnceLock<Before>,
    /// The places a reference was added to, sorted.
    kept: Vec<(Base, u32)>,
    /// What is written to each local, with the offset, and whether that is
    /// all of it that is written: in the order of the locals.
    given: Vec<(LocalId, u32, bool, From)>,
    /// What is known of each local: [`HELD`] and those after it.
    marks: Vec<u8>,
    /// The releases that end nothing ([`crate::held`]), once asked for.
    safe: OnceLock<Safe>,
}

pub(crate) struct LetGo<'a> {
    program: &'a Program,
    bodies: Vec<Body>,
    /// The functions whose result is borrowed.
    gives: Vec<bool>,
    /// The program has no heap (`freestanding`).
    pub(crate) bare: bool,
    /// What each function lets go of with a lambda.
    pub(crate) lambdas: crate::lambdas::Found,
}

impl<'a> LetGo<'a> {
    pub(crate) fn new(program: &'a Program) -> LetGo<'a> {
        // The prelude's `__contextSwap` and `__fiberScopeSwap`.
        let swaps = |f: &Function| {
            let mut all = f.blocks.iter().flat_map(|b| &b.stmts);
            all.any(|s| {
                matches!(
                    &s.kind,
                    Stmt::Call { callee: Callee::Runtime(RuntimeFn::ContextSwap | RuntimeFn::FiberScopeSwap), .. }
                )
            })
        };
        let keeps: HashSet<FuncId> =
            program.functions.iter().enumerate().filter(|(_, f)| swaps(f)).map(|(i, _)| FuncId(i as u32)).collect();
        // Each by itself: on several threads.
        let bodies = crate::each::in_order(program.functions.len(), |i| Body::new(&program.functions[i], &keeps));
        let mut out = LetGo {
            program,
            bodies,
            gives: vec![true; program.functions.len()],
            bare: false,
            lambdas: Default::default(),
        };
        // Taken to be so until one of what it returns is not.
        loop {
            let mut changed = false;
            for (i, f) in program.functions.iter().enumerate() {
                let Some(ret) = f.ret_local.filter(|_| out.gives[i]) else { continue };
                // What it gives was read from the list, which has it no more.
                let taken = f.marks.list == Some(ListOp::Takes);
                if taken || !f.ret_refs.iter().all(|r| out.local(i, ret, r.offset, &mut Vec::new())) {
                    out.gives[i] = false;
                    changed = true;
                }
            }
            if !changed {
                return out;
            }
        }
    }

    fn safe(&self, f: usize) -> &Safe {
        self.bodies[f]
            .safe
            .get_or_init(|| crate::held::safe(self.program, &self.program.functions[f], &self.bodies[f].failing))
    }

    /// Whether the release of what is at `p`, statement `k` of the block `b`
    /// of `f`, may end an object.
    pub(crate) fn may_end(&self, f: FuncId, (b, k): (usize, usize), p: &Place) -> bool {
        let i = f.0 as usize;
        let func = &self.program.functions[i];
        !self.bodies[i].failing[b]
            && !self.safe(i).has((b, k), p)
            && match p.base {
                Base::Local(l) => {
                    // A local whose reference was moved holds nothing.
                    let body = &self.bodies[i];
                    let from = || body.from.get_or_init(|| came_from(func, &body.failing));
                    !self.local(i, l, p.offset, &mut Vec::new())
                        && !is_null_at(func, from(), b, k, (l, p.offset))
                        && !given_back(func, body, from(), b, k, (l, p.offset))
                }
                Base::Deref(_) => true,
            }
    }

    /// Whether what `f` reads at `p` is held by something else too: it is
    /// that one's end that may end an object.
    pub(crate) fn borrowed(&self, f: FuncId, p: &Place) -> bool {
        let i = f.0 as usize;
        self.bodies[i].keeps(p.base, p.offset)
            || matches!(p.base, Base::Local(l) if self.local(i, l, p.offset, &mut Vec::new()))
    }

    /// Whether what the local `l` of the function `f` holds at `offset` is
    /// always borrowed.
    fn local(&self, f: usize, l: LocalId, offset: u32, seen: &mut Vec<(LocalId, u32)>) -> bool {
        if seen.contains(&(l, offset)) {
            return true;
        }
        seen.push((l, offset));
        let body = &self.bodies[f];
        if body.is(l, HELD) {
            return true;
        }
        // The place it was read from holds something else since.
        if self.safe(f).owners.contains(&(l, offset)) {
            return false;
        }
        let mut any = body.is(l, LENT);
        for (_, at, whole, from) in body.writes(l) {
            if *at > offset || *whole && *at != offset {
                continue;
            }
            any = true;
            let ok = match from {
                From::Held => true,
                From::New | From::Moved => false,
                From::Call(g) => self.gives[g.0 as usize],
                From::Place(q) => {
                    let inside = q.offset + offset - at;
                    body.keeps(q.base, inside)
                        || match q.base {
                            Base::Local(m) => self.local(f, m, inside, seen),
                            Base::Deref(_) => body.keeps(Base::Local(l), offset),
                        }
                }
            };
            if !ok {
                return false;
            }
        }
        // Nothing but null was ever written there.
        any || body.is(l, EMPTIED) && !body.is(l, SHOWN)
    }
}

impl Body {
    fn is(&self, l: LocalId, mark: u8) -> bool {
        self.marks[l.0 as usize] & mark != 0
    }

    /// Whether a reference was added to what is there.
    fn keeps(&self, base: Base, offset: u32) -> bool {
        self.kept.binary_search(&(base, offset)).is_ok()
    }

    /// What is written to `l`.
    fn writes(&self, l: LocalId) -> &[(LocalId, u32, bool, From)] {
        written(&self.given, l)
    }

    /// The local `l` is a copy of, or `l`.
    fn root(&self, mut l: LocalId) -> LocalId {
        for _ in 0..self.given.len() {
            match self.writes(l) {
                [(_, 0, true, From::Place(Place { base: Base::Local(m), offset: 0, .. }))] => l = *m,
                _ => break,
            }
        }
        l
    }

    /// Whether the reference `l` holds is given to something else in the
    /// end: neither it nor a local it is copied to lets go of one.
    fn goes_on(&self, f: &Function, from: &Before, l: LocalId) -> bool {
        let mut all = vec![l];
        let mut i = 0;
        while i < all.len() {
            for (to, _, _, from) in &self.given {
                let copied = matches!(from, From::Place(p) if p.base == Base::Local(all[i]));
                if copied && !all.contains(to) {
                    all.push(*to);
                }
            }
            i += 1;
        }
        let ends = |b: usize, k: usize, s: &Stmt| match s {
            Stmt::Call { callee: Callee::Runtime(RuntimeFn::Release | RuntimeFn::ReleaseDyn), args, .. } => {
                matches!(args.first(), Some(Operand::Copy(Place { base: Base::Local(m), offset, .. }))
                    if all.contains(m) && !is_null_at(f, from, b, k, (*m, *offset)))
            }
            _ => false,
        };
        let blocks = f.blocks.iter().enumerate().filter(|(b, _)| !self.failing[*b]);
        !blocks.into_iter().any(|(b, block)| block.stmts.iter().enumerate().any(|(k, s)| ends(b, k, &s.kind)))
    }

    fn new(f: &Function, keeps: &HashSet<FuncId>) -> Body {
        let mut failing = vec![true; f.blocks.len()];
        let mut todo = vec![0];
        while let Some(b) = todo.pop() {
            if !std::mem::replace(&mut failing[b], false) {
                continue;
            }
            match &f.blocks[b].term {
                Terminator::Goto(to) => todo.push(to.0 as usize),
                Terminator::Branch { then, els, .. } => todo.extend([then.0 as usize, els.0 as usize]),
                _ => {}
            }
        }
        let mut kept = Vec::new();
        let mut given: Vec<(LocalId, u32, bool, From)> = Vec::new();
        let mut marks = vec![0u8; f.locals.len()];
        let mut put = |to: &Place, whole: bool, from: From| {
            if let Base::Local(l) = to.base {
                given.push((l, to.offset, whole, from));
            }
        };
        for (s, next) in
            f.blocks.iter().flat_map(|b| b.stmts.iter().zip(b.stmts.iter().skip(1).map(Some).chain([None])))
        {
            let loaded = |from: &Place| {
                let moved = matches!(from.base, Base::Deref(_)) && next.is_some_and(|n| replaces(&n.kind, from));
                if moved { From::Moved } else { From::Place(*from) }
            };
            let mut show = |o: &Operand| {
                if let Operand::Addr(Place { base: Base::Local(l), .. }) = o {
                    marks[l.0 as usize] |= SHOWN;
                }
            };
            match &s.kind {
                Stmt::Assign(_, rv) => crate::moved::operands(rv).for_each(&mut show),
                Stmt::Call { args, .. } => args.iter().for_each(&mut show),
                Stmt::Copy { .. } => {}
            }
            match &s.kind {
                // Null holds nothing.
                Stmt::Assign(to, Rvalue::Use(Operand::Const(Const::Int(0, _)))) => {
                    if let Base::Local(l) = to.base {
                        marks[l.0 as usize] |= EMPTIED;
                    }
                }
                Stmt::Assign(to, Rvalue::Use(Operand::Copy(from))) => put(to, true, loaded(from)),
                Stmt::Assign(to, _) => put(to, true, From::New),
                Stmt::Copy { dst, src } => put(dst, false, loaded(src)),
                Stmt::Call { dest, callee, args } => {
                    if let Callee::Func(g) = callee
                        && keeps.contains(g)
                        && let Some(Operand::Copy(Place { base: Base::Local(l), .. })) = args.first()
                    {
                        marks[l.0 as usize] |= HELD;
                    }
                    let from = match callee {
                        Callee::Func(g) => From::Call(*g),
                        // What the fiber has around it: what a `with` set
                        // is still its caller's.
                        Callee::Runtime(
                            RuntimeFn::ContextGet
                            | RuntimeFn::ContextSwap
                            | RuntimeFn::FiberScopeGet
                            | RuntimeFn::FiberScopeSwap,
                        ) => From::Held,
                        _ => From::New,
                    };
                    if let Some(d) = dest {
                        put(d, !d.ty.is_agg(), from);
                    }
                    if let Callee::Runtime(RuntimeFn::Retain | RuntimeFn::RetainDyn) = callee
                        && let Some(Operand::Copy(p)) = args.first()
                    {
                        kept.push((p.base, p.offset));
                    }
                }
            }
        }
        kept.sort_unstable();
        kept.dedup();
        // The writes to one local stay in their order.
        given.sort_by_key(|(l, ..)| *l);
        // And what those were copied from.
        let mut todo: Vec<LocalId> =
            (0..f.locals.len()).filter(|l| marks[*l] & HELD != 0).map(|l| LocalId(l as u32)).collect();
        while let Some(l) = todo.pop() {
            for (.., from) in written(&given, l) {
                if let From::Place(Place { base: Base::Local(m), .. }) = from
                    && marks[m.0 as usize] & HELD == 0
                {
                    marks[m.0 as usize] |= HELD;
                    todo.push(*m);
                }
            }
        }
        for p in f.params.iter().filter(|p| !f.given.contains(p)) {
            marks[p.0 as usize] |= LENT;
        }
        Body { from: OnceLock::new(), safe: OnceLock::new(), failing, kept, given, marks }
    }
}

/// Those of `given`, in the order of the locals, that write to `l`.
fn written(given: &[(LocalId, u32, bool, From)], l: LocalId) -> &[(LocalId, u32, bool, From)] {
    let start = given.partition_point(|w| w.0 < l);
    let len = given[start..].iter().take_while(|w| w.0 == l).count();
    &given[start..start + len]
}

/// Whether `s` writes all of `at`.
pub(crate) fn replaces(s: &Stmt, at: &Place) -> bool {
    let (Stmt::Assign(to, _) | Stmt::Copy { dst: to, .. }) = s else { return false };
    (to.base, to.offset, to.ty) == (at.base, at.offset, at.ty)
}

/// The blocks that go on to each block of `f`, among those reached when
/// nothing failed.
pub(crate) fn came_from(f: &Function, failing: &[bool]) -> Before {
    Before::of(f, |b| !failing[b])
}

/// What a statement does to a slot of a local.
enum Done {
    Left,
    Null,
    /// Gives it what this one holds.
    Moved((LocalId, u32)),
    Written,
}

fn done_to(s: &Stmt, slot: (LocalId, u32)) -> Done {
    let covers = |p: &Place, offset: u32| p.base == Base::Local(slot.0) && slot.1 >= offset;
    let written = match s {
        Stmt::Assign(to, rv) => {
            if to.base != Base::Local(slot.0) || to.offset != slot.1 {
                return Done::Left;
            }
            return match rv {
                Rvalue::Use(Operand::Const(Const::Int(0, _))) => Done::Null,
                Rvalue::Use(Operand::Copy(Place { base: Base::Local(m), offset, .. })) => Done::Moved((*m, *offset)),
                _ => Done::Written,
            };
        }
        Stmt::Copy { dst, .. } => covers(dst, dst.offset),
        Stmt::Call { dest, args, .. } => {
            dest.as_ref().is_some_and(|d| covers(d, d.offset))
                || args.iter().any(|a| matches!(a, Operand::Addr(p) if covers(p, 0)))
        }
    };
    if written { Done::Written } else { Done::Left }
}

/// Whether `slot` holds null at statement `at` of the block `block`: on
/// every path there it was written null, or its reference was moved.
fn is_null_at(f: &Function, from: &Before, block: usize, at: usize, slot: (LocalId, u32)) -> bool {
    // The blocks looked at for each slot: seldom more than one.
    let mut seen: Vec<((LocalId, u32), Vec<bool>)> = Vec::new();
    let mut todo = vec![(block, at, slot)];
    'paths: while let Some((b, end, mut want)) = todo.pop() {
        for s in f.blocks[b].stmts[..end].iter().rev() {
            match done_to(&s.kind, want) {
                Done::Left => {}
                Done::Null => continue 'paths,
                Done::Moved(from) => want = from,
                Done::Written => return false,
            }
        }
        if b == 0 {
            return false;
        }
        let k = seen.iter().position(|(slot, _)| *slot == want).unwrap_or_else(|| {
            seen.push((want, vec![false; f.blocks.len()]));
            seen.len() - 1
        });
        for p in &from[b] {
            if !std::mem::replace(&mut seen[k].1[*p], true) {
                todo.push((*p, f.blocks[*p].stmts.len(), want));
            }
        }
    }
    true
}

/// Whether the release of `slot`, statement `at` of the block `block`, is of
/// what a field held, and ends nothing: the field was just tested to be
/// null, or what it held was taken first, and goes on to who called.
///
/// ```text
/// let all = idle
/// idle = []       // here
/// return all
/// ```
///
/// Looks back along the blocks that lead only here, while nothing may have
/// changed the field. What was loaded may be larger than the reference: a
/// function value, or a `T?` that holds one.
fn given_back(f: &Function, body: &Body, from: &Before, block: usize, at: usize, slot: (LocalId, u32)) -> bool {
    let (mut b, mut end) = (block, at);
    let k = loop {
        let before = &f.blocks[b].stmts[..end];
        if let Some(k) = before.iter().rposition(|s| !matches!(done_to(&s.kind, slot), Done::Left)) {
            break k;
        }
        let Some((p, _)) = block_before(f, from, b).filter(|(p, _)| *p < b) else { return false };
        (b, end) = (p, f.blocks[p].stmts.len());
    };
    let Some(((_, start), Place { base: Base::Deref(object), offset: field, .. })) = loaded(&f.blocks[b].stmts[k].kind)
    else {
        return false;
    };
    // How far in what was loaded the reference is.
    let inside = slot.1 - start;
    let object = body.root(object);
    let same = |p: &Place| matches!(p.base, Base::Deref(d) if p.offset == field && body.root(d) == object);
    end = k;
    // A local that is true (or not) here, and a slot that is null.
    let mut test: Option<(LocalId, bool)> = None;
    let mut null: Option<(LocalId, u32)> = None;
    for _ in 0..f.blocks.len() {
        for s in f.blocks[b].stmts[..end].iter().rev() {
            if let Some((c, yes)) = test
                && let Stmt::Assign(Place { base: Base::Local(to), offset: 0, .. }, rv) = &s.kind
                && *to == c
            {
                test = None;
                match rv {
                    Rvalue::Use(Operand::Copy(Place { base: Base::Local(x), offset: 0, .. })) => test = Some((*x, yes)),
                    Rvalue::Bin(
                        BinOp::Xor,
                        _,
                        Operand::Copy(Place { base: Base::Local(x), offset: 0, .. }),
                        Operand::Const(Const::Int(1, _)),
                        _,
                    ) => test = Some((*x, !yes)),
                    Rvalue::Bin(
                        op @ (BinOp::Eq | BinOp::Ne),
                        _,
                        Operand::Copy(p),
                        Operand::Const(Const::Int(0, _)),
                        _,
                    ) if (*op == BinOp::Eq) == yes => {
                        if same(p) {
                            return true;
                        }
                        if let Base::Local(x) = p.base {
                            null = Some((x, p.offset));
                        }
                    }
                    _ => {}
                }
            }
            if let Some((to, p)) = loaded(&s.kind)
                && same(&p)
            {
                let counted = body.keeps(p.base, p.offset + inside) || body.keeps(Base::Local(to.0), to.1 + inside);
                if null == Some(to) || counted && body.goes_on(f, from, to.0) {
                    return true;
                }
            }
            if null.is_some_and(|n| !matches!(done_to(&s.kind, n), Done::Left)) {
                null = None;
            }
            if may_change(&s.kind, field, inside) {
                return false;
            }
        }
        let Some((p, only)) = block_before(f, from, b) else { return false };
        test = match &f.blocks[p].term {
            Terminator::Branch { cond: Operand::Copy(Place { base: Base::Local(c), offset: 0, .. }), then, els }
                if only && then != els =>
            {
                Some((*c, then.0 as usize == b))
            }
            _ => None,
        };
        (b, end) = (p, f.blocks[p].stmts.len());
    }
    false
}

/// The block every path to `b` goes through last, and whether it leads
/// here directly: between the two may be one that only adds a reference to
/// what a `T?` holds, when it holds something.
fn block_before(f: &Function, from: &Before, b: usize) -> Option<(usize, bool)> {
    if let [p] = from[b][..] {
        return Some((p, true));
    }
    let adds = |s: &crate::Statement| {
        matches!(
            &s.kind,
            Stmt::Call {
                dest: None,
                callee: Callee::Runtime(RuntimeFn::Retain | RuntimeFn::RetainStr | RuntimeFn::RetainDyn),
                ..
            }
        )
    };
    let mut heads = from[b].iter().map(|p| match (&f.blocks[*p].term, &from[*p][..]) {
        (Terminator::Goto(_), [head]) if f.blocks[*p].stmts.iter().all(adds) => Some(*head),
        (Terminator::Branch { .. }, _) => Some(*p),
        _ => None,
    });
    let head = heads.next()??;
    heads.all(|h| h == Some(head)).then_some((head, false))
}

/// The slot of a local `s` loads, and from where.
fn loaded(s: &Stmt) -> Option<((LocalId, u32), Place)> {
    let (to, from) = match s {
        Stmt::Assign(to, Rvalue::Use(Operand::Copy(from))) => (to, from),
        Stmt::Copy { dst, src } => (dst, src),
        _ => return None,
    };
    let Base::Local(l) = to.base else { return None };
    Some(((l, to.offset), *from))
}

/// Whether `s` may change what the field at `offset` of an object holds, up
/// to the reference `inside` it, or let another fiber do it.
fn may_change(s: &Stmt, offset: u32, inside: u32) -> bool {
    match s {
        Stmt::Assign(to, _) => matches!(to.base, Base::Deref(_)) && (offset..=offset + inside).contains(&to.offset),
        Stmt::Copy { dst, .. } => matches!(dst.base, Base::Deref(_)) && dst.offset <= offset + inside,
        Stmt::Call { callee, .. } => !matches!(
            callee,
            Callee::Runtime(
                RuntimeFn::Retain
                    | RuntimeFn::RetainStr
                    | RuntimeFn::RetainDyn
                    | RuntimeFn::ReleaseStr
                    | RuntimeFn::Alloc
            )
        ),
    }
}
