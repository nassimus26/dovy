// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A fiber's stack on Windows is 8 MB of addresses that the system gives
//! memory as the fiber goes deeper (chapter 11.1): fibers go deep, on new
//! stacks and on ones that others used, with small frames and large ones,
//! and one that recurses without end is a stack overflow, as `main` is. Any
//! other fault says what it was and where, in C called from Dovy too.

#![cfg(windows)]

use std::process::Command;

const DEEP: &str = "fun depth(n: Int): Int {
    if n == 0 { return 0 }
    return 1 + depth(n - 1)
}

fun big(n: Int): Int {
    var a: Array<Int, 2000> = Array.filled(n)
    if n == 0 { return a[0] }
    a[n % 2000] = a[n % 2000] + big(n - 1)
    return a[n % 2000]
}

fun main() {
    for i in 0..<20 {
        let deep = async { depth(40000) }
        assert await deep == 40000
        let shallow = async { depth(i) }
        assert await shallow == i
        let large = async { big(100) }
        assert await large == 5050
    }
    var tasks: List<Task<Int>> = []
    for i in 0..<5000 {
        tasks.add(async {
            sleep(200ms)
            depth(i % 50)
        })
    }
    var sum = 0
    for t in tasks {
        sum += await t
    }
    print(sum)
}
";

const ENDLESS: &str = "fun depth(n: Int): Int {
    if n == 0 { return 0 }
    return 1 + depth(n - 1)
}

fun main() {
    print(\"before\")
    let t = async { depth(1000000000) }
    print(await t)
}
";

const ENDLESS_MAIN: &str = "fun depth(n: Int): Int {
    if n == 0 { return 0 }
    return 1 + depth(n - 1)
}

fun main() {
    print(\"before\")
    // The first thread's stack is looked at after a wait too.
    sleep(1ms)
    print(depth(1000000000))
}
";

const IN_C: &str = "@Foreign
unsafe fun memset(p: Ptr<u8>?, byte: c.Int, count: c.Size): Ptr<u8>?

fun clear() {
    unsafe { memset(null, 0, 8) }
}

fun main() {
    print(\"before\")
    clear()
    print(\"after\")
}
";

fn run(name: &str, source: &str, release: bool) -> std::process::Output {
    let dir = std::env::temp_dir().join(format!("dovy-stacks-{}-{name}-{release}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), source).unwrap();
    let exe = dir.join("t.exe");
    let mut build = Command::new(env!("CARGO_BIN_EXE_dovy"));
    build.args(["build", "t.dovy", "-o"]).arg(&exe);
    if release {
        build.arg("--release");
    }
    let out = build.current_dir(&dir).env("NO_COLOR", "1").env("DOVY_MIXED", "0").output().expect("dovy runs");
    assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(exe).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn modes() -> Vec<bool> {
    if dovy_codegen_llvm::find_clang().is_ok() {
        vec![false, true]
    } else {
        eprintln!("windows stacks (release): SKIPPED, release builds need clang 15 or later");
        vec![false]
    }
}

#[test]
fn fibers_go_deep() {
    for release in modes() {
        let out = run("deep", DEEP, release);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "release {release}: {stderr}");
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), "122500", "release {release}: {stderr}");
    }
}

#[test]
fn endless_recursion_in_a_fiber_is_a_failure() {
    for release in modes() {
        let out = run("endless", ENDLESS, release);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), "before", "release {release}: {stderr}");
        assert_eq!(out.status.code(), Some(70), "release {release}: {stderr}");
        assert!(stderr.starts_with("failure: stack overflow"), "release {release}: {stderr}");
    }
}

#[test]
fn endless_recursion_in_main_is_a_failure() {
    for release in modes() {
        let out = run("endless-main", ENDLESS_MAIN, release);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), "before", "release {release}: {stderr}");
        assert_eq!(out.status.code(), Some(70), "release {release}: {stderr}");
        assert!(stderr.starts_with("failure: stack overflow"), "release {release}: {stderr}");
        assert!(stderr.contains("at depth  t.dovy:3"), "release {release}: {stderr}");
    }
}

#[test]
fn a_fault_in_c_says_what_it_was_and_where() {
    for release in modes() {
        let out = run("in-c", IN_C, release);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim_end(), "before", "release {release}: {stderr}");
        assert_eq!(out.status.code(), Some(0xC000_0005u32 as i32), "release {release}: {stderr}");
        let said = "failure: the program crashed: an access violation (exception 0xC0000005)";
        assert!(stderr.starts_with(said), "release {release}: {stderr}");
        assert!(stderr.contains("t.dovy:10"), "release {release}: {stderr}");
    }
}
