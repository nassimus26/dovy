// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy mir-verify`: the MIR verifier's report on a program, for the
//! compiler written in Dovy to match (`src/compiler/src/mir`, the
//! `selfhost_mir` test). A verifier is only checked by programs it must
//! refuse, and lowering makes none, so `--mutant SEED` first breaks one
//! function of the program, chosen and broken by the seed: a retain or a
//! release removed or made twice, a statement removed, a failure handler
//! taken away or pointed nowhere, a destination given another type. The
//! broken program is written to `--out` in the text form, and the report
//! is on that one function.

use dovy_mir::verify::{Report, verify, verify_function};
use dovy_mir::{BlockId, Callee, MTy, Program, RuntimeFn, Stmt};

/// A small generator, the same on every platform.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn counts(s: &Stmt) -> bool {
    use RuntimeFn as R;
    matches!(
        s,
        Stmt::Call {
            callee: Callee::Runtime(
                R::Retain
                    | R::Release
                    | R::RetainStr
                    | R::ReleaseStr
                    | R::RetainDyn
                    | R::ReleaseDyn
                    | R::WeakRetain
                    | R::WeakRelease
            ),
            ..
        }
    )
}

/// Break one function of `program`; its index, or `None` when the program
/// has no statement to break.
pub fn mutate(program: &mut Program, seed: u64) -> Option<usize> {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let candidates: Vec<usize> = program
        .functions
        .iter()
        .enumerate()
        .filter(|(_, f)| f.blocks.iter().any(|b| !b.stmts.is_empty()))
        .map(|(i, _)| i)
        .collect();
    if candidates.is_empty() {
        return None;
    }
    let fi = candidates[rng.below(candidates.len())];
    let f = &mut program.functions[fi];
    let all: Vec<(usize, usize)> =
        f.blocks.iter().enumerate().flat_map(|(b, block)| (0..block.stmts.len()).map(move |s| (b, s))).collect();
    let pick = |rng: &mut Rng, of: &dyn Fn(&dovy_mir::Statement) -> bool| {
        let some: Vec<(usize, usize)> = all.iter().copied().filter(|(b, s)| of(&f.blocks[*b].stmts[*s])).collect();
        if some.is_empty() { all[rng.below(all.len())] } else { some[rng.below(some.len())] }
    };
    let kind = rng.below(6);
    let (b, s) = match kind {
        0 | 2 => pick(&mut rng, &|st| counts(&st.kind)),
        3 => pick(&mut rng, &|st| st.unwind.is_some()),
        4 => pick(&mut rng, &|st| matches!(st.kind, Stmt::Assign(..))),
        _ => pick(&mut rng, &|_| true),
    };
    let blocks = f.blocks.len() as u32;
    let stmts = &mut f.blocks[b].stmts;
    match kind {
        0 | 1 => {
            stmts.remove(s);
        }
        2 => {
            let again = stmts[s].clone();
            stmts.insert(s, again);
        }
        3 => stmts[s].unwind = None,
        4 => {
            if let Stmt::Assign(dst, _) = &mut stmts[s].kind {
                dst.ty = if dst.ty == MTy::I64 { MTy::I32 } else { MTy::I64 };
            } else {
                stmts.remove(s);
            }
        }
        _ => stmts[s].unwind = Some(BlockId(blocks)),
    }
    Some(fi)
}

/// The report as text: each error, then the functions whose proof was
/// not finished, then the number of states explored.
pub fn show(report: &Report) -> String {
    let mut out = String::new();
    for e in &report.errors {
        out.push_str(&format!("{e}\n"));
    }
    for (name, states) in &report.incomplete {
        out.push_str(&format!("incomplete {name} {states}\n"));
    }
    out.push_str(&format!("states {}\n", report.states));
    out
}

/// What `dovy mir-verify` prints: with a seed, `function N` and the
/// report on that function once broken; without, the report on the
/// program.
pub fn run(program: &mut Program, mutant: Option<u64>) -> String {
    match mutant {
        None => show(&verify(program, "lowering")),
        Some(seed) => match mutate(program, seed) {
            None => "function -\n".into(),
            Some(fi) => {
                let mut report = Report::default();
                verify_function(program, &program.functions[fi], "mutant", &mut report);
                format!("function {fi}\n{}", show(&report))
            }
        },
    }
}
