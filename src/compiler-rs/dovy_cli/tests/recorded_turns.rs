// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4): a replay waits for the recorded order. A
//! fiber that comes to an ordered operation before its turn is set aside
//! before the operation changes anything, and a replay in which no fiber
//! can make the next recorded operation stops and says so.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A program may hang: none runs without a limit.
const LIMIT: Duration = Duration::from_secs(600);

fn dovy(dir: &Path, words: &[&str]) -> Output {
    dovy_with(dir, words, &[])
}

fn dovy_with(dir: &Path, words: &[&str], env: &[(&str, &str)]) -> Output {
    let mut child = Command::new(option_env!("DOVY_RECORDER").unwrap_or(env!("CARGO_BIN_EXE_dovy")))
        .args(words)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .envs(env.iter().copied())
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
    let dir = std::env::temp_dir().join(format!("dovy-recorded-turns-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), program).unwrap();
    dir
}

/// Two fibers and one atomic value: `writer` computes for a while, then
/// stores in one atomic step, the first of its ordered operations; `reader`
/// loads at once. On several carriers the load comes first.
/// A replay has one carrier, where the fiber started first runs until its
/// time slice ends or it has to wait: the writer comes to its `store` before
/// the reader has run at all, and must not have stored when the load is
/// made.
fn early(writer_first: bool) -> String {
    let writer = "    let writer = async {
        var x = 1
        for i in 0..<20000 {
            x = (x * 31 + i) % 1000003
        }
        value.store(if x < 0 { 2 } else { 1 })
    }
";
    let reader = "    let reader = async { value.load() }
";
    let (first, second) = if writer_first { (writer, reader) } else { (reader, writer) };
    format!(
        "import sync.*

fun main() {{
    let value = Atomic<Int>(0)
{first}{second}    let seen = await reader
    await writer
    print(\"seen $seen, after ${{value.load()}}\")
}}
"
    )
}

fn an_early_change_waits(name: &str, writer_first: bool) {
    let dir = project(name, &early(writer_first));
    // The run where the load came first is the one to replay: nearly
    // every run is.
    let recorded = (0..40).any(|_| {
        let run = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
        assert!(run.status.success(), "{}", text(&run.stderr));
        text(&run.stdout) == "seen 0, after 1\n"
    });
    assert!(recorded, "the load never came before the store");
    for _ in 0..3 {
        let again = dovy(&dir, &["replay", "t.dovytrace"]);
        let err = text(&again.stderr);
        assert!(again.status.success(), "{err}");
        assert_eq!(text(&again.stdout), "seen 0, after 1\n", "{err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_change_before_its_turn_waits_when_its_fiber_started_first() {
    an_early_change_waits("first", true);
}

#[test]
fn a_change_before_its_turn_waits_when_its_fiber_started_last() {
    an_early_change_waits("last", false);
}

/// The next operation of the recording is of a fiber that never comes:
/// every fiber of the replay waits for its turn, and the replay stops
/// there instead of waiting.
#[test]
fn a_replay_where_no_fiber_can_go_on_says_it_diverged() {
    let program = "shared class Tally {
    var n = 0

    pub fun add(): Int {
        n += 1
        return n
    }
}

fun main() {
    let tally = Tally()
    let a = async { tally.add() }
    let b = async { tally.add() }
    print(\"${await a + await b}\")
}
";
    let dir = project("nobody", program);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    assert_eq!(text(&first.stdout), "3\n");
    // The first lock taken is given to fiber 99, which the program never
    // starts.
    let file = dir.join("t.dovytrace");
    let mut bytes = std::fs::read(&file).unwrap();
    let mut at = 10 + 8 + 40;
    let number = |at: &mut usize| {
        let (mut value, mut shift) = (0u64, 0);
        loop {
            let byte = bytes[*at];
            *at += 1;
            value |= u64::from(byte & 0x7f) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                return value;
            }
        }
    };
    // The build, the target, the arguments.
    for _ in 0..2 {
        at += number(&mut at) as usize;
    }
    for _ in 0..number(&mut at) {
        at += number(&mut at) as usize;
    }
    let mut operation = 1;
    let fiber = loop {
        let kind = bytes[at];
        at += 1;
        let fiber = at;
        let (_fiber, _object) = (number(&mut at), number(&mut at));
        if kind == 0x50 {
            break fiber;
        }
        if (0x40..0xf0).contains(&kind) {
            number(&mut at);
        } else {
            at += 8;
            at += number(&mut at) as usize;
        }
        operation += 1;
    };
    bytes[fiber] = 99;
    std::fs::write(&file, &bytes).unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace"]);
    let (out, err) = (text(&again.stdout), text(&again.stderr));
    assert_eq!(again.status.code(), Some(71), "{err}");
    assert!(out.is_empty(), "nothing after it ran: {out}");
    assert!(err.contains(&format!("dovy replay: diverged at operation {operation}: ")), "{err}");
    assert!(err.contains("has no fiber left to make it (fiber 99 made it in the recording"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A striped counter read while fibers add to it: which stripe each one
/// adds to depends on the thread it runs on, and a sum reads the stripes
/// one after the other.
#[test]
fn a_striped_counter_replays() {
    let program = "import sync.*

fun main() {
    let counter = Counter()
    var tasks: List<Task<Unit>> = []
    for _ in 0..<6 {
        tasks.add(async {
            for _ in 0..<300 {
                counter.increment()
            }
        })
    }
    var last = 0
    for _ in 0..<40 {
        let now = counter.sum()
        if now != last {
            print(\"sum $now\")
            last = now
        }
    }
    for t in tasks {
        await t
    }
    print(\"all ${counter.sum()}\")
}
";
    let dir = project("stripes", program);
    for _ in 0..3 {
        let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
        let out = text(&first.stdout);
        assert!(first.status.success(), "{}", text(&first.stderr));
        assert!(out.ends_with("all 1800\n"), "{out}");
        let again = dovy(&dir, &["replay", "t.dovytrace"]);
        let err = text(&again.stderr);
        assert!(again.status.success(), "{err}");
        assert_eq!(text(&again.stdout), out, "{err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// What only the running program reads from the environment is no part of
/// the build a recording names.
#[test]
fn a_recording_made_on_one_carrier_replays_without_the_variable() {
    let dir = project("threads", &early(true));
    let first = dovy_with(&dir, &["run", "--record", "t.dovytrace", "t.dovy"], &[("DOVY_THREADS", "1")]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let again = dovy(&dir, &["replay", "t.dovytrace"]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(text(&again.stdout), text(&first.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}
