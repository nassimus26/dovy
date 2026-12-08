// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `object(instance)` (chapter 21.3): a dev build keeps each function's
//! machine code, and the next build reuses every function whose code
//! would come out the same, with stack traces still pointing at the
//! current lines.

use std::path::Path;
use std::process::{Command, Output};

const PROGRAM: &str = "fun check(n: Int): Int {
    require(n < 10, \"too big: $n\")
    return n * 2
}

fun twice(n: Int): Int = n + n

fun main() {
    print(check(3))
    print(twice(4))
    print(check(30))
}
";

fn build(dir: &Path) -> (String, Output) {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "t.dovy"])
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_CACHE_STATS", "1")
        .env("DOVY_MIXED", "0")
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stats = String::from_utf8_lossy(&out.stderr).lines().find(|l| l.starts_with("cache:")).unwrap().to_string();
    let run = Command::new(dir.join("t")).output().unwrap();
    (stats, run)
}

/// `(reused, compiled)` from the build's line.
fn counts(stats: &str) -> (usize, usize) {
    let n: Vec<usize> = stats.split_whitespace().filter_map(|w| w.parse().ok()).collect();
    (n[0], n[1])
}

#[test]
fn unchanged_functions_are_reused() {
    let dir = std::env::temp_dir().join(format!("dovy-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), PROGRAM).unwrap();

    let (first, run) = build(&dir);
    let (_, compiled) = counts(&first);
    assert!(compiled > 0, "{first}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "6\n8\n");

    // Nothing changed: nothing is compiled.
    let (again, _) = build(&dir);
    assert_eq!(counts(&again).1, 0, "{again}");

    // Lines moved: the code is the same, the trace says the new lines.
    std::fs::write(dir.join("t.dovy"), format!("// moved\n\n{PROGRAM}")).unwrap();
    let (moved, run) = build(&dir);
    assert_eq!(counts(&moved).1, 0, "{moved}");
    let trace = String::from_utf8_lossy(&run.stderr);
    assert!(trace.contains("at check  t.dovy:4") && trace.contains("at main   t.dovy:13"), "{trace}");

    // One body changed: that function alone is compiled.
    std::fs::write(dir.join("t.dovy"), PROGRAM.replace("n + n", "n + n + 1")).unwrap();
    let (edited, run) = build(&dir);
    assert_eq!(counts(&edited).1, 1, "{edited}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "6\n9\n");
    let _ = std::fs::remove_dir_all(&dir);
}
