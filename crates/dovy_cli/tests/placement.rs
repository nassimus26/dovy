// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a release build for x86-64 Linux places where (chapter 21.8): each
//! function on a cache line of its own, and a call before `main` that asks
//! the system for its barrier, only in a program that uses the lock-free
//! collections.
#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::process::Command;

fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().ok()?;
    assert!(out.status.success(), "{program}: {}", String::from_utf8_lossy(&out.stderr));
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Builds `source`, and gives the program's path.
fn built(dir: &std::path::Path, name: &str, source: &str) -> String {
    let file = dir.join(format!("{name}.dovy"));
    std::fs::write(&file, source).unwrap();
    let exe = dir.join(name);
    let exe = exe.to_str().unwrap();
    output(env!("CARGO_BIN_EXE_dovy"), &["build", "--release", file.to_str().unwrap(), "-o", exe]);
    exe.to_string()
}

/// The size of the list of functions called before `main`.
fn called_first(exe: &str) -> Option<u64> {
    let sections = output("readelf", &["-SW", exe])?;
    let line = sections.lines().find(|l| l.contains(" .init_array ")).unwrap_or_else(|| panic!("{sections}"));
    let words: Vec<&str> = line.split_whitespace().collect();
    let kind = words.iter().position(|w| *w == "INIT_ARRAY").unwrap();
    Some(u64::from_str_radix(words[kind + 3], 16).unwrap())
}

const PLAIN: &str = "@NoInline\nfun twice(n: Int): Int = n * 2\n\n@NoInline\nfun longer(n: Int): Int {\n    var t = 0\n    for i in 0..<n {\n        t += twice(i) % 7\n    }\n    return t\n}\n\nfun main() {\n    print(longer(10))\n}\n";
const SHARED: &str = "import sync.{ConcurrentMap}\n\nfun main() {\n    let m: ConcurrentMap<Int, Int> = ConcurrentMap()\n    m[1] = 2\n    print(m[1])\n}\n";

const FIRST: &str = "import sync.{Atomic}\nimport time.{Instant}\n\nfun main() {\n    let other = async { sleep(1ms) }\n    await other\n    let start = Instant.now()\n    let n = Atomic(1)\n    n.store(2)\n    print((Instant.now() - start).micros)\n}\n";

#[test]
fn functions_start_on_a_cache_line() {
    let dir = tempfile::tempdir().unwrap();
    let exe = built(dir.path(), "plain", PLAIN);
    let Some(symbols) = output("nm", &[&exe]) else { return };
    for name in ["twice", "longer"] {
        let line =
            symbols.lines().find(|l| l.contains("_DV") && l.ends_with(name)).unwrap_or_else(|| panic!("{symbols}"));
        let at = u64::from_str_radix(line.split_whitespace().next().unwrap(), 16).unwrap();
        assert_eq!(at % 64, 0, "{line}");
    }
}

#[test]
fn only_a_program_that_needs_the_barrier_asks_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let plain = built(dir.path(), "plain", PLAIN);
    let shared = built(dir.path(), "shared", SHARED);
    let (Some(plain), Some(shared)) = (called_first(&plain), called_first(&shared)) else { return };
    assert_eq!(shared, plain + 8);
}

/// Asked for once the program has threads, the system answers after 9 to 30
/// milliseconds: a build that does not ask before `main` goes without.
#[test]
fn the_first_use_of_an_atomic_does_not_wait_for_the_system() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("first.dovy");
    std::fs::write(&file, FIRST).unwrap();
    for args in [&["--release"][..], &[]] {
        let exe = dir.path().join("first");
        let (exe, file) = (exe.to_str().unwrap(), file.to_str().unwrap());
        output(env!("CARGO_BIN_EXE_dovy"), &[&["build"], args, &[file, "-o", exe]].concat());
        // The least of some runs, as the machine may be busy.
        let least = (0..20).map(|_| output(exe, &[]).unwrap().trim().parse::<u64>().unwrap()).min().unwrap();
        assert!(least < 2_000, "{args:?}: {least} microseconds");
    }
}
