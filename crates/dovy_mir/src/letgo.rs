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
//! The compiler written in Dovy has the same (`compiler/src/mir/letgo.dovy`).

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::{
    Base, Callee, Const, FuncId, Function, LocalId, Operand, Place, Program, RuntimeFn, Rvalue, Stmt, Terminator,
};

/// What a local is given.
#[derive(Clone, Copy)]
enum From {
    /// What this place holds.
    Place(Place),
    /// The result of this function.
    Call(FuncId),
    /// A reference the fiber holds too.
    Held,
    New,
}

/// One function, as far as references are concerned.
struct Body {
    /// The blocks reached only when something failed.
    failing: Vec<bool>,
    /// The releases of a local that holds nothing there, by block and
    /// place in it: what it held was moved.
    null: HashSet<(usize, usize)>,
    /// The places a reference was added to.
    kept: HashSet<(Base, u32)>,
    /// What is written to each local, with the offset, and whether that is
    /// all of it that is written.
    given: HashMap<LocalId, Vec<(u32, bool, From)>>,
    /// The locals whose object the fiber was given to hold.
    held: HashSet<LocalId>,
    /// The parameters whose references the caller keeps.
    lent: HashSet<LocalId>,
}

pub(crate) struct LetGo {
    bodies: Vec<Body>,
    /// The functions whose result is borrowed.
    gives: Vec<bool>,
}

impl LetGo {
    pub(crate) fn new(program: &Program) -> LetGo {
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
        let bodies = program.functions.iter().map(|f| Body::new(f, &keeps)).collect();
        let mut out = LetGo { bodies, gives: vec![true; program.functions.len()] };
        // Taken to be so until one of what it returns is not.
        loop {
            let mut changed = false;
            for (i, f) in program.functions.iter().enumerate() {
                let Some(ret) = f.ret_local.filter(|_| out.gives[i]) else { continue };
                if !f.ret_refs.iter().all(|r| out.local(i, ret, r.offset, &mut Vec::new())) {
                    out.gives[i] = false;
                    changed = true;
                }
            }
            if !changed {
                return out;
            }
        }
    }

    /// Whether the release of what is at `p`, statement `k` of the block `b`
    /// of `f`, may end an object.
    pub(crate) fn may_end(&self, f: FuncId, (b, k): (usize, usize), p: &Place) -> bool {
        let i = f.0 as usize;
        !self.bodies[i].failing[b]
            && !self.bodies[i].null.contains(&(b, k))
            && match p.base {
                Base::Local(l) => !self.local(i, l, p.offset, &mut Vec::new()),
                Base::Deref(_) => true,
            }
    }

    /// Whether what the local `l` of the function `f` holds at `offset` is
    /// always borrowed.
    fn local(&self, f: usize, l: LocalId, offset: u32, seen: &mut Vec<(LocalId, u32)>) -> bool {
        if seen.contains(&(l, offset)) {
            return true;
        }
        seen.push((l, offset));
        let body = &self.bodies[f];
        let kept = |base: Base, offset: u32| body.kept.contains(&(base, offset));
        if body.held.contains(&l) {
            return true;
        }
        let writes = body.given.get(&l).into_iter().flatten();
        let mut any = body.lent.contains(&l);
        for (at, whole, from) in writes {
            if *at > offset || *whole && *at != offset {
                continue;
            }
            any = true;
            let ok = match from {
                From::Held => true,
                From::New => false,
                From::Call(g) => self.gives[g.0 as usize],
                From::Place(q) => {
                    let inside = q.offset + offset - at;
                    kept(q.base, inside)
                        || match q.base {
                            Base::Local(m) => self.local(f, m, inside, seen),
                            Base::Deref(_) => kept(Base::Local(l), offset),
                        }
                }
            };
            if !ok {
                return false;
            }
        }
        any
    }
}

impl Body {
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
        let mut kept = HashSet::new();
        let mut held: HashSet<LocalId> = HashSet::new();
        let mut given: HashMap<LocalId, Vec<(u32, bool, From)>> = HashMap::new();
        let mut put = |to: &Place, whole: bool, from: From| {
            if let Base::Local(l) = to.base {
                given.entry(l).or_default().push((to.offset, whole, from));
            }
        };
        for s in f.blocks.iter().flat_map(|b| &b.stmts) {
            match &s.kind {
                // Null holds nothing.
                Stmt::Assign(_, Rvalue::Use(Operand::Const(Const::Int(0, _)))) => {}
                Stmt::Assign(to, Rvalue::Use(Operand::Copy(from))) => put(to, true, From::Place(*from)),
                Stmt::Assign(to, _) => put(to, true, From::New),
                Stmt::Copy { dst, src } => put(dst, false, From::Place(*src)),
                Stmt::Call { dest, callee, args } => {
                    if let Callee::Func(g) = callee
                        && keeps.contains(g)
                        && let Some(Operand::Copy(Place { base: Base::Local(l), .. })) = args.first()
                    {
                        held.insert(*l);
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
                        kept.insert((p.base, p.offset));
                    }
                }
            }
        }
        // And what those were copied from.
        let mut todo: Vec<LocalId> = held.iter().copied().collect();
        while let Some(l) = todo.pop() {
            for (_, _, from) in given.get(&l).into_iter().flatten() {
                if let From::Place(Place { base: Base::Local(m), .. }) = from
                    && held.insert(*m)
                {
                    todo.push(*m);
                }
            }
        }
        let lent = f.params.iter().filter(|p| !f.given.contains(p)).copied().collect();
        Body { null: null_releases(f, &failing), failing, kept, given, held, lent }
    }
}

/// The releases that find null: of a local written null, or whose reference
/// was moved, on every path there.
fn null_releases(f: &Function, failing: &[bool]) -> HashSet<(usize, usize)> {
    type Null = BTreeSet<(LocalId, u32)>;
    let released = |s: &Stmt| match s {
        Stmt::Call { callee: Callee::Runtime(RuntimeFn::Release | RuntimeFn::ReleaseDyn), args, .. } => {
            match args.first() {
                Some(Operand::Copy(Place { base: Base::Local(l), offset, .. })) => Some((*l, *offset)),
                _ => None,
            }
        }
        _ => None,
    };
    let mut out = HashSet::new();
    let any = f.blocks.iter().enumerate().filter(|(b, _)| !failing[*b]).flat_map(|(_, b)| &b.stmts);
    if !any.into_iter().any(|s| released(&s.kind).is_some()) {
        return out;
    }
    let written = |null: &mut Null, p: &Place| {
        if let Base::Local(l) = p.base {
            null.retain(|(m, o)| *m != l || *o < p.offset);
        }
    };
    let step = |null: &mut Null, s: &Stmt| match s {
        Stmt::Assign(to, rv) => {
            let Base::Local(l) = to.base else { return };
            let empty = match rv {
                Rvalue::Use(Operand::Const(Const::Int(0, _))) => true,
                Rvalue::Use(Operand::Copy(Place { base: Base::Local(m), offset, .. })) => null.contains(&(*m, *offset)),
                _ => false,
            };
            if empty {
                null.insert((l, to.offset));
            } else {
                null.remove(&(l, to.offset));
            }
        }
        Stmt::Copy { dst, .. } => written(null, dst),
        Stmt::Call { dest, args, .. } => {
            dest.iter().for_each(|d| written(null, d));
            for a in args {
                if let Operand::Addr(p) = a {
                    written(null, &Place { offset: 0, ..*p });
                }
            }
        }
    };
    let mut starts: Vec<Option<Null>> = vec![None; f.blocks.len()];
    starts[0] = Some(Null::new());
    let mut todo = vec![0];
    while let Some(b) = todo.pop() {
        let mut null = starts[b].clone().unwrap_or_default();
        f.blocks[b].stmts.iter().for_each(|s| step(&mut null, &s.kind));
        let next = match &f.blocks[b].term {
            Terminator::Goto(to) => vec![*to],
            Terminator::Branch { then, els, .. } => vec![*then, *els],
            _ => Vec::new(),
        };
        for n in next {
            let start = &mut starts[n.0 as usize];
            let joined = match start {
                Some(old) => old.intersection(&null).copied().collect(),
                None => null.clone(),
            };
            if start.as_ref() != Some(&joined) {
                *start = Some(joined);
                todo.push(n.0 as usize);
            }
        }
    }
    for (b, start) in starts.into_iter().enumerate() {
        let Some(mut null) = start else { continue };
        for (k, s) in f.blocks[b].stmts.iter().enumerate() {
            if released(&s.kind).is_some_and(|p| null.contains(&p)) {
                out.insert((b, k));
            }
            step(&mut null, &s.kind);
        }
    }
    out
}
