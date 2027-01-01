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
    /// The thread has failed when the condition is this, and goes on to
    /// where it can leave: see [`softened`].
    Check(Operand, bool),
}

/// `pieces` with the checks that end the blocks of `soft` as
/// [`Piece::Check`], for a language that writes them without leaving.
pub fn softened(pieces: Vec<Piece>, soft: &HashSet<u32>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    for p in pieces {
        let checked = matches!(out.last(), Some(Piece::Code(b)) if soft.contains(b));
        out.push(match p {
            Piece::If(c, a, b) if checked && b.is_empty() && matches!(a[..], [Piece::Fail]) => Piece::Check(c, true),
            Piece::If(c, a, b) if checked && a.is_empty() && matches!(b[..], [Piece::Fail]) => Piece::Check(c, false),
            Piece::If(c, a, b) => Piece::If(c, softened(a, soft), softened(b, soft)),
            Piece::Loop(h, after, body) => Piece::Loop(h, after, softened(body, soft)),
            Piece::Block(y, body) => Piece::Block(y, softened(body, soft)),
            other => other,
        });
    }
    out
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

/// How a language writes the frames: C's `while (true)` and a `do` that runs
/// once, or WGSL's `loop`.
#[derive(Clone, Copy, PartialEq)]
pub enum Words {
    C,
    Wgsl,
}

/// Writes pieces as source, with the statements of a block and a condition
/// written by the caller.
pub struct Source<'w> {
    /// Writes block `b`'s statements at an indent.
    pub code: &'w mut dyn FnMut(u32, &str) -> Result<String, String>,
    pub condition: &'w mut dyn FnMut(&Operand) -> String,
    pub words: Words,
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
                    let head = if self.words == Words::C { "while (true)" } else { "loop" };
                    out.push_str(&format!("{indent}{head} {{\n"));
                    frames.push(Frame { header: Some(*h), after: *after });
                    let left = self.pieces(body, &deeper, frames, out)?;
                    frames.pop();
                    out.push_str(&format!("{indent}}}\n"));
                    self.land(left, indent, frames, &mut far, out);
                }
                Piece::Block(y, body) if self.real.contains(y) => {
                    let head = if self.words == Words::C { "do" } else { "loop" };
                    out.push_str(&format!("{indent}{head} {{\n"));
                    frames.push(Frame { header: None, after: Some(*y) });
                    let left = self.pieces(body, &deeper, frames, out)?;
                    frames.pop();
                    if self.words == Words::C {
                        out.push_str(&format!("{indent}}} while (false);\n"));
                    } else {
                        // Left at its end too, unless that jumps already:
                        // WGSL takes no statement after a jump.
                        let last = out.trim_end().rsplit('\n').next().unwrap_or("");
                        if !["break;", "continue;", "return;"].iter().any(|j| last.ends_with(j)) {
                            out.push_str(&format!("{deeper}break;\n"));
                        }
                        out.push_str(&format!("{indent}}}\n"));
                    }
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
                Piece::Check(c, on) => {
                    let c = (self.condition)(c);
                    let op = if *on { "!=" } else { "==" };
                    out.push_str(&format!("{indent}dovy_bad = dovy_bad || (({c}) {op} 0);\n"));
                }
                Piece::Return => out.push_str(&format!("{indent}return;\n")),
                Piece::Fail if self.words == Words::C => out.push_str(&format!("{indent}dovy_fail();\n")),
                Piece::Fail => out.push_str(&format!("{indent}dovy_fail_at(dovy_index); return;\n")),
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FBlock;
    use dovy_mir::{Const, MTy};
    use std::fmt::Write as _;

    /// Numbers that repeat from run to run.
    struct Draw(u64);

    impl Draw {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) % n
        }
    }

    /// Blocks that end at random: mostly a little further on, at times back.
    fn graph(draw: &mut Draw) -> Flat {
        let n = 3 + draw.below(12);
        let mut to = |i: u64| {
            let near = if draw.below(4) == 0 { draw.below(n) } else { (i + 1 + draw.below(4)).min(n - 1) };
            (near as u32, draw.below(6))
        };
        let blocks = (0..n)
            .map(|i| {
                let ((a, kind), (b, _)) = (to(i), to(i));
                let term = match kind {
                    _ if i == n - 1 => FTerm::Return,
                    0 => FTerm::Goto(a),
                    1 if i > 2 => FTerm::Fail,
                    _ => FTerm::Branch(Operand::Const(Const::Int(1, MTy::I8)), a, b),
                };
                // Not empty: a jump to an empty block that returns
                // is written as the return.
                FBlock { stmts: vec![crate::FStmt::Barrier], term }
            })
            .collect();
        Flat { name: "k".into(), locals: Vec::new(), params: Vec::new(), blocks, shared: Vec::new() }
    }

    /// Random graphs written with `goto` and nested, as C, go through the
    /// same blocks for the same choices.
    #[test]
    fn nested_pieces_go_where_the_blocks_go() {
        let mut draw = Draw(0x9e3779b97f4a7c15);
        let mut c = String::from(
            "#include <stdio.h>\n#include <stdbool.h>\nstatic unsigned long s, h; static int left;\n\
             static int bit(void) { s ^= s << 13; s ^= s >> 7; s ^= s << 17; return (s >> 20) & 1; }\n\
             #define AT(b) do { h = h * 1000003 + b + 1; if (--left < 0) return; } while (0)\n\
             #define dovy_fail() do { h = h * 7 + 5; return; } while (0)\n",
        );
        let (mut nested, mut far, mut other) = (0, 0, 0);
        let mut calls = String::new();
        while nested < 400 {
            let flat = graph(&mut draw);
            let Some(pieces) = nest(&flat) else {
                other += 1;
                continue;
            };
            let mut source = Source {
                code: &mut |b, indent| Ok(format!("{indent}AT({b});\n")),
                condition: &mut |_| "bit()".into(),
                words: Words::C,
                real: broken(&pieces),
                far: false,
            };
            let text = source.write(&pieces, "    ").unwrap();
            far += u32::from(source.far);
            let _ = writeln!(c, "static void n{nested}(void) {{\n    int dovy_to = 0; (void)dovy_to;\n{text}}}");
            let _ = writeln!(c, "static void g{nested}(void) {{");
            for (i, b) in flat.blocks.iter().enumerate() {
                let end = match &b.term {
                    FTerm::Goto(a) => format!("goto b{a};"),
                    FTerm::Branch(_, a, b) if a == b => format!("goto b{a};"),
                    FTerm::Branch(_, a, b) => format!("if (bit()) goto b{a}; else goto b{b};"),
                    FTerm::Return => "return;".into(),
                    FTerm::Fail => "dovy_fail();".into(),
                };
                let _ = writeln!(c, "b{i}: AT({i}); {end}");
            }
            c.push_str("}\n");
            let _ = write!(calls, "{{n{nested}, g{nested}}},");
            nested += 1;
        }
        assert!(far > 20 && other > 20, "{far} graphs with a jump out of several, {other} that do not nest");
        let _ = write!(
            c,
            "static void (*all[][2])(void) = {{{calls}}};\nint main(void) {{ int wrong = 0;\n\
             for (int i = 0; i < {nested}; i++) for (unsigned long d = 1; d < 200; d++) {{\n\
             unsigned long got[2]; for (int v = 0; v < 2; v++) {{ s = d * 88172645463325252UL; h = 0; left = 300; all[i][v](); got[v] = h; }}\n\
             if (got[0] != got[1]) {{ wrong++; printf(\"graph %d\\n\", i); break; }} }}\n return wrong != 0; }}\n"
        );
        let dir = std::env::temp_dir().join(format!("dovy-structure-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("t.c"), c).unwrap();
        let built = std::process::Command::new("cc").args(["-O1", "-w", "t.c", "-o", "t"]).current_dir(&dir).output();
        let Ok(built) = built else {
            eprintln!("skipped: no C compiler");
            return;
        };
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let run = std::process::Command::new(dir.join("t")).output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(run.status.success(), "differ: {}", String::from_utf8_lossy(&run.stdout));
    }
}
