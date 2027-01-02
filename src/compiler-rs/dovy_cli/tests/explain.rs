// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy build --explain` (chapter 27.3): the report says, by source line
//! and with the source's names, what the optimizer did.

use std::path::Path;
use std::process::Command;

const PROGRAM: &str = "@Optimize
fun square(x: Int): Int = x * x

fun heavy(x: Int): Int {
    var t = x
    for i in 0..50 {
        t = t * 31 + i
        if t > 1000000 { t = t - 999999 }
        t = t * 7 + i * 3
        if t > 2000000 { t = t - 1999999 }
        t = t * 13 + i
        if t > 3000000 { t = t - 2999999 }
    }
    return t
}

fun total(xs: List<Int>): Int {
    var t = 0
    for x in xs {
        t += square(x)
    }
    return t
}

@Optimize
fun twice(x: Int): Int = square(x) * 2

fun main() {
    print(total([1, 2, 3]))
    print(heavy(1) + heavy(2) + heavy(3) + heavy(4) + heavy(5))
    print(twice(3))
}
";

fn dovy(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-explain-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hot.dovy"), PROGRAM).unwrap();
    dir
}

#[test]
fn release_report_names_lines_and_functions() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let dir = scratch("release");
    let out = dovy(&dir, &["build", "--release", "--explain", "hot.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report =
        std::fs::read_to_string(dir.join("release/hot.explain.txt")).expect("the report is beside the executable");
    assert!(report.contains("hot.dovy:20  in total\n    inlined `square` into `total`"), "{report}");
    assert!(report.contains("did not inline `heavy` into `main`: too costly to inline (cost "), "{report}");
    // Symbols and the generated entry point stay out of the report.
    assert!(!report.contains("_DV") && !report.contains("dovy_entry"), "{report}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dev_report_covers_optimize_functions() {
    if dovy_codegen_llvm::find_clang().is_err() || cfg!(windows) {
        eprintln!("skipped: mixed builds need clang 15 or later");
        return;
    }
    let dir = scratch("dev");
    let out = dovy(&dir, &["build", "--explain", "hot.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report = std::fs::read_to_string(dir.join("hot.explain.txt")).unwrap();
    assert!(report.contains("inlined `square` into `twice`"), "{report}");
    // Only the @Optimize part went through LLVM.
    assert!(!report.contains("into `total`"), "{report}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn inline_annotations_reach_the_release_inliner() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let dir = scratch("hints");
    std::fs::write(
        dir.join("hot.dovy"),
        "@NoInline
fun square(x: Int): Int = x * x

@Cold
fun report(x: Int): Int = x + 1

@Inline
fun heavy(x: Int): Int {
    var t = x
    for i in 0..5 {
        t = t * 31 + i
        if t > 1000000 { t = t - 999999 }
        t = t * 7 + i * 3
        if t > 2000000 { t = t - 1999999 }
    }
    return t
}

fun main() {
    print(square(3) + square(4))
    print(heavy(1) + heavy(2) + heavy(3) + heavy(4) + heavy(5))
    print(report(2))
}
",
    )
    .unwrap();
    let out = dovy(&dir, &["build", "--release", "--explain", "hot.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report = std::fs::read_to_string(dir.join("release/hot.explain.txt")).unwrap();
    assert!(report.contains("did not inline `square` into `main`: it should never be inlined"), "{report}");
    assert!(report.contains("did not inline `report` into `main`: it should never be inlined"), "{report}");
    assert!(report.contains("inlined `heavy` into `main`"), "{report}");
    let run = Command::new(dir.join("release/hot")).output().expect("it runs");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

const LOOPS: &str = "class Point(pub let x: Int, pub let y: Int)

@Hot
fun pick(xs: List<Int>, at: List<Int>): Int {
    var t = 0
    for i in at {
        t += xs[i]
    }
    return t
}

@NoInline
fun points(xs: List<Int>): List<Point> {
    var out: List<Point> = []
    for x in xs {
        out.add(Point(x, x))
    }
    return out
}

fun names(xs: List<Int>): Int {
    var n = 0
    for x in xs {
        let s = \"n${x}\"
        if s == \"n2\" { n += 1 }
    }
    return n
}

// The loops run over lists the optimizer does not see: it computes one
// over `[1, 2, 3]` whole, and nothing is left in it.
@NoInline
fun upTo(n: Int): List<Int> {
    var out: List<Int> = []
    for i in 1..n {
        out.add(i)
    }
    return out
}

fun main() {
    print(pick(upTo(3), upTo(2)))
    print(points(upTo(3)).count)
    print(names(upTo(4)))
}
";

/// Chapter 27.4: the report lists the checks, counts and allocations the
/// optimizer left in loops, and `@Hot` makes those of its function
/// `perf-hot-loop` warnings.
#[test]
fn report_lists_what_loops_keep_and_hot_functions_warn() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let dir = scratch("loops");
    std::fs::write(dir.join("loops.dovy"), LOOPS).unwrap();
    // The optimized IR is kept, to show which files it names when the
    // report finds nothing.
    let llvm = dir.join("llvm");
    std::fs::create_dir_all(&llvm).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release", "--explain", "loops.dovy"])
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .env("DOVY_KEEP_LLVM", "1")
        .env("TMPDIR", &llvm)
        .env("TMP", &llvm)
        .env("TEMP", &llvm)
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let files: Vec<String> = std::fs::read_dir(&llvm)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|d| std::fs::read_to_string(d.path().join("optimized.ll")).ok())
        .flat_map(|ir| ir.lines().filter(|l| l.contains("!DIFile(")).map(str::to_string).collect::<Vec<_>>())
        .collect();
    let report = std::fs::read_to_string(dir.join("release/loops.explain.txt")).unwrap();
    assert!(report.contains("Left in loops: "), "{report}");
    for line in [
        "loops.dovy:7  in pick\n",
        "    left in a loop: index check\n",
        "    left in a loop: overflow check\n",
        "    left in a loop: allocation\n",
        "    left in a loop: list growth, which may allocate\n",
        "    left in a loop: release\n",
        "    left in a loop: a new string\n",
    ] {
        assert!(report.contains(line), "{line}\n{report}\nfiles in the IR: {files:#?}");
    }
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("warning: index check left in a loop, and `pick` is `@Hot` [perf-hot-loop]\n  --> loops.dovy:7\n"),
        "{err}"
    );
    // Only the `@Hot` function warns.
    assert_eq!(err.matches("[perf-hot-loop]").count(), 2, "{err}");
    let run = Command::new(dir.join("release/loops")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "5\n3\n1\n");
    // A dev build has no optimizer to report on, and does not warn.
    let out = dovy(&dir, &["build", "loops.dovy"]);
    assert!(out.status.success() && !String::from_utf8_lossy(&out.stderr).contains("perf-hot-loop"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A `Simd` of floats reaches LLVM as whole vectors (27.5), so a vector
/// held across a loop stays in a vector register.
#[test]
fn simd_floats_reach_llvm_as_vectors() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    let dir = scratch("vectors");
    let tmp = dir.join("tmp");
    std::fs::create_dir_all(&tmp).unwrap();
    let program = "fun dot(a: List<f64>, b: List<f64>): f64 {
    var acc: Simd<f64, 4> = Simd.splat(0.0)
    var i = 0
    while i + 4 <= a.count {
        let x: Simd<f64, 4> = Simd.load(a, i)
        let y: Simd<f64, 4> = Simd.load(b, i)
        acc = x.fma(y, acc)
        i += 4
    }
    return acc.sum()
}

fun main() {
    print(dot([1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0], [1.0, 1.0, 1.0, 1.0, 2.0, 2.0, 2.0, 2.0]))
}
";
    std::fs::write(dir.join("vec.dovy"), program).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release", "vec.dovy"])
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .env("DOVY_KEEP_LLVM", "1")
        // Where the system keeps temporary files: `TMP` on Windows.
        .env("TMPDIR", &tmp)
        .env("TMP", &tmp)
        .env("TEMP", &tmp)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let module = std::fs::read_dir(&tmp)
        .unwrap()
        .map(|e| e.unwrap().path().join("module.ll"))
        .find(|p| p.is_file())
        .expect("the module is kept");
    let ir = std::fs::read_to_string(module).unwrap();
    for op in ["@llvm.fma.v4f64(<4 x double>", "load <4 x double>", "shufflevector <4 x double>"] {
        assert!(ir.contains(op), "{op}");
    }
    let run = Command::new(dir.join("release/vec")).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&run.stdout), "62\n");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `--cpu` sets the instruction-set baseline of release code (23.4): a
/// fused `fma` is one instruction on `x86-64-v3`, and a call of the C
/// library's `fma` on the x86-64 baseline, with the same result.
#[test]
fn cpu_selects_the_instruction_set() {
    if dovy_codegen_llvm::find_clang().is_err() || !cfg!(target_arch = "x86_64") {
        eprintln!("skipped: needs clang 15 or later on x64");
        return;
    }
    let dir = scratch("cpu");
    let program = "fun dot(a: List<f32>, b: List<f32>): f32 {
    var acc: Simd<f32, 8> = Simd.splat(0.0)
    var i = 0
    while i < a.count {
        let x: Simd<f32, 8> = Simd.loadPartial(a, i)
        let y: Simd<f32, 8> = Simd.loadPartial(b, i)
        acc = x.fma(y, acc)
        i += 8
    }
    return acc.sum()
}

fun main() {
    var a: List<f32> = []
    for i in 0..<20 {
        a.add(f32(i) * 0.1)
    }
    print(dot(a, a))
}
";
    std::fs::write(dir.join("fma.dovy"), program).unwrap();
    let mut outputs = Vec::new();
    for (cpu, fused) in [(None, false), (Some("x86-64-v3"), true)] {
        let tmp = dir.join(format!("tmp-{}", cpu.unwrap_or("base")));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut args = vec!["build", "--release", "fma.dovy"];
        if let Some(c) = cpu {
            args.extend(["--cpu", c]);
        }
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(&args)
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .env("DOVY_KEEP_LLVM", "1")
            // Where the system keeps temporary files: `TMP` on Windows.
            .env("TMPDIR", &tmp)
            .env("TMP", &tmp)
            .env("TEMP", &tmp)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let asm = std::fs::read_dir(&tmp)
            .unwrap()
            .map(|e| e.unwrap().path().join("module.s"))
            .find(|p| p.is_file())
            .expect("the assembly is kept");
        let asm = std::fs::read_to_string(asm).unwrap();
        // The copy of a loop for processors with AVX2 (27.4) may use it.
        let mut wide = false;
        let used = asm.lines().any(|l| {
            // A function starts at its label, in the assembly of every
            // system; a local label starts with a dot or, on a Mac, an L.
            let name = l.trim_start_matches('"');
            if l.contains(':') && name.starts_with(|c: char| c == '_' || c.is_ascii_alphabetic() && c != 'L') {
                wide = l.contains(".wide");
            }
            !wide && l.contains("vfmadd")
        });
        assert_eq!(used, fused, "{cpu:?}");
        let run = Command::new(dir.join("release/fma")).output().unwrap();
        outputs.push(String::from_utf8_lossy(&run.stdout).into_owned());
    }
    assert_eq!(outputs[0], outputs[1]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A short function that calls itself has those calls compiled in place,
/// once, with the results and the failure of a build that does not.
#[test]
fn a_function_that_calls_itself_is_inlined_into_itself() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: needs clang 15 or later");
        return;
    }
    let run = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run");
    let dir = scratch("itself");
    std::fs::copy(run.join("calls_itself.dovy"), dir.join("calls_itself.dovy")).unwrap();
    let built = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release", "--explain", "calls_itself.dovy"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let report = std::fs::read_to_string(dir.join("release/calls_itself.explain.txt")).unwrap();
    for name in ["fib", "ackermann", "names", "fill"] {
        let line = format!("inlined `{name}` into `{name}`");
        assert!(report.contains(&line), "{line}:\n{report}");
    }
    let expected = std::fs::read_to_string(run.join("calls_itself.out")).unwrap().replace("\r\n", "\n");
    let ran = Command::new(dir.join("release/calls_itself")).output().unwrap();
    let out = String::from_utf8_lossy(&ran.stdout).replace("\r\n", "\n");
    assert!(expected.starts_with(&out) && out.ends_with("4\n"), "{out}");
    let frames = String::from_utf8_lossy(&ran.stderr).lines().filter(|l| l.contains("at at ")).count();
    assert_eq!(frames, 3, "{}", String::from_utf8_lossy(&ran.stderr));
}

/// A function compiled twice (27.4) runs either copy, chosen when the
/// program starts, with the same results and failures. A processor with
/// AVX2 takes the other copy with `DOVY_VECTORS=base`.
#[test]
fn both_copies_of_a_loop_give_the_same_results() {
    if dovy_codegen_llvm::find_clang().is_err() || !cfg!(target_arch = "x86_64") {
        eprintln!("skipped: needs clang 15 or later on x64");
        return;
    }
    let run = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run");
    let dir = scratch("twice");
    for name in ["loops_compiled_twice", "loops_by_multiples"] {
        std::fs::copy(run.join(format!("{name}.dovy")), dir.join(format!("{name}.dovy"))).unwrap();
        let tmp = dir.join(format!("tmp-{name}"));
        std::fs::create_dir_all(&tmp).unwrap();
        let built = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "--release", &format!("{name}.dovy")])
            .current_dir(&dir)
            .env("DOVY_KEEP_LLVM", "1")
            .env("TMPDIR", &tmp)
            .env("TMP", &tmp)
            .env("TEMP", &tmp)
            .output()
            .unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        // The program is written in several parts, each in its folder.
        let asm: String = std::fs::read_dir(&tmp)
            .unwrap()
            .map(|e| e.unwrap().path().join("module.s"))
            .filter(|p| p.is_file())
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect();
        assert!(asm.contains(".wide:") && asm.contains("ymm"), "{name}: no copy for AVX2");
        let expected = std::fs::read_to_string(run.join(format!("{name}.out"))).unwrap().replace("\r\n", "\n");
        let runs = [None, Some("base")].map(|vectors| {
            let mut program = Command::new(dir.join("release").join(name));
            program.env_remove("DOVY_VECTORS");
            if let Some(v) = vectors {
                program.env("DOVY_VECTORS", v);
            }
            let out = program.output().unwrap();
            assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), expected, "{name}, {vectors:?}");
            (out.status.code(), String::from_utf8_lossy(&out.stderr).into_owned())
        });
        assert_eq!(runs[0], runs[1], "{name}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// `Simd<T, auto>` fills 16 bytes on the x86-64 baseline, 32 with AVX2 and
/// 64 where AVX-512 runs at full speed (27.5), in every build mode.
#[test]
fn auto_lanes_follow_the_cpu() {
    if !cfg!(target_arch = "x86_64") {
        eprintln!("skipped: x64 only");
        return;
    }
    let dir = scratch("auto-lanes");
    let program = "fun main() {
    print(Simd<f32, auto>.splat(0.0).count)
    print(Simd<f64, auto>.splat(0.0).count)
}
";
    std::fs::write(dir.join("w.dovy"), program).unwrap();
    for (cpu, want) in [
        (None, "4\n2\n"),
        (Some("x86-64-v3"), "8\n4\n"),
        (Some("skylake-avx512"), "8\n4\n"),
        (Some("znver4"), "16\n8\n"),
        (Some("x86-64-v4"), "16\n8\n"),
    ] {
        let mut args = vec!["run", "w.dovy"];
        if let Some(c) = cpu {
            args.extend(["--cpu", c]);
        }
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(&args)
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout), want, "{cpu:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_vectorized_loop_without_a_source_line_is_counted() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: release builds need clang 15 or later");
        return;
    }
    // The checked sum's blocks are loops the compiler writes: LLVM gives
    // their remarks no line, and the report still counts and names them.
    let dir = scratch("unplaced");
    std::fs::write(
        dir.join("hot.dovy"),
        "@NoInline
fun total(xs: List<Int>): Int {
    var sum = 0
    for x in xs {
        sum += x
    }
    sum
}

fun main() {
    var xs: List<Int> = []
    for i in 0..<1000 {
        xs.add(i % 1000 - 500)
    }
    print(total(xs))
}
",
    )
    .unwrap();
    let out = dovy(&dir, &["build", "--release", "--explain", "hot.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let report = std::fs::read_to_string(dir.join("release/hot.explain.txt")).unwrap();
    assert!(!report.contains(" 0 loops or blocks vectorized"), "{report}");
    assert!(report.contains("vectorized: "), "{report}");
    let _ = std::fs::remove_dir_all(&dir);
}
