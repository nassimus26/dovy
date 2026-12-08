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
use crate::{Base, BlockId, Callee, Function, LocalId, Operand, Place, RuntimeFn, Rvalue, Statement, Stmt};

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
pub fn moves(func: &mut Function) {
    let addressed = addressed_locals(func);
    let mut lighter: HashMap<(BlockId, String), BlockId> = HashMap::new();
    for bi in 0..func.blocks.len() {
        let mut i = 0;
        while i < func.blocks[bi].stmts.len() {
            if let Some((place, release)) = retained(&func.blocks[bi].stmts[i].kind)
                && let Base::Local(l) = place.base
                && !addressed.contains(&l)
                && let Some((j, raising)) = matching_release(&func.blocks[bi].stmts[i + 1..], place, l, release)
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
fn matching_release(rest: &[Statement], place: Place, l: LocalId, release: RuntimeFn) -> Option<(usize, Vec<usize>)> {
    let mut copies = 0;
    let mut raising = Vec::new();
    for (j, s) in rest.iter().enumerate() {
        if raises_to_handler(s) {
            if copies == 0 {
                return None;
            }
            raising.push(j);
        }
        match &s.kind {
            Stmt::Call { dest: None, callee: Callee::Runtime(f), args }
                if *f == release && args.as_slice() == [Operand::Copy(place)] =>
            {
                return Some((j, raising));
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
                    Rvalue::Use(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. } => op_uses(o, l),
                    Rvalue::Bin(_, _, a, b, _) => op_uses(a, l) || op_uses(b, l),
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
fn addressed_locals(func: &Function) -> Vec<LocalId> {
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
                Stmt::Assign(_, Rvalue::Use(o) | Rvalue::Un(_, _, o, _) | Rvalue::Cast { value: o, .. }) => note(o),
                Stmt::Assign(_, Rvalue::Bin(_, _, a, c, _)) => {
                    note(a);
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

#[cfg(test)]
mod tests {
    use crate::{Callee, Loc, RuntimeFn, Stmt};

    fn rc_calls(src: &str, func: &str) -> (usize, usize) {
        let parse = dovy_syntax::parse(src);
        let (hir, diags) = dovy_hir::check_package(&[parse]);
        assert!(diags.is_empty(), "{diags:?}");
        let files = ["t.dovy", "<prelude>"].map(|n| crate::SourceFile { display: n.into(), path: n.into() }).to_vec();
        let program = crate::lower::lower(&hir, &["t"], 8, files, &|s| Loc { file: s.file as u32, line: 1, col: 1 });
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
