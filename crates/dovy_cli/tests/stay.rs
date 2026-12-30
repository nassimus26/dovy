// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! A task that keeps its thread to itself (`dovy_rt_stay_enter`), as the
//! code that opens an autorelease pool of Objective-C does: the thread's
//! own stack of open pools, here a number kept with pthreads, is left as it
//! was found, though the tasks run for longer than a time slice.
#![cfg(unix)]

use std::process::Command;

const PROGRAM: &str = r#"
// An object whose lock the tasks wait for.
shared class Shelf {
    var sum = 0

    pub fun add(n: Int): Int {
        for i in 0..<200000 {
            sum = (sum * 31 + n + i) % 1000003
        }
        return sum
    }
}

lazy let shelf = Shelf()

@Foreign
unsafe fun pthread_key_create(key: Ptr<u8>, destructor: Ptr<Unit>?): c.Int
@Foreign
unsafe fun pthread_getspecific(key: KEY): Int
@Foreign
unsafe fun pthread_setspecific(key: KEY, value: Int): c.Int
@Foreign
unsafe fun calloc(count: c.Size, size: c.Size): Ptr<u8>?
@Foreign
unsafe fun dovy_rt_stay_enter(): u8
@Foreign
unsafe fun dovy_rt_stay_leave()

// Opens a pool, works, and closes it: whether it was the last one open.
fun nested(key: KEY, n: Int, waits: Bool): Bool {
    unsafe {
        STAY dovy_rt_stay_enter()
        let depth = pthread_getspecific(key) + 1
        _ = pthread_setspecific(key, depth)
        var x = n
        for i in 0..<3000000 {
            x = (x * 31 + i) % 1000003
        }
        if waits {
            sleep(1ms)
            x += shelf.add(n) % 2
        }
        let right = pthread_getspecific(key) == depth and x >= 0
        _ = pthread_setspecific(key, depth - 1)
        STAY dovy_rt_stay_leave()
        return right
    }
}

fun main() {
    let at = unsafe { calloc(8, 1) } ?? fail("out of memory")
    let key = unsafe {
        _ = pthread_key_create(at, null)
        at.cast<KEY>().read()
    }
    let tasks = (0..<24).toList().map { n ->
        async {
            var wrong = 0
            for i in 0..<4 {
                if not nested(key, n + i, WAITS) {
                    wrong += 1
                }
            }
            wrong
        }
    }
    var wrong = 0
    for t in tasks {
        wrong += await t
    }
    print(if wrong == 0 then "nested" else "crossed")
}
"#;

fn run(name: &str, stay: bool, waits: bool, release: bool) -> String {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(format!("{name}.dovy"));
    let key = if cfg!(target_vendor = "apple") { "u64" } else { "u32" };
    let source = PROGRAM
        .replace("KEY", key)
        .replace("WAITS", if waits { "true" } else { "false" })
        .replace("STAY", if stay { "_ =" } else { "//" });
    std::fs::write(&file, source.replace("_ = dovy_rt_stay_leave", "dovy_rt_stay_leave")).unwrap();
    let exe = dir.path().join(name);
    let mut build = Command::new(env!("CARGO_BIN_EXE_dovy"));
    build.arg("build").arg(&file).arg("-o").arg(&exe);
    if release {
        build.arg("--release");
    }
    let out = build.output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(&exe).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn a_task_that_keeps_its_thread_leaves_it_as_it_was() {
    assert_eq!(run("kept", true, false, false), "nested");
    assert_eq!(run("kept", true, false, true), "nested");
    // Also when they wait meanwhile, for a time and for a lock.
    assert_eq!(run("waits", true, true, false), "nested");
    assert_eq!(run("waits", true, true, true), "nested");
    // Without it the tasks cross, or this test shows nothing.
    assert_eq!(run("free", false, false, false), "crossed");
}
