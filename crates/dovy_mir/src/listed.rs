// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The lists of a function that hold only what the function is seen to put
//! there, and that it goes through from the first element to the last:
//!
//! ```text
//! let steps = [{ a.hit() }, { b.hit() }]
//! for f in steps {
//!     f()    // one, then the other
//! }
//! ```
//!
//! The order of the locks ([`crate::lockorder`]) then knows what `f` is.
//! Nothing is known of a list that goes anywhere else, to a call, a lambda
//! or another place, nor of one read by an index (`steps[0]()`), as the other
//! elements are then not called.

use crate::moved::operands;
use crate::{Base, BinOp, Callee, Const, Function, LocalId, Operand, Place, Rvalue, Stmt};
use crate::{RuntimeFn, Terminator};
use std::collections::{HashMap, HashSet};

/// Where a list's block has the number of its elements, and the first one.
const COUNT_AT: u32 = 16;
const ELEMS_AT: u32 = 32;

/// One list: the locals put in it, and those that point to its elements.
pub(crate) struct Listed {
    pub(crate) stored: Vec<LocalId>,
    pub(crate) elements: HashSet<LocalId>,
}

fn local(p: &Place) -> Option<LocalId> {
    match p.base {
        Base::Local(l) if p.offset == 0 => Some(l),
        _ => None,
    }
}

fn copied(o: &Operand) -> Option<LocalId> {
    if let Operand::Copy(p) = o { local(p) } else { None }
}

fn of(p: &Place) -> LocalId {
    match p.base {
        Base::Local(l) | Base::Deref(l) => l,
    }
}

fn number(o: &Operand, n: i128) -> bool {
    matches!(o, Operand::Const(Const::Int(v, _)) if *v as i128 == n)
}

pub(crate) fn lists(f: &Function) -> Vec<Listed> {
    let stmts = || f.blocks.iter().flat_map(|b| &b.stmts).map(|s| &s.kind);
    let made = |s: &Stmt| matches!(s, Stmt::Call { callee: Callee::Runtime(RuntimeFn::ListReserve), .. });
    if !stmts().any(made) {
        return Vec::new();
    }
    // The copies from one local to another, and the elements reached: read
    // once for all the lists.
    let copies = stmts().filter_map(|s| match s {
        Stmt::Assign(p, Rvalue::Use(Operand::Copy(q))) => Some((local(p)?, local(q)?)),
        _ => None,
    });
    let copies: Vec<(LocalId, LocalId)> = copies.collect();
    let reached = stmts().filter_map(|s| match s {
        Stmt::Assign(p, Rvalue::Offset(a, i, _)) => Some((copied(a)?, local(p), copied(i))),
        _ => None,
    });
    let reached: Vec<Reached> = reached.collect();
    let mut out = Vec::new();
    for s in stmts() {
        let Stmt::Call { callee: Callee::Runtime(RuntimeFn::ListReserve), args, .. } = s else { continue };
        let Some(Operand::Addr(at)) = args.first() else { continue };
        let Some(start) = local(at) else { continue };
        out.extend(list(f, start, &copies, &reached));
    }
    out
}

/// The block of a list, the local that points to an element of it, and the
/// index of that one.
type Reached = (LocalId, Option<LocalId>, Option<LocalId>);

/// The list whose block is made in `start`, when all of it is seen.
fn list(f: &Function, start: LocalId, copies: &[(LocalId, LocalId)], reached: &[Reached]) -> Option<Listed> {
    let stmts = || f.blocks.iter().flat_map(|b| &b.stmts).map(|s| &s.kind);
    // The locals that point to the block, and to its elements.
    let mut block: HashSet<LocalId> = [start].into();
    let mut elements: HashSet<LocalId> = HashSet::new();
    let mut indexes: HashSet<LocalId> = HashSet::new();
    loop {
        let before = block.len();
        for (to, from) in copies {
            if block.contains(to) || block.contains(from) {
                block.extend([*to, *from]);
            }
        }
        if block.len() == before {
            break;
        }
    }
    for (_, element, index) in reached.iter().filter(|(a, ..)| block.contains(a)) {
        elements.insert((*element)?);
        indexes.insert((*index)?);
    }
    if elements.is_empty() || f.params.iter().chain(&f.marks.vars).any(|l| block.contains(l) || elements.contains(l)) {
        return None;
    }
    let ours = |p: &Place| block.contains(&of(p)) || elements.contains(&of(p));
    let named = |o: &Operand| matches!(o, Operand::Copy(p) | Operand::Addr(p) if ours(p));
    let mut stored = Vec::new();
    let mut counts: HashSet<LocalId> = HashSet::new();
    let mut made = 0;
    for s in stmts() {
        match s {
            Stmt::Assign(p, rv) => {
                let good = match (local(p).filter(|_| ours(p)), rv) {
                    (Some(l), Rvalue::Offset(..)) => elements.contains(&l),
                    (Some(l), Rvalue::Use(o)) => {
                        block.contains(&l) && (number(o, 0) || copied(o).is_some_and(|q| block.contains(&q)))
                    }
                    (Some(_), _) => false,
                    // The number of elements, written and read.
                    (None, Rvalue::Use(o)) if ours(p) => p.offset == COUNT_AT && !named(o),
                    (None, _) if ours(p) => false,
                    (None, Rvalue::Use(Operand::Copy(q))) if ours(q) => {
                        counts.extend(local(p));
                        q.base != Base::Local(of(q)) && block.contains(&of(q)) && q.offset == COUNT_AT
                    }
                    (None, Rvalue::Bin(BinOp::Eq | BinOp::Ne, _, a, b, _)) => {
                        [a, b].iter().all(|o| !named(o) || copied(o).is_some())
                    }
                    (None, rv) => !operands(rv).into_iter().any(named),
                };
                if !good {
                    return None;
                }
            }
            Stmt::Copy { dst, src } => match (ours(dst), ours(src)) {
                (true, true) => return None,
                (true, false) => {
                    let known = dst.base == Base::Deref(of(dst)) && block.contains(&of(dst)) && dst.offset >= ELEMS_AT;
                    stored.push(local(src).filter(|_| known)?);
                }
                (false, true) => {
                    let known = src.base == Base::Deref(of(src)) && elements.contains(&of(src));
                    local(dst).filter(|_| known)?;
                }
                (false, false) => {}
            },
            Stmt::Call { dest, callee, args } => {
                if dest.as_ref().is_some_and(ours) {
                    return None;
                }
                match callee {
                    Callee::Runtime(RuntimeFn::ListReserve) if args.first().is_some_and(named) => {
                        made += 1;
                        if made > 1 || args[1..].iter().any(named) {
                            return None;
                        }
                    }
                    Callee::Runtime(RuntimeFn::Retain | RuntimeFn::Release) => {
                        if args.iter().any(|a| matches!(a, Operand::Addr(p) if ours(p))) {
                            return None;
                        }
                    }
                    Callee::Indirect(p) | Callee::IndirectC(p) | Callee::ForeignPtr(_, p) if ours(p) => return None,
                    _ if args.iter().any(named) => return None,
                    _ => {}
                }
            }
        }
    }
    let ends = f.blocks.iter().any(|b| match &b.term {
        Terminator::Branch { cond, .. } => named(cond),
        Terminator::Fail { message, .. } => named(message),
        _ => false,
    });
    (!ends && indexes.iter().all(|i| goes_through(f, *i, &block, &counts))).then_some(Listed { stored, elements })
}

/// Whether `i` counts from 0, by 1, to one of `counts`, the number
/// of elements of `block`, and is used for
/// nothing else.
fn goes_through(f: &Function, i: LocalId, block: &HashSet<LocalId>, counts: &HashSet<LocalId>) -> bool {
    let mut assigned: HashMap<LocalId, Vec<&Rvalue>> = HashMap::new();
    let stmts = || f.blocks.iter().flat_map(|b| &b.stmts).map(|s| &s.kind);
    for s in stmts() {
        if let Stmt::Assign(p, rv) = s
            && let Some(l) = local(p)
        {
            assigned.entry(l).or_default().push(rv);
        }
    }
    let is = |o: &Operand| copied(o) == Some(i);
    // The number of elements, or 0 for a list with no block.
    let whole = |n: LocalId| {
        counts.contains(&n)
            && assigned[&n].iter().all(|rv| match rv {
                Rvalue::Use(o @ Operand::Const(_)) => number(o, 0),
                Rvalue::Use(Operand::Copy(q)) => {
                    q.base == Base::Deref(of(q)) && block.contains(&of(q)) && q.offset == COUNT_AT
                }
                _ => false,
            })
    };
    let (mut starts, mut adds, mut ends) = (false, false, false);
    for s in stmts() {
        match s {
            Stmt::Assign(p, rv) if local(p) == Some(i) => match rv {
                Rvalue::Use(o) if number(o, 0) => starts = true,
                Rvalue::Bin(BinOp::Add, _, a, b, _) if is(a) && number(b, 1) => adds = true,
                _ => return false,
            },
            Stmt::Assign(_, Rvalue::Offset(..)) => {}
            Stmt::Assign(_, Rvalue::Bin(BinOp::Lt, _, a, b, _)) if is(a) => {
                ends = true;
                if !copied(b).is_some_and(whole) {
                    return false;
                }
            }
            Stmt::Assign(_, rv) if operands(rv).into_iter().any(is) => return false,
            Stmt::Call { args, .. } if args.iter().any(is) => return false,
            _ => {}
        }
    }
    starts && adds && ends && !f.params.contains(&i) && !f.marks.vars.contains(&i)
}
