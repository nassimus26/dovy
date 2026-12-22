// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A kernel's blocks as nested loops and branches, for languages without
//! `goto`. Written as the cases of a `switch` in a loop, a kernel stays
//! that way: the compiler of the source cannot thread the jumps through
//! the loop, so nothing is known at any point and no loop is seen as one.
//!
//! The method is that of N. Ramsey, "Beyond Relooper" (ICFP 2022), over the
//! dominator tree: a block several others jump to follows a construct
//! those jumps leave, and any other block goes where the jump to it is.
//! Here a block a loop exits to follows the loop, so that what comes after
//! a loop (a barrier, say) is not written inside it. What Dovy compiles
//! is always reducible; a graph that is not has no such form.

use std::collections::HashSet;

use dovy_mir::Operand;

use crate::{FTerm, Flat};

/// A piece of a kernel. A label is the index of the block it leads to.
#[derive(Debug, Clone)]
pub enum Piece {
    /// The statements of this block, without what ends it.
    Code(u32),
    /// Two ways on a condition; either may be empty.
    If(Operand, Vec<Piece>, Vec<Piece>),
    /// The loop of this header, with where control goes when it is left by
    /// a break, if anywhere.
    Loop(u32, Option<u32>, Vec<Piece>),
    /// Pieces that jumps to this label leave.
    Block(u32, Vec<Piece>),
    /// Control goes to this label: the end of a `Block`, the start of a
    /// `Loop` around it, or what follows one.
    Jump(u32),
    Return,
    Fail,
}

struct Shape<'f> {
    flat: &'f Flat,
    /// The place of each block in reverse postorder.
    order: Vec<usize>,
    /// The blocks of the loop each block heads; empty for the others.
    loops: Vec<HashSet<u32>>,
    /// The blocks written after what each block dominates, and after the
    /// loop each heads, in order.
    within: Vec<Vec<u32>>,
    after: Vec<Vec<u32>>,
    /// Whether a block is jumped to by its label.
    labelled: Vec<bool>,
}

fn successors(t: &FTerm) -> Vec<u32> {
    match t {
        FTerm::Goto(a) => vec![*a],
        FTerm::Branch(_, a, b) if a == b => vec![*a],
        FTerm::Branch(_, a, b) => vec![*a, *b],
        FTerm::Return | FTerm::Fail => vec![],
    }
}

/// The kernel as nested pieces, or `None` when its blocks do not nest.
pub fn nest(flat: &Flat) -> Option<Vec<Piece>> {
    let n = flat.blocks.len();
    let next: Vec<Vec<u32>> = flat.blocks.iter().map(|b| successors(&b.term)).collect();
    // Reverse postorder, without recursion.
    let mut seen = vec![false; n];
    let mut post = Vec::new();
    let mut stack = vec![(0u32, 0usize)];
    seen[0] = true;
    while let Some((b, i)) = stack.pop() {
        if let Some(&s) = next[b as usize].get(i) {
            stack.push((b, i + 1));
            if !std::mem::replace(&mut seen[s as usize], true) {
                stack.push((s, 0));
            }
        } else {
            post.push(b);
        }
    }
    let sorted: Vec<u32> = post.into_iter().rev().collect();
    let mut order = vec![usize::MAX; n];
    for (i, b) in sorted.iter().enumerate() {
        order[*b as usize] = i;
    }
    let mut before: Vec<Vec<u32>> = vec![Vec::new(); n];
    for b in &sorted {
        for s in &next[*b as usize] {
            before[*s as usize].push(*b);
        }
    }
    // Immediate dominators (Cooper, Harvey and Kennedy).
    let mut idom = vec![u32::MAX; n];
    idom[0] = 0;
    let mut changed = true;
    while changed {
        changed = false;
        for &b in &sorted[1..] {
            let mut d = u32::MAX;
            for &p in &before[b as usize] {
                if idom[p as usize] == u32::MAX {
                    continue;
                }
                if d == u32::MAX {
                    d = p;
                    continue;
                }
                let mut p = p;
                while p != d {
                    while order[p as usize] > order[d as usize] {
                        p = idom[p as usize];
                    }
                    while order[d as usize] > order[p as usize] {
                        d = idom[d as usize];
                    }
                }
            }
            if idom[b as usize] != d {
                idom[b as usize] = d;
                changed = true;
            }
        }
    }
    let dominates = |a: u32, b: u32| {
        let mut b = b;
        while order[b as usize] > order[a as usize] {
            b = idom[b as usize];
        }
        a == b
    };
    // The loops, from the edges that go back.
    let mut loops: Vec<HashSet<u32>> = vec![HashSet::new(); n];
    for &b in &sorted {
        for &s in &next[b as usize] {
            if order[s as usize] > order[b as usize] {
                continue;
            }
            if !dominates(s, b) {
                return None;
            }
            let body = &mut loops[s as usize];
            body.insert(s);
            let mut todo = vec![b];
            while let Some(x) = todo.pop() {
                if body.insert(x) {
                    todo.extend(&before[x as usize]);
                }
            }
        }
    }
    let mut shape =
        Shape { flat, within: vec![Vec::new(); n], after: vec![Vec::new(); n], labelled: vec![false; n], order, loops };
    for &y in &sorted[1..] {
        let x = idom[y as usize];
        // The outermost loop that is left on the way from `x` to `y`.
        let left = sorted
            .iter()
            .filter(|h| shape.loops[**h as usize].contains(&x) && !shape.loops[**h as usize].contains(&y))
            .max_by_key(|h| shape.loops[**h as usize].len());
        let forward = before[y as usize].iter().filter(|p| shape.order[**p as usize] < shape.order[y as usize]).count();
        if let Some(&h) = left {
            shape.after[h as usize].push(y);
            shape.labelled[y as usize] = true;
        } else if forward > 1 {
            shape.within[x as usize].push(y);
            shape.labelled[y as usize] = true;
        }
    }
    Some(shape.tree(0, None))
}

impl Shape<'_> {
    /// Block `x` and all it dominates, then control goes to `next`.
    fn tree(&self, x: u32, next: Option<u32>) -> Vec<Piece> {
        if self.loops[x as usize].is_empty() {
            return self.followed(&self.within[x as usize], next, |to| self.node(x, to));
        }
        self.followed(&self.after[x as usize], next, |to| {
            vec![Piece::Loop(x, to, self.followed(&self.within[x as usize], Some(x), |to| self.node(x, to)))]
        })
    }

    /// `first`, then each of `blocks`, which jumps from what is before it
    /// lead to.
    fn followed(&self, blocks: &[u32], next: Option<u32>, first: impl Fn(Option<u32>) -> Vec<Piece>) -> Vec<Piece> {
        let mut out = first(blocks.first().copied().or(next));
        for (i, &y) in blocks.iter().enumerate() {
            out = vec![Piece::Block(y, out)];
            out.extend(self.tree(y, blocks.get(i + 1).copied().or(next)));
        }
        out
    }

    /// Block `x` alone, and the ways it ends in.
    fn node(&self, x: u32, next: Option<u32>) -> Vec<Piece> {
        let mut out = vec![Piece::Code(x)];
        match &self.flat.blocks[x as usize].term {
            FTerm::Return => out.push(Piece::Return),
            FTerm::Fail => out.push(Piece::Fail),
            FTerm::Goto(t) => out.extend(self.to(x, *t, next)),
            FTerm::Branch(_, a, b) if a == b => out.extend(self.to(x, *a, next)),
            FTerm::Branch(c, a, b) => {
                // A way that only leaves needs no `else` after it, which
                // keeps a long run of checks from nesting.
                if let Some(leave) = self.leaves(x, *a, next) {
                    out.push(Piece::If(*c, leave, Vec::new()));
                    out.extend(self.to(x, *b, next));
                } else if let Some(leave) = self.leaves(x, *b, next) {
                    out.push(Piece::If(*c, Vec::new(), leave));
                    out.extend(self.to(x, *a, next));
                } else {
                    out.push(Piece::If(*c, self.to(x, *a, next), self.to(x, *b, next)));
                }
            }
        }
        out
    }

    /// Whether the jump from `x` to `t` names a label.
    fn jumps(&self, x: u32, t: u32) -> bool {
        self.labelled[t as usize] || self.order[t as usize] <= self.order[x as usize]
    }

    /// From `x` to `t`, when that is no more than leaving where `x` is.
    fn leaves(&self, x: u32, t: u32, next: Option<u32>) -> Option<Vec<Piece>> {
        if self.jumps(x, t) {
            return (next != Some(t)).then(|| vec![Piece::Jump(t)]);
        }
        let b = &self.flat.blocks[t as usize];
        match b.term {
            FTerm::Return if b.stmts.is_empty() => Some(vec![Piece::Return]),
            FTerm::Fail if b.stmts.is_empty() => Some(vec![Piece::Fail]),
            _ => None,
        }
    }

    fn to(&self, x: u32, t: u32, next: Option<u32>) -> Vec<Piece> {
        if !self.jumps(x, t) {
            return self.tree(t, next);
        }
        if next == Some(t) { Vec::new() } else { vec![Piece::Jump(t)] }
    }
}

/// What the source has around a jump: a loop, or a block written as one
/// that runs once.
#[derive(Clone, Copy)]
struct Frame {
    /// The loop's header, to which `continue` goes.
    header: Option<u32>,
    /// Where `break` goes.
    after: Option<u32>,
}

/// How a jump is written: how many frames it leaves before the one it is
/// about, and whether it continues that one (a loop) or breaks out of it.
fn resolve(frames: &[Frame], label: u32) -> Option<(usize, bool)> {
    frames.iter().rev().enumerate().find_map(|(i, f)| {
        if f.header == Some(label) {
            Some((i, true))
        } else if f.after == Some(label) {
            Some((i, false))
        } else {
            None
        }
    })
}

/// Writes pieces as source, with the statements of a block and a condition
/// written by the caller.
pub struct Source<'w> {
    /// Writes block `b`'s statements at an indent.
    pub code: &'w mut dyn FnMut(u32, &str) -> Result<String, String>,
    pub condition: &'w mut dyn FnMut(&Operand) -> String,
    /// The blocks that are left by a jump of their own.
    pub real: HashSet<u32>,
    /// Whether a jump leaves more than one frame, through `dovy_to`.
    pub far: bool,
}

/// The labels of the blocks that jumps in `pieces` have to break out of:
/// the others are written as the pieces they hold.
pub fn broken(pieces: &[Piece]) -> HashSet<u32> {
    fn look(pieces: &[Piece], frames: &mut Vec<Frame>, real: &HashSet<u32>, missing: &mut HashSet<u32>) {
        for p in pieces {
            match p {
                Piece::If(_, a, b) => {
                    look(a, frames, real, missing);
                    look(b, frames, real, missing);
                }
                Piece::Loop(h, after, body) => {
                    frames.push(Frame { header: Some(*h), after: *after });
                    look(body, frames, real, missing);
                    frames.pop();
                }
                Piece::Block(y, body) if real.contains(y) => {
                    frames.push(Frame { header: None, after: Some(*y) });
                    look(body, frames, real, missing);
                    frames.pop();
                }
                Piece::Block(_, body) => look(body, frames, real, missing),
                Piece::Jump(t) if resolve(frames, *t).is_none() => {
                    missing.insert(*t);
                }
                _ => {}
            }
        }
    }
    let mut real = HashSet::new();
    loop {
        let mut missing = HashSet::new();
        look(pieces, &mut Vec::new(), &real, &mut missing);
        if missing.is_empty() {
            return real;
        }
        real.extend(missing);
    }
}

impl Source<'_> {
    /// `pieces` as statements at `indent`.
    pub fn write(&mut self, pieces: &[Piece], indent: &str) -> Result<String, String> {
        let mut out = String::new();
        self.pieces(pieces, indent, &mut Vec::new(), &mut out)?;
        Ok(out)
    }

    /// Writes `pieces`; the labels that jumps in them go to past the
    /// innermost frame.
    fn pieces(
        &mut self,
        pieces: &[Piece],
        indent: &str,
        frames: &mut Vec<Frame>,
        out: &mut String,
    ) -> Result<HashSet<u32>, String> {
        let deeper = format!("{indent}    ");
        let mut far = HashSet::new();
        for p in pieces {
            match p {
                Piece::Code(b) => out.push_str(&(self.code)(*b, indent)?),
                Piece::If(c, a, b) => {
                    let c = (self.condition)(c);
                    if a.is_empty() && b.is_empty() {
                        continue;
                    }
                    let (test, first, second) =
                        if a.is_empty() { (format!("({c}) == 0"), b, a) } else { (format!("({c}) != 0"), a, b) };
                    let mut texts = [String::new(), String::new()];
                    for (text, way) in texts.iter_mut().zip([first, second]) {
                        far.extend(self.pieces(way, &deeper, frames, text)?);
                    }
                    let [first, second] = texts;
                    out.push_str(&format!("{indent}if ({test}) {{\n{first}"));
                    if !second.is_empty() {
                        out.push_str(&format!("{indent}}} else {{\n{second}"));
                    }
                    out.push_str(&format!("{indent}}}\n"));
                }
                Piece::Loop(h, after, body) => {
                    out.push_str(&format!("{indent}while (true) {{\n"));
                    frames.push(Frame { header: Some(*h), after: *after });
                    let left = self.pieces(body, &deeper, frames, out)?;
                    frames.pop();
                    out.push_str(&format!("{indent}}}\n"));
                    self.land(left, indent, frames, &mut far, out);
                }
                Piece::Block(y, body) if self.real.contains(y) => {
                    out.push_str(&format!("{indent}do {{\n"));
                    frames.push(Frame { header: None, after: Some(*y) });
                    let left = self.pieces(body, &deeper, frames, out)?;
                    frames.pop();
                    out.push_str(&format!("{indent}}} while (false);\n"));
                    self.land(left, indent, frames, &mut far, out);
                }
                Piece::Block(_, body) => far.extend(self.pieces(body, indent, frames, out)?),
                Piece::Jump(t) => {
                    let (over, again) = resolve(frames, *t).ok_or("a jump out of the kernel")?;
                    if over == 0 {
                        out.push_str(&format!("{indent}{};\n", if again { "continue" } else { "break" }));
                    } else {
                        self.far = true;
                        out.push_str(&format!("{indent}dovy_to = {}; break;\n", t + 1));
                        far.insert(*t);
                    }
                }
                Piece::Return => out.push_str(&format!("{indent}return;\n")),
                Piece::Fail => out.push_str(&format!("{indent}dovy_fail();\n")),
            }
        }
        Ok(far)
    }

    /// After a frame that jumps to `left` leave: each goes on from here.
    fn land(&self, left: HashSet<u32>, indent: &str, frames: &[Frame], far: &mut HashSet<u32>, out: &mut String) {
        let mut left: Vec<u32> = left.into_iter().collect();
        left.sort_unstable();
        for t in left {
            match resolve(frames, t) {
                Some((0, again)) => {
                    let go = if again { "continue" } else { "break" };
                    out.push_str(&format!("{indent}if (dovy_to == {}) {{ dovy_to = 0; {go}; }}\n", t + 1));
                }
                _ => {
                    out.push_str(&format!("{indent}if (dovy_to == {}) {{ break; }}\n", t + 1));
                    far.insert(t);
                }
            }
        }
    }
}
