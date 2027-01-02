// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Optimizing with a recording of the CPU profiler (chapters 20.9 and
//! 27.3): `--pgo prod.dovyrec`. The stacks of the recording become LLVM's
//! text sample profile, which says of each function how often each of its
//! lines was seen, by the line's distance from the function's first.
//!
//! A recording names functions as the source does, with absolute lines,
//! and the source may have changed since: a function is found by its name
//! and file, and its lines by the one distance at which most of them are
//! lines of it again ([`shifts`]).
//!
//! A line is not a place of the code: a `for` is run once before its loop
//! and at every turn, and a failed check is on the line of what it checks.
//! The IR of a build that follows a recording therefore marks code with
//! DWARF discriminators ([`Shape`]): what is seen on a line counts for its
//! innermost loop, nothing for its failures, and by the function that ran
//! for a call through a method table.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

use dovy_codegen::Error;
use dovy_mir::{Base, Block, Callee, Const, FuncId, Function, Operand, Place, Program, Rvalue, Stmt, Terminator};

/// The code that runs when something failed, and a call no function seen
/// was reached by: never.
pub(crate) const NEVER: u32 = 1;
/// The code of a line outside the line's innermost loop: not known.
pub(crate) const ELSEWHERE: u32 = 2;
/// The direct call of the first function a call through a method table can
/// reach; the others follow.
pub(crate) const TARGETS: u32 = 3;
/// The discriminators that LLVM writes in one piece end here.
const LAST: u32 = 31;

/// The functions a call through the method table at `slot` can reach, when
/// they are few and take what it gives: those the release build compares
/// the address with (`FnGen::devirtualize`).
pub(crate) fn table_targets(
    p: &Program,
    func: &Function,
    slot: Place,
    dest: Option<Place>,
    args: &[Operand],
) -> Option<Vec<FuncId>> {
    const MOST: usize = 4;
    let Base::Deref(l) = slot.base else { return None };
    let key = func.vcalls.get(&l).copied()?;
    let index = (slot.offset / p.ptr_bytes).checked_sub(dovy_mir::VTABLE_HEADER_WORDS)?;
    let mut targets: Vec<FuncId> = Vec::new();
    for vt in p.vtables.iter().filter(|vt| vt.dyn_key == key) {
        let f = vt.funcs.get(index as usize).copied()?;
        if !targets.contains(&f) {
            targets.push(f);
        }
    }
    if targets.is_empty() || targets.len() > MOST {
        return None;
    }
    // The arguments must fit each function as they fit the call.
    let ret = dest.map(|d| d.ty);
    let fits = |f: &FuncId| {
        let func = p.function(*f);
        func.params.len() == args.len() && func.ret == ret
    };
    targets.iter().all(fits).then_some(targets)
}

/// What of a function its lines do not say.
pub(crate) struct Shape {
    /// In how many loops each block is.
    depth: Vec<u32>,
    /// Each line with code, and in how many loops its innermost code is.
    pub lines: BTreeMap<u32, u32>,
    /// By line, the functions its calls through method tables can reach.
    pub targets: BTreeMap<u32, Vec<FuncId>>,
    /// By line, the functions it calls, and the lines that call what an
    /// address says.
    calls: BTreeMap<u32, BTreeSet<usize>>,
    indirect: BTreeSet<u32>,
    /// The blocks only a failure leads to, and the lines with no other code.
    failed: Vec<bool>,
    handling: BTreeSet<u32>,
}

impl Shape {
    pub fn of(program: &Program, func: &Function) -> Shape {
        let depth = depths(&func.blocks);
        let mut failed = vec![true; func.blocks.len()];
        let mut left = if func.blocks.is_empty() { Vec::new() } else { vec![0] };
        while let Some(b) = left.pop() {
            if std::mem::replace(&mut failed[b], false) {
                left.extend(goes_on(&func.blocks[b]));
            }
        }
        let mut lines = BTreeMap::from([(func.loc.line, 0)]);
        let mut handled: BTreeMap<u32, u32> = BTreeMap::new();
        let mut targets: BTreeMap<u32, Vec<FuncId>> = BTreeMap::new();
        let mut calls: BTreeMap<u32, BTreeSet<usize>> = BTreeMap::new();
        let mut indirect = BTreeSet::new();
        for (b, block) in func.blocks.iter().enumerate() {
            let of = if failed[b] { &mut handled } else { &mut lines };
            for line in block.stmts.iter().map(|s| s.loc.line).chain([block.term_loc.line]).filter(|l| *l != 0) {
                let d = of.entry(line).or_insert(0);
                *d = (*d).max(depth[b]);
            }
            for s in &block.stmts {
                let Stmt::Call { dest, callee, args } = &s.kind else { continue };
                match callee {
                    Callee::Func(f) => _ = calls.entry(s.loc.line).or_default().insert(f.0 as usize),
                    Callee::Indirect(slot) => {
                        indirect.insert(s.loc.line);
                        let all = targets.entry(s.loc.line).or_default();
                        for f in table_targets(program, func, *slot, *dest, args).unwrap_or_default() {
                            if !all.contains(&f) {
                                all.push(f);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        let handling: BTreeSet<u32> = handled.keys().copied().filter(|l| !lines.contains_key(l)).collect();
        lines.extend(handled.into_iter().filter(|(l, _)| handling.contains(l)));
        Shape { depth, lines, targets, calls, indirect, failed, handling }
    }

    /// The discriminator of the code of `line` in block `b`.
    pub fn place(&self, line: u32, b: usize) -> u32 {
        if self.failed.get(b) == Some(&true) && !self.handling.contains(&line) {
            return NEVER;
        }
        let here = self.depth.get(b).copied().unwrap_or(0);
        if self.lines.get(&line).is_some_and(|d| here < *d) { ELSEWHERE } else { 0 }
    }

    /// The discriminator of the direct call of `f` on `line`.
    pub fn target(&self, line: u32, f: FuncId) -> u32 {
        let at = self.targets.get(&line).and_then(|all| all.iter().position(|t| *t == f));
        at.map(|i| TARGETS + i as u32).filter(|d| *d <= LAST).unwrap_or(ELSEWHERE)
    }
}

/// Where a block goes next when nothing fails.
fn goes_on(block: &Block) -> Vec<usize> {
    match &block.term {
        Terminator::Goto(b) => vec![b.0 as usize],
        Terminator::Branch { then, els, .. } => vec![then.0 as usize, els.0 as usize],
        _ => Vec::new(),
    }
}

/// Where a block goes next, its failures' handlers included.
fn nexts(block: &Block) -> Vec<usize> {
    let mut out = goes_on(block);
    out.extend(block.stmts.iter().filter_map(|s| s.unwind).chain(block.unwind).map(|b| b.0 as usize));
    out
}

/// In how many loops each block is: an edge back to a block on the way to
/// it makes a loop, of the blocks from which the edge is reached without
/// passing that one.
fn depths(blocks: &[Block]) -> Vec<u32> {
    let next: Vec<Vec<usize>> = blocks.iter().map(nexts).collect();
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); blocks.len()];
    // 0 not seen, 1 on the way, 2 done.
    let mut state = vec![0u8; blocks.len()];
    let mut back: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut way: Vec<(usize, usize)> = Vec::new();
    if !blocks.is_empty() {
        state[0] = 1;
        way.push((0, 0));
    }
    while let Some((b, i)) = way.last_mut() {
        let b = *b;
        let Some(&to) = next[b].get(*i) else {
            state[b] = 2;
            way.pop();
            continue;
        };
        *i += 1;
        before[to].push(b);
        if state[to] == 1 {
            back.entry(to).or_default().push(b);
        } else if state[to] == 0 {
            state[to] = 1;
            way.push((to, 0));
        }
    }
    let mut depth = vec![0; blocks.len()];
    for (head, from) in back {
        let mut inside = vec![false; blocks.len()];
        inside[head] = true;
        let mut left = from;
        while let Some(b) = left.pop() {
            if !inside[b] {
                inside[b] = true;
                left.extend(&before[b]);
            }
        }
        for (d, _) in depth.iter_mut().zip(&inside).filter(|(_, i)| **i) {
            *d += 1;
        }
    }
    depth
}

/// A frame of Dovy code: its function, file and line (0 when not known).
type Frame = (String, String, u32);

/// The processor's samples of recordings.
#[derive(Default)]
pub struct Recording {
    /// How often each stack was seen, innermost frame first. Frames of C and
    /// of the runtime are left out: their time is that of the line that
    /// called them.
    stacks: Vec<(u64, Vec<Frame>)>,
}

impl Recording {
    /// How many samples of Dovy code there are.
    pub fn samples(&self) -> u64 {
        self.stacks.iter().map(|s| s.0).sum()
    }

    /// Add the samples of `text`, the content of the `.dovyrec` file `path`.
    pub fn add(&mut self, text: &str, path: &str) -> Result<(), Error> {
        let (head, rest) = text.split_once('\n').unwrap_or((text, ""));
        let words: Vec<&str> = head.split(' ').collect();
        let other = match words[0] {
            "waits" => "waits",
            "memory" => "allocations",
            "heap" => "the heap",
            _ => "",
        };
        if !other.is_empty() {
            return Err(Error(format!(
                "{path} is a recording of {other}, which does not say where the processor's time goes; record that with `dovy profile cpu`"
            )));
        }
        let before = self.samples();
        if words[0] == "flight" {
            for line in rest.lines() {
                if let Some((first, frames)) = line.split_once('\t')
                    && first.starts_with("cpu ")
                {
                    self.stack(1, frames);
                }
            }
        } else {
            if words[0] != "dovyrec" || words.len() < 3 {
                return Err(Error(format!("{path} is not a recording of `dovy profile`")));
            }
            let second = rest.lines().next().unwrap_or("");
            if words[1] != "1" || !second.starts_with("cpu ") {
                return Err(Error(format!("{path} is not a recording this version reads")));
            }
            for line in rest.lines().skip(1) {
                if let Some((first, frames)) = line.split_once('\t')
                    && let Ok(count) = first.parse::<u64>()
                {
                    self.stack(count, frames);
                }
            }
        }
        if self.samples() == before {
            return Err(Error(format!("{path} holds no samples of Dovy code that ran; record for longer")));
        }
        Ok(())
    }

    fn stack(&mut self, count: u64, frames: &str) {
        // `(sleeping)`: the fiber waited, and took no processor time.
        if frames.starts_with('(') && !frames.starts_with("(native code)") {
            return;
        }
        let frames: Vec<Frame> = frames.split('\t').filter_map(frame).collect();
        if count > 0 && !frames.is_empty() {
            self.stacks.push((count, frames));
        }
    }
}

/// `NAME FILE:LINE`; `None` for a function that is not Dovy's.
fn frame(text: &str) -> Option<Frame> {
    // The name holds spaces; one file does too, `<test runner>`.
    let mut cut = text.rfind(' ')?;
    if text[cut + 1..].starts_with("runner>:") {
        cut = text[..cut].rfind(' ')?;
    }
    let (file, line) = text[cut + 1..].rsplit_once(':')?;
    let line = if line.is_empty() { 0 } else { line.parse().ok()? };
    Some((unnumbered(&text[..cut]), file.replace('\\', "/"), line))
}

/// The name of a function without the lines of its lambdas: `main.<lambda:34>`
/// is at another line once the source has changed.
fn unnumbered(name: &str) -> String {
    const LAMBDA: &str = "<lambda:";
    let mut out = String::new();
    let mut rest = name;
    while let Some(at) = rest.find(LAMBDA) {
        let (before, after) = rest.split_at(at + LAMBDA.len());
        out += before;
        rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    out + rest
}

/// A recording as a profile of a program.
pub struct Mapped {
    /// LLVM's text sample profile.
    pub text: String,
    /// How many samples were of a line the program still has, of how many.
    pub matched: u64,
    pub samples: u64,
    /// The lines, by their function's symbol, that were running or calling
    /// in one sample of a hundred or more.
    pub hot: BTreeSet<(String, u32)>,
}

/// A function of the recording, and what it is in the program.
struct Recorded {
    /// How often each of its lines was seen, running or calling.
    seen: BTreeMap<u32, u64>,
    /// How often a line was seen calling a function of the recording.
    called: BTreeMap<(u32, usize), u64>,
    /// The functions of that name: the overloads, and the forms a function
    /// is compiled in.
    functions: Vec<usize>,
    /// What is added to a line of the recording to find it again.
    shift: i64,
}

/// A function where it was called from: the samples of its lines, and of
/// what each called.
#[derive(Default)]
struct Node {
    recorded: usize,
    lines: BTreeMap<u32, (u64, Vec<usize>)>,
}

/// The profile `recording` is of `program`.
pub fn map(program: &Program, recording: &Recording) -> Mapped {
    let shapes: Vec<Shape> = program.functions.iter().map(|f| Shape::of(program, f)).collect();
    let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, f) in program.functions.iter().enumerate() {
        by_name.entry(unnumbered(&f.name)).or_default().push(i);
    }
    // The functions of the recording, and the stacks with their numbers.
    let mut numbers: HashMap<(&str, &str), usize> = HashMap::new();
    let mut recorded: Vec<Recorded> = Vec::new();
    let mut files: Vec<&str> = Vec::new();
    let mut stacks: Vec<(u64, Vec<(usize, u32)>)> = Vec::new();
    for (count, frames) in &recording.stacks {
        let mut stack: Vec<(usize, u32)> = Vec::new();
        for (name, file, line) in frames {
            let n = *numbers.entry((name, file)).or_insert_with(|| {
                let functions = named(program, by_name.get(name).map_or(&[], Vec::as_slice), file);
                recorded.push(Recorded { seen: BTreeMap::new(), called: BTreeMap::new(), functions, shift: 0 });
                files.push(file);
                recorded.len() - 1
            });
            if *line != 0 {
                *recorded[n].seen.entry(*line).or_insert(0) += count;
                if let Some((called, _)) = stack.last() {
                    *recorded[n].called.entry((*line, *called)).or_insert(0) += count;
                }
            }
            stack.push((n, *line));
        }
        stacks.push((*count, stack));
    }
    shifts(&mut recorded, &files, &shapes);

    // The calls as a tree, each function under the line that called it.
    let mut nodes: Vec<Node> = vec![Node::default()];
    let mut under: HashMap<(usize, u32, usize), usize> = HashMap::new();
    let (mut matched, mut samples) = (0, 0);
    let mut through: BTreeMap<(usize, u32), u64> = BTreeMap::new();
    for (count, stack) in &stacks {
        samples += count;
        let (mut at, mut line) = (0, 0);
        let mut once: BTreeSet<(usize, u32)> = BTreeSet::new();
        for (i, (n, place)) in stack.iter().enumerate().rev() {
            let r = &recorded[*n];
            let node = *under.entry((at, line, *n)).or_insert_with(|| {
                nodes.push(Node { recorded: *n, lines: BTreeMap::new() });
                let new = nodes.len() - 1;
                nodes[at].lines.entry(line).or_default().1.push(new);
                new
            });
            at = node;
            let now = i64::from(*place) + r.shift;
            line = u32::try_from(now).unwrap_or(0);
            if *place == 0 || !r.functions.iter().any(|f| shapes[*f].lines.contains_key(&line)) {
                line = 0;
            }
            if line != 0 && once.insert((*n, line)) {
                *through.entry((*n, line)).or_insert(0) += count;
            }
            if i == 0 {
                nodes[at].lines.entry(line).or_default().0 += count;
                if line != 0 || *place == 0 && !r.functions.is_empty() {
                    matched += count;
                }
            }
        }
    }

    // How often each function was entered from where it was called, by
    // what was seen of the lines it runs once: at least once. Called
    // functions follow their callers.
    let mut entered = vec![1u64; nodes.len()];
    for i in (1..nodes.len()).rev() {
        let r = &recorded[nodes[i].recorded];
        for (line, (own, calls)) in nodes[i].lines.iter().filter(|(l, _)| **l != 0) {
            let once = r.functions.iter().any(|f| shapes[*f].lines.get(line) == Some(&0));
            if once {
                entered[i] = entered[i].max(times(*own, calls, &entered));
            }
        }
    }

    // What each function of the program did, whoever called it.
    let pointed = pointed(program);
    let mut did: BTreeMap<usize, (u64, BTreeMap<u32, Line>)> = BTreeMap::new();
    for (i, node) in nodes.iter().enumerate().skip(1) {
        for f in &recorded[node.recorded].functions {
            let (head, lines) = did.entry(*f).or_default();
            *head += entered[i];
            for (line, (own, calls)) in node.lines.iter().filter(|(l, _)| shapes[*f].lines.contains_key(l)) {
                let to = lines.entry(*line).or_default();
                to.count += times(*own, calls, &entered);
                for c in calls {
                    for g in &recorded[nodes[*c].recorded].functions {
                        *to.calls.entry(*g).or_insert(0) += entered[*c];
                    }
                }
            }
        }
    }
    let mut text = String::new();
    for (f, (head, lines)) in &did {
        let func = &program.functions[*f];
        let shape = &shapes[*f];
        let all: u64 = lines.values().map(|l| l.count).sum();
        // An instance none of whose lines were seen says nothing.
        if all == 0 {
            continue;
        }
        let _ = writeln!(text, "{}:{all}:{head}", func.symbol);
        let mut rows: BTreeMap<(u32, u32), String> = BTreeMap::new();
        for line in shape.lines.keys() {
            let at = line.wrapping_sub(func.loc.line) & 0xffff;
            rows.insert((at, NEVER), "0".into());
            let Some(l) = lines.get(line) else { continue };
            let mut row = l.count.to_string();
            for (g, n) in l.calls.iter().filter(|(g, _)| pointed.contains(g)) {
                let _ = write!(row, " {}:{n}", program.functions[*g].symbol);
            }
            rows.insert((at, 0), row);
            let targets = shape.targets.get(line).map_or(&[][..], Vec::as_slice);
            let ran = |t: &FuncId| l.calls.get(&(t.0 as usize)).copied().unwrap_or(0);
            if targets.iter().any(|t| ran(t) > 0) {
                for t in targets {
                    let d = shape.target(*line, *t);
                    if d != ELSEWHERE {
                        rows.insert((at, d), ran(t).to_string());
                    }
                }
            }
        }
        for ((at, d), row) in rows {
            let _ = if d == 0 { writeln!(text, " {at}: {row}") } else { writeln!(text, " {at}.{d}: {row}") };
        }
    }
    let mut hot = BTreeSet::new();
    for ((n, line), _) in through.iter().filter(|(_, count)| **count * 100 >= samples) {
        for f in recorded[*n].functions.iter().filter(|f| shapes[**f].lines.contains_key(line)) {
            hot.insert((program.functions[*f].symbol.clone(), *line));
        }
    }
    Mapped { text, matched, samples, hot }
}

/// What a function did on a line: how often it came there, and how often
/// it called each function.
#[derive(Default)]
struct Line {
    count: u64,
    calls: BTreeMap<usize, u64>,
}

/// How often a line ran: as often as it was seen, and as what it called was
/// entered.
fn times(own: u64, calls: &[usize], entered: &[u64]) -> u64 {
    own.max(calls.iter().map(|c| entered[*c]).sum())
}

/// Of the functions of one name, those of the file `file`: of a file of
/// the same name elsewhere if there is none, and of the only file that has
/// one otherwise.
fn named(program: &Program, functions: &[usize], file: &str) -> Vec<usize> {
    let of = |f: usize| {
        let at = program.functions[f].loc.file as usize;
        program.files.get(at).map_or(String::new(), |p| p.display.replace('\\', "/"))
    };
    let last = |path: &str| path.rsplit('/').next().unwrap_or(path).to_string();
    let same: Vec<usize> = functions.iter().copied().filter(|f| of(*f) == file).collect();
    if !same.is_empty() {
        return same;
    }
    let moved: Vec<usize> = functions.iter().copied().filter(|f| last(&of(*f)) == last(file)).collect();
    let found = if moved.is_empty() { functions.to_vec() } else { moved };
    let places: BTreeSet<String> = found.iter().map(|f| of(*f)).collect();
    if places.len() == 1 { found } else { Vec::new() }
}

/// Find how far each function's lines moved: the distance at which most of
/// what was seen of it is on lines of it, and its calls on lines that call
/// the same. When several do equally, the one that most of what was seen of
/// its file agrees with, then the shortest.
fn shifts(recorded: &mut [Recorded], files: &[&str], shapes: &[Shape]) {
    let mut best: Vec<BTreeSet<i64>> = Vec::new();
    let mut votes: HashMap<(&str, i64), u64> = HashMap::new();
    for (r, file) in recorded.iter().zip(files) {
        let lines: BTreeSet<u32> = r.functions.iter().flat_map(|f| shapes[*f].lines.keys().copied()).collect();
        let mut fits: BTreeMap<i64, u64> = BTreeMap::new();
        for (line, count) in &r.seen {
            for l in lines.iter().filter(|l| **l != 0) {
                *fits.entry(i64::from(*l) - i64::from(*line)).or_insert(0) += count;
            }
        }
        for ((line, called), count) in &r.called {
            let same = |f: &usize, l: &u32| {
                let s = &shapes[*f];
                s.indirect.contains(l)
                    || s.calls.get(l).is_some_and(|all| recorded[*called].functions.iter().any(|g| all.contains(g)))
            };
            for l in lines.iter().filter(|l| r.functions.iter().any(|f| same(f, l))) {
                *fits.entry(i64::from(*l) - i64::from(*line)).or_insert(0) += count;
            }
        }
        let most = fits.values().copied().max().unwrap_or(0);
        let good: BTreeSet<i64> = fits.iter().filter(|(_, n)| **n == most).map(|(d, _)| *d).collect();
        for d in &good {
            *votes.entry((file, *d)).or_insert(0) += most;
        }
        best.push(good);
    }
    for ((r, file), good) in recorded.iter_mut().zip(files).zip(&best) {
        let key = |d: &i64| (votes.get(&(*file, *d)).copied().unwrap_or(0), -d.abs(), *d);
        r.shift = good.iter().copied().max_by_key(key).unwrap_or(0);
    }
}

/// The functions something else than a direct call can reach: those of
/// method tables, and those the program makes values of.
fn pointed(program: &Program) -> BTreeSet<usize> {
    let mut out: BTreeSet<usize> = program.vtables.iter().flat_map(|v| &v.funcs).map(|f| f.0 as usize).collect();
    for s in program.functions.iter().flat_map(|f| &f.blocks).flat_map(|b| &b.stmts) {
        if let Stmt::Assign(_, Rvalue::Use(Operand::Const(Const::FuncAddr(id)))) = &s.kind {
            out.insert(id.0 as usize);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn goes(to: &[u32]) -> Block {
        let id = |i: usize| dovy_mir::BlockId(to[i]);
        let term = match to.len() {
            0 => Terminator::Return,
            1 => Terminator::Goto(id(0)),
            _ => Terminator::Branch { cond: Operand::Const(Const::Int(1, dovy_mir::MTy::I8)), then: id(0), els: id(1) },
        };
        Block { stmts: Vec::new(), term, term_loc: dovy_mir::Loc::default(), unwind: None }
    }

    #[test]
    fn loops_are_counted_in_loops() {
        // 1 { 2 { 3 } 4 } 5, and 6, which nothing reaches.
        let blocks = [goes(&[1]), goes(&[2, 5]), goes(&[3, 4]), goes(&[2]), goes(&[1]), goes(&[]), goes(&[6])];
        assert_eq!(depths(&blocks), [0, 1, 2, 2, 1, 0, 0]);
    }

    #[test]
    fn frames_are_read() {
        let is = |t: &str| frame(t).map(|(n, f, l)| format!("{n}|{f}|{l}"));
        assert_eq!(
            is("List.sortedBy<Int, Int> <prelude>:840").as_deref(),
            Some("List.sortedBy<Int, Int>|<prelude>|840")
        );
        assert_eq!(is("main.<lambda:34> src\\main.dovy:35").as_deref(), Some("main.<lambda:>|src/main.dovy|35"));
        assert_eq!(is("test \"a b\" <test runner>:12").as_deref(), Some("test \"a b\"|<test runner>|12"));
        assert_eq!(is("drop List<Int> <prelude>:").as_deref(), Some("drop List<Int>|<prelude>|0"));
        assert_eq!(is("_platform_memmove"), None);
        assert_eq!(is("(native code)"), None);
    }

    #[test]
    fn only_processor_time_is_read() {
        let mut r = Recording::default();
        r.add("dovyrec 1 99 wall release/llvm/1.0\ncpu 9 9 0\n4\t(sleeping)\tf a.dovy:2\n3\tmalloc\tf a.dovy:2\n", "a")
            .unwrap();
        assert_eq!(r.samples(), 3);
        r.add("flight 9 0 50000000\ncpu 5 1\tf a.dovy:2\nlock 5 9\tf a.dovy:2\n", "b").unwrap();
        assert_eq!(r.samples(), 4);
        let mut fails = |t: &str| r.add(t, "x").unwrap_err().0;
        assert!(fails("waits 9\n").contains("a recording of waits"));
        assert!(fails("hello").contains("not a recording of"));
        assert!(fails("").contains("not a recording of"));
        assert!(fails("dovyrec 2 99\ncpu 1 1 0\n").contains("not a recording this version reads"));
        assert!(fails("dovyrec 1 99 cpu\ncpu 1 0 0\n").contains("holds no samples"));
    }
}
