// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4), stage 2: the end of shared objects. Which
//! fiber gives up the last reference, and so runs `close()`, what a weak
//! reference reads and the identity an object shows change from run to
//! run; a replay gives those of the recorded one.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A program may hang: none runs without a limit.
const LIMIT: Duration = Duration::from_secs(600);

fn dovy(dir: &Path, words: &[&str]) -> Output {
    let mut child = Command::new(option_env!("DOVY_RECORDER").unwrap_or(env!("CARGO_BIN_EXE_dovy")))
        .args(words)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("dovy starts");
    // Both are read while the program runs, so that it never waits for
    // room in a pipe.
    fn read(mut from: impl std::io::Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = from.read_to_end(&mut bytes);
            bytes
        })
    }
    let (out, err) = (read(child.stdout.take().unwrap()), read(child.stderr.take().unwrap()));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("the program can be waited for") {
            break status;
        }
        if started.elapsed() > LIMIT {
            let _ = child.kill();
            panic!("still running after {LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Output { status, stdout: out.join().unwrap(), stderr: err.join().unwrap() }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn project(name: &str, program: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-recorded-objects-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), program).unwrap();
    dir
}

/// Record the program, then replay it twice: the same lines in the same
/// order, which are given back.
fn replays(dir: &Path, options: &[&str]) -> String {
    let first = dovy(dir, &[&["run"], options, &["--record", "t.dovytrace", "t.dovy"]].concat());
    let (out, err) = (text(&first.stdout), text(&first.stderr));
    assert!(first.status.success(), "{err}");
    assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
    for _ in 0..2 {
        let again = dovy(dir, &["replay", "t.dovytrace"]);
        let err = text(&again.stderr);
        assert!(again.status.success(), "{err}");
        assert_eq!(text(&again.stdout), out, "{err}");
        assert!(err.contains("Replayed "), "{err}");
    }
    out
}

/// Four fibers hold one closeable object, a list of two that one of them
/// changes, and the objects a watcher refers to weakly: one that holds
/// nothing and one that holds a string. Which fiber closes, whether the
/// changed list was copied, and what the watcher still finds all depend on
/// how the fibers interleave.
const OBJECTS: &str = "shared class Door(pub let name: String) : Closeable {
    pub fun close() {
        print(\"close $name\")
    }
}

shared class Mark(pub let n: Int)

shared class Named(pub let text: String)

shared class Watcher {
    weak var mark: Mark? = null
    weak var named: Named? = null

    pub fun watch(m: Mark, n: Named) {
        mark = m
        named = n
    }

    pub fun look(): String = \"${mark?.n ?? -1} ${named?.text ?? \"gone\"}\"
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
    let watcher = Watcher()
    for round in 0..<25 {
        var tasks: List<Task<Unit>> = []
        if round >= 0 {
            // Let go of at the end of this block, while the tasks run.
            let door = Door(\"one $round\")
            let doors = [Door(\"a $round\"), Door(\"b $round\")]
            let mark = Mark(round)
            let named = Named(\"named $round\")
            watcher.watch(mark, named)
            for k in 0..<4 {
                tasks.add(async {
                    let held = door
                    let (m, n) = (mark, named)
                    var own = doors
                    let x = work(k * round) + m.n + n.text.byteCount
                    if k % 2 == 1 {
                        own.add(Door(\"added $round by $k\"))
                    }
                    print(\"$round $k ${held.name} ${own.count} $x\")
                })
            }
        }
        for _ in 0..<6 {
            print(\"look ${watcher.look()}\")
            _ = work(round)
        }
        for t in tasks {
            await t
        }
        print(\"after ${watcher.look()}\")
    }
    print(\"${Plain(3)}\")
}
";

fn shared_objects(options: &[&str], name: &str) {
    let dir = project(name, OBJECTS);
    for _ in 0..2 {
        let out = replays(&dir, options);
        assert_eq!(out.matches("close one ").count(), 25, "{out}");
        assert_eq!(out.matches("close added ").count(), 50, "{out}");
        assert_eq!(out.matches("close ").count(), 125, "{out}");
        assert!(out.lines().last().is_some_and(|l| l.starts_with("Plain@")), "{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_release_weak_reads_and_identities_replay() {
    shared_objects(&[], "dev");
}

#[test]
fn the_last_release_weak_reads_and_identities_replay_in_a_release_build() {
    shared_objects(&["--release"], "release");
}

/// A map with weak keys sweeps its dead entries as it grows, and its keys
/// are addresses: when it sweeps depends on the addresses the system gave.
#[test]
fn a_map_with_weak_keys_replays() {
    let program = "import collections.*

shared class Key(pub let name: String)

fun main() {
    let keys = Channel<Key>(capacity = 4)
    let maker = async {
        for i in 0..<120 {
            keys.send(Key(\"k$i\"))
        }
    }
    var map = WeakMap<Key, Int>()
    var kept: List<Key> = []
    for i in 0..<120 {
        let k = keys.receive() ?? break
        map[k] = i
        if i % 5 == 0 {
            kept.add(k)
        }
        if i % 10 == 9 {
            print(\"$i holds ${map.count}\")
        }
    }
    await maker
    print(\"kept ${kept.count}, first ${map[kept[0]]}, of ${map.count}\")
}
";
    let dir = project("weakmap", program);
    let out = replays(&dir, &[]);
    assert!(out.contains("kept 24, first 0, of "), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}
