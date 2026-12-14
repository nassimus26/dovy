// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovyc test` (`compiler/src/test.dovy`, roadmap Phase 3 step 5) is
//! checked against `dovy test`. Both run the tests of copies of the same
//! projects: one written here, with tests that pass, fail an assertion,
//! return an error, fail outright, run out of time, are ignored, tagged
//! and serial, under each option of the command; and projects of the
//! repository. What they print, their status, the JUnit report and the
//! coverage report must be the same, apart from the times.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Build `compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .env("DOVY_VERIFY_MIR", "0")
        .current_dir(root())
        .arg("build")
        .arg(root().join("compiler"))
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
        let want = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("test")
            .args(args)
            .current_dir(self.rust.join(project))
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovy");
        let got = Command::new(&self.dovyc)
            .arg("test")
            .args(args)
            .arg("--std")
            .arg(root().join("std"))
            .arg("--prelude")
            .arg(root().join("crates/dovy_hir/src"))
            .arg("--runtime")
            .arg(&self.runtime)
            .current_dir(self.dovy.join(project))
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovyc");
        (want, got)
    }

    /// Both commands on `project` with `args`: the same output, status
    /// and reports. With `warnings` false, the warnings of the compiler
    /// written in Rust are left out: `dovyc` does not print them yet.
    fn same(&self, project: &str, args: &[&str], warnings: bool) -> String {
        let (want, got) = self.run(project, args);
        let what = format!("`test {}` in {project}", args.join(" "));
        let mut errors = plain(&want.stderr, &self.rust);
        if !warnings && let Some(at) = errors.find("\ntest result: ") {
            let start = errors[..at].rfind("\n\n").map_or(0, |i| i + 1);
            let head = &errors[..start];
            if head.starts_with("warning: ") {
                errors = errors[start..].to_string();
            }
        }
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
}

#[test]
fn the_dovy_test_runner_reports_what_the_rust_one_reports() {
    let dir = tempfile::tempdir().unwrap();
    // Without symbolic links in it: both name files from the project's root.
    let base = dir.path().canonicalize().unwrap();
    let sides =
        Sides { rust: base.join("rust"), dovy: base.join("dovy"), dovyc: dovyc(&base), runtime: runtime_dir(&base) };
    for side in [&sides.rust, &sides.dovy] {
        for (name, text) in PROJECT {
            let at = side.join("proj").join(name);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        }
        // Projects of the repository: a tutorial's, and Dovy-DB's core.
        copy_tree(&root().join("tutorials/code/09-projects-packages-and-tests/shop"), &side.join("shop"));
        copy_tree(&root().join("db/core"), &side.join("core"));
    }
    let report = sides.same("proj", &[], true);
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
        &["--coverage"],
        &["--coverage-min", "99.5"],
        // One at a time, so that the results come in one order.
        &["--format", "teamcity", "--jobs", "1"],
        &["--race", "3"],
        &["--schedule", "2", "double"],
        &["--release"],
    ];
    for args in options {
        sides.same("proj", args, true);
    }
    let coverage = sides.same("proj", &["--coverage"], true);
    assert!(coverage.contains("coverage: 30.0% of lines (3 of 10)"), "{coverage}");
    assert!(sides.same("shop", &[], true).contains("test result: ok. 2 passed, 0 failed;"));
    let core = sides.same("core", &[], false);
    assert!(core.contains(" passed, 0 failed;"), "{core}");
    sides.same("core", &["--coverage", "wal"], false);
}
