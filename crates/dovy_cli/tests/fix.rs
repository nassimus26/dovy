// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy fix` and `dovy check --json` (chapter 18.2): proven fixes are
//! applied alone, fixes that only make the program compile are listed, and
//! problems with one cause point at the first of them.

use std::path::Path;
use std::process::Command;

const PROGRAM: &str = "import time.Instant

@MustUse
fun next(n: Int): Int = n + 1

fun total(xs: List<Int>): Int {
    var sum = 0
    let unused = 3
    for x in xs {
        sum += x
    }
    next(sum)
    return sum
}

fun main() {
    let counts = [1, 2, 3]
    print(totl(counts))
    print(totl([4]))
}
";

fn dovy(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_dovy")).current_dir(dir).args(args).output().expect("runs dovy")
}

/// An error in the code an annotation makes, which stands after the text
/// of the file, and a file that `embed` reads.
#[test]
fn check_json_of_made_code_and_of_a_file_read() {
    let programs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/conformance");
    let tmp = tempfile::tempdir().unwrap();
    // The client that is written calls `web`, which the program imports.
    let client = "@HttpClient\ntrait Api {\n    @Get(\"/x\")\n    fun x(): Result<Int>\n}\n\nfun main() {}\n";
    std::fs::write(tmp.path().join("client.dovy"), client).unwrap();
    let out = dovy(tmp.path(), &["check", "--json", "client.dovy"]);
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let errors = v["problems"].as_array().unwrap().iter().filter(|p| p["severity"] == "error").count();
    assert!(out.status.code() == Some(1) && errors > 0, "{v:#}");
    let out = dovy(&programs.join("run"), &["check", "--json", "graphql_client.dovy"]);
    assert_eq!(out.status.code(), Some(0), "{}", String::from_utf8_lossy(&out.stdout));
}

#[test]
fn check_json_gives_fixes_their_class_and_groups_by_cause() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.dovy"), PROGRAM).unwrap();
    let out = dovy(dir.path(), &["check", "--json", "main.dovy"]);
    assert_eq!(out.status.code(), Some(1), "errors make the exit status 1");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let problems = v["problems"].as_array().unwrap();
    let find = |needle: &str| {
        problems.iter().enumerate().filter(|(_, p)| p["message"].as_str().unwrap().contains(needle)).collect::<Vec<_>>()
    };
    let class = |p: &serde_json::Value| p["fixes"][0]["class"].as_str().unwrap().to_string();
    let missing = find("cannot find `totl`");
    assert_eq!(missing.len(), 2, "{v:#}");
    assert_eq!(class(missing[0].1), "compiles");
    assert_eq!(missing[0].1["cause"].as_u64(), Some(missing[0].0 as u64));
    assert_eq!(missing[1].1["cause"].as_u64(), Some(missing[0].0 as u64), "the second use has the first as its cause");
    assert_eq!(class(find("is imported but never used")[0].1), "proven");
    assert_eq!(class(find("`unused` is never used")[0].1), "proven");
    assert_eq!(class(find("the result of this call is dropped")[0].1), "proven");
    assert_eq!(v["causes"].as_u64(), Some(problems.len() as u64 - 1));
}

#[test]
fn fix_applies_proven_fixes_and_lists_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main.dovy");
    std::fs::write(&file, PROGRAM).unwrap();
    let dry = dovy(dir.path(), &["fix", "--dry-run", "main.dovy"]);
    assert!(dry.status.success());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), PROGRAM, "a dry run changes nothing");
    let out = dovy(dir.path(), &["fix", "main.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let fixed = std::fs::read_to_string(&file).unwrap();
    assert!(!fixed.contains("import time.Instant"), "{fixed}");
    assert!(fixed.contains("let _unused = 3"), "{fixed}");
    assert!(fixed.contains("let _ = next(sum)"), "{fixed}");
    assert!(fixed.contains("totl(counts)"), "a fix that changes the program is not applied alone: {fixed}");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("fix (compiles): Change to `total`"), "{stdout}");
    let out = dovy(dir.path(), &["fix", "--compiles", "main.dovy"]);
    assert!(out.status.success());
    let run = dovy(dir.path(), &["run", "main.dovy"]);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "6\n4\n");
}

/// A test whose answer is known goes with the code it never lets run; one
/// that calls a function, or that lets a name of its block out, stays. The
/// program prints the same after it.
#[test]
fn fix_removes_the_tests_whose_answer_is_known() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fix");
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(from.join("known.dovy"), dir.path().join("main.dovy")).unwrap();
    let before = dovy(dir.path(), &["run", "main.dovy"]);
    assert!(before.status.success(), "{}", String::from_utf8_lossy(&before.stderr));
    let out = dovy(dir.path(), &["fix", "main.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let fixed = std::fs::read_to_string(dir.path().join("main.dovy")).unwrap();
    assert_eq!(fixed, std::fs::read_to_string(from.join("known.fixed.dovy")).unwrap());
    let after = dovy(dir.path(), &["run", "main.dovy"]);
    assert_eq!(String::from_utf8_lossy(&after.stdout), String::from_utf8_lossy(&before.stdout));
}

/// `.value` on a relation that is loaded gives its rows, with a warning
/// whose fix drops it (24.6). The program prints the same after it.
#[test]
fn fix_drops_the_value_of_a_loaded_relation() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fix");
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(from.join("loaded.dovy"), dir.path().join("main.dovy")).unwrap();
    let before = dovy(dir.path(), &["run", "main.dovy"]);
    let said = String::from_utf8_lossy(&before.stderr).into_owned();
    assert!(before.status.success(), "{said}");
    assert_eq!(said.matches("is loaded here, so this already is its rows").count(), 3, "{said}");
    let out = dovy(dir.path(), &["fix", "main.dovy"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let fixed = std::fs::read_to_string(dir.path().join("main.dovy")).unwrap();
    assert!(!fixed.contains("orders.value"), "{fixed}");
    let after = dovy(dir.path(), &["run", "main.dovy"]);
    assert_eq!(String::from_utf8_lossy(&after.stdout), String::from_utf8_lossy(&before.stdout));
    assert!(!String::from_utf8_lossy(&after.stderr).contains("warning"));
}

/// A project whose `dovy.toml` asks for the lint `unproved-condition`.
fn unproved(dir: &Path) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fix/unproved.dovy");
    asking(dir, &std::fs::read_to_string(from).unwrap());
}

fn asking(dir: &Path, program: &str) {
    std::fs::create_dir(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/main.dovy"), program).unwrap();
    let manifest = "[package]\nname = \"unproved\"\nversion = \"0.1.0\"\n\n[lints]\nunproved-condition = \"warn\"\n";
    std::fs::write(dir.join("dovy.toml"), manifest).unwrap();
}

/// A condition that is not proved has a code, and a fix that tests the
/// value before (32.13): the program prints the same after it, and only
/// what may not run where the test would stand is still reported.
#[test]
fn fix_tests_what_is_not_proved() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fix");
    let dir = tempfile::tempdir().unwrap();
    unproved(dir.path());
    let codes = |fixes: bool| {
        let out = dovy(dir.path(), &["check", "--json"]);
        let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("JSON");
        let all = v["problems"].as_array().unwrap().clone();
        let known = all.iter().filter(|p| p["code"] == "unproved-condition");
        known.filter(|p| !fixes || p["fixes"].to_string().contains("Test it first with `require`")).count()
    };
    assert_eq!((codes(false), codes(true)), (7, 5));
    let before = dovy(dir.path(), &["run"]);
    assert!(before.status.success(), "{}", String::from_utf8_lossy(&before.stderr));
    let out = dovy(dir.path(), &["fix", "--compiles"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let fixed = std::fs::read_to_string(dir.path().join("src/main.dovy")).unwrap();
    assert_eq!(fixed, std::fs::read_to_string(from.join("unproved.fixed.dovy")).unwrap());
    let after = dovy(dir.path(), &["run"]);
    assert_eq!(String::from_utf8_lossy(&after.stdout), String::from_utf8_lossy(&before.stdout));
    assert_eq!((codes(false), codes(true)), (2, 0));
}

/// Fixes made from the same text do not break one another: a test written
/// inside a test that goes waits for the next round, and two values of one
/// function have two names. The program prints the same after them.
#[test]
fn fixes_of_one_round_go_together() {
    let program = r#"type Port = Int where it in 1..65535

fun listen(p: Port) {
    print("listening on $p")
}

pub fun start(n: Int, port: Int) {
    if n < 0 {
        return
    }
    if n >= 0 {
        print("starting $n")
        listen(port)
    }
}

pub fun first(n: Int, port: Int) {
    if n < 0 { return }
    if n >= 0 { listen(port) }
}

pub fun both(base: Int) {
    listen(base + 1)
    listen(base + 2)
    if base > 5 {
        listen(base + 3)
    }
}

pub fun one(base: Int) {
    listen(base + 4)
}

fun main() {
    start(2, 8080)
    first(3, 8081)
    both(8080)
    one(8080)
}
"#;
    let dir = tempfile::tempdir().unwrap();
    asking(dir.path(), program);
    let before = dovy(dir.path(), &["run"]);
    assert!(before.status.success(), "{}", String::from_utf8_lossy(&before.stderr));
    let out = dovy(dir.path(), &["fix", "--compiles"]);
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{said}");
    assert!(said.contains("fixed 8 problems in 1 file; 0 fixes need a choice"), "{said}");
    let fixed = std::fs::read_to_string(dir.path().join("src/main.dovy")).unwrap();
    for (want, times) in [
        ("    print(\"starting $n\")\n    require(port is Port)\n    listen(port)\n", 1),
        ("    require(port is Port)\n    listen(port)\n", 4),
        ("    let port = base + 1\n    require(port is Port)\n    listen(port)\n", 1),
        ("    let port2 = base + 2\n    require(port2 is Port)\n    listen(port2)\n", 1),
        ("        let port3 = base + 3\n        require(port3 is Port)\n        listen(port3)\n", 1),
        ("    let port = base + 4\n", 1),
        ("n >= 0", 0),
    ] {
        assert_eq!(fixed.matches(want).count(), times, "{want}\n{fixed}");
    }
    let after = dovy(dir.path(), &["run"]);
    assert_eq!(String::from_utf8_lossy(&after.stdout), String::from_utf8_lossy(&before.stdout), "{fixed}");
}

/// Without the test of `n > 2`, `digit(y)` surely fails and the program is
/// refused: that test stays, and the others go.
#[test]
fn fix_keeps_a_test_that_hides_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let program = r#"type Digit = Int where it >= 0 and it <= 9

fun digit(d: Digit): Int = d

fun last(n: Int): Int {
    var y = 3
    if n > 5 {
        if n > 1 { print("one") }
        if n > 2 { y = 20 }
        if n > 3 { print("three") }
        return digit(y)
    }
    return y
}

fun main() {
    print(last(1))
}
"#;
    std::fs::write(dir.path().join("main.dovy"), program).unwrap();
    let out = dovy(dir.path(), &["fix", "main.dovy"]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("kept: without this test, the compiler finds an error"), "{said}");
    let fixed = std::fs::read_to_string(dir.path().join("main.dovy")).unwrap();
    let want = program.replace("if n > 1 { print(\"one\") }", "print(\"one\")");
    assert_eq!(fixed, want.replace("if n > 3 { print(\"three\") }", "print(\"three\")"));
    let run = dovy(dir.path(), &["run", "main.dovy"]);
    assert_eq!(String::from_utf8_lossy(&run.stdout), "3\n");
}

/// Tests that can each go alone but not together: one goes, the other
/// stays or is a choice, and nothing is said to be fixed that is not.
#[test]
fn fix_judges_the_tests_that_go_together() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fix");
    let cases = [
        ("hides", "m > 1", "m > 1", "fixed 0 problems in 0 files; 1 fix needs a choice"),
        ("both", "m > 2 and m > 1", "m > 1", "fixed 1 problem in 1 file; 0 fixes need a choice"),
        ("leaves", "m > 2 and m > 1", "m > 1", "fixed 1 problem in 1 file; 1 fix needs a choice"),
    ];
    for (name, old, new, said) in cases {
        let dir = tempfile::tempdir().unwrap();
        let program = std::fs::read_to_string(from.join(format!("{name}.dovy"))).unwrap();
        std::fs::write(dir.path().join("main.dovy"), &program).unwrap();
        let out = dovy(dir.path(), &["fix", "main.dovy"]);
        assert_eq!(String::from_utf8_lossy(&out.stderr).trim(), said, "{name}");
        let fixed = std::fs::read_to_string(dir.path().join("main.dovy")).unwrap();
        assert_eq!(fixed, program.replace(old, new), "{name}");
    }
}
