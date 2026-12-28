// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4), stage 1: `dovy run --record` writes the
//! inputs of a program, and `dovy replay` runs the same build again on
//! them (`recorded_order.rs` has the programs of several fibers). What is
//! not recorded yet ends the recording with a
//! mark, where the replay stops; a replay on another build is refused, and
//! one that is no longer the recorded run says so.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A program may hang: none runs without a limit.
const LIMIT: Duration = Duration::from_secs(600);

fn finish(mut command: Command) -> Output {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("dovy starts");
    let started = Instant::now();
    loop {
        if child.try_wait().expect("the program can be waited for").is_some() {
            return child.wait_with_output().unwrap();
        }
        if started.elapsed() > LIMIT {
            let _ = child.kill();
            panic!("still running after {LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn dovy(dir: &Path, words: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(option_env!("DOVY_RECORDER").unwrap_or(env!("CARGO_BIN_EXE_dovy")));
    c.args(words).current_dir(dir).env("NO_COLOR", "1").env_remove("RECORDED_VALUE");
    for (k, v) in env {
        c.env(k, v);
    }
    finish(c)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn project(name: &str, program: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-recorded-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), program).unwrap();
    dir
}

/// Everything stage 1 records: the arguments, a random seed, the three
/// clocks, an environment variable, the number of cores and the hash seed.
const INPUTS: &str = "import os
import time
import math.{Random}

fun main(args: List<String>) {
    print(\"args $args\")
    let r = Random()
    print(\"seed ${r.startSeed} first ${r.below(1000000)}\")
    print(\"wall ${time.Instant.now().nanos}\")
    print(\"monotonic ${__monotonicNanos()}\")
    print(\"value ${os.env(\"RECORDED_VALUE\") ?? \"none\"}\")
    print(\"absent ${os.env(\"RECORDED_ABSENT\") ?? \"none\"}\")
    print(\"cores ${os.cpuCount()}\")
    print(\"hash ${\"dovy\".hash()}\")
    print(\"wall again ${time.Instant.now().nanos}\")
}
";

#[test]
fn a_recorded_run_replays_on_its_inputs() {
    let dir = project("inputs", INPUTS);
    let first = dovy(
        &dir,
        &["run", "--record", "t.dovytrace", "t.dovy", "--", "one", "two words"],
        &[("RECORDED_VALUE", "first")],
    );
    let (out, err) = (text(&first.stdout), text(&first.stderr));
    assert!(first.status.success(), "{err}");
    assert!(out.contains("one, two words") || out.contains("\"one\", \"two words\""), "{out}");
    assert!(out.contains("value first\nabsent none\n"), "{out}");
    assert!(err.contains("Recorded ") && err.contains("t.dovytrace"), "{err}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for file in ["t.dovytrace", "t.dovytrace.key"] {
            let mode = std::fs::metadata(dir.join(file)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "{file} is its owner's only");
        }
    }

    // Another run reads other values: the program does depend on them.
    let other = dovy(&dir, &["run", "t.dovy"], &[("RECORDED_VALUE", "second")]);
    assert_ne!(text(&other.stdout), out);

    // The replay is given no argument and another environment, and prints
    // what the recorded run printed.
    for _ in 0..2 {
        let again = dovy(&dir, &["replay", "t.dovytrace"], &[("RECORDED_VALUE", "second")]);
        let err = text(&again.stderr);
        assert!(again.status.success(), "{err}");
        assert_eq!(text(&again.stdout), out);
        assert!(err.contains("Replayed "), "{err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_recording_without_a_name_is_named_after_the_program() {
    let dir = project("named", "fun main() {\n    print(\"at ${__monotonicNanos() > 0}\")\n}\n");
    let first = dovy(&dir, &["run", "--record", "t.dovy"], &[]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    assert!(dir.join("t.dovytrace").is_file(), "{}", text(&first.stderr));
    assert_eq!(std::fs::read_to_string(dir.join("t.dovy")).unwrap().lines().next(), Some("fun main() {"));
    let again = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    assert!(again.status.success(), "{}", text(&again.stderr));
    assert_eq!(text(&again.stdout), "at true\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_exit_status_is_part_of_the_recording() {
    let program = "class Refused(pub message: String) : Error

fun main(): Result<Unit> {
    print(\"clock ${__monotonicNanos() > 0}\")
    return Err(Refused(\"no\"))
}
";
    let dir = project("status", program);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"], &[]);
    assert_eq!(first.status.code(), Some(1), "{}", text(&first.stderr));
    let again = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    let err = text(&again.stderr);
    assert_eq!(again.status.code(), Some(1), "{err}");
    assert_eq!(text(&again.stdout), text(&first.stdout));
    assert!(err.contains("error: no") && err.contains("Replayed "), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What is not recorded yet ends the recording, never the program; the
/// replay stops there, and names the operation and where it is.
fn stops_at(name: &str, program: &str, whole: &str, before: &str, what: &str) {
    for mode in [&["run"][..], &["run", "--release"]] {
        stops_in(name, mode, program, whole, before, what);
    }
}

fn stops_in(name: &str, mode: &[&str], program: &str, whole: &str, before: &str, what: &str) {
    let dir = project(name, program);
    let first = dovy(&dir, &[mode, &["--record", "t.dovytrace", "t.dovy"]].concat(), &[]);
    let err = text(&first.stderr);
    assert!(first.status.success(), "{err}");
    assert_eq!(text(&first.stdout), whole, "the recorded program runs to its end");
    // The operation the recording stops at: the replay stops at the same.
    let at = err.split("which stops at operation ").nth(1).and_then(|rest| rest.split(':').next()).unwrap_or("none");
    assert!(at.parse::<u64>().is_ok() && err.contains(what), "{err}");
    assert!(err.contains("t.dovy:"), "the mark says where: {err}");
    assert!(err.contains("`dovy replay` is exact up to there"), "{err}");

    let again = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    let err = text(&again.stderr);
    assert_eq!(again.status.code(), Some(72), "{err}");
    assert_eq!(text(&again.stdout), before, "nothing runs past the mark");
    assert!(err.contains(&format!("dovy replay: stopped at operation {at}: ")) && err.contains(what), "{err}");
    assert!(err.contains("t.dovy:"), "{err}");
    assert!(err.contains("replay is exact up to here"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_foreign_call_ends_the_recording_and_the_replay_stops_there() {
    let program = "@Foreign(\"abs\")
unsafe fun cAbs(n: c.Int): c.Int

fun main() {
    print(\"clock ${__monotonicNanos() > 0}\")
    print(\"abs ${unsafe { cAbs(-3) }}\")
}
";
    stops_at("foreign", program, "clock true\nabs 3\n", "clock true\n", "a foreign call");
}

#[test]
fn a_replay_on_another_build_is_refused() {
    let program = "fun main() {\n    print(\"clock ${__monotonicNanos() > 0}\")\n}\n";
    let dir = project("build", program);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"], &[]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    std::fs::write(dir.join("t.dovy"), program.replace("clock", "time")).unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    let err = text(&again.stderr);
    assert!(!again.status.success());
    assert_eq!(text(&again.stdout), "", "the other build is not run");
    assert!(err.contains("was recorded by another build of this program"), "{err}");
    // The sources as they were are the recorded build again.
    std::fs::write(dir.join("t.dovy"), program).unwrap();
    let ok = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    assert!(ok.status.success(), "{}", text(&ok.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_replay_that_is_not_the_recorded_run_says_where_it_diverged() {
    let dir = project(
        "diverged",
        "fun main() {\n    print(\"a ${__monotonicNanos() > 0}\")\n    print(\"b ${__monotonicNanos() > 0}\")\n}\n",
    );
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"], &[]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    // The digests are keyed, and the key is beside the recording, not in
    // it.
    let key = std::fs::read(dir.join("t.dovytrace.key")).unwrap();
    assert_eq!(key.len(), 16);
    let recording = std::fs::read(dir.join("t.dovytrace")).unwrap();
    assert!(!recording.windows(16).any(|w| w == key), "the key is not in the recording");

    // The first operation, a reading of the clock, with another digest:
    // the program asks for something the recording does not hold there.
    let mut at = 10 + 8 + 40;
    let number = |at: &mut usize| {
        let (mut value, mut shift) = (0u64, 0);
        loop {
            let byte = recording[*at];
            *at += 1;
            value |= u64::from(byte & 0x7f) << shift;
            shift += 7;
            if byte & 0x80 == 0 {
                return value;
            }
        }
    };
    // The build, the target, the arguments; then the operation's kind,
    // its fiber and its object, before its digest.
    for _ in 0..2 {
        at += number(&mut at) as usize;
    }
    for _ in 0..number(&mut at) {
        at += number(&mut at) as usize;
    }
    at += 3;
    let mut changed = recording.clone();
    changed[at] ^= 0xff;
    std::fs::write(dir.join("t.dovytrace"), &changed).unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    let err = text(&again.stderr);
    assert_eq!(again.status.code(), Some(71), "{err}");
    assert_eq!(text(&again.stdout), "");
    assert!(err.contains("dovy replay: diverged at operation 1: "), "{err}");
    assert!(err.contains("t.dovy:2"), "{err}");
    std::fs::write(dir.join("t.dovytrace"), &recording).unwrap();

    // Under another key no digest is the recorded one: the replay says
    // that the key is not the recording's, before anything runs.
    let mut other = key.clone();
    other[0] ^= 0xff;
    std::fs::write(dir.join("t.dovytrace.key"), &other).unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    let err = text(&again.stderr);
    assert!(!again.status.success(), "{err}");
    assert_eq!(text(&again.stdout), "");
    assert!(err.contains("t.dovytrace.key is not this recording's"), "{err}");

    // Without its key, a recording is not replayed at all.
    std::fs::remove_file(dir.join("t.dovytrace.key")).unwrap();
    let keyless = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    let err = text(&keyless.stderr);
    assert!(!keyless.status.success());
    assert_eq!(text(&keyless.stdout), "");
    assert!(err.contains("t.dovytrace.key is missing"), "{err}");

    // What is no recording is refused before anything is built.
    std::fs::write(dir.join("t.dovytrace"), "not one").unwrap();
    let refused = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    assert!(!refused.status.success());
    assert!(text(&refused.stderr).contains("is not a recording"), "{}", text(&refused.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_limit_stops_the_recording_and_not_the_program() {
    let program = "fun main() {
    var last = 0
    for _ in 0..<2000 {
        last = __monotonicNanos()
    }
    print(\"done ${last > 0}\")
}
";
    let dir = project("limit", program);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "--record-limit", "8K", "t.dovy"], &[]);
    let err = text(&first.stderr);
    assert!(first.status.success(), "{err}");
    assert_eq!(text(&first.stdout), "done true\n");
    assert!(err.contains("it reached `--record-limit`"), "{err}");
    let size = std::fs::metadata(dir.join("t.dovytrace")).unwrap().len();
    assert!(size > 4096 && size <= 8192, "{size} bytes");

    let again = dovy(&dir, &["replay", "t.dovytrace"], &[]);
    let err = text(&again.stderr);
    assert_eq!(again.status.code(), Some(72), "{err}");
    assert_eq!(text(&again.stdout), "");
    assert!(err.contains("the recording reached its size limit (--record-limit)"), "{err}");
    assert!(err.contains("replay is exact up to here"), "{err}");

    let bad = dovy(&dir, &["run", "--record", "t.dovytrace", "--record-limit", "big", "t.dovy"], &[]);
    assert!(!bad.status.success());
    assert!(text(&bad.stderr).contains("a size is a number of bytes"), "{}", text(&bad.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}
