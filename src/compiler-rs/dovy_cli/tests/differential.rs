// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Differential testing of the backends (chapter 21.8, "One behaviour"):
//! random programs are built as dev builds (Cranelift, with random
//! functions marked `@Optimize`, so that the build is mixed and calls go
//! between the backends both ways) and as release builds (LLVM), and must
//! print the same output, end with the same status, and fail with the same
//! message and stack trace.
//!
//! The programs exercise what the backends decide alone: integer
//! arithmetic with its overflow and division checks, comparisons,
//! branches, loops, calls and recursion, lists and their bounds checks,
//! strings. `DOVY_DIFF_SEED` picks the first seed and
//! `DOVY_DIFF_PROGRAMS` how many programs (default 12); a program that
//! differs is kept in `target/differential/`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// A random program: a few functions of `Int`s, each calling only those
/// before it (so recursion is bounded), and a `main` printing results.
struct Gen {
    rng: Rng,
    out: String,
    /// Arity of each function so far.
    funcs: Vec<usize>,
    /// For fresh names.
    names: usize,
}

impl Gen {
    fn literal(&mut self) -> String {
        match self.rng.below(10) {
            0 => "9223372036854775807".into(),
            1 => "-9223372036854775807".into(),
            2 => "0".into(),
            3 => format!("{}", self.rng.below(1 << 20)),
            _ => format!("{}", self.rng.below(20) as i64 - 5),
        }
    }

    fn expr(&mut self, vars: &[String], depth: usize) -> String {
        if depth == 0 || self.rng.chance(30) {
            return if !vars.is_empty() && self.rng.chance(70) {
                vars[self.rng.below(vars.len())].clone()
            } else {
                self.literal()
            };
        }
        match self.rng.below(12) {
            0..=5 => {
                let op = ["+", "-", "*", "/", "%", "+"][self.rng.below(6)];
                let (a, b) = (self.expr(vars, depth - 1), self.expr(vars, depth - 1));
                format!("({a} {op} {b})")
            }
            6 => {
                let (c, a, b) = (self.cond(vars, depth - 1), self.expr(vars, depth - 1), self.expr(vars, depth - 1));
                format!("(if {c} {{ {a} }} else {{ {b} }})")
            }
            7 if !self.funcs.is_empty() => {
                let f = self.rng.below(self.funcs.len());
                let args: Vec<String> = (0..self.funcs[f]).map(|_| self.expr(vars, depth - 1)).collect();
                format!("f{f}({})", args.join(", "))
            }
            8 => {
                let a = self.expr(vars, depth - 1);
                format!("(-{a})")
            }
            9 => {
                // A list and an index into it, in range or not.
                let n = 1 + self.rng.below(4);
                let items: Vec<String> = (0..n).map(|_| self.expr(vars, depth - 1)).collect();
                let i = if self.rng.chance(85) { format!("{}", self.rng.below(n)) } else { format!("{}", n) };
                format!("[{}][{i}]", items.join(", "))
            }
            10 => {
                let a = self.expr(vars, depth - 1);
                format!("\"${{{a}}}\".byteCount")
            }
            _ => self.literal(),
        }
    }

    fn cond(&mut self, vars: &[String], depth: usize) -> String {
        let op = ["<", "<=", ">", ">=", "==", "!="][self.rng.below(6)];
        let (a, b) = (self.expr(vars, depth), self.expr(vars, depth));
        match self.rng.below(5) {
            0 => {
                let c = self.cond(vars, depth.saturating_sub(1));
                format!("({a} {op} {b} and {c})")
            }
            1 => {
                let c = self.cond(vars, depth.saturating_sub(1));
                format!("({a} {op} {b} or not {c})")
            }
            _ => format!("({a} {op} {b})"),
        }
    }

    fn block(&mut self, vars: &mut Vec<String>, indent: &str, stmts: usize, depth: usize) {
        let base = vars.len();
        for _ in 0..stmts {
            match self.rng.below(6) {
                0 | 1 => {
                    self.names += 1;
                    let name = format!("v{}", self.names);
                    let e = self.expr(vars, depth);
                    let _ = writeln!(self.out, "{indent}var {name} = {e}");
                    vars.push(name);
                }
                2 if vars.len() > base => {
                    let v = vars[base + self.rng.below(vars.len() - base)].clone();
                    let e = self.expr(vars, depth);
                    let _ = writeln!(self.out, "{indent}{v} = {e}");
                }
                3 if depth > 0 => {
                    let c = self.cond(vars, depth - 1);
                    let _ = writeln!(self.out, "{indent}if {c} {{");
                    let mut inner = vars.clone();
                    let k = 1 + self.rng.below(2);
                    self.block(&mut inner, &format!("{indent}    "), k, depth - 1);
                    let _ = writeln!(self.out, "{indent}}} else {{");
                    let mut inner = vars.clone();
                    let k = 1 + self.rng.below(2);
                    self.block(&mut inner, &format!("{indent}    "), k, depth - 1);
                    let _ = writeln!(self.out, "{indent}}}");
                }
                4 if depth > 0 => {
                    // A bounded loop.
                    self.names += 1;
                    let i = format!("i{}", self.names);
                    let n = 1 + self.rng.below(5);
                    let _ = writeln!(self.out, "{indent}var {i} = 0");
                    let _ = writeln!(self.out, "{indent}while {i} < {n} {{");
                    let mut inner = vars.clone();
                    inner.push(i.clone());
                    let k = 1 + self.rng.below(2);
                    self.block(&mut inner, &format!("{indent}    "), k, depth - 1);
                    let _ = writeln!(self.out, "{indent}    {i} = {i} + 1");
                    let _ = writeln!(self.out, "{indent}}}");
                }
                _ => {
                    let e = self.expr(vars, depth);
                    let _ = writeln!(self.out, "{indent}print({e})");
                }
            }
        }
    }

    fn program(seed: u64) -> String {
        let mut g =
            Gen { rng: Rng(seed.wrapping_mul(2654435761).max(1)), out: String::new(), funcs: Vec::new(), names: 0 };
        let _ = writeln!(g.out, "// Generated by the differential test, seed {seed}.\n");
        let n = 1 + g.rng.below(4);
        for f in 0..n {
            let arity = g.rng.below(3);
            let params: Vec<String> = (0..arity).map(|p| format!("p{p}")).collect();
            if g.rng.chance(50) {
                g.out += "@Optimize\n";
            }
            let shown: Vec<String> = params.iter().map(|p| format!("{p}: Int")).collect();
            let _ = writeln!(g.out, "fun f{f}({}): Int {{", shown.join(", "));
            let mut vars = params.clone();
            let k = 1 + g.rng.below(3);
            g.block(&mut vars, "    ", k, 2);
            let e = g.expr(&vars, 3);
            let _ = writeln!(g.out, "    return {e}\n}}\n");
            g.funcs.push(arity);
        }
        g.out += "fun main() {\n";
        let mut vars = Vec::new();
        let k = 3 + g.rng.below(5);
        g.block(&mut vars, "    ", k, 3);
        g.out += "}\n";
        g.out
    }
}

fn run(dir: &Path, file: &str, release: bool) -> Output {
    let mut args = vec!["run", file];
    if release {
        args.push("--release");
    }
    dovy(dir, &args)
}

fn dovy(dir: &Path, args: &[&str]) -> Output {
    let mut out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
        .output()
        .expect("dovy runs");
    // That the system's linker crashed and another took over (GNU ld on Arm
    // does) says nothing of the program.
    let kept: Vec<&[u8]> = out
        .stderr
        .split_inclusive(|b| *b == b'\n')
        .filter(|l| !l.starts_with(b"warning: the linker crashed (signal "))
        .collect();
    out.stderr = kept.concat();
    out
}

fn kept() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../target/differential")
}

#[test]
fn dev_and_release_builds_agree() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let first: u64 = std::env::var("DOVY_DIFF_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let count: u64 = std::env::var("DOVY_DIFF_PROGRAMS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut failures = Vec::new();
    let mut compiled = 0;
    for seed in first..first + count {
        let text = Gen::program(seed);
        let file = format!("diff_{seed}.dovy");
        std::fs::write(dir.path().join(&file), &text).expect("writes the program");
        let dev = run(dir.path(), &file, false);
        let release = run(dir.path(), &file, true);
        let dev_err = String::from_utf8_lossy(&dev.stderr).into_owned();
        // A program the checker refuses (a constant division by zero, say)
        // must be refused by both.
        if dev_err.contains("error:") || dev.status.code() == Some(1) {
            assert_eq!(dev.status.code(), release.status.code(), "seed {seed}: one build refused the program");
            eprintln!("seed {seed}: refused\n{text}\n{dev_err}");
            continue;
        }
        compiled += 1;
        if dev.status.code() != release.status.code() || dev.stdout != release.stdout || dev.stderr != release.stderr {
            let keep = kept();
            let _ = std::fs::create_dir_all(&keep);
            let _ = std::fs::write(keep.join(&file), &text);
            failures.push(format!(
                "seed {seed} (kept in {}): dev exited {:?}, release {:?}\n--- dev\n{}{}\n--- release\n{}{}",
                keep.join(&file).display(),
                dev.status.code(),
                release.status.code(),
                String::from_utf8_lossy(&dev.stdout),
                dev_err,
                String::from_utf8_lossy(&release.stdout),
                String::from_utf8_lossy(&release.stderr),
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(compiled * 2 >= count, "most generated programs should compile; only {compiled} of {count} did");
}

/// The same programs, run by the reference MIR interpreter (chapter 21.8)
/// and as dev builds: what the MIR means and what Cranelift made of it
/// must agree, failures and stack traces included. The interpreter also
/// faults on any read outside a block, which compiled code would not
/// notice.
#[test]
fn interpreter_and_dev_builds_agree() {
    let first: u64 = std::env::var("DOVY_DIFF_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let count: u64 = std::env::var("DOVY_DIFF_PROGRAMS").ok().and_then(|s| s.parse().ok()).unwrap_or(12);
    let dir = tempfile::tempdir().expect("a temporary directory");
    let mut failures = Vec::new();
    let mut compared = 0;
    for seed in first..first + count {
        let text = Gen::program(seed);
        let file = format!("interp_{seed}.dovy");
        std::fs::write(dir.path().join(&file), &text).expect("writes the program");
        let dev = run(dir.path(), &file, false);
        if dev.status.code() == Some(1) {
            continue;
        }
        let interp = dovy(dir.path(), &["interpret", &file]);
        compared += 1;
        if dev.status.code() != interp.status.code() || dev.stdout != interp.stdout || dev.stderr != interp.stderr {
            let keep = kept();
            let _ = std::fs::create_dir_all(&keep);
            let _ = std::fs::write(keep.join(&file), &text);
            failures.push(format!(
                "seed {seed} (kept in {}): dev exited {:?}, interpreter {:?}\n--- dev\n{}{}\n--- interpreter\n{}{}",
                keep.join(&file).display(),
                dev.status.code(),
                interp.status.code(),
                String::from_utf8_lossy(&dev.stdout),
                String::from_utf8_lossy(&dev.stderr),
                String::from_utf8_lossy(&interp.stdout),
                String::from_utf8_lossy(&interp.stderr),
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(compared * 2 >= count, "most generated programs should compile; only {compared} of {count} did");
}
