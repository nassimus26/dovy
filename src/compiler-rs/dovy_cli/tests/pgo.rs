// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Profile-guided optimization (chapter 27.3): `--pgo record` builds a
//! program that writes its profile when it runs, and `--pgo <recording>`
//! optimizes with it, with the same behaviour.

use std::path::Path;
use std::process::{Command, Output};

const PROGRAM: &str = "fun classify(n: Int): Int {
    if n % 97 == 0 { return 3 }
    if n % 2 == 0 { return 1 }
    return 2
}

fun main() {
    var t = 0
    for i in 0..20000 {
        t += classify(i)
    }
    print(t)
    require(t > 0, \"no work\")
}
";

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Whether this machine can record: clang, its profile runtime and
/// `llvm-profdata`.
fn can_record(dir: &Path) -> bool {
    if dovy_codegen_llvm::find_clang().is_err() || cfg!(windows) {
        return false;
    }
    let out = dovy(dir, &["build", "--release", "--pgo", "record", "hot.dovy"]);
    out.status.success()
}

#[test]
fn recorded_profile_optimizes_the_same_program() {
    let dir = std::env::temp_dir().join(format!("dovy-pgo-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hot.dovy"), PROGRAM).unwrap();
    if !can_record(&dir) {
        eprintln!("skipped: recording needs clang with its profile runtime");
        return;
    }
    let run = Command::new(dir.join("release/hot")).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    let expected = text(&run.stdout);
    let raw: Vec<_> = std::fs::read_dir(dir.join("hot.pgo")).unwrap().collect();
    assert_eq!(raw.len(), 1, "one run, one raw profile");

    let out = dovy(&dir, &["build", "--release", "--pgo", "hot.pgo", "hot.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(!text(&out.stderr).contains("out of date"), "{}", text(&out.stderr));
    assert!(dir.join(".dovy-build/release/hot.profdata").is_file());
    let optimized = Command::new(dir.join("release/hot")).output().unwrap();
    assert_eq!(text(&optimized.stdout), expected);
    // No profile is written by a build that uses one.
    assert_eq!(std::fs::read_dir(dir.join("hot.pgo")).unwrap().count(), 1);

    // A changed function is optimized without its stale profile, and said so.
    std::fs::write(dir.join("hot.dovy"), PROGRAM.replace("return 2", "if n % 5 == 0 { return 4 }\n    return 2"))
        .unwrap();
    let out = dovy(&dir, &["build", "--release", "--pgo", "hot.pgo", "hot.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert!(text(&out.stderr).contains("the profile is out of date for 1 function"), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A loop the profile says is hot is checked as if its function were
/// `@Hot` (chapter 27.4): what the optimizer left in it is a warning. This
/// needs the profile of internal functions, named after the module rather
/// than the build's scratch directory, to reach the build that uses it.
#[test]
fn the_profile_names_hot_loops() {
    let dir = std::env::temp_dir().join(format!("dovy-pgo-hot-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let program = "fun pick(xs: List<Int>, at: List<Int>): Int {
    var t = 0
    for i in at {
        t += xs[i]
    }
    return t
}

fun once(xs: List<Int>): Int {
    var t = 0
    for x in xs {
        t += x
    }
    return t
}

fun main() {
    var xs: List<Int> = []
    for i in 0..<100000 {
        xs.add(i % 7)
    }
    var t = 0
    for r in 0..<40 {
        t += pick(xs, xs)
    }
    print(t + once([1, 2, 3]))
}
";
    std::fs::write(dir.join("hot.dovy"), program).unwrap();
    if !can_record(&dir) {
        eprintln!("skipped: recording needs clang with its profile runtime");
        return;
    }
    let run = Command::new(dir.join("release/hot")).output().unwrap();
    assert!(run.status.success(), "{}", text(&run.stderr));
    let out = dovy(&dir, &["build", "--release", "--pgo", "hot.pgo", "hot.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let err = text(&out.stderr);
    assert!(
        err.contains(
            "index check left in a loop, and the profile says this loop is hot [perf-hot-loop]\n  --> hot.dovy:4"
        ),
        "{err}"
    );
    // The loop that ran three times is not hot.
    assert!(!err.contains("hot.dovy:12"), "{err}");
    // Without a profile or `@Hot`, the same build says nothing.
    let out = dovy(&dir, &["build", "--release", "hot.dovy"]);
    assert!(!text(&out.stderr).contains("perf-hot-loop"), "{}", text(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pgo_needs_a_release_build_and_a_profile() {
    let dir = std::env::temp_dir().join(format!("dovy-pgo-errors-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("empty")).unwrap();
    std::fs::write(dir.join("hot.dovy"), PROGRAM).unwrap();
    let out = dovy(&dir, &["build", "--pgo", "record", "hot.dovy"]);
    assert!(text(&out.stderr).contains("`--pgo` is for release builds"), "{}", text(&out.stderr));
    if dovy_codegen_llvm::find_clang().is_ok() {
        let out = dovy(&dir, &["build", "--release", "--pgo", "missing", "hot.dovy"]);
        assert!(text(&out.stderr).contains("no profile at"), "{}", text(&out.stderr));
        let out = dovy(&dir, &["build", "--release", "--pgo", "empty", "hot.dovy"]);
        assert!(text(&out.stderr).contains("holds no profile"), "{}", text(&out.stderr));
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A build with `--pgo` of recordings, its temporary files kept in `tmp`:
/// what it said, and the IR of the program once optimized.
fn sampled(dir: &Path, args: &[&str]) -> (String, String) {
    static RUN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let tmp = dir.join(format!("tmp{}", RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&tmp).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "--release"])
        .args(args)
        .current_dir(dir)
        .envs([("TMPDIR", &tmp), ("TMP", &tmp), ("TEMP", &tmp)])
        .env("DOVY_KEEP_LLVM", "1")
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let err = text(&out.stderr);
    assert!(out.status.success(), "{err}");
    let kept = std::fs::read_dir(&tmp).unwrap().flatten().map(|e| e.path().join("optimized.ll")).find(|p| p.is_file());
    let ir = std::fs::read_to_string(kept.expect("the optimized IR")).unwrap();
    // The first line names the temporary file.
    let (_, ir) = ir.split_once('\n').unwrap();
    (err, ir.to_string())
}

const SHAPES: &str = "trait Shape {
    fun area(k: Int): Int
}
class A(let s: Int): Shape {
    fun area(k: Int): Int = k * s % 7
}
class B(let s: Int): Shape {
    fun area(k: Int): Int = k * s % 11
}
class C(let s: Int): Shape {
    fun area(k: Int): Int = k * s % 13
}
class D(let s: Int): Shape {
    fun area(k: Int): Int = k * s % 17
}
class E(let s: Int): Shape {
    fun area(k: Int): Int = k * s % 19
}

fun sum(shapes: List<any Shape>, n: Int): Int {
    var t = 0
    for i in 0..<n {
        t += shapes[i % shapes.count].area(i)
    }
    return t
}

fun seldom(n: Int): Int {
    var t = n
    for i in 0..<n {
        t += i * t
    }
    return t
}

fun apply(n: Int, f: (Int) -> Int): Int {
    var t = 0
    for i in 0..<n {
        t += f(i)
    }
    return t
}

fun main() {
    let shapes: List<any Shape> = [A(1), B(2), C(3), D(4), E(5), C(6)]
    print(sum(shapes, 1000) + seldom(3))
    print(apply(100) { it % 5 })
}
";

/// Two hundred samples of `SHAPES`: in `C.area`, `D.area`, `malloc` and a
/// lambda, and as many of a fiber that slept.
const SAMPLES: &str = "dovyrec 1 99 wall release/llvm/0.6.0
cpu 1000000 400 0
150\tC.area shapes.dovy:11\tsum shapes.dovy:23\tmain shapes.dovy:46
30\tD.area shapes.dovy:14\tsum shapes.dovy:23\tmain shapes.dovy:46
10\tmalloc\tsum shapes.dovy:23\tmain shapes.dovy:46
10\tmain.<lambda:47> shapes.dovy:47\tapply shapes.dovy:39\tmain shapes.dovy:47
200\t(sleeping)\tseldom shapes.dovy:31\tmain shapes.dovy:46
";

/// `--pgo FILE.dovyrec` (chapter 20.9): what a recording of a running
/// program says is what the program is optimized for.
#[test]
fn a_recording_optimizes_the_program() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: no clang");
        return;
    }
    let kept = tempfile::tempdir().unwrap();
    let dir = kept.path();
    std::fs::write(dir.join("shapes.dovy"), SHAPES).unwrap();
    std::fs::write(dir.join("prod.dovyrec"), SAMPLES).unwrap();
    let exe = dir.join("release").join(format!("shapes{}", std::env::consts::EXE_SUFFIX));
    let run = || text(&Command::new(&exe).output().unwrap().stdout);
    let out = dovy(dir, &["build", "--release", "shapes.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let expected = run();

    let (err, ir) = sampled(dir, &["--pgo", "prod.dovyrec", "shapes.dovy"]);
    assert!(err.contains("pgo: 100% of the samples matched (200 of 200, 1 recording)"), "{err}");
    assert_eq!(run(), expected);
    assert!(ir.contains("!\"SampleProfile\""), "no profile in the IR");
    // The type that was seen most is asked for first, and its method is
    // called directly: the program has five, which are not compared else.
    let asked: Vec<&str> = ir.lines().filter(|l| l.contains("icmp eq ptr %") && l.contains("4area")).collect();
    assert!(asked.len() == 2 && asked[0].contains("1C4area") && asked[1].contains("1D4area"), "{asked:?}");
    // The loop where the time went is hot, the one that slept is not.
    assert!(err.contains("the profile says this loop is hot [perf-hot-loop]\n  --> shapes.dovy:23"), "{err}");
    assert!(!err.contains("--> shapes.dovy:31"), "{err}");
    // The same build gives the same code. The linker of macOS writes the
    // object's time into the program, of every build.
    let object = || {
        let of = |ending| std::fs::read(dir.join(format!(".dovy-build/release/shapes.{ending}"))).ok();
        of("o").or_else(|| of("obj")).expect("the object")
    };
    let first = object();
    sampled(dir, &["--pgo", "prod.dovyrec", "shapes.dovy"]);
    assert!(first == object(), "two builds differ");

    // Several recordings add up: given one by one, or as their directory.
    std::fs::create_dir(dir.join("many")).unwrap();
    std::fs::write(dir.join("many/a.dovyrec"), SAMPLES).unwrap();
    std::fs::write(
        dir.join("many/b.dovyrec"),
        "flight 9 0 50000000\ncpu 5 1\tE.area shapes.dovy:17\tsum shapes.dovy:23\tmain shapes.dovy:46\nlock 9 9\tseldom shapes.dovy:31\n",
    )
    .unwrap();
    let both = sampled(dir, &["--pgo", "many/a.dovyrec", "--pgo", "many/b.dovyrec", "shapes.dovy"]);
    assert!(both.0.contains("pgo: 100% of the samples matched (201 of 201, 2 recordings)"), "{}", both.0);
    let many = sampled(dir, &["--pgo", "many", "shapes.dovy"]);
    assert!(both == many, "{}", many.0);

    // The sources changed: lines went in above the functions, and one into
    // `sum`, whose loop is found again.
    let changed = format!("// One\n// Two\n{SHAPES}").replace(
        "    var t = 0\n    for i in 0..<n {\n        t += s",
        "    var t = 1\n    t -= 1\n    for i in 0..<n {\n        t += s",
    );
    std::fs::write(dir.join("shapes.dovy"), &changed).unwrap();
    let (err, ir) = sampled(dir, &["--pgo", "prod.dovyrec", "shapes.dovy"]);
    assert!(err.contains("pgo: 100% of the samples matched"), "{err}");
    assert!(err.contains("the profile says this loop is hot [perf-hot-loop]\n  --> shapes.dovy:26"), "{err}");
    assert!(ir.lines().any(|l| l.contains("icmp eq ptr %") && l.contains("1C4area")));
    assert_eq!(run(), expected);
    // Most of them are of code that is gone.
    std::fs::write(dir.join("shapes.dovy"), SHAPES.replace("C(", "F(")).unwrap();
    let (err, _) = sampled(dir, &["--pgo", "prod.dovyrec", "shapes.dovy"]);
    assert!(err.contains("pgo: 25% of the samples matched (50 of 200, 1 recording)"), "{err}");
    assert!(err.contains("warning: the sources have changed much since the recording"), "{err}");
}

/// The marks that tell the code of one line apart for the profile leave the
/// lines of a stack trace as they are.
#[test]
fn a_program_that_follows_a_recording_fails_as_before() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: no clang");
        return;
    }
    let kept = tempfile::tempdir().unwrap();
    let dir = kept.path();
    let program = "fun at(xs: List<Int>, n: Int): Int {
    var t = 0
    for i in 0..n { t += xs[i] }
    return t
}

fun twice(xs: List<Int>): Int = at(xs, 2) + at(xs, 3)

fun main() {
    print(twice([1, 2, 3]))
}
";
    std::fs::write(dir.join("fails.dovy"), program).unwrap();
    let samples = "dovyrec 1 99 cpu release/llvm/0.6.0
cpu 1000000 90 0
90\tat fails.dovy:3\ttwice fails.dovy:7\tmain fails.dovy:10
";
    std::fs::write(dir.join("prod.dovyrec"), samples).unwrap();
    let exe = dir.join("release").join(format!("fails{}", std::env::consts::EXE_SUFFIX));
    let run = || {
        let out = Command::new(&exe).output().unwrap();
        assert!(!out.status.success());
        text(&out.stderr)
    };
    assert!(dovy(dir, &["build", "--release", "fails.dovy"]).status.success());
    let plain = run();
    assert!(plain.contains("fails.dovy:3") && plain.contains("fails.dovy:7"), "{plain}");
    sampled(dir, &["--pgo", "prod.dovyrec", "fails.dovy"]);
    assert_eq!(run(), plain);
}

#[test]
fn a_recording_that_says_nothing_is_an_error() {
    let kept = tempfile::tempdir().unwrap();
    let dir = kept.path();
    std::fs::write(dir.join("shapes.dovy"), SHAPES).unwrap();
    let fails = |file: &str, content: Option<&str>, said: &str| {
        if let Some(content) = content {
            std::fs::write(dir.join(file), content).unwrap();
        }
        let out = dovy(dir, &["build", "--release", "--pgo", file, "shapes.dovy"]);
        assert!(!out.status.success() && text(&out.stderr).contains(said), "{file}: {}", text(&out.stderr));
    };
    fails("missing.dovyrec", None, "cannot read ");
    fails("locks.dovyrec", Some("waits 9 release/llvm/0.6.0\nlock 1 9\tf a.dovy:1\n"), "is a recording of waits");
    fails("memory.dovyrec", Some("memory 9\n"), "is a recording of allocations");
    fails("heap.dovyrec", Some("heap 1 2 0 0\n"), "is a recording of the heap");
    fails("empty.dovyrec", Some(""), "is not a recording of `dovy profile`");
    fails("none.dovyrec", Some("dovyrec 1 99 cpu release/llvm/0.6.0\ncpu 9 0 0\n"), "holds no samples of Dovy code");
    fails("newer.dovyrec", Some("dovyrec 2 99 cpu\ncpu 9 1 0\n"), "is not a recording this version reads");
    let other = "dovyrec 1 99 cpu release/llvm/0.6.0\ncpu 9 4 0\n4\tother else.dovy:3\n";
    fails(
        "other.dovyrec",
        Some(other),
        "none of the 4 samples of 1 recording are of functions and lines of this program",
    );
    std::fs::write(dir.join("prod.dovyrec"), SAMPLES).unwrap();
    let out = dovy(dir, &["build", "--pgo", "prod.dovyrec", "shapes.dovy"]);
    assert!(text(&out.stderr).contains("`--pgo` is for release builds"), "{}", text(&out.stderr));
    let out = dovy(dir, &["build", "--release", "--pgo", "prod.dovyrec", "--pgo", "record", "shapes.dovy"]);
    assert!(text(&out.stderr).contains("`--pgo` is given more than once"), "{}", text(&out.stderr));
}

/// The whole way: `dovy profile cpu` records a release build as it runs,
/// and the next build follows what it recorded.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[test]
fn what_dovy_profile_records_is_a_profile() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: no clang");
        return;
    }
    let kept = tempfile::tempdir().unwrap();
    let dir = kept.path();
    let program = "fun hot(n: Int): Int {
    var x = n
    for i in 0..<3000000 {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun main() {
    var s = 1
    for i in 0..<100 {
        s = hot(s % 7 + i)
    }
    print(s)
}
";
    std::fs::write(dir.join("busy.dovy"), program).unwrap();
    let out = dovy(dir, &["build", "--release", "busy.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let tool = dir.join(format!("dovy-monitor{}", std::env::consts::EXE_SUFFIX));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor");
    let out = dovy(dir, &["build", source.to_str().unwrap(), "-o", tool.to_str().unwrap()]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    let exe = dir.join("release").join(format!("busy{}", std::env::consts::EXE_SUFFIX));
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["profile", "cpu", "--hz", "999", "--quiet", "-o", "prod.dovyrec", "--"])
        .arg(&exe)
        .current_dir(dir)
        .env("DOVY_MONITOR", &tool)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}{}", text(&out.stdout), text(&out.stderr));
    let (err, ir) = sampled(dir, &["--pgo", "prod.dovyrec", "busy.dovy"]);
    let share = err.split_once("pgo: ").and_then(|(_, r)| r.split_once('%')).and_then(|(n, _)| n.parse::<u32>().ok());
    assert!(share.is_some_and(|n| n >= 90), "{err}");
    assert!(ir.contains("!\"SampleProfile\""), "no profile in the IR");
    // The loop of `hot`, left where the optimizer put it, turns as often as
    // it was seen to, from the samples of its one line.
    let weights = ir.lines().filter(|l| l.contains("!{!\"branch_weights\", ") && !l.contains("i32 2000"));
    assert!(weights.count() > 0, "no branch weights in the IR");
}

/// `--pgo auto`: the project's `bench` blocks are run and recorded, and the
/// program is built for what they did.
#[test]
fn the_benchmarks_of_a_project_are_a_profile() {
    if dovy_codegen_llvm::find_clang().is_err() {
        eprintln!("skipped: no clang");
        return;
    }
    let kept = tempfile::tempdir().unwrap();
    let dir = kept.path();
    std::fs::create_dir(dir.join("src")).unwrap();
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"mixer\"\nversion = \"0.1.0\"\n").unwrap();
    let program = "fun mixed(n: Int): Int {
    var t = 0
    for i in 0..<n {
        t = t * 31 % 1000003 + i % 7
    }
    return t
}

fun main() {
    print(mixed(10))
}
";
    std::fs::write(dir.join("src/main.dovy"), program).unwrap();
    let build = || dovy(dir, &["build", "--release", "--pgo", "auto"]);
    let out = build();
    assert!(
        !out.status.success() && text(&out.stderr).contains("`bench` blocks, and it has none"),
        "{}",
        text(&out.stderr)
    );
    let bench = "import perf.{measure, consume}\n\nbench \"mixing\" {\n    measure { consume(mixed(200000)) }\n}\n";
    std::fs::write(dir.join("src/main_test.dovy"), bench).unwrap();
    let out = build();
    let err = text(&out.stderr);
    assert!(out.status.success(), "{err}");
    assert!(err.contains("pgo: running the project's benchmarks") && err.contains("% of the samples matched"), "{err}");
    let profile = std::fs::read_to_string(dir.join("target/release/mixer.samples.prof")).unwrap();
    assert!(profile.contains("5mixed:"), "{profile}");
    let exe = dir.join(format!("target/release/mixer{}", std::env::consts::EXE_SUFFIX));
    assert_eq!(text(&Command::new(exe).output().unwrap().stdout), "357609\n");
    // Alone, a file has no benchmarks.
    std::fs::write(dir.join("alone.dovy"), program).unwrap();
    let out = dovy(dir, &["build", "--release", "--pgo", "auto", "alone.dovy"]);
    assert!(text(&out.stderr).contains("a single file has none"), "{}", text(&out.stderr));
}
