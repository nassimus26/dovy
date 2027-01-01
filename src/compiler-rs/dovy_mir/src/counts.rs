// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What `dovy check --costs NAME --counts` adds (chapter 33.1): the
//! reference counts and the copies of large values this compiler leaves
//! in a function once it has lent and moved what it can. They are read on
//! the lowered program, and nothing is accepted or refused on them.
//!
//! What only a failure runs is left out: letting go of what a function
//! holds when it fails is not a cost of its lines.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::{Base, Callee, Function, MTy, Operand, Program, RuntimeFn, Stmt, Terminator};

/// A copy of a value above this many bytes is listed.
const LARGE: u32 = 64;

/// The lines of the function `name` declared at `line` of the file
/// `file`, once for each way its instances differ. `source` gives the
/// text of a line of the file, cut to what the report shows.
pub fn report(program: &Program, name: &str, file: usize, line: usize, source: impl Fn(usize) -> String) -> String {
    let mut shown: Vec<(String, String)> = Vec::new();
    for f in &program.functions {
        let same = f.name.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with('<'));
        if same && f.loc.file as usize == file && f.loc.line as usize == line {
            let text = function(program, f, &source);
            if !shown.iter().any(|(_, t)| *t == text) {
                shown.push((f.name.clone(), text));
            }
        }
    }
    let head = "counts and large copies left by this compiler";
    match shown.as_slice() {
        [] => format!("  {head}: unknown, nothing calls it\n"),
        [(_, text)] => format!("  {head}:{text}"),
        many => many.iter().map(|(name, text)| format!("  {head}, for {name}:{text}")).collect(),
    }
}

fn function(program: &Program, f: &Function, source: &impl Fn(usize) -> String) -> String {
    let mut lines: BTreeMap<usize, (BTreeSet<String>, usize, BTreeSet<u32>)> = BTreeMap::new();
    for b in runs(f) {
        for s in &f.blocks[b].stmts {
            let at = s.loc.line as usize;
            match &s.kind {
                Stmt::Call { callee: Callee::Runtime(rt), args, .. } => match rt {
                    RuntimeFn::Retain | RuntimeFn::RetainStr | RuntimeFn::RetainDyn => {
                        let of = match args.first() {
                            Some(Operand::Copy(p) | Operand::Addr(p)) => match p.base {
                                Base::Local(l) | Base::Deref(l) => f.marks.kept.get(&l),
                            },
                            _ => None,
                        };
                        let text = of.map_or("counts a reference".to_string(), |k| format!("counts `{}`", k.text));
                        lines.entry(at).or_default().0.insert(text);
                    }
                    RuntimeFn::Release
                    | RuntimeFn::ReleaseInto
                    | RuntimeFn::ReleaseExact
                    | RuntimeFn::ReleaseStr
                    | RuntimeFn::ReleaseDyn => lines.entry(at).or_default().1 += 1,
                    _ => {}
                },
                Stmt::Copy { dst, .. } => {
                    if let MTy::Agg(l) = dst.ty {
                        let size = program.layouts[l.0 as usize].size;
                        if size > LARGE {
                            lines.entry(at).or_default().2.insert(size);
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if lines.is_empty() {
        return " none\n".into();
    }
    let number = lines.keys().map(|l| l.to_string().len()).max().unwrap_or(0);
    let width = lines.keys().map(|l| source(*l).chars().count()).max().unwrap_or(0);
    let mut out = String::from("\n");
    for (line, (counts, releases, copies)) in lines {
        let mut items: Vec<String> = counts.into_iter().collect();
        // What the end of the function runs is placed where it starts.
        let end = if line == f.loc.line as usize { " as it ends" } else { "" };
        match releases {
            0 => {}
            1 => items.push(format!("lets go of 1 reference{end}")),
            n => items.push(format!("lets go of {n} references{end}")),
        }
        items.extend(copies.iter().map(|n| format!("copies a value of {n} bytes")));
        let text = source(line);
        let pad = " ".repeat(width - text.chars().count());
        for (k, item) in items.iter().enumerate() {
            match k {
                0 => out += &format!("  {line:>number$}  {text}{pad}  {item}\n"),
                _ => out += &format!("  {}  {}  {item}\n", " ".repeat(number), " ".repeat(width)),
            }
        }
    }
    out
}

/// The blocks that run when nothing fails.
fn runs(f: &Function) -> BTreeSet<usize> {
    let mut seen = HashSet::new();
    let mut queue = vec![0usize];
    while let Some(b) = queue.pop() {
        if b >= f.blocks.len() || !seen.insert(b) {
            continue;
        }
        match &f.blocks[b].term {
            Terminator::Goto(t) => queue.push(t.0 as usize),
            Terminator::Branch { then, els, .. } => queue.extend([then.0 as usize, els.0 as usize]),
            _ => {}
        }
    }
    seen.into_iter().collect()
}
