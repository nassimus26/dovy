// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Calls nested until the stack is full (chapter 9.6): the program ends
//! with `failure: stack overflow`, the innermost calls and the status of
//! a failure, on the first thread's stack and on a fiber's, in dev and
//! release builds. The exact frames depend on how the backend laid the
//! code out, so this test, and not the conformance suite's exact texts,
//! holds it.

#![cfg(any(target_os = "linux", target_os = "macos"))]

use std::process::Command;

const MAIN: &str = "fun depth(n: Int): Int {
    if n == 0 { return 0 }
    return 1 + depth(n - 1)
}

fun main() {
    print(depth(1000))
    print(depth(1000000000))
}
";

const FIBER: &str = "fun isEven(n: Int): Bool {
    if n == 0 { return true }
    return not isOdd(n - 1)
}

fun isOdd(n: Int): Bool {
    if n == 0 { return false }
    return not isEven(n - 1)
}

fun main() {
    print(isEven(1000))
    let t = async { isEven(1000000000) }
    print(await t)
}
";

/// A fault that is not an overflow still ends the program as the system
/// ends it: a C function writing at address 0.
const OTHER: &str = "@Foreign
unsafe fun memset(p: Ptr<u8>?, byte: c.Int, count: c.Size): Ptr<u8>?

fun main() {
    print(\"before\")
    unsafe { memset(null, 0, 8) }
    print(\"after\")
}
";

/// And so does the signal when something sends it.
const SENT: &str = "@Foreign
unsafe fun raise(signal: c.Int): c.Int

fun main() {
    print(\"before\")
    unsafe { raise(11) }
    print(\"after\")
}
";

const FRAMES: &str = "fun big(n: Int): Int {
    var a: Array<Int, 2000> = Array.filled(n)
    if n == 0 { return a[0] }
    a[n % 2000] = a[n % 2000] + big(n - 1)
    return a[n % 2000]
}

fun main() {
    print(big(10))
    print(big(1000000000))
}
";

const ROOMY: &str = "fun depth(n: Int): Int {
    if n == 0 { return 0 }
    return 1 + depth(n - 1)
}

fun main() {
    let deep = async { depth(100000) }
    print(await deep)
    var tasks: List<Task<Int>> = []
    for i in 0..<50000 {
        tasks.add(async {
            sleep(1s)
            i
        })
    }
    var sum = 0
    for t in tasks {
        sum += await t
    }
    print(sum)
}
";

fn run(name: &str, source: &str, release: bool) -> std::process::Output {
    let dir = std::env::temp_dir().join(format!("dovy-overflow-{}-{name}-{release}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), source).unwrap();
    let mut build = Command::new(env!("CARGO_BIN_EXE_dovy"));
    build.args(["build", "t.dovy"]);
    if release {
        build.arg("--release");
    }
    let out = build.current_dir(&dir).env("NO_COLOR", "1").env("DOVY_MIXED", "0").output().expect("dovy runs");
    assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    let exe = if release { dir.join("release").join("t") } else { dir.join("t") };
    let out = Command::new(exe).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    out
}

fn modes() -> Vec<bool> {
    if dovy_codegen_llvm::find_clang().is_ok() {
        vec![false, true]
    } else {
        eprintln!("stack overflow (release): SKIPPED, release builds need clang 15 or later");
        vec![false]
    }
}

fn overflows(name: &str, source: &str, printed: &str, functions: &[&str]) {
    for release in modes() {
        let out = run(name, source, release);
        let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        let what = format!("{name}, release {release}: status {:?}\n{stderr}", out.status.code());
        assert_eq!(out.status.code(), Some(70), "{what}");
        assert_eq!(stdout, printed, "{what}");
        let mut lines = stderr.lines();
        assert_eq!(lines.next(), Some("failure: stack overflow"), "{what}");
        let frames: Vec<&str> = lines.collect();
        assert_eq!(frames.len(), 17, "{what}");
        assert_eq!(frames[16], "  ... more frames", "{what}");
        for frame in &frames[..16] {
            assert!(
                functions.iter().any(|f| frame.trim_start().starts_with(&format!("at {f} ")))
                    && frame.contains("t.dovy:"),
                "{what}"
            );
        }
        for f in functions {
            assert!(frames.iter().any(|l| l.contains(&format!("at {f} "))), "{what}");
        }
    }
}

#[test]
fn deep_recursion_on_the_first_thread_is_a_failure() {
    overflows("main", MAIN, "1000\n", &["depth"]);
}

#[test]
fn deep_recursion_in_a_fiber_is_a_failure() {
    overflows("fiber", FIBER, "true\n", &["isEven", "isOdd"]);
}

/// A frame larger than what every function leaves free under itself
/// counts itself in the test.
#[test]
fn deep_recursion_with_large_frames_is_a_failure() {
    overflows("frames", FRAMES, "55\n", &["big"]);
}

#[test]
fn other_faults_end_the_program_as_before() {
    for (name, source) in [("other", OTHER), ("sent", SENT)] {
        let out = run(name, source, false);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(String::from_utf8_lossy(&out.stdout), "before\n", "{name}: {stderr}");
        assert_eq!(out.status.code(), None, "{name}: ended by the signal: {stderr}");
        assert!(!stderr.contains("stack overflow"), "{name}: {stderr}");
    }
}

/// A fiber's stack is as deep as the first thread's, and has no mapping
/// of its own: more fibers are alive at once than a process may have
/// mappings for stacks with guard pages (about 32,000 on Linux).
#[test]
fn fibers_go_deep_and_are_many() {
    for release in modes() {
        let out = run("roomy", ROOMY, release);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "release {release}: {stderr}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "100000\n1249975000\n", "release {release}: {stderr}");
    }
}

/// A header for [`c_calls_run_on_the_threads_own_stack`].
#[cfg(unix)]
const OWN_STACK_H: &str = r#"#include <pthread.h>
#include <stddef.h>
#ifndef __APPLE__
extern int pthread_getattr_np(pthread_t, pthread_attr_t *);
#endif
/* Whether this call runs on the stack the system gave its thread. */
static inline int onOwnStack(void) {
    char here;
    char *at = &here;
#ifdef __APPLE__
    pthread_t t = pthread_self();
    char *top = (char *)pthread_get_stackaddr_np(t);
    size_t n = pthread_get_stacksize_np(t);
    return at < top && at >= top - n;
#else
    pthread_attr_t a;
    void *low;
    size_t n;
    if (pthread_getattr_np(pthread_self(), &a) != 0) return -1;
    pthread_attr_getstack(&a, &low, &n);
    pthread_attr_destroy(&a);
    return at >= (char *)low && at < (char *)low + n;
#endif
}
"#;

#[cfg(unix)]
const OWN_STACK: &str = r#"import c "own.h" as own

fun depth(n: Int): Int {
    if n == 0 { return 0 }
    return 1 + depth(n - 1)
}

fun main() {
    print(unsafe { own.onOwnStack() })
    print(depth(100000))
    print(unsafe { own.onOwnStack() })
    // From fibers, on whichever carrier runs them.
    let one = async { unsafe { Int(own.onOwnStack()) } }
    print(await one)
    var tasks: List<Task<Int>> = []
    for i in 0..<64 {
        tasks.add(async {
            sleep(1ms)
            unsafe { Int(own.onOwnStack()) }
        })
    }
    var inside = 0
    for t in tasks {
        inside += await t
    }
    print(inside)
}
"#;

/// `main` and every fiber run on stacks of the runtime's; the C calls they
/// make run on the stack the system knows for their thread, which a C
/// library may measure its depth against (CPython 3.14 puts off freeing
/// objects when it runs outside it).
#[cfg(unix)]
#[test]
fn c_calls_run_on_the_threads_own_stack() {
    for release in modes() {
        let dir = std::env::temp_dir().join(format!("dovy-overflow-{}-own-{release}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("own.h"), OWN_STACK_H).unwrap();
        std::fs::write(dir.join("t.dovy"), OWN_STACK).unwrap();
        let mut build = Command::new(env!("CARGO_BIN_EXE_dovy"));
        build.args(["build", "t.dovy"]);
        if release {
            build.arg("--release");
        }
        let out = build.current_dir(&dir).env("NO_COLOR", "1").env("DOVY_MIXED", "0").output().expect("dovy runs");
        assert!(out.status.success(), "release {release}: {}", String::from_utf8_lossy(&out.stderr));
        let exe = if release { dir.join("release").join("t") } else { dir.join("t") };
        let out = Command::new(exe).output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(0), "release {release}: {stderr}");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "1\n100000\n1\n1\n64\n", "release {release}: {stderr}");
    }
}
