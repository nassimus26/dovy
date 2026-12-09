// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Python interop (chapter 15.3): programs that import Python modules and
//! the `python` package, linked with the embedded interpreter. Skipped
//! where no Python 3.12 or newer with `python3-config` is installed.

use std::path::Path;
use std::process::{Command, Output};

/// Whether a Python the bridge can embed is installed.
fn python() -> bool {
    let config = std::env::var("DOVY_PYTHON_CONFIG").unwrap_or_else(|_| "python3-config".into());
    let embeds = Command::new(&config).args(["--ldflags", "--embed"]).output().is_ok_and(|o| o.status.success());
    let python = std::env::var("DOVY_PYTHON").unwrap_or_else(|_| "python3".into());
    let recent = Command::new(python)
        .args(["-c", "import sys; sys.exit(0 if sys.version_info >= (3, 12) else 1)"])
        .status()
        .is_ok_and(|s| s.success());
    if !(embeds && recent) {
        eprintln!("skipped: no Python 3.12 or newer with python3-config");
    }
    embeds && recent
}

fn run(dir: &Path, name: &str, source: &str) -> Output {
    let file = dir.join(name);
    std::fs::write(&file, source).unwrap();
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run", name])
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CHECK_LEAKS", "1")
        .output()
        .expect("dovy runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).replace("\r\n", "\n")
}

#[test]
fn modules_are_called_with_ints_strings_and_lists() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "calls.dovy",
        r#"import py "math"
import py "json" as js

fun main() {
    print(math.gcd(48, 18))
    print(math.sqrt(2.0))
    let m: Map<String, dyn> = ["a": 1, "b": [1, 2, 3]]
    print(js.dumps(m))
    let back = js.loads("{\"x\": [10, 20, 30], \"name\": \"dovy\"}")
    print(back["name"])
    let n = back["x"][2] as Int
    print(n + 1)
    print(math.factorial(5) * 2)
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "6\n1.4142135623730951\n{\"a\": 1, \"b\": [1, 2, 3]}\ndovy\n31\n240\n");
    // Code working with Python is `dyn` by design: no warning.
    assert!(!text(&out.stderr).contains("warning"), "{}", text(&out.stderr));
}

#[test]
fn python_exceptions_become_errors() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "errors.dovy",
        r#"import python

fun main() {
    python.exec("def half(n):\n    if n % 2:\n        raise ValueError(f'{n} is odd')\n    return n // 2\n").orFail("exec")
    let main = python.module("__main__").orFail("main")
    print(main.invoke("half", 10).orFail("half").toInt().orFail("int"))
    match main.invoke("half", 7) {
        Ok(v) -> print("no error")
        Err(e) -> {
            print(e.type)
            print(e.message)
            print(e.traceback.contains("in half"))
        }
    }
    match python.module("no_such_module_here") {
        Ok(m) -> print("imported")
        Err(e) -> print(e.type)
    }
    let builtins = python.module("builtins").orFail("builtins")
    print(builtins.invoke("sorted", [3, 1, 2]).orFail("sorted").show())
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "5\nValueError\nValueError: 7 is odd\ntrue\nModuleNotFoundError\n[1, 2, 3]\n");
}

#[test]
fn an_exception_through_dyn_fails_the_program() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(tmp.path(), "fails.dovy", "import py \"math\"\n\nfun main() {\n    print(math.sqrt(-1.0))\n}\n");
    assert!(!out.status.success());
    assert!(text(&out.stderr).contains("ValueError: expected a nonnegative input"), "{}", text(&out.stderr));
}

#[test]
fn fibers_share_the_interpreter() {
    if !python() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let out = run(
        tmp.path(),
        "fibers.dovy",
        r#"import py "math"
import py "hashlib"

fun work(i: Int): Int {
    var total = 0
    for k in 0..200 {
        total += math.gcd(i * 12, k * 18) as Int
    }
    return total
}

fun main() {
    var tasks: List<Task<Int>> = []
    for i in 0..16 {
        tasks.add(async { work(i) })
    }
    var sum = 0
    for t in tasks {
        sum += await t
    }
    print(sum)
    print(hashlib.sha256("dovy".bytes()).hexdigest())
}
"#,
    );
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "440736\nea902028faa840ff44ced9f917fa434c2f066e18a5a98bd2056d4114797fb387\n");
}

#[test]
fn programs_without_python_do_not_link_it() {
    let tmp = tempfile::tempdir().unwrap();
    let out = run(tmp.path(), "plain.dovy", "fun main() {\n    print(\"no python\")\n}\n");
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(text(&out.stdout), "no python\n");
    if cfg!(target_os = "macos") && python() {
        let build = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "plain.dovy"])
            .current_dir(tmp.path())
            .output()
            .unwrap();
        assert!(build.status.success(), "{}", text(&build.stderr));
        let libs = Command::new("otool").arg("-L").arg(tmp.path().join("plain")).output().unwrap();
        assert!(!text(&libs.stdout).contains("Python"), "{}", text(&libs.stdout));
    }
}
