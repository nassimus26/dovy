// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4) with the compiler written in Dovy:
//! `dovyc run --record` and `dovyc replay`, in dev and release builds, of
//! a program whose fibers race for a lock, an atomic, the last release of
//! an object with a `close()`, a weak reference, an identity, a file and a
//! declared C function. The `recorded_*.rs` tests cover each of these
//! alone, and run with `dovyc` too when `DOVY_RECORDER` names it as they
//! are built.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// Build `src/compiler/` with this compiler, and a program whose runtime
/// library `dovyc` links with.
fn dovyc(dir: &Path) -> (PathBuf, PathBuf) {
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    std::fs::write(dir.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    for (program, out) in [(root().join("src/compiler"), exe.clone()), (dir.join("hello.dovy"), dir.join("hello"))] {
        let made = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .env("DOVY_VERIFY_MIR", "0")
            .current_dir(dir)
            .arg("build")
            .arg(program)
            .arg("-o")
            .arg(out)
            .output()
            .expect("runs dovy");
        assert!(made.status.success(), "{}", text(&made.stderr));
    }
    (exe, dir.join(".dovy-build"))
}

const PROGRAM: &str = r#"import fs
import sync.*

@Foreign("abs", writes = false)
unsafe fun cAbs(n: c.Int): c.Int

shared class Door(pub let name: String) : Closeable {
    pub fun close() {
        print("close $name")
    }
}

shared class Mark(pub let n: Int)

shared class Watcher {
    weak var mark: Mark? = null

    pub fun watch(m: Mark) {
        mark = m
    }

    pub fun look(): String = "${mark?.n ?? -1}"
}

class Plain(pub let n: Int)

fun work(n: Int): Int {
    var x = n
    for i in 0..<2000 {
        x = (x * 31 + i) % 1000003
    }
    return x
}

fun main() {
    print(fs.readText("in.txt").ok() ?? "none")
    let watcher = Watcher()
    let turns = Atomic<Int>(0)
    for round in 0..<10 {
        var tasks: List<Task<Unit>> = []
        if round >= 0 {
            // Let go of at the end of this block, while the tasks run.
            let door = Door("$round")
            let mark = Mark(round)
            watcher.watch(mark)
            for k in 0..<4 {
                tasks.add(async {
                    let held = door
                    let x = work(k * round) + mark.n
                    print("$round $k ${held.name} $x turn ${turns.add(1)}")
                })
            }
        }
        for _ in 0..<4 {
            print("look ${watcher.look()}")
            _ = work(round)
        }
        for t in tasks {
            await t
        }
    }
    print("${unsafe { cAbs(-7) }} ${Plain(3)}")
}
"#;

fn run(exe: &Path, runtime: &Path, dir: &Path, words: &[&str]) -> Output {
    Command::new(exe)
        .args(words)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_RUNTIME_DIR", runtime)
        .env("DOVY_STD", root().join("src/std"))
        .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
        .output()
        .expect("runs dovyc")
}

#[test]
fn dovyc_records_and_replays() {
    let dir = std::env::temp_dir().join(format!("dovyc-recorded-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (exe, runtime) = dovyc(&dir);
    let dovyc = |words: &[&str]| run(&exe, &runtime, &dir, words);
    std::fs::write(dir.join("t.dovy"), PROGRAM).unwrap();
    for options in [&[][..], &["--release"]] {
        std::fs::write(dir.join("in.txt"), "first").unwrap();
        let first = dovyc(&[&["run"], options, &["--record", "t.dovytrace", "t.dovy"]].concat());
        let (out, err) = (text(&first.stdout), text(&first.stderr));
        assert!(first.status.success(), "{err}");
        assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
        assert_eq!(out.matches("close ").count(), 10, "{out}");
        assert!(out.starts_with("first\n") && out.contains("\n7 Plain@"), "{out}");
        std::fs::write(dir.join("in.txt"), "changed since").unwrap();
        let again = dovyc(&["replay", "t.dovytrace"]);
        let err = text(&again.stderr);
        assert!(again.status.success(), "{err}");
        assert_eq!(text(&again.stdout), out, "{err}");
        assert!(err.contains("Replayed "), "{err}");
    }
    let stopped = dovyc(&["replay", "t.dovytrace", "--until", "5"]);
    assert!(stopped.status.success(), "{}", text(&stopped.stderr));
    // Another program is not the one recorded.
    std::fs::write(dir.join("t.dovy"), PROGRAM.replace("cAbs(-7)", "cAbs(-8)")).unwrap();
    let other = dovyc(&["replay", "t.dovytrace"]);
    assert!(!other.status.success());
    assert!(text(&other.stderr).contains("was recorded by another build of this program"), "{}", text(&other.stderr));
    let wrong = dovyc(&["run", "t.dovy", "--record-limit", "1K"]);
    assert_eq!(wrong.status.code(), Some(2), "{}", text(&wrong.stderr));
    // The signal that stops a program is named (18.1).
    if cfg!(unix) {
        let program = "@Foreign(\"raise\", writes = false)\nunsafe fun cRaise(n: c.Int): c.Int\n\nfun main() {\n    let _ = unsafe { cRaise(11) }\n}\n";
        std::fs::write(dir.join("s.dovy"), program).unwrap();
        let stopped = dovyc(&["run", "s.dovy"]);
        let err = text(&stopped.stderr);
        assert!(err.ends_with("error: the program was stopped by SIGSEGV (segmentation fault)\n"), "{err}");
        assert_eq!(stopped.status.code(), Some(139));
    }
    let _ = std::fs::remove_dir_all(&dir);
}
