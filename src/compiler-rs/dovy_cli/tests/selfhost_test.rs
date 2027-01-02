// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovyc test` (`src/compiler/src/test.dovy`, roadmap Phase 4 step 5) is
//! checked against `dovy test`. Both run the tests of copies of the same
//! projects: one written here, with tests that pass, fail an assertion,
//! return an error, fail outright, run out of time, are ignored, tagged
//! and serial, under each option of the command; and projects of the
//! repository. What they print, their status, the JUnit report and the
//! coverage report must be the same, apart from the times.

mod paths;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Build `src/compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    // Two builds of `src/compiler/` at once write the same objects.
    static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .env("DOVY_VERIFY_MIR", "0")
        .current_dir(root())
        .arg("build")
        .arg(root().join("src/compiler"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("runs dovy");
    assert!(
        out.status.success(),
        "the compiler written in Dovy does not build:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

/// The runtime libraries `dovy build` writes beside its objects, for
/// `dovyc` to link with: the directory that holds them. A program without
/// `crypto` and one with it: each writes its runtime library.
fn runtime_dir(dir: &Path) -> PathBuf {
    let project = dir.join("runtime");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    std::fs::write(
        project.join("digest.dovy"),
        "import crypto\n\nfun main() {\n    print(crypto.sha256(\"hello\".bytes()).count)\n}\n",
    )
    .unwrap();
    for program in ["hello.dovy", "digest.dovy"] {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("build")
            .arg(program)
            .current_dir(&project)
            .output()
            .expect("runs dovy");
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    }
    project.join(".dovy-build")
}

/// A project whose tests end in every way a test can.
const PROJECT: &[(&str, &str)] = &[
    (
        "dovy.toml",
        r#"[package]
name = "proj"
"#,
    ),
    (
        "src/main.dovy",
        r#"import util.{double, describe}

fun main() {
    print(describe(double(2)))
}

fun secret(n: Int): Int = n + 1

fun unused(n: Int): Int {
    if n > 3 {
        return n
    }
    return 0
}

test "secret adds one" {
    assert(secret(1) == 2)
}

@Tag("slow")
test "a failing assertion" {
    print("noise from a test")
    assert(secret(1) == 3)
}

@Ignore("not ready")
test "ignored for now" {
    assert(false)
}

// Left out of every test build: not compiled, so not run or counted.
@When(not test)
test "left out by @When" {
    assert(false)
}
"#,
    ),
    (
        "src/util/util.dovy",
        r#"pub fun double(n: Int): Int = n * 2

pub fun describe(n: Int): String {
    if n > 100 {
        return "big"
    }
    return "small $n"
}

fun hidden(): Int = 7
"#,
    ),
    (
        "src/util/util_test.dovy",
        r#"test "double doubles" {
    assert(double(4) == 8)
}

@Serial
test "hidden is seen by tests" {
    assert(hidden() == 7)
}

@Tag("slow")
test "an error result" {
    let n = "x".toInt(10) ?? return Err(Failed("not a number & <odd>"))
    assert(n == 0)
}

@Timeout(50ms)
test "too slow" {
    sleep(2s)
}

class Failed(pub message: String) : Error
"#,
    ),
    (
        "tests/it.dovy",
        r#"import util.double

test "integration: double" {
    assert(double(1) == 2)
}

test "a failure in a test" {
    let xs: List<Int> = []
    print(xs[3])
}
"#,
    ),
];

/// A project whose documentation has examples (chapter 18.6): one that
/// passes, one that fails, one that is compiled only, and blocks that are
/// not Dovy.
const DOCS: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"docs\"\n"),
    (
        "src/main.dovy",
        r#"import util.{double, Counter}

fun main() {
    print(double(Counter().bump()))
}

test "an ordinary test" {
    assert(double(1) == 2)
}
"#,
    ),
    (
        "src/util/util.dovy",
        r#"import math.{PI}

/// Twice `x`.
///
/// ```dovy
/// assert double(2) == 4
/// let three = if PI > 3.0 { 3 } else { 0 }
/// assert double(three) == 6
/// ```
///
/// ```text
/// ```dovy is not read in here
/// ```
///
/// A wrong example:
///
/// ```dovy
/// print("shown with the failure")
/// assert double(2) == 5
/// ```
@Inline
pub fun double(x: Int): Int = x * 2

pub class Counter(var n: Int = 0) {
    /// Adds one, and gives the count.
    ///
    /// ```dovy
    /// let c = Counter()
    /// assert c.bump() == 1
    /// ```
    ///
    /// ```dovy no-run
    /// Counter().bump()
    /// ```
    pub fun bump(): Int {
        n += 1
        return n
    }
}
"#,
    ),
];

/// A workspace without a package of its own (chapter 12.6): two members
/// under `libs/`, one of them with a failing test, an application, and
/// groups that name them.
const WORKSPACE: &[(&str, &str)] = &[
    (
        "dovy.toml",
        r#"[workspace]
members = ["libs/*", "app"]

[workspace.groups]
libs = ["libs/*"]
apps = ["app"]
everything = ["libs", "apps"]
"#,
    ),
    ("libs/alpha/dovy.toml", "[package]\nname = \"alpha\"\n"),
    (
        "libs/alpha/src/main.dovy",
        "fun main() {\n    print(\"alpha\")\n}\n\nfun twice(n: Int): Int = n * 2\n\ntest \"twice doubles\" {\n    assert twice(2) == 4\n}\n",
    ),
    ("libs/beta/dovy.toml", "[package]\nname = \"beta-lib\"\n"),
    (
        "libs/beta/src/main.dovy",
        "fun main() {\n    print(\"beta\")\n}\n\ntest \"beta passes\" {\n    assert 1 + 1 == 2\n}\n\ntest \"beta fails\" {\n    assert 1 + 1 == 3\n}\n",
    ),
    ("app/dovy.toml", "[package]\nname = \"app\"\n"),
    (
        "app/src/main.dovy",
        "fun main() {\n    print(\"app\")\n}\n\ntest \"the app runs\" {\n    assert \"app\".byteCount == 3\n}\n",
    ),
    // Not a member: no dovy.toml.
    ("libs/notes/README.md", "notes\n"),
];

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().flatten() {
        let name = e.file_name();
        if name == "target" {
            continue;
        }
        if e.path().is_dir() {
            copy_tree(&e.path(), &to.join(&name));
        } else {
            std::fs::copy(e.path(), to.join(&name)).unwrap();
        }
    }
}

/// `text` without what differs from one run to the next: times, and the
/// directory of the side that ran.
fn plain(text: &[u8], side: &Path) -> String {
    let text = String::from_utf8_lossy(text).replace(&*side.to_string_lossy(), "SIDE");
    let mut out = String::new();
    for line in text.lines() {
        let mut words: Vec<String> = line.split(' ').map(str::to_string).collect();
        for i in 0..words.len() {
            let digits = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit() || c == '.');
            let next = words.get(i + 1).map(|w| w.trim_end_matches([',', ')']).to_string());
            if digits(&words[i]) && matches!(next.as_deref(), Some("ms" | "s")) {
                words[i] = "N".into();
            }
            for key in ["time=\"", "duration='"] {
                if let Some(rest) = words[i].strip_prefix(key) {
                    let end = rest.find(['"', '\'']).unwrap_or(rest.len());
                    words[i] = format!("{key}N{}", &rest[end..]);
                }
            }
        }
        out.push_str(&words.join(" "));
        out.push('\n');
    }
    out
}

struct Sides {
    rust: PathBuf,
    dovy: PathBuf,
    dovyc: PathBuf,
    runtime: PathBuf,
}

impl Sides {
    fn run(&self, project: &str, args: &[&str]) -> (Output, Output) {
        self.command("test", project, args)
    }

    fn command(&self, command: &str, project: &str, args: &[&str]) -> (Output, Output) {
        let want = Command::new(env!("CARGO_BIN_EXE_dovy"))
            // Its warnings about functions too large to verify are the
            // development build's alone: dovyc has no such check.
            .env("DOVY_VERIFY_MIR", "0")
            .arg(command)
            .args(args)
            .current_dir(self.rust.join(project))
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovy");
        let got = Command::new(&self.dovyc)
            .arg(command)
            .args(args)
            .arg("--std")
            .arg(root().join("src/std"))
            .arg("--prelude")
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .arg("--runtime")
            .arg(&self.runtime)
            .current_dir(self.dovy.join(project))
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovyc");
        (want, got)
    }

    /// `config ARGS` of both compilers in `project`: the same output and
    /// status. What the Rust one printed.
    fn config(&self, project: &str, args: &[&str]) -> String {
        let want = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("config")
            .args(args)
            .current_dir(self.rust.join(project))
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovy");
        let got = Command::new(&self.dovyc)
            .arg("config")
            .args(args)
            .arg("--std")
            .arg(root().join("src/std"))
            .arg("--prelude")
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .current_dir(self.dovy.join(project))
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovyc");
        let what = format!("`config {}` in {project}", args.join(" "));
        assert_eq!(plain(&want.stderr, &self.rust), plain(&got.stderr, &self.dovy), "{what}: the report");
        assert_eq!(plain(&want.stdout, &self.rust), plain(&got.stdout, &self.dovy), "{what}: what is printed");
        assert_eq!(want.status.code(), got.status.code(), "{what}: the status");
        String::from_utf8_lossy(&want.stdout).into_owned()
    }

    /// Both commands on `project` with `args`: the same output, status
    /// and reports, the compiler's warnings and errors included.
    fn same(&self, project: &str, args: &[&str]) -> String {
        let (want, got) = self.run(project, args);
        let what = format!("`test {}` in {project}", args.join(" "));
        let errors = plain(&want.stderr, &self.rust);
        assert_eq!(errors, plain(&got.stderr, &self.dovy), "{what}: the report");
        assert_eq!(plain(&want.stdout, &self.rust), plain(&got.stdout, &self.dovy), "{what}: what is printed");
        assert_eq!(want.status.code(), got.status.code(), "{what}: the status");
        for report in ["junit.xml", "lcov.info"] {
            let at = Path::new(project).join("target/test").join(report);
            let read = |side: &Path| std::fs::read(side.join(&at)).map(|b| plain(&b, side)).unwrap_or_default();
            if report == "lcov.info" && !args.iter().any(|a| a.starts_with("--coverage")) {
                continue;
            }
            assert_eq!(read(&self.rust), read(&self.dovy), "{what}: {report}");
        }
        String::from_utf8_lossy(&want.stderr).into_owned()
    }

    /// `bench ARGS` of both compilers in `project`: the same benchmarks,
    /// rows and allocation counts, and the same report. What the Rust one
    /// printed.
    fn bench(&self, project: &str, args: &[&str]) -> String {
        let (want, got) = self.command("bench", project, args);
        let what = format!("`bench {}` in {project}", args.join(" "));
        assert_eq!(plain(&want.stderr, &self.rust), plain(&got.stderr, &self.dovy), "{what}: the report");
        let printed = String::from_utf8_lossy(&want.stdout).into_owned();
        let mine = String::from_utf8_lossy(&got.stdout).into_owned();
        assert_eq!(bench_shape(&printed), bench_shape(&mine), "{what}: the tables");
        let (want_bytes, got_bytes) = (bench_bytes(&printed), bench_bytes(&mine));
        assert_eq!(want_bytes.len(), got_bytes.len(), "{what}: the rows with bytes");
        for (a, b) in want_bytes.iter().zip(&got_bytes) {
            assert!(same_bytes(*a, *b), "{what}: {a} and {b} bytes per run differ by more than 5%");
        }
        assert_eq!(want.status.code(), got.status.code(), "{what}: the status");
        printed
    }
}

/// `dovy bench`'s tables without their times and byte counts: each
/// benchmark's heading, and each row's label, runs and allocations per run,
/// which are exact. The bytes per run are compared apart, by `same_bytes`.
fn bench_shape(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let cells = bench_cells(line);
        if line.starts_with("bench \"") {
            out.push_str(line);
        } else if cells.first() == Some(&"runs") || cells.len() < 8 {
            // The header's spacing follows the widths of the times, and its
            // last columns what the system tells.
            out.push_str(&cells[..cells.len().min(7)].join(" "));
        } else {
            // label, runs, then four times, then two counts.
            out.push_str(&format!("{} {} {}", cells[0], cells[1], cells[6]));
        }
        out.push('\n');
    }
    out
}

/// The cells of a line of `dovy bench`'s tables: two spaces or more are between
/// two of them.
fn bench_cells(line: &str) -> Vec<&str> {
    line.split("  ").map(str::trim).filter(|c| !c.is_empty()).collect()
}

/// The bytes per run of each row of `dovy bench`'s tables, in order.
fn bench_bytes(text: &str) -> Vec<u64> {
    text.lines()
        .map(bench_cells)
        .filter(|c| c.len() >= 8 && c.first() != Some(&"runs"))
        .filter_map(|c| c[7].parse().ok())
        .collect()
}

/// Whether two counts of bytes per run agree. They need not be equal: a
/// block too large for the pool's size classes is counted at the size
/// `malloc` says it has (`malloc_usable_size`), which depends on where the
/// system allocator placed it, and so on what the program allocated
/// earlier. That moves a list of 100 integers by up to 144 bytes in 4000
/// (3856 to 4000 seen), so 5% is allowed.
fn same_bytes(a: u64, b: u64) -> bool {
    a.abs_diff(b) * 20 <= a.max(b)
}

/// Whether a count of bytes per run is about the one written in the test:
/// macOS gives large blocks more room than Linux does (4176 bytes for
/// 3856, 29520 for 26728), so an eighth is allowed.
fn near_bytes(a: u64, b: u64) -> bool {
    a.abs_diff(b) * 8 <= a.max(b)
}

/// A project testing its annotation with `assertCompiles`,
/// `assertCompileError` and `assertCompileWarning` (13.9).
const COMPILES: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"cp\"\nversion = \"0.1.0\"\n"),
    // Tests run in the profile `dev` (13.6, *Changing what an annotation
    // does*).
    ("config/app.dev.toml", "[annotations]\n\"cp.Doubled\" = false\nTripled = true\n"),
    (
        "src/main.dovy",
        r#"annotation Id on Field

annotation Entity(table: String) on Type {
    comptime fun apply(target: TypeDecl) {
        for f in target.fields {
            if f.type.isNullable and f.annotation<Id>() != null {
                f.error("the @Id field `${f.name}` cannot be nullable")
            }
        }
        target.addMethod(quote {
            fun tableName(): String = $table
        })
    }
}

@Switchable
annotation Doubled on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call -> call.proceed() * 2 }
}

@Switchable(default = false)
annotation Tripled on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call -> call.proceed() * 3 }
}

@Doubled
@Tripled
fun one(): Int = 1

fun main() {
    print("entities")
}
"#,
    ),
    (
        "src/main_test.dovy",
        r#"test "a nullable @Id is refused" {
    assertCompileError("""
        @Entity("users") value User(@Id id: Int?, name: String)
    """, contains = "cannot be nullable", at = "id")
}

test "an entity gets its table name" {
    assertCompiles("""
        @Entity("users") value User(@Id id: Int, name: String)
        fun use(u: User): String = u.tableName()
    """)
}

test "the configuration switches annotations" {
    assert(one() == 3)
}

test "a wide tuple is warned about" {
    assertCompileWarning("fun f(): (Int, Int, Int, Int) = (1, 2, 3, 4)", contains = "hard to read")
}

test "a wrong expectation fails" {
    assertCompileError("""
        @Entity("users") value User(@Id id: Int, name: String)
    """, contains = "cannot be nullable")
}

test "a compile error is shown" {
    assertCompiles("fun f(): Int = \"no\"")
}

test "an entity's $generated code" {
    assertExpands("@Entity(\"users\") value User(id: Int)", snapshot = "user entity")
    assertSnapshot("one\ntwo")
    assertSnapshot([1, 2])
}

@Softly
test "every failed check is reported" {
    let xs = [1, 2]
    assertThat(xs.count).isEqualTo(3)
    assertThat(xs).contains(5)
}
"#,
    ),
];

/// A project whose dovy.toml says how its tests compare (19.3).
const COMPARED: &[(&str, &str)] = &[
    ("compared/dovy.toml", include_str!("compared/dovy.toml")),
    ("compared/src/main.dovy", "fun main() {}\n"),
    ("compared/src/main_test.dovy", include_str!("compared/main_test.dovy")),
    (
        "miscompared/dovy.toml",
        "[package]\nname = \"mc\"\nversion = \"0.1.0\"\n\n[test.recursive-comparison]\nignore-type = []\n",
    ),
    ("miscompared/src/main.dovy", "fun main() {}\n"),
    ("miscompared/src/main_test.dovy", "test \"one\" { assert true }\n"),
];

/// A project whose tests turn wrapping annotations off and replace them
/// (13.6), and one with what is refused there.
const SWAPS: &[(&str, &str)] = &[
    ("swaps/dovy.toml", "[package]\nname = \"sp\"\nversion = \"0.1.0\"\n"),
    ("swaps/src/main.dovy", include_str!("swaps/main.dovy")),
    ("swaps/src/main_test.dovy", include_str!("swaps/main_test.dovy")),
    ("swaps/src/marks/marks.dovy", include_str!("swaps/marks.dovy")),
    ("refused/dovy.toml", "[package]\nname = \"rf\"\nversion = \"0.1.0\"\n"),
    ("refused/src/main.dovy", include_str!("swaps/refused.dovy")),
    ("refused/src/main_test.dovy", include_str!("swaps/refused_test.dovy")),
    (
        "program/main.dovy",
        "annotation Quiet on Function {\n    comptime fun apply(target: FunctionDecl) = target.wrap { call -> call.proceed() }\n}\n\nfun main() {\n    disabling(Quiet) { print(1) }\n}\n",
    ),
];

/// A project with tests and benchmarks (19.11, 19.14).
const BENCH: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"bp\"\nversion = \"0.1.0\"\n"),
    // A file under `benches/` is test code too (19.1).
    (
        "benches/sums.dovy",
        "import perf.{measure, consume}\n\nbench \"sums from benches\" {\n    let xs = squares(10)\n    measure { consume(total(xs)) }\n}\n",
    ),
    (
        "src/main.dovy",
        r#"pub fun total(xs: List<Int>): Int {
    var s = 0
    for x in xs {
        s += x
    }
    return s
}

pub fun squares(n: Int): List<Int> {
    var out: List<Int> = []
    for i in 0..<n {
        out.add(i * i)
    }
    return out
}

fun main() {
    print(total(squares(10)))
}
"#,
    ),
    (
        "src/main_test.dovy",
        r#"import perf.{measure, consume, assertNoAllocation}

test "the total of squares" {
    assert(total(squares(4)) == 14)
    let xs = squares(100)
    assertNoAllocation { total(xs) }
}

bench "totals" {
    let xs = squares(1000)
    measure { consume(total(xs)) }
}

bench "making lists" {
    measure("100 squares", runs = 200) { consume(squares(100)) }
    measure("1000 squares", runs = 50) { consume(squares(1000)) }
}

bench "a failing benchmark" {
    measure(runs = 5) { consume(squares(2)) }
    assert(squares(2).count == 3)
}
"#,
    ),
];

/// A project whose tests would fail if a schedule of `--race` saw what an
/// earlier one sent or set.
const FRESH: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"fresh\"\nversion = \"0.1.0\"\n"),
    ("src/main.dovy", "fun main() {}\n"),
    (
        "src/fakes_test.dovy",
        "import http\nimport os\n\ntest \"one request is listed\" {\n    test.http.on(\"GET\", \"http://rates.test/latest\").returns(200, \"1.1\")\n    assert http.get(\"http://rates.test/latest\").ok() != null\n    assert test.http.requests.count == 1\n}\n\ntest \"a variable is not set yet\" {\n    assert os.env(\"FRESH_SEEN\") == null\n    test.env.set(\"FRESH_SEEN\", \"yes\")\n    assert os.env(\"FRESH_SEEN\") == \"yes\"\n}\n",
    ),
];

#[test]
fn the_dovy_test_runner_reports_what_the_rust_one_reports() {
    let dir = tempfile::tempdir().unwrap();
    // Without symbolic links in it: both name files from the project's root.
    let base = paths::real(dir.path());
    let sides =
        Sides { rust: base.join("rust"), dovy: base.join("dovy"), dovyc: dovyc(&base), runtime: runtime_dir(&base) };
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in PROJECT {
            let at = side.join("proj").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        for (name, text) in DOCS {
            let at = side.join("docs").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        for (name, text) in WORKSPACE {
            let at = side.join("ws").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        // Projects of the repository: a tutorial's, and Dovy-DB's core.
        copy_tree(&root().join("tutorials/code/09-projects-packages-and-tests/shop"), &side.join("shop"));
        copy_tree(&root().join("products/db/core"), &side.join("core"));
    }
    let report = sides.same("proj", &[]);
    for expected in [
        "FAIL test \"a failing assertion\" (src/main.dovy,",
        "  assertion failed: (secret(1) == 3)",
        "    at test \"a failing assertion\"  src/main.dovy:23",
        "  error: not a number & <odd>",
        "  timed out after 50 ms",
        "  failure: index out of range",
        "output of the tests:\nnoise from a test",
        "test result: FAILED. 4 passed, 4 failed, 1 ignored;",
    ] {
        assert!(report.contains(expected), "`{expected}` is not in the report:\n{report}");
    }
    let options: &[&[&str]] = &[
        &["double"],
        &["util"],
        &["ignored for now"],
        &["nothing-matches"],
        &["--fail-fast", "--jobs", "1"],
        &["--jobs", "2"],
        &["--tag", "slow"],
        &["--skip-tag", "slow"],
        // One device that is there, one that is not, and a name of none.
        &["--device", "cpu,rocm", "double"],
        &["--device", "rocm"],
        &["--device", "gpu"],
        &["--coverage"],
        &["--coverage-min", "99.5"],
        // One at a time, so that the results come in one order.
        &["--format", "teamcity", "--jobs", "1"],
        &["--race", "3"],
        &["--schedule", "2", "double"],
        &["--release", "--coverage"],
    ];
    for args in options {
        sides.same("proj", args);
    }
    // The optimized build runs the same tests, and a failure names the
    // same place, without the runner's own frames.
    let release = sides.same("proj", &["--release"]);
    for expected in
        ["    at test \"a failing assertion\"  src/main.dovy:23", "test result: FAILED. 4 passed, 4 failed, 1 ignored;"]
    {
        assert!(release.contains(expected), "`{expected}` is not in the report:\n{release}");
    }
    assert!(!release.contains("__outcome"), "the runner's frames show:\n{release}");
    // Examples in documentation are tests, at their lines in the comment.
    let docs = sides.same("docs", &[]);
    for expected in [
        "FAIL test \"doc: double #2\" (src/util/util.dovy,",
        "    at test \"doc: double #2\"  src/util/util.dovy:19",
        "output of the tests:\nshown with the failure",
        "test result: FAILED. 3 passed, 1 failed, 1 ignored;",
    ] {
        assert!(docs.contains(expected), "`{expected}` is not in the report:\n{docs}");
    }
    // `PI` is imported for an example only.
    assert!(!docs.contains("is imported but never used"), "{docs}");
    let only = sides.same("docs", &["--doc"]);
    assert!(only.contains("test result: FAILED. 2 passed, 1 failed, 1 ignored, 1 filtered out;"), "{only}");
    let one = sides.same("docs", &["doc: bump"]);
    assert!(one.contains("test result: ok. 1 passed, 0 failed, 4 filtered out;"), "{one}");
    for args in [&["--doc", "--release"][..], &["--coverage"], &["--doc", "--format", "teamcity", "--jobs", "1"]] {
        sides.same("docs", args);
    }
    // Under `--race` each schedule is the test run anew, with its own fakes.
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in FRESH {
            let at = side.join("fresh").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
    }
    let fresh = sides.same("fresh", &["--race", "5"]);
    assert!(fresh.contains("test result: ok. 2 passed, 0 failed;"), "{fresh}");
    // An example that does not compile is an error at its place.
    for side in [&sides.rust, &sides.dovy] {
        let at = side.join("docs/src/util/util.dovy");
        std::fs::write(&at, std::fs::read_to_string(&at).unwrap().replace("c.bump() == 1", "c.bunp() == 1")).unwrap();
    }
    let broken = sides.same("docs", &["--doc"]);
    assert!(broken.contains("--> src/util/util.dovy:29:18"), "{broken}");
    // `--changed`: the tests the uncommitted changes of the Git repository
    // can affect, through the packages their package imports.
    let outside = sides.same("proj", &["--changed"]);
    assert!(outside.contains("is not in a Git repository"), "{outside}");
    let both = |change: &dyn Fn(&Path)| {
        for side in [&sides.rust, &sides.dovy] {
            change(&side.join("proj"));
        }
    };
    let git = |dir: &Path, args: &[&str]| {
        let out = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .output()
            .expect("runs git");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    let append = |dir: &Path, file: &str, text: &str| {
        let at = dir.join(file);
        std::fs::write(&at, std::fs::read_to_string(&at).unwrap() + text).unwrap();
    };
    both(&|dir| {
        std::fs::write(dir.join(".gitignore"), "target/\n").unwrap();
        git(dir, &["init", "-q"]);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "start"]);
    });
    let clean = sides.same("proj", &["--changed"]);
    assert!(clean.contains("--changed: no uncommitted change in the files of the build"), "{clean}");
    assert!(clean.contains("test result: ok. 0 passed, 0 failed, 9 filtered out;"), "{clean}");
    // Every package imports `util`.
    both(&|dir| append(dir, "src/util/util.dovy", "\n// A change.\n"));
    let util = sides.same("proj", &["--changed"]);
    assert!(util.contains("--changed: 1 changed file in the build"), "{util}");
    assert!(util.contains("test result: FAILED. 4 passed, 4 failed, 1 ignored;"), "{util}");
    // Nothing imports the root package.
    both(&|dir| {
        git(dir, &["checkout", "-q", "."]);
        append(dir, "src/main.dovy", "\n// A change.\n");
        std::fs::write(dir.join("NOTES.md"), "notes\n").unwrap();
    });
    let main = sides.same("proj", &["--changed"]);
    assert!(main.contains("--changed: 1 changed file in the build"), "{main}");
    assert!(main.contains("filtered out;"), "{main}");
    sides.same("proj", &["--changed", "--tag", "slow"]);
    // The manifest may change anything.
    both(&|dir| append(dir, "dovy.toml", "\n# A change.\n"));
    let manifest = sides.same("proj", &["--changed"]);
    assert!(manifest.contains("--changed: dovy.toml changed, which may affect every test"), "{manifest}");
    assert!(manifest.contains("test result: FAILED. 4 passed, 4 failed, 1 ignored;"), "{manifest}");
    let coverage = sides.same("proj", &["--coverage"]);
    assert!(coverage.contains("coverage: 30.0% of lines (3 of 10)"), "{coverage}");
    assert!(sides.same("shop", &[]).contains("test result: ok. 2 passed, 0 failed;"));
    let core = sides.same("core", &[]);
    assert!(core.contains(" passed, 0 failed;"), "{core}");
    sides.same("core", &["--coverage", "wal"]);

    // A workspace: its members, by group and one by one (chapter 12.6).
    let all = sides.same("ws", &[]);
    for expected in
        ["Testing SIDE/ws/libs/alpha", "Testing SIDE/ws/libs/beta", "Testing SIDE/ws/app", "FAIL test \"beta fails\""]
    {
        let shown = plain(all.as_bytes(), &sides.rust).replace('\\', "/");
        assert!(shown.contains(expected), "`{expected}` is not in the report:\n{all}");
    }
    let workspace: &[&[&str]] = &[
        &["--group", "libs"],
        &["--group", "apps"],
        &["--group", "apps,libs"],
        &["--group", "everything", "twice"],
        &["--group", "all"],
        &["-p", "alpha"],
        &["-p", "beta-lib"],
        &["--package", "libs/beta"],
        &["--group", "nope"],
        &["-p", "nope"],
        &["--group", "apps", "--release"],
    ];
    for args in workspace {
        sides.same("ws", args);
    }
    // In a member, without an option: that member alone.
    sides.same("ws/app", &[]);
    // In a member, `-p` picks another one.
    sides.same("ws/app", &["-p", "alpha"]);

    // Benchmarks (19.11): `test` leaves them out, `bench` runs them alone.
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in BENCH {
            let at = side.join("bench").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
    }
    let tested = sides.same("bench", &[]);
    assert!(tested.contains("1 passed, 0 failed;"), "{tested}");
    let tables = sides.bench("bench", &["--dev"]);
    for expected in [
        "bench \"making lists\" (src/main_test.dovy)",
        "bench \"sums from benches\" (benches/sums.dovy)",
        "  100 squares    200",
        "#1   100",
    ] {
        assert!(tables.contains(expected), "`{expected}` is not in the tables:\n{tables}");
    }
    let shape = bench_shape(&tables);
    assert!(shape.contains("100 squares 200 10") && shape.contains("1000 squares 50 15"), "{shape}");
    let bytes = bench_bytes(&tables);
    assert!(bytes.iter().any(|b| near_bytes(*b, 3856)) && bytes.iter().any(|b| near_bytes(*b, 26728)), "{bytes:?}");
    sides.bench("bench", &["making"]);

    // Saved results (19.14): `--save`, `--compare` and `--check`.
    let checked = |args: &[&str], passes: bool, wanted: &str| {
        let (want, got) = sides.command("bench", "bench", args);
        for (side, out) in [("rust", &want), ("dovy", &got)] {
            let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), passes, "{side} {args:?}: {text}");
            assert!(text.contains(wanted), "{side} {args:?} does not say `{wanted}`: {text}");
        }
    };
    checked(&["making", "--dev", "--check"], false, "no results are saved as `baseline`: `dovy bench --save baseline`");
    checked(&["making", "--dev", "--save", "a/b"], false, "`a/b` is no name for saved results");
    checked(&["making", "--dev", "--save", "baseline"], true, "100 squares");
    checked(&["making", "--dev", "--check", "--regress", "100000%"], true, "against `baseline`");
    for side in [&sides.rust, &sides.dovy] {
        // Before, 100 squares took two allocations.
        let at = side.join("bench/target/bench/baseline.tsv");
        let text = std::fs::read_to_string(&at).unwrap();
        let lines: Vec<String> = text
            .lines()
            .map(|l| {
                let mut f: Vec<&str> = l.split('\t').collect();
                assert_eq!(f.len(), 15, "{l}");
                if f[2] == "100 squares" {
                    f[8] = "2";
                }
                f.join("\t")
            })
            .collect();
        std::fs::write(&at, lines.join("\n") + "\n").unwrap();
    }
    checked(&["making", "--dev", "--check", "--regress", "100000"], false, "allocates 10 per run, not 2");
    checked(&["making", "--dev", "--compare", "baseline"], true, "making lists: 100 squares");

    // `assertCompiles`, `assertCompileError`, `assertCompileWarning` (13.9).
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in COMPILES {
            let at = side.join("compiles").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
    }
    let report = sides.same("compiles", &[]);
    for expected in [
        "4 passed, 4 failed;",
        "no snapshot `src/__snapshots__/user_entity.snap`: `dovy test --update-snapshots` writes it",
        "2 checks failed:",
        "expected a compile error containing `cannot be nullable`, but the code compiled without one",
        "expected `Int`, found `String` (at `\"no\"`)",
    ] {
        assert!(report.contains(expected), "`{expected}` is not in the report:\n{report}");
    }

    // `--update-snapshots` (19.10): the same files, which then agree.
    let report = sides.same("compiles", &["--update-snapshots"]);
    assert!(report.contains("5 passed, 3 failed;"), "{report}");
    for name in
        ["user_entity.snap", "main_test.an_entity_s_generated_code.snap", "main_test.an_entity_s_generated_code-2.snap"]
    {
        let read = |side: &Path| std::fs::read_to_string(side.join("compiles/src/__snapshots__").join(name));
        assert_eq!(read(&sides.rust).expect(name), read(&sides.dovy).expect(name), "{name}");
    }
    assert!(sides.same("compiles", &[]).contains("5 passed, 3 failed;"));

    // `disabling` and `replacing` (13.6), and what they refuse.
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in SWAPS.iter().chain(COMPARED) {
            let at = side.join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
    }
    let report = sides.same("swaps", &[]);
    assert!(report.contains("4 passed, 0 failed;") && !report.contains("warning"), "{report}");
    let report = sides.same("refused", &[]);
    for expected in [
        "`@Mark` does not wrap functions, so a test cannot change it",
        "`one` is not an annotation",
        "`@Needs` cannot take the place of `@Plus`: nothing gives its parameter `tag`",
        "`Plus` is an annotation",
    ] {
        assert!(report.contains(expected), "`{expected}` is not in the report:\n{report}");
    }
    let report = sides.same("compared", &[]);
    assert!(report.contains("1 passed, 1 failed;") && report.contains("2 fields differ"), "{report}");
    let report = sides.same("miscompared", &[]);
    assert!(report.contains("[test.recursive-comparison]: unknown key `ignore-type`"), "{report}");
    let (want, got) = sides.command("check", "program", &["main.dovy"]);
    let report = plain(&want.stderr, &sides.rust);
    assert_eq!(report, plain(&got.stderr, &sides.dovy), "`disabling` in a program");
    assert!(report.contains("an annotation is turned off or replaced in a test only"), "{report}");

    // `expand` (13.9): the file, then the members its annotations generated.
    for side in [&sides.rust, &sides.dovy] {
        let at = side.join("expand").join("main.dovy");
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, include_str!("../../../../tests/conformance/run/quote_methods.dovy")).unwrap();
    }
    let (want, got) = sides.command("expand", "expand", &["main.dovy"]);
    let expanded = String::from_utf8_lossy(&want.stdout).into_owned();
    assert_eq!(plain(&want.stderr, &sides.rust), plain(&got.stderr, &sides.dovy), "`expand`: the report");
    assert_eq!(expanded, String::from_utf8_lossy(&got.stdout), "`expand`: what is printed");
    for expected in [
        "// Generated by @Describe\nextend Point {",
        "    static fun make(x: Int, y: Int): Point =",
        "// Generated by @Tagged",
    ] {
        assert!(expanded.contains(expected), "`{expected}` is not in the expansion:\n{expanded}");
    }

    // `explain wrappers` (13.6): each wrapped function, outermost first.
    for side in [&sides.rust, &sides.dovy] {
        std::fs::write(
            side.join("expand").join("main.dovy"),
            include_str!("../../../../tests/conformance/run/type_wraps.dovy"),
        )
        .unwrap();
    }
    let (want, got) = sides.command("expand", "expand", &["main.dovy"]);
    let expanded = String::from_utf8_lossy(&want.stdout).into_owned();
    assert_eq!(expanded, String::from_utf8_lossy(&got.stdout), "`expand` of wrapped functions");
    assert!(expanded.contains("//     OrderService.cancel: @Logged(tag = \"own\")\n"), "{expanded}");
    let (want, got) = sides.command("explain", "expand", &["wrappers", "main.dovy"]);
    let listed = String::from_utf8_lossy(&want.stdout).into_owned();
    assert_eq!(plain(&want.stderr, &sides.rust), plain(&got.stderr, &sides.dovy), "`explain wrappers`: the report");
    assert_eq!(listed, String::from_utf8_lossy(&got.stdout), "`explain wrappers`: what is printed");
    assert!(
        listed.contains("OrderService.cancel: @Logged(tag = \"own\")\n")
            && listed.contains("@Timed(only = [\"find*\"]) (from the type)"),
        "{listed}"
    );

    // `explain security` (24.12): every route and who may call it.
    for side in [&sides.rust, &sides.dovy] {
        std::fs::write(
            side.join("expand").join("main.dovy"),
            include_str!("../../../../tests/conformance/run/security_routes.dovy"),
        )
        .unwrap();
    }
    let (want, got) = sides.command("explain", "expand", &["security", "main.dovy"]);
    let listed = String::from_utf8_lossy(&want.stdout).into_owned();
    assert_eq!(listed, String::from_utf8_lossy(&got.stdout), "`explain security`: what is printed");
    // The named facts trusted, with who gives them.
    for side in [&sides.rust, &sides.dovy] {
        std::fs::write(side.join("expand").join("main.dovy"), include_str!("facts/given.dovy")).unwrap();
    }
    let (want, got) = sides.command("audit", "expand", &["main.dovy"]);
    let text = |out: &std::process::Output| String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(text(&want).contains("2 named facts trusted"), "{}", text(&want));
    assert_eq!(text(&want), text(&got), "`audit`: what is printed");
    for expected in ["@Auth(role = ", "@Public\n", "(from the class)", "GET /openapi.json: "] {
        assert!(listed.contains(expected), "`{expected}` is not in the list:\n{listed}");
    }
}

/// Programs `dovy` stops on, or warns about, are reported the same by
/// `dovyc build`: every program of tests/conformance/errors and the
/// warnings of tests/warnings, the source line underlined and the help
/// under it (src/compiler-rs/dovy_cli/src/diag.rs, src/compiler/src/driver/diag.dovy).
/// A project whose tests do not compile is reported the same by `dovyc test`,
/// and so are the problems of a project's configuration files (24.3).
#[test]
fn the_dovy_compiler_reports_errors_and_warnings_as_the_rust_one_does() {
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    // What the compiler written in Dovy does not report yet, and why.
    let known: &[(&str, &str)] = &[];
    let mut programs: Vec<PathBuf> = Vec::new();
    for (part, ext) in [("tests/conformance/errors", "dovy"), ("src/compiler-rs/dovy_cli/tests/warnings", "dovy")] {
        for e in std::fs::read_dir(root().join(part)).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == ext) {
                programs.push(e.path());
            }
        }
    }
    programs.sort();
    assert!(programs.len() > 90, "only {} programs found", programs.len());
    let out = base.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let failures: Vec<String> = std::thread::scope(|scope| {
        let lots: Vec<_> = programs
            .chunks(programs.len().div_ceil(4))
            .map(|lot| {
                let (dovyc, runtime, out) = (&dovyc, &runtime, &out);
                scope.spawn(move || {
                    let mut failures = Vec::new();
                    for program in lot {
                        let name = program.file_name().unwrap().to_str().unwrap();
                        let at = program.parent().unwrap();
                        let want = Command::new(env!("CARGO_BIN_EXE_dovy"))
                            .arg("build")
                            .arg(name)
                            .arg("-o")
                            .arg(out.join(format!("{name}.rust")))
                            .current_dir(at)
                            .env("NO_COLOR", "1")
                            .output()
                            .expect("runs dovy");
                        let got = Command::new(dovyc)
                            .arg("build")
                            .arg(name)
                            .arg("-o")
                            .arg(out.join(format!("{name}.dovy")))
                            .arg("--std")
                            .arg(root().join("src/std"))
                            .arg("--prelude")
                            .arg(root().join("src/compiler-rs/dovy_hir/src"))
                            .arg("--runtime")
                            .arg(runtime)
                            .current_dir(at)
                            .env("NO_COLOR", "1")
                            .output()
                            .expect("runs dovyc");
                        // Both name what they built, each its own output.
                        let shown = String::from_utf8_lossy(&want.stderr)
                            .replace(&format!("{name}.rust"), &format!("{name}.dovy"));
                        let mine = String::from_utf8_lossy(&got.stderr).into_owned();
                        let same = shown == mine && want.status.code() == got.status.code();
                        let excused = known.iter().any(|(k, _)| *k == name);
                        if !same && !excused {
                            failures.push(format!(
                                "{name}: exited with {:?} and {:?}\n--- dovy\n{shown}--- dovyc\n{mine}",
                                want.status.code(),
                                got.status.code()
                            ));
                        } else if same && excused {
                            failures.push(format!("{name} is reported the same now: take it off the known list"));
                        }
                    }
                    failures
                })
            })
            .collect();
        lots.into_iter().flat_map(|l| l.join().unwrap()).collect()
    });
    assert!(failures.is_empty(), "{} differences:\n{}", failures.len(), failures.join("\n"));

    // `dovyc test` on a project whose test code has an error and a warning.
    let sides = Sides { rust: base.join("rust"), dovy: base.join("dovy"), dovyc, runtime };
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in [
            ("dovy.toml", "[package]\nname = \"broken\"\n"),
            ("src/main.dovy", "import util.double\n\nfun main() {\n    print(1)\n}\n"),
            ("src/util/util.dovy", "pub fun double(n: Int): Int = n * 2\n"),
            (
                "tests/util_test.dovy",
                "import util.double\n\ntest \"doubles\" {\n    require(double(\"two\") == 4)\n}\n\ntest \"doubles\" {\n    require(double(2) == 4)\n}\n",
            ),
            // The same name in another file is another test.
            ("tests/more_test.dovy", "import util.double\n\ntest \"doubles\" {\n    require(double(2) == 4)\n}\n"),
        ] {
            let at = side.join("broken").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
    }
    let report = sides.same("broken", &[]);
    assert!(report.contains("error: expected `Int`, found `String`"), "{report}");
    assert_eq!(report.matches("error: two tests of this file are named \"doubles\"").count(), 1, "{report}");
    // `config` on a program with errors.
    sides.config("broken", &["metadata"]);

    // Imports (12.2): names a package does not have or keeps to itself,
    // names imported twice or declared too, and what test code may import.
    for (project, test_imports) in
        [("imports", "Hidden, inner, Secret, Nothing"), ("imported", "Hidden, inner, Secret")]
    {
        let main = if project == "imports" {
            "import time.{Duration}\nimport json.{Nope, parse, pars}\n\
             import shapes.{Circle, Hidden, Secret, Circel, doubled, tripled, inner}\nimport shapes.Circle\n\
             import util.{area, unit}\nimport util.aera\nimport shapes.*\nimport shapes.area\n\n\
             fun unit(): Int = 2\n\nfun main() {\n    print(area(Circle(2)))\n    print(2.doubled())\n    \
             print(parse(\"1\").isOk())\n}\n"
        } else {
            "import shapes.{Circle, doubled}\nimport util.{area}\n\n\
             fun main() {\n    print(area(Circle(2)))\n    print(2.doubled())\n}\n"
        };
        for side in [&sides.rust, &sides.dovy] {
            for (name, text) in [
                ("dovy.toml", format!("[package]\nname = \"{project}\"\n")),
                ("src/main.dovy", main.to_string()),
                (
                    "src/shapes/shapes.dovy",
                    "pub value Circle(pub r: Int)\ninternal value Hidden(pub x: Int)\nvalue Secret(pub x: Int)\n\
                     pub fun area(c: Circle): Int = c.r * c.r * 3\ninternal fun inner(): Int = 1\n\
                     pub fun Int.doubled(): Int = self * 2\nfun Int.tripled(): Int = self * 3\n"
                        .to_string(),
                ),
                (
                    "src/util/util.dovy",
                    "import shapes.{Circle}\npub import shapes.{area}\n\npub fun unit(): Circle = Circle(1)\n"
                        .to_string(),
                ),
                (
                    "tests/main_test.dovy",
                    format!(
                        "import shapes.{{{test_imports}}}\n\ntest \"hidden\" {{\n    assert Hidden(1).x == inner()\n}}\n"
                    ),
                ),
            ] {
                let at = side.join(project).join(name);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(at, text).unwrap();
            }
        }
        let report = sides.same(project, &[]);
        let expected: &[&str] = if project == "imports" {
            &[
                "error: package `std.time` has no `Duration`",
                "error: `Hidden` is `internal` to package `shapes`",
                "error: `Secret` is private to its file in package `shapes`",
                "error: package `shapes` has no `Circel`",
                "help: did you mean `Circle`?",
                "error: package `shapes` has no `tripled`",
                "error: `Circle` is imported twice",
                "error: `unit` is imported, and declared in this package too",
                "error: package `util` has no `aera`",
            ]
        } else {
            // Test code imports what its project does not export (19.2).
            &["warning: `Secret` is imported but never used"]
        };
        for expected in expected {
            assert!(report.contains(expected), "{expected} is missing:\n{report}");
        }
        assert_eq!(report.contains("error"), project == "imports", "{report}");
    }

    // Configuration files (24.3): every kind of problem, then warnings
    // alone, which do not stop the tests.
    let fixtures = root().join("src/compiler-rs/dovy_cli/tests/settings");
    for kind in ["errors", "warnings"] {
        for side in [&sides.rust, &sides.dovy] {
            let project = side.join(kind);
            std::fs::create_dir_all(project.join("src")).unwrap();
            std::fs::create_dir_all(project.join("config")).unwrap();
            std::fs::write(project.join("dovy.toml"), format!("[package]\nname = \"{kind}\"\n")).unwrap();
            std::fs::copy(fixtures.join("main.dovy"), project.join("src/main.dovy")).unwrap();
            std::fs::write(project.join("src/main_test.dovy"), "test \"one\" {\n    assert 1 + 1 == 2\n}\n").unwrap();
            for e in std::fs::read_dir(fixtures.join(kind).join("config")).unwrap().flatten() {
                std::fs::copy(e.path(), project.join("config").join(e.file_name())).unwrap();
            }
        }
        let report = sides.same(kind, &[]);
        if kind == "errors" {
            for expected in [
                "error: app.properties and app.toml are the same configuration in two formats",
                "error: no setting `pool.max-sise` in the program's configuration types",
                "help: did you mean `max-size`?",
                "error: must be at most 500",
                "error: `${nope}` names no setting",
                "error: `mail.region` cannot be null",
                "error: expected a size in bytes (`512KB`, `10MiB`, `4096`), found a string",
                "error: expected a size in bytes (`512KB`, `10MiB`, `4096`), found a number",
                "error: expected a date (`2026-12-09`), found a string",
                "error: expected an instant (`2026-12-09T10:15:30Z`), found a string",
                "error: expected a URL (`https://host/path`), found a string",
                "error: the configuration files have ",
            ] {
                assert!(report.contains(expected), "{expected} is missing:\n{report}");
            }
        } else {
            assert!(report.contains("warning: `mail.legacy_key` is deprecated: use token"), "{report}");
            assert!(!report.contains("error"), "{report}");
        }
        // `sql`'s own table is not asked for where no file has it.
        assert!(!report.contains("datasource"), "{report}");

        // `config metadata` and `config schema`: the same JSON, printed
        // and written.
        let settings = sides.config(kind, &["metadata"]);
        for expected in ["\"renamedFrom\": [", "\"deprecation\": {", "\"values\": [", "\"option\": \"--"] {
            assert!(settings.contains(expected), "{expected} is missing:\n{settings}");
        }
        let schema = sides.config(kind, &["schema", "--print"]);
        assert!(schema.contains("\"$schema\": \"https://json-schema.org/draft/2020-12/schema\""), "{schema}");
        assert!(schema.contains("\"deprecated\": true"), "{schema}");
        assert_eq!(sides.config(kind, &["schema"]), "wrote target/config/app.schema.json\n");
        let written = |side: &Path| std::fs::read_to_string(side.join(kind).join("target/config/app.schema.json"));
        assert_eq!(written(&sides.rust).unwrap(), written(&sides.dovy).unwrap());
        assert_eq!(written(&sides.dovy).unwrap(), schema);
    }
}

/// Tests that pass their limit in every way (19.12): two that never stop,
/// one that stops late, one that answers, and what runs beside them.
const LIMITS: &[(&str, &str)] = &[
    (
        "dovy.toml",
        r#"[package]
name = "limits"

[test]
timeout = "20s"
grace = "2s"
"#,
    ),
    (
        "src/main.dovy",
        r#"import time.{Instant}

fun main() {
    print("limits")
}

fun spin(d: Duration): Int {
    let until = Instant.now() + d
    var turns = 0
    while Instant.now() < until {
        turns += 1
    }
    return turns
}
"#,
    ),
    (
        "src/main_test.dovy",
        r#"import sync.{Atomic}

test "quick" {
    assert 1 + 1 == 2
}

@Timeout(200ms)
test "never stops" {
    let on = Atomic(true)
    while on.load() {
    }
}

// Past its limit it has failed, though it then ends well.
@Timeout(100ms)
test "ends in its grace period" {
    assert spin(400ms) > 0
}

// Its limit has passed when the process is ended for the first.
@Timeout(1200ms)
test "never stops either" {
    assert spin(60s) > 0
}

// Stopped before its limit, it runs again from the start.
test "neighbour" {
    print("the neighbour starts")
    sleep(5s)
}

@Timeout(100ms)
test "answers its limit" {
    sleep(10s)
}

// A day of virtual time is not near the limit.
@Timeout(2s)
test "virtual time" {
    test.clock.advance(24h)
}

@Serial
test "alone" {
    print("the serial test runs")
}
"#,
    ),
];

/// Benchmarks with parameters, and tests that are recorded (19.14).
const MEASURED: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"mp\"\nversion = \"0.1.0\"\n\n[bench]\nregress = \"100000%\"\nforks = 2\n"),
    (".gitignore", "target\n"),
    (
        "src/main.dovy",
        r#"pub fun make(n: Int): List<Int> {
    var out: List<Int> = []
    for i in 0..<n {
        out.add((i * 7919) % 1009)
    }
    return out
}

pub fun spin(rounds: Int): Int {
    var x = 1
    for i in 0..<rounds {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun main() {}
"#,
    ),
    (
        "src/main_test.dovy",
        r#"import dovy.observe.perf.{measure, measureEach, consume, profile, assertNoAllocation, assertRunsWithin}

@Param("size", [10, 1_000])
@Param("order", ["up", "down"])
bench "sorting" { size: Int, order: String ->
    let xs = if order == "up" then make(size) else make(size).reversed()
    measure("sorted", runs = 20) { consume(xs.sorted()) }
}

bench "emptying" {
    measureEach({ make(100) }, label = "a new list", runs = 20) { xs -> consume(xs.count) }
}

@Profile(cpu = true, memory = true)
test "a recorded one" {
    for _ in 0..<5 {
        consume(spin(20_000_000))
    }
    let rec = profile(memory = true) {
        consume(make(1000))
    }
    assert(rec.share("spin") < 50.0)
    assert(rec.allocations().any({ a -> a.place.startsWith("make (") }))
}

test "a block is recorded" {
    let rec = profile { consume(spin(100_000_000)) }
    assert(rec.share("spin") > 50.0)
    assert((rec.hottest(1).first?.name ?? "").startsWith("spin"))
}

test "allocates" {
    assertNoAllocation { consume(make(100)) }
}

@When(profile = "release")
test "takes too long" {
    assertRunsWithin(1ns, runs = 3) { consume(spin(1_000_000)) }
}
"#,
    ),
];

/// What `@Param` and `@Profile` refuse, one problem each.
const MISMEASURED: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"mm\"\nversion = \"0.1.0\"\n"),
    (
        "src/main.dovy",
        r#"import dovy.observe.perf.{measure}

bench "no values" { size: Int ->
    measure { size }
}

@Param("other", [1])
bench "no such parameter" {
    measure { 1 }
}

@Param("size", [1, "two"])
bench "another type" { size: Int ->
    measure { size }
}

@Param("size", [1])
test "a test" {
    assert(true)
}

@Profile(heap = true)
test "nothing of that name" {
    assert(true)
}

fun main() {}
"#,
    ),
];

/// `@Param`, `--forks`, a branch as the baseline, `[bench]` in dovy.toml,
/// `@Profile` and `--cpu-profile`, in both compilers.
#[test]
fn benchmarks_take_parameters_and_tests_are_profiled() {
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let sides =
        Sides { rust: base.join("rust"), dovy: base.join("dovy"), dovyc: dovyc(&base), runtime: runtime_dir(&base) };
    for side in [&sides.rust, &sides.dovy] {
        for (project, files) in [("measured", MEASURED), ("mismeasured", MISMEASURED)] {
            for (name, text) in files {
                let at = side.join(project).join(name);
                std::fs::create_dir_all(at.parent().unwrap()).unwrap();
                std::fs::write(at, text).unwrap();
            }
        }
        for args in [
            &["init", "-q", "-b", "trunk"][..],
            &["add", "-A"],
            &["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "one"],
        ] {
            let out = Command::new("git").args(args).current_dir(side.join("measured")).output().expect("runs git");
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        }
    }

    // One run for each combination, in two processes each.
    let tables = bench_shape(&sides.bench("measured", &["--dev"]));
    for expected in [
        "bench \"sorting[size=10, order=up]\" (src/main_test.dovy)",
        "bench \"sorting[size=10, order=down]\" (src/main_test.dovy)",
        "bench \"sorting[size=1_000, order=down]\" (src/main_test.dovy)",
        "sorted 40 ",
        "a new list 40 0",
    ] {
        assert!(tables.contains(expected), "`{expected}` is not in the tables:\n{tables}");
    }
    assert_eq!(tables.matches("bench \"").count(), 5, "{tables}");
    // What the processor counted, as both compilers' commands show it: the
    // columns the system has, or none.
    let (want, got) = sides.command("bench", "measured", &["emptying", "--dev", "--save", "counted"]);
    for (side, out) in [(&sides.rust, want), (&sides.dovy, got)] {
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let saved = std::fs::read_to_string(side.join("measured/target/bench/counted.tsv")).unwrap();
        let fields: Vec<i64> = saved.lines().next().unwrap().split('\t').skip(15).map(|f| f.parse().unwrap()).collect();
        assert_eq!(fields.len(), 5, "{saved}");
        let names = ["instructions/run", "cycles/run", "cache misses/run", "branch misses/run", "peak bytes"];
        for (name, n) in names.iter().zip(&fields) {
            assert_eq!(text.contains(name), *n >= 0, "{name}: {text}\n{saved}");
        }
    }
    let one = sides.bench("measured", &["sorting[size=10, order=up]", "--dev", "--forks", "3"]);
    assert!(bench_shape(&one).contains("sorted 60 ") && one.matches("bench \"").count() == 1, "{one}");

    // Against a branch, whose benchmarks run in a tree that is then removed.
    let both = |args: &[&str], passes: bool, wanted: &[&str]| {
        let (want, got) = sides.command("bench", "measured", args);
        for (side, out) in [("rust", &want), ("dovy", &got)] {
            let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
            assert_eq!(out.status.success(), passes, "{side} {args:?}: {text}");
            for w in wanted {
                assert!(text.contains(w), "{side} {args:?} does not say `{w}`: {text}");
            }
        }
    };
    both(
        &["emptying", "--dev", "--compare", "trunk", "--check"],
        true,
        &["Measuring `trunk` (", "against `trunk`", "95% of the mean", "emptying: a new list"],
    );
    for side in [&sides.rust, &sides.dovy] {
        let out = Command::new("git").args(["worktree", "list"]).current_dir(side.join("measured")).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).lines().count(), 1, "a tree is left");
    }
    both(
        &["emptying", "--dev", "--compare", "nowhere"],
        false,
        &["no results are saved as `nowhere`", "no branch or commit has that name"],
    );

    // Recordings. Without `dovy-monitor` there is no page, which
    // `monitor.rs` looks at.
    let report = sides.same("measured", &[]);
    assert!(report.contains("expected none, but the block allocated"), "{report}");
    assert!(report.contains("2 passed, 1 failed;"), "{report}");
    assert!(report.contains("    make (src/main.dovy:4): "), "no allocation site: {report}");
    let report = sides.same("measured", &["--cpu-profile"]);
    for expected in [
        "  profile: target/test/profiles/allocates.dovyrec\n",
        "profiles:\n  \"a recorded one\": target/test/profiles/a_recorded_one.dovyrec",
        "target/test/profiles/a_recorded_one-memory.dovyrec",
        "  \"a block is recorded\": target/test/profiles/a_block_is_recorded.dovyrec",
    ] {
        assert!(report.contains(expected), "`{expected}` is not in the report:\n{report}");
    }
    for side in [&sides.rust, &sides.dovy] {
        let at = side.join("measured/target/test/profiles/a_recorded_one.dovyrec");
        let kept = std::fs::read_to_string(at).unwrap();
        assert!(kept.starts_with("dovyrec 1 999 cpu dev/") && kept.contains("\tspin "), "{kept}");
    }

    // A time limit that does not hold names what took the time.
    both_tests(&sides, "takes too long", &["expected a median of at most", "spin: ", "% of the time"]);

    // What they refuse, in the same words.
    let (want, got) = sides.command("bench", "mismeasured", &["--dev"]);
    let report = plain(&want.stderr, &sides.rust);
    assert_eq!(report, plain(&got.stderr, &sides.dovy));
    assert!(!want.status.success() && !got.status.success());
    for expected in [
        "`size`",
        "`other`",
        "this value is of type `String`",
        "`@Param` is for `bench`",
        "`@Profile` says what to record",
    ] {
        assert!(report.contains(expected), "`{expected}` is not in the report:\n{report}");
    }
}

/// Runs the release build of one test of `measured`, which fails in both and
/// says `wanted`; its times differ.
fn both_tests(sides: &Sides, name: &str, wanted: &[&str]) {
    let (want, got) = sides.command("test", "measured", &["--release", name]);
    for (side, out) in [("rust", &want), ("dovy", &got)] {
        let text = String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{side}: {text}");
        for w in wanted {
            assert!(text.contains(w), "{side} does not say `{w}`: {text}");
        }
    }
}

/// The limit of a test is kept from outside its process: one that never
/// stops fails and ends the process, every other test has its own result.
#[test]
fn tests_that_never_stop_are_ended_from_outside() {
    // A shell that starts the tests in the background has `SIGQUIT`
    // ignored, and so would every program from here on: none would take
    // it to print its stacks.
    #[cfg(unix)]
    {
        unsafe extern "C" {
            fn signal(signal: i32, handler: usize) -> usize;
        }
        const SIGQUIT: i32 = 3;
        // SAFETY: the default action, which is what a terminal's shell gives.
        unsafe { signal(SIGQUIT, 0) };
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let sides =
        Sides { rust: base.join("rust"), dovy: base.join("dovy"), dovyc: dovyc(&base), runtime: runtime_dir(&base) };
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in LIMITS {
            let at = side.join("limits").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
    }
    let (want, got) = sides.run("limits", &["--jobs", "8"]);
    // Between the two are the stacks, which differ from run to run.
    let parts = |o: &Output, side: &Path| {
        let text = plain(&o.stderr, side);
        let at = text.find("a test did not stop").unwrap_or_else(|| panic!("no process was ended:\n{text}"));
        let lint = text.lines().filter(|l| l.starts_with("warning: unresponsive-cancellation")).map(str::to_string);
        (lint.collect::<Vec<_>>(), text[..at].to_string(), text[at..].to_string())
    };
    let (lint, stacks, report) = parts(&want, &sides.rust);
    let (lint2, stacks2, report2) = parts(&got, &sides.dovy);
    assert_eq!((&lint, &report), (&lint2, &report2));
    assert_eq!(want.status.code(), Some(1));
    assert_eq!(got.status.code(), Some(1));
    assert_eq!(lint.len(), 1, "{lint:?}");
    assert!(lint[0].contains("the test's time limit cannot stop it"), "{lint:?}");
    if cfg!(unix) {
        for stacks in [&stacks, &stacks2] {
            assert!(stacks.contains("at test \"never stops\""), "no stack of the test:\n{stacks}");
        }
    }
    let late = "it was still stopping when its process was ended for another test";
    let ended = "it did not stop in the N ms it had for that, so its process was ended";
    for expected in [
        "a test did not stop, so its process was ended; 2 tests are left for a new one\n".to_string(),
        format!("FAIL test \"never stops\" (src/main_test.dovy, N ms)\n  timed out after 200 ms: {ended}"),
        "FAIL test \"ends in its grace period\" (src/main_test.dovy, N ms)\n  timed out after 100 ms: it ended after N ms\n"
            .into(),
        format!("FAIL test \"never stops either\" (src/main_test.dovy, N ms)\n  timed out after 1200 ms: {late}"),
        "FAIL test \"answers its limit\" (src/main_test.dovy, N ms)\n  timed out after N ms\n".into(),
        "test result: FAILED. 4 passed, 4 failed;".into(),
    ] {
        assert!(report.contains(&expected), "`{expected}` is not in the report:\n{report}");
    }
    assert_eq!(report.matches("the neighbour starts").count(), 2, "{report}");
    assert_eq!(report.matches("the serial test runs").count(), 1, "{report}");

    // After a failure `--fail-fast` starts no other process.
    let (want, got) = sides.run("limits", &["--jobs", "8", "--fail-fast"]);
    for (o, side) in [(&want, &sides.rust), (&got, &sides.dovy)] {
        let text = plain(&o.stderr, side);
        assert!(text.contains("2 passed, 4 failed, 2 not run after the first failure;"), "{text}");
        assert_eq!(o.status.code(), Some(1));
    }

    // What the manifest may not say.
    for side in [&sides.rust, &sides.dovy] {
        std::fs::remove_file(side.join("limits/target/test/junit.xml")).unwrap();
        std::fs::write(side.join("limits/dovy.toml"), "[package]\nname = \"limits\"\n[test]\ngrace = 5\n").unwrap();
    }
    let report = sides.same("limits", &["quick"]);
    assert!(report.contains("[test] grace is a duration, like \"30s\""), "{report}");
}
