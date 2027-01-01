// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4), stage 3: files, the network, processes,
//! the console's input and random values; and stage 4: simulations, and C
//! functions declared `writes = false`. The replay gives the program
//! what the recorded run got, and touches nothing: the tests change or
//! remove what the program used before they replay it.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// A program may hang: none runs without a limit.
const LIMIT: Duration = Duration::from_secs(120);

fn dovy(dir: &Path, words: &[&str], input: &str) -> Output {
    let mut child = Command::new(option_env!("DOVY_RECORDER").unwrap_or(env!("CARGO_BIN_EXE_dovy")))
        .args(words)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("dovy starts");
    // A replay reads nothing: its input may be closed already.
    let _ = child.stdin.take().expect("a pipe").write_all(input.as_bytes());
    let started = Instant::now();
    while child.try_wait().expect("the program can be waited for").is_none() {
        if started.elapsed() > LIMIT {
            let _ = child.kill();
            panic!("still running after {LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn project(name: &str, program: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-recorded-outside-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), program).unwrap();
    dir
}

/// Record the program on `input`; what it printed.
fn recorded(dir: &Path, input: &str) -> String {
    let first = dovy(dir, &["run", "--record", "t.dovytrace", "t.dovy"], input);
    let err = text(&first.stderr);
    assert!(first.status.success(), "{err}");
    assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
    text(&first.stdout)
}

/// Replay it, with nothing on its input: it prints `out`.
fn replays(dir: &Path, out: &str) {
    let again = dovy(dir, &["replay", "t.dovytrace"], "");
    let err = text(&again.stderr);
    assert!(again.status.success(), "{err}");
    assert_eq!(text(&again.stdout), out, "{err}");
    assert!(err.contains("Replayed "), "{err}");
}

/// Reads, writes, a directory's names, an error: a replay reads neither
/// the changed file nor the missing one, and writes nothing.
#[test]
fn files_replay_without_the_files() {
    let program = r#"import fs

fun main() {
    print("in: ${fs.readText("in.txt").ok() ?? "none"}")
    print("wrote ${fs.writeText("out.txt", "made by the program").isOk()}")
    print("back: ${fs.readText("out.txt").ok() ?? "none"}")
    match fs.readText("missing.txt") {
        Ok(_)  -> print("found")
        Err(e) -> print("missing: ${e.kind}")
    }
}
"#;
    let dir = project("files", program);
    std::fs::write(dir.join("in.txt"), "first").unwrap();
    let out = recorded(&dir, "");
    assert_eq!(out, "in: first\nwrote true\nback: made by the program\nmissing: NotFound\n");
    std::fs::write(dir.join("in.txt"), "changed since").unwrap();
    std::fs::remove_file(dir.join("out.txt")).unwrap();
    std::fs::write(dir.join("missing.txt"), "here now").unwrap();
    replays(&dir, &out);
    assert!(!dir.join("out.txt").exists(), "a replay writes no file");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The lines of the console, and what the program writes to its output
/// through an open file, which a replay shows as it shows printed lines.
#[test]
fn the_console_replays_without_its_input() {
    let program = r#"import fs

fun main() {
    var n = 0
    while true {
        let line = readLine() ?? break
        n += 1
        _ = fs.stdout().write("$n: ")
        print(line)
    }
    print("$n lines")
}
"#;
    let dir = project("console", program);
    let out = recorded(&dir, "one\ntwo é\n\nlast");
    assert_eq!(out, "1: one\n2: two é\n3: \n4: last\n4 lines\n");
    replays(&dir, &out);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A server and its clients in one program, each on its fiber: which
/// client is served first changes from run to run, and not in a replay.
#[test]
fn a_server_and_its_clients_replay() {
    let program = r#"import net.{TcpListener, TcpStream}

fun main() {
    let listener = TcpListener.bind("127.0.0.1", 0).ok() ?? fail("bind")
    let port = listener.localAddress().ok()?.port ?? fail("port")
    let server = async {
        for _ in 0..<12 {
            let s = listener.accept().ok() ?? fail("accept")
            let asked = s.readText().ok() ?? fail("read")
            print("served $asked")
            s.write(asked.bytes()).ok()
            s.close()
        }
    }
    let clients = (0..<12).toList().map { n ->
        async {
            let s = TcpStream.connect("127.0.0.1", port).ok() ?? fail("connect")
            s.write("client $n".bytes()).ok()
            s.shutdownWrite().ok()
            let answer = s.readText().ok() ?? fail("answer")
            s.close()
            print("port $port: $answer")
        }
    }
    for c in clients {
        await c
    }
    await server
    listener.close()
}
"#;
    let dir = project("server", program);
    let out = recorded(&dir, "");
    assert_eq!(out.lines().count(), 24, "{out}");
    replays(&dir, &out);
    replays(&dir, &out);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A process is not started again: the file it writes stays removed.
#[test]
#[cfg(unix)]
fn processes_replay_without_being_started() {
    let program = r#"import os

fun main() {
    match os.run("sh", ["-c", "echo ran > trace.txt; echo pid $$; exit 3"]) {
        Ok(r)  -> print("status ${r.status} ${r.stdout.trim()}")
        Err(e) -> print("failed ${e.message}")
    }
}
"#;
    let dir = project("process", &program.replace("$$", "\\$\\$"));
    let out = recorded(&dir, "");
    assert!(out.starts_with("status 3 pid "), "{out}");
    std::fs::remove_file(dir.join("trace.txt")).unwrap();
    replays(&dir, &out);
    assert!(!dir.join("trace.txt").exists(), "a replay starts no process");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A signature that draws a random value (ML-DSA, as ECDSA and RSA-PSS)
/// is an input: computed again, it would be another one.
#[test]
fn random_signatures_replay() {
    let program = r#"import crypto.{SigningKey}

fun main() {
    let key = SigningKey.generateMlDsa65()
    let signature = key.sign("a message".bytes()).ok() ?? fail("sign")
    var sum = 0
    for b in signature {
        sum = (sum * 31 + Int(b)) % 1000000007
    }
    print("signature $sum")
}
"#;
    let dir = project("signature", program);
    let out = recorded(&dir, "");
    replays(&dir, &out);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A C function declared `writes = false`: its result is recorded, and the
/// replay, another process with another number, does not call it.
#[test]
#[cfg(unix)]
fn foreign_calls_that_write_nothing_replay() {
    let program = r#"@Foreign(writes = false)
unsafe fun getpid(): c.Int

@Foreign("abs", writes = false)
unsafe fun cAbs(n: c.Int): c.Int

@Foreign(writes = false)
unsafe fun sqrt(x: c.Double): c.Double

@Foreign(writes = false)
unsafe fun strlen(s: c.Str): c.Size

fun main() {
    print("pid ${unsafe { getpid() }}")
    print("${unsafe { cAbs(-3) }} ${unsafe { sqrt(2.0) }} ${unsafe { strlen("four".toC()) }}")
}
"#;
    let dir = project("foreign", program);
    let out = recorded(&dir, "");
    assert!(out.starts_with("pid ") && out.ends_with("\n3 1.4142135623730951 4\n"), "{out}");
    replays(&dir, &out);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A simulation (19.9) with sleeps, a timeout and a race for a lock, and a
/// parallel loop: the replay simulates nothing and gives the same lines.
#[test]
fn a_simulation_replays() {
    let program = r#"import time.{Instant}

shared class Log() {
    var lines = 0

    pub fun add(text: String) {
        lines += 1
        print("$lines $text")
    }
}

fun main() {
    let log = Log()
    deterministic(seed = 7, explore = true) {
        let start = Instant.now()
        let tasks = (0..<6).toList().map { n ->
            async {
                sleep(1h)
                log.add("task $n after ${start.elapsed()}")
            }
        }
        let slow = timeout(30min) {
            sleep(2h)
            1
        }
        log.add("timeout ${slow ?? 0} after ${start.elapsed()}")
        for t in tasks {
            await t
        }
    }
    print("done")
}
"#;
    let dir = project("simulation", program);
    let out = recorded(&dir, "");
    assert!(out.lines().count() == 8 && out.contains("after PT1H"), "{out}");
    replays(&dir, &out);
    let _ = std::fs::remove_dir_all(&dir);
}
