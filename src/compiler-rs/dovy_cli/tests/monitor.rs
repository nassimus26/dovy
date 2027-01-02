// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy monitor` and `dovy profile` (chapters 20.6 and 20.9) on a program
//! that runs: its figures, its fibers' stacks, and the three profilers,
//! which must find where the program spends its time, waits and allocates.

#![cfg(any(target_os = "macos", target_os = "linux", windows))]

use std::io::BufRead as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

const PROGRAM: &str = r#"class Item(let name: String, let n: Int)

shared class Box() {
    var total = 0
    // Long beside the 2 ms of `rest`: on a fast machine a shorter loop is a
    // few samples of a second, below what the runtime spends waking.
    pub fun slow(n: Int) {
        var x = 0
        for i in 0..<1000000 {
            x = (x * 31 + i + n) % 1000003
        }
        total += x
    }
    @ParksLocked
    pub fun rest() {
        sleep(2ms)
        total += 1
    }
}

fun hot(n: Int): Int {
    var x = n
    for i in 0..<3000000 {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun build(kept: List<Item>): List<Item> {
    var items = kept
    for i in 0..<2000 {
        items.add(Item("item number $i of the list", i))
    }
    return if items.count > 100000 { items.drop(items.count - 2000) } else { items }
}

fun compete(box: Box, n: Int) {
    while true {
        box.slow(n)
        box.rest()
    }
}

fun main() {
    let box = Box()
    async { sleep(300s) }
    async { compete(box, 1) }
    async { compete(box, 2) }
    var s = 0
    var kept: List<Item> = []
    while s >= 0 {
        s = hot(s % 7)
        kept = build(kept)
    }
}
"#;

fn dovy() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.current_dir(env!("CARGO_TARGET_TMPDIR"));
    c
}

fn build(source: &Path, name: &str) -> PathBuf {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let built = dovy().arg("build").arg(source).arg("-o").arg(&out).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    out
}

/// A program of the test, ended with it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start(program: &Path, diagnostics: &str) -> Running {
    let child = Command::new(program)
        .env("DOVY_THREADS", "3")
        .env("DOVY_DIAGNOSTICS", diagnostics)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(500));
    Running(child)
}

#[test]
fn a_running_program_is_watched_and_profiled() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR"));
    let source = tmp.join("watched.dovy");
    std::fs::write(&source, PROGRAM).unwrap();
    let program = build(&source, "watched");
    let tool = build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor"), "dovy-monitor");
    let run = |args: &[&str]| {
        let out = dovy().args(args).env("DOVY_MONITOR", &tool).output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr))
    };
    let ok = |args: &[&str], wanted: &[&str]| {
        let (done, text) = run(args);
        assert!(done, "{args:?}: {text}");
        for w in wanted {
            assert!(text.contains(w), "{args:?} does not say `{w}`: {text}");
        }
        text
    };

    let watched = start(&program, "on");
    let pid = watched.0.id().to_string();
    ok(&["monitor"], &[&pid, "watched"]);
    ok(&["monitor", &pid, "--once"], &["Processor", "3 live", "3 carriers"]);
    ok(&["monitor", &pid, "--stacks"], &["main (", "(sleeping)", "watched.dovy:"]);
    // Each fiber under the one that started it, and nothing else.
    let text =
        ok(&["monitor", &pid, "--tasks"], &["4 fibers", "main (running)", "\n  fiber ", "(sleeping)  main.<lambda:"]);
    assert!(text.contains(" hot (watched.dovy:") || text.contains(" build (watched.dovy:"), "{text}");
    ok(&["monitor", &pid, "--memory"], &["Item", "List<Item>"]);
    let recording = tmp.join("watched.dovyrec");
    let recording = recording.to_str().unwrap();
    let text = ok(&["profile", "cpu", &pid, "--for", "1s", "-o", recording], &["hot", "Box.slow", "samples"]);
    let first: Vec<&str> = text.lines().filter(|l| l.contains('%')).take(2).collect();
    assert!(first.iter().any(|l| l.ends_with(" hot")), "`hot` is not among the first two: {text}");
    assert!(first.iter().any(|l| l.ends_with(" Box.slow")), "`Box.slow` is not among the first two: {text}");
    ok(&["profile", "show", recording], &["hot"]);
    ok(
        &["profile", "show", recording, "--source", tmp.to_str().unwrap()],
        &["watched.dovy: ", "  for i in 0..<3000000 {", "1103515245"],
    );
    let folded = tmp.join("watched.folded");
    ok(&["profile", "export", recording, "--format", "folded", "-o", folded.to_str().unwrap()], &[]);
    assert!(std::fs::read_to_string(folded).unwrap().contains("main;hot "));
    let page = tmp.join("watched.html");
    let page = page.to_str().unwrap();
    ok(&["profile", "locks", &pid, "--for", "1s", "-o", page], &["lock: Box.", "lock held by", "Box.rest ("]);
    let wall = tmp.join("wall.dovyrec");
    let wall = wall.to_str().unwrap();
    ok(&["profile", "wall", &pid, "--for", "1s", "-o", wall], &["(sleeping)", "hot"]);
    ok(&["profile", "show", wall], &["(sleeping)"]);
    // The same beside the processor's time, and as often.
    ok(&["profile", "cpu", "--wall", &pid, "--for", "1s", "-o", wall], &["(sleeping)", " hot"]);
    // Every allocation: on a busy machine the few samples of a second may
    // all fall on the texts.
    ok(&["profile", "memory", &pid, "--for", "1s", "--all", "-o", page], &["build (", "Item"]);
    assert!(std::fs::read_to_string(page).unwrap().contains("build"));
    let memory = tmp.join("watched.dovyrec");
    let memory = memory.to_str().unwrap();
    ok(&["profile", "show", memory], &["still live, by type", "Item"]);
    ok(&["profile", "diff", memory, memory], &["change", "Item"]);
    assert!(!run(&["profile", "diff", memory, wall]).0, "a memory recording was compared with another kind");
    ok(&["monitor", &pid, "--once"], &["Processor"]);
    // What the flight recorder kept since the start.
    let flight = tmp.join("flight.dovyrec");
    let flight = flight.to_str().unwrap();
    let text = ok(&["profile", "dump", &pid, "-o", flight], &["live memory", "hot", "lock: Box."]);
    // The allocations' own lines: `build` is among the functions that ran
    // too, whatever the allocations count for.
    let made = text.split("allocated, from samples").nth(1).and_then(|t| t.split("\n\n").next());
    let made = made.unwrap_or_else(|| panic!("no allocations were sampled: {text}"));
    assert!(made.contains(" build (watched.dovy:"), "the allocations do not count for `build`: {text}");
    assert!(!made.contains(" main ("), "allocations of `build` count for `main`: {text}");
    ok(&["profile", "show", flight], &["samples", "hot"]);
    drop(watched);

    #[cfg(unix)]
    a_new_program_keeps_its_socket(&program, &tool, tmp);

    // One that refuses goes on, and a process that is none is told apart.
    let mut closed = start(&program, "off");
    let pid = closed.0.id().to_string();
    let (done, text) = run(&["monitor", &pid, "--once"]);
    assert!(!done && text.contains("does not answer"), "{text}");
    assert!(closed.0.try_wait().unwrap().is_none(), "attaching ended the program");
}

/// A program that serves its diagnostics over the network.
const SERVES: &str = r#"import diagnostics
import fs
import net.tls.{TlsServerConfig, TrustStore}

fun hot(n: Int): Int {
    var x = n
    for i in 0..<3000000 {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun main(args: List<String>) {
    let token = "0123456789abcdef"
    print(diagnostics.bind(host = "127.0.0.1", token = "short").err()?.message ?? "open")
    print(diagnostics.bind(host = "127.0.0.1").err()?.message ?? "open")
    print(diagnostics.bind(token = token).err()?.message ?? "open")
    let plain = diagnostics.bind(port = 0, host = "127.0.0.1", token = token).ok() ?? fail("not made")
    let pem = { name: String -> fs.readText("${args[0]}/$name.pem").ok() ?? fail("not made") }
    let tls = TlsServerConfig.fromPem(pem("server"), pem("server-key")).ok() ?? fail("not made")
    let secure = diagnostics.bind(port = 0, tls = tls.copy(clients = TrustStore.fromPem(pem("ca")))).ok() ?? fail("not made")
    async { _ = plain.serve() }
    async { _ = secure.serve() }
    print("${plain.port} ${secure.port}")
    var s = 0
    while s >= 0 {
        s = hot(s % 7)
        sleep(1ms)
    }
}
"#;

fn openssl(dir: &Path, args: &str) {
    let out = Command::new("openssl").current_dir(dir).args(args.split(' ')).output().unwrap();
    assert!(out.status.success(), "openssl {args}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A certificate `NAME.pem` with its key, signed by `ca.pem` unless it is it.
fn certificate(dir: &Path, name: &str, extensions: &str) {
    openssl(dir, &format!("ecparam -name prime256v1 -genkey -noout -out {name}-ec.pem"));
    openssl(dir, &format!("pkcs8 -topk8 -nocrypt -in {name}-ec.pem -out {name}-key.pem"));
    std::fs::write(
        dir.join("req.cnf"),
        "[req]\ndistinguished_name=dn\nprompt=no\n[dn]\nCN=dovy-test\n".replace("dovy-test", &format!("dovy-{name}")),
    )
    .unwrap();
    std::fs::write(dir.join("ext.cnf"), extensions).unwrap();
    openssl(dir, &format!("req -new -config req.cnf -key {name}-key.pem -out {name}.csr"));
    let signer = if name == "ca" { "-signkey ca-key.pem" } else { "-CA ca.pem -CAkey ca-key.pem -set_serial 7" };
    openssl(dir, &format!("x509 -req -in {name}.csr {signer} -days 30 -sha256 -extfile ext.cnf -out {name}.pem"));
}

/// A program that records itself, with no tool (20.9).
const RECORDS: &str = r#"import perf

fun spin(n: Int): Int {
    var x = n
    for i in 0..<50000000 {
        x = (x * 31 + i) % 1000003
    }
    return x
}

fun main(args: List<String>) {
    let p = perf.startProfile().ok() ?? fail("cannot record")
    print("${perf.startProfile().err() ?? "twice"}")
    _ = spin(3)
    print("${p.stop().share("spin") > 50.0}")
    print("${perf.startProfile().err() == null}")
    print("${perf.dumpFlightRecorder(args[0])}")
}
"#;

#[test]
fn a_program_starts_and_stops_its_own_recording() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("records");
    std::fs::create_dir_all(&tmp).unwrap();
    std::fs::write(tmp.join("records.dovy"), RECORDS).unwrap();
    let kept = tmp.join("kept.dovyrec");
    let out = Command::new(build(&tmp.join("records.dovy"), "records-itself")).arg(&kept).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(lines[1..], ["true", "true", "Ok(())"], "{text}");
    assert!(std::fs::read_to_string(kept).unwrap().starts_with("flight "));
}

#[test]
fn a_program_of_another_machine_is_read_with_a_token_or_a_certificate() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("remote");
    std::fs::create_dir_all(&tmp).unwrap();
    certificate(&tmp, "ca", "basicConstraints=critical,CA:TRUE\n");
    certificate(&tmp, "server", "basicConstraints=CA:FALSE\nsubjectAltName=DNS:localhost\n");
    certificate(&tmp, "client", "basicConstraints=CA:FALSE\n");
    let source = tmp.join("serves.dovy");
    std::fs::write(&source, SERVES).unwrap();
    let program = build(&source, "serves");
    let tool = build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor"), "dovy-monitor-remote");
    let child = Command::new(&program).arg(&tmp).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().unwrap();
    let mut served = Running(child);
    let mut lines = std::io::BufReader::new(served.0.stdout.take().unwrap()).lines().map(Result::unwrap);
    for refused in ["fewer than 16 bytes", "needs a `token`", "needs `tls` to listen on 0.0.0.0"] {
        let line = lines.next().unwrap();
        assert!(line.contains(refused), "{line}");
    }
    let ports = lines.next().unwrap();
    let (plain, secure) = ports.split_once(' ').unwrap();
    let plain = format!("http://127.0.0.1:{plain}");
    let secure = format!("https://localhost:{secure}");
    let run = |token: &str, args: &[&str]| {
        let mut c = dovy();
        c.args(args).env("DOVY_MONITOR", &tool).env("DOVY_MONITOR_TOKEN", token);
        let out = c.output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr))
    };
    let token = "0123456789abcdef";
    let (done, text) = run(token, &["monitor", "--remote", &plain, "--tasks"]);
    assert!(done && text.contains("main (") && text.contains("serves.dovy:"), "{text}");
    let recording = tmp.join("remote.dovyrec");
    let recording = recording.to_str().unwrap();
    let (done, text) = run(token, &["profile", "cpu", "--remote", &plain, "--for", "1s", "-o", recording]);
    assert!(done && text.contains(" hot") && text.contains("samples"), "{text}");
    let (done, text) = run("0123456789abcdeX", &["monitor", "--remote", &plain, "--once"]);
    assert!(!done && text.contains("refuses the token"), "{text}");
    let (done, text) = run(token, &["monitor", "--remote", "http://192.0.2.1:9370", "--once"]);
    assert!(!done && text.contains("use https://"), "{text}");

    let file = |name: &str| tmp.join(name).to_str().unwrap().to_string();
    let (ca, cert, key) = (file("ca.pem"), file("client.pem"), file("client-key.pem"));
    let known = ["monitor", "--remote", &secure, "--once", "--ca", &ca, "--cert", &cert, "--key", &key];
    let (done, text) = run("", &known);
    assert!(done && text.contains("Processor"), "{text}");
    let (done, text) = run("", &known[..6]);
    assert!(!done, "a tool without a certificate was answered: {text}");
}

#[cfg(unix)]
fn a_new_program_keeps_its_socket(program: &Path, tool: &Path, tmp: &Path) {
    // A program that starts while a tool looks for what killed programs
    // left keeps its socket: `ps` here takes its time after its list.
    let slow = tmp.join("slow-ps");
    std::fs::create_dir_all(&slow).unwrap();
    std::fs::write(slow.join("ps"), "#!/bin/sh\n/bin/ps \"$@\"\nsleep 2\n").unwrap();
    assert!(Command::new("chmod").arg("+x").arg(slow.join("ps")).status().unwrap().success());
    let watched = start(program, "on");
    let looks = Command::new(tool)
        .args(["monitor", &watched.0.id().to_string(), "--once"])
        .env("PATH", format!("{}:{}", slow.display(), std::env::var("PATH").unwrap()))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_secs(1));
    let held = Command::new(program).env("DOVY_PROFILED", "1").stdout(Stdio::null()).spawn().unwrap();
    let mut held = Running(held);
    Running(looks).0.wait().unwrap();
    let id = Command::new("id").arg("-u").output().unwrap();
    let socket = format!("/tmp/dovy-{}/{}.sock", String::from_utf8_lossy(&id.stdout).trim(), held.0.id());
    assert!(held.0.try_wait().unwrap().is_none() && Path::new(&socket).exists(), "{socket} was removed");
    drop((watched, held));
}

/// `dovy profile KIND -- PROGRAM`: the recording starts with the program and
/// holds it to its end, however it ends, and the program is not changed.
/// What the system tells of the processor's counters is in a recording, and
/// on Linux one of them can take the stacks: page faults where the machine
/// hides those of the processor, unless the administrator closed them all.
fn the_processor_counts(run: &dyn Fn(&[&str]) -> (Option<i32>, String), program: &str, kept: &str) {
    let line = kept.lines().nth(2).unwrap_or("");
    if let Some(counts) = line.strip_prefix("counters ") {
        let counts: Vec<u64> = counts.split(' ').map(|n| n.parse().unwrap()).collect();
        // 150 rounds of 3 million, each of several instructions.
        assert!(counts.len() == 4 && (counts[0] == 0 || counts[0] > 450_000_000), "{line}");
        assert!(counts.iter().any(|n| *n > 0), "{line}");
    } else if cfg!(windows) {
        panic!("Windows tells the cycles: {kept}");
    }
    let (status, text) = run(&["cpu", "--event", "page-faults", "-o", "faults.dovyrec", "--", program, "3", "x"]);
    let open = std::fs::read_to_string("/proc/sys/kernel/perf_event_paranoid").ok().and_then(|n| n.trim().parse().ok());
    if open.is_some_and(|level: i32| level <= 2) {
        assert!(status == Some(3) && text.contains(" page-faults in "), "{text}");
    } else {
        let why = if cfg!(target_os = "linux") { "perf_event_paranoid" } else { "only Linux" };
        assert!(status == Some(1) && text.contains(why) && !text.contains("x free"), "{text}");
    }
    // The same of the processor's own, or why not.
    let (status, text) = run(&["cpu", "--event", "instructions", "-o", "counted.dovyrec", "--", program, "20", "x"]);
    assert!(
        status == Some(3) && text.contains(" instructions in ") && text.contains("hot") || status == Some(1),
        "{text}"
    );
    assert!(run(&["cpu", "--event", "luck", "--", program, "3", "x"]).1.contains("takes one of instructions"));
}

#[test]
fn a_program_is_recorded_from_its_start_to_its_end() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recorded");
    std::fs::create_dir_all(&tmp).unwrap();
    // One that only computes, which no signal reaches: it never waits.
    let source = tmp.join("counted.dovy");
    std::fs::write(
        &source,
        "import os\n\nclass Kept(pub let n: Int)\n\nfun hot(n: Int): Int {\n    var x = n\n    for i in 0..<3000000 {\n        \
         x = (x * 1103515245 + 12345 + i) % 2147483647\n    }\n    return x\n}\n\nfun main(args: List<String>): Int {\n    \
         let rounds = args[0].toInt() ?? 0\n    var x = 0\n    var kept: List<Kept> = []\n    for _ in 0..<rounds {\n        \
         x = hot(x % 7)\n        kept.add(Kept(x))\n    }\n    print(\"${args[1]} ${os.env(\"DOVY_PROFILED\") ?? \"free\"} \
         ${kept.count}\")\n    return 3\n}\n",
    )
    .unwrap();
    let waits = tmp.join("waiting.dovy");
    std::fs::write(
        &waits,
        "import os\n\nfun main() {\n    os.awaitShutdown()\n    sleep(300ms)\n    print(\"in order\")\n}\n",
    )
    .unwrap();
    let (program, waiting, tool) = std::thread::scope(|s| {
        let program = s.spawn(|| build(&source, "recorded/counted"));
        let waiting = s.spawn(|| build(&waits, "recorded/waiting"));
        let tool =
            build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor"), "recorded/dovy-monitor");
        (program.join().unwrap(), waiting.join().unwrap(), tool)
    });
    let profile = |args: &[&str]| {
        let mut c = dovy();
        c.arg("profile").args(args).env("DOVY_MONITOR", &tool).current_dir(&tmp);
        #[cfg(windows)]
        {
            // CREATE_NEW_PROCESS_GROUP: what stops it does not stop the test.
            use std::os::windows::process::CommandExt as _;
            c.creation_flags(0x200);
        }
        c
    };
    let run = |args: &[&str]| {
        let out = profile(args).output().unwrap();
        (out.status.code(), String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr))
    };
    let program = program.to_str().unwrap();

    // All of it: the time it took, its output, its arguments, its status.
    let (status, text) = run(&["cpu", "-o", "all.dovyrec", "--", program, "150", "--for"]);
    assert_eq!(status, Some(3), "{text}");
    assert!(text.contains("--for free 150") && text.contains("hot") && text.contains("dev/"), "{text}");
    let kept = std::fs::read_to_string(tmp.join("all.dovyrec")).unwrap();
    assert!(kept.starts_with("dovyrec 1 99 cpu dev/"), "{kept}");
    the_processor_counts(&run, program, &kept);
    // One that ends at once is held until its recording is read.
    let (status, text) = run(&["cpu", "--quiet", "-o", "none.dovyrec", "--", program, "0", "x"]);
    assert_eq!(status, Some(3), "{text}");
    assert!(text.contains("recording: none.dovyrec") && !text.contains("own"), "{text}");
    let none = std::fs::read_to_string(tmp.join("none.dovyrec")).unwrap();
    assert!(!none.contains("\tpoll") && !none.contains("semwait"), "the wait for the tool was recorded: {none}");
    // Every kind, and every kind read back.
    let (_, text) = run(&["memory", "--all", "-o", "memory.dovyrec", "--", program, "50", "x"]);
    assert!(text.contains("allocated at") && text.contains("main ("), "{text}");
    let (_, text) = run(&["wall", "--hz", "50", "-o", "wall.dovyrec", "--", program, "100", "x"]);
    assert!(text.contains("hot"), "{text}");
    for (file, kind, unit) in
        [("all", "cpu", "nanoseconds"), ("memory", "memory", "bytes"), ("wall", "wall", "nanoseconds")]
    {
        let (status, text) = run(&["export", &format!("{file}.dovyrec"), "--format", "json", "-o", "-"]);
        assert_eq!(status, Some(0), "{text}");
        for w in [format!("\"kind\":\"{kind}\""), format!("\"unit\":\"{unit}\""), "counted.dovy:".to_string()] {
            assert!(text.contains(&w), "no `{w}`: {text}");
        }
    }
    // The same with the change since another, which must be of the same kind;
    // and the page that the editors show.
    let (status, text) = run(&["export", "all.dovyrec", "--against", "all.dovyrec", "--format", "json", "-o", "-"]);
    assert!(status == Some(0) && text.contains("\"compared\":true") && text.contains("\"before\":"), "{text}");
    let (status, text) = run(&["export", "all.dovyrec", "--against", "wall.dovyrec", "--format", "json", "-o", "-"]);
    assert!(status == Some(1) && text.contains("of the kind `wall`"), "{text}");
    let (status, text) = run(&["export", "all.dovyrec", "--format", "html", "-o", "-"]);
    assert!(status == Some(0) && text.contains("<!DOCTYPE html>") && text.contains("acquireVsCodeApi"), "{text}");
    assert!(text.contains("\"summary\":\"Processor time") && !text.contains("@VIEW@"), "{text}");
    // The page of a test's recording.
    let project = tmp.join("recorded test");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("dovy.toml"), "[package]\nname = \"rt\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(
        project.join("src/main.dovy"),
        "fun main() {}\n\n@Profile\ntest \"a page\" {\n    var x = 1\n    for i in 0..<50000000 {\n        x = (x * 31 + i) % 65537\n    }\n    assert(x >= 0)\n}\n",
    )
    .unwrap();
    let out = dovy().arg("test").env("DOVY_MONITOR", &tool).current_dir(&project).output().unwrap();
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{text}");
    let files = "\"a page\": target/test/profiles/a_page.dovyrec, target/test/profiles/a_page.html\n";
    assert!(text.contains(files), "{text}");
    let page = std::fs::read_to_string(project.join("target/test/profiles/a_page.html")).unwrap();
    assert!(page.contains("<!DOCTYPE html>") && page.contains("main.dovy"), "{page}");
    // After `--for` the program goes on without the tool.
    let (status, text) = run(&["cpu", "--for", "100ms", "--quiet", "-o", "part.dovyrec", "--", program, "150", "x"]);
    assert!(status == Some(3) && text.contains("x free 150"), "{text}");

    // Ended by a signal: the recording is whole, the status is the signal's.
    let signalled = |args: &[&str], file: &str, signal: &str, both: bool| {
        let mut c = profile(args);
        let mut child = Running(c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap());
        let mut line = String::new();
        let mut said = std::io::BufReader::new(child.0.stderr.take().unwrap());
        said.read_line(&mut line).unwrap();
        let pid = line.trim().rsplit(' ').next().unwrap().to_string();
        std::thread::sleep(std::time::Duration::from_millis(700));
        #[cfg(unix)]
        {
            let mut kill = Command::new("kill");
            kill.args([signal, &pid]);
            if both {
                kill.arg(child.0.id().to_string());
            }
            assert!(kill.status().unwrap().success(), "{line}");
        }
        // Ctrl-Break, the one that can be sent to some programs of a console
        // alone: it reaches all three, as Ctrl-C does.
        #[cfg(windows)]
        {
            #[link(name = "kernel32")]
            unsafe extern "system" {
                fn GenerateConsoleCtrlEvent(kind: u32, group: u32) -> i32;
            }
            let _ = (signal, both);
            assert_ne!(unsafe { GenerateConsoleCtrlEvent(1, child.0.id()) }, 0, "{pid}");
        }
        let status = child.0.wait().unwrap();
        let mut text = String::new();
        std::io::Read::read_to_string(child.0.stdout.as_mut().unwrap(), &mut text).unwrap();
        (status.code(), text, std::fs::read_to_string(tmp.join(file)).unwrap_or_default())
    };
    // Ctrl-C in a terminal, Stop in an editor and a terminal that closes
    // reach `dovy` as well.
    for (signal, both, file, ended) in [
        ("-INT", false, "cut.dovyrec", 130),
        ("-INT", true, "stopped.dovyrec", 130),
        ("-HUP", true, "closed.dovyrec", 129),
    ] {
        if cfg!(windows) && (signal, both) != ("-INT", true) {
            continue;
        }
        let (status, _, kept) =
            signalled(&["cpu", "--quiet", "-o", file, "--", program, "1000000", "x"], file, signal, both);
        assert!(status == Some(ended) && kept.contains("\thot "), "{status:?} {kept}");
    }
    // A program that listens for the signal ends in its own way.
    let (status, text, kept) =
        signalled(&["locks", "-o", "locks.html", "--", waiting.to_str().unwrap()], "locks.dovyrec", "-INT", false);
    assert!(status == Some(0) && text.contains("in order") && kept.starts_with("waits "), "{status:?} {text} {kept}");
    let (_, text) = run(&["diff", "locks.dovyrec", "locks.dovyrec"]);
    assert!(text.contains("waits for"), "{text}");

    // What cannot be recorded is said, and does not hang.
    let other = if cfg!(windows) { "C:\\Windows\\System32\\whoami.exe" } else { "/bin/echo" };
    let (status, text) = run(&["cpu", "--", other]);
    assert!(status == Some(1) && text.contains("it is not a Dovy program"), "{text}");
    let (status, text) = run(&["cpu", "--", "./missing"]);
    assert!(status == Some(1) && text.contains("missing"), "{text}");
}

/// Orders, each in a span, computed by a task of their own, which leave
/// cycles behind.
const ORDERS: &str = r#"import perf
import trace

class Node(pub let n: Int) {
    pub var next: Node? = null
}

fun link(n: Int): Int {
    for i in 0..<n {
        let a = Node(i)
        let b = Node(i)
        a.next = b
        b.next = a
    }
    return n
}

fun burn(n: Int): Int {
    var x = n
    for i in 0..<3000000 {
        x = (x * 1103515245 + 12345 + i) % 2147483647
    }
    return x
}

fun order(n: Int): Int = trace.span("an order") { _ ->
    let work = async { burn(n) }
    await work + link(200)
}

fun main(args: List<String>) {
    var s = 0
    for i in 0..<(args[0].toInt() ?? 0) {
        s += order(i) % 7
    }
    if args.count > 1 {
        print("${perf.dumpFlightRecorder(args[1])}")
    }
    print("$s")
}
"#;

/// What a recording says beside the functions: the spans of the program, who
/// started a task, the kind of code, and the cycles that were collected; and
/// what other tools read.
#[test]
fn a_recording_holds_spans_tasks_and_cycles() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("orders");
    std::fs::create_dir_all(&tmp).unwrap();
    let source = tmp.join("orders.dovy");
    std::fs::write(&source, ORDERS).unwrap();
    let (program, tool) = std::thread::scope(|s| {
        let program = s.spawn(|| build(&source, "orders/orders"));
        let tool = build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor"), "orders/dovy-monitor");
        (program.join().unwrap(), tool)
    });
    let program = program.to_str().unwrap();
    let run = |args: &[&str]| {
        let out = dovy().arg("profile").args(args).env("DOVY_MONITOR", &tool).current_dir(&tmp).output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {text}");
        text
    };

    let text = run(&["cpu", "--hz", "200", "-o", "cpu.dovyrec", "--", program, "60"]);
    assert!(text.contains("an order: order (orders/orders.dovy:") && text.contains("Dovy code"), "{text}");
    let kept = std::fs::read_to_string(tmp.join("cpu.dovyrec")).unwrap();
    // The task's stack goes on with the one of `main`, which waits for it.
    let whole = |l: &str| !l.starts_with("span ") && l.contains("\tburn ") && l.contains("\tmain orders/orders.dovy:");
    assert!(kept.lines().any(whole), "no stack of `burn` leads to `main`: {kept}");
    let text = run(&["memory", "--all", "-o", "memory.dovyrec", "--", program, "60"]);
    assert!(text.contains("Node -> Node -> Node: link (orders/orders.dovy:"), "{text}");

    // The flight recorder keeps the spans with their times.
    let out = Command::new(program).args(["60", "flight.dovyrec"]).current_dir(&tmp).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let text = run(&["show", "flight.dovyrec"]);
    assert!(text.contains("an order: order (orders/orders.dovy:"), "{text}");
    let text = run(&["export", "flight.dovyrec", "--format", "chrome", "-o", "-"]);
    assert!(text.contains("\"name\":\"an order\",\"cat\":\"span\",\"ph\":\"X\""), "{text}");
    for (file, format, holds) in [
        ("cpu", "speedscope", "\"unit\":\"nanoseconds\""),
        ("memory", "speedscope", "\"unit\":\"bytes\""),
        ("memory", "otlp", "\"stackTable\":[{},"),
    ] {
        let text = run(&["export", &format!("{file}.dovyrec"), "--format", format, "-o", "-"]);
        assert!(text.contains(holds) && text.contains("orders.dovy"), "{text}");
    }
    run(&["export", "memory.dovyrec", "--format", "pprof", "-o", "memory.pb"]);

    // Said at the end when asked for.
    let out = Command::new(program).arg("5").env("DOVY_CHECK_CYCLES", "1").output().unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && text.contains("cycle check: 1000 cycles of Node -> Node -> Node had"), "{text}");
    assert!(text.contains("made in link  orders/orders.dovy:"), "{text}");
    let out = Command::new(program).arg("5").output().unwrap();
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
}

/// `dovy profile heap`: every live block by what holds it, from a program
/// whose fibers wait, compute and have ended.
#[test]
fn a_snapshot_of_the_heap_says_what_holds_each_block() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("heap");
    std::fs::create_dir_all(&tmp).unwrap();
    let source = tmp.join("holds.dovy");
    std::fs::write(
        &source,
        r#"class Item(pub let name: String, pub let n: Int)

class Shelf() {
    pub var items: List<Item> = []
}

// Two that hold each other, and nothing else holds.
class Twin(pub let n: Int) {
    pub var other: Twin? = null
}

value Entry(pub name: String, pub n: Int)

lazy let table: List<Entry> = (0..<3000).toList().map { Entry("an entry of the table, number $it", it) }

fun leave(n: Int) {
    let a = Twin(n)
    let b = Twin(-n)
    a.other = b
    b.other = a
}

fun keep(n: Int) {
    let shelf = Shelf()
    for i in 0..<n {
        shelf.items.add(Item("item number $i of this shelf", i))
    }
    sleep(300s)
    print(shelf.items.count)
}

fun compute(n: Int) {
    var mine: List<Item> = []
    for i in 0..<n {
        mine.add(Item("one of those that are computed with $i", i))
    }
    var x = 0
    while x >= 0 {
        for item in mine {
            x = (x * 31 + item.n) % 1000003
        }
    }
    print(mine.count)
}

fun main() {
    print(table.count)
    for i in 1..50 {
        leave(i)
    }
    async { keep(20000) }
    async { compute(700) }
    sleep(300s)
}
"#,
    )
    .unwrap();
    let tool = build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor"), "heap/dovy-monitor");
    let run = |args: &[&str]| {
        let out = dovy().args(args).env("DOVY_MONITOR", &tool).current_dir(&tmp).output().unwrap();
        let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{args:?}: {text}");
        text.replace('\\', "/")
    };
    for release in [false, true] {
        let name = if release { "holds-release" } else { "holds" };
        let out = tmp.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        let mut c = dovy();
        c.arg("build").args(release.then_some("--release")).arg(&source).arg("-o").arg(&out);
        let built = c.output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let running = start(&out, "on");
        let pid = running.0.id().to_string();
        let text = run(&["profile", "heap", &pid, "-o", "one.dovyrec", "--top", "100"]);
        let kept = std::fs::read_to_string(tmp.join("one.dovyrec")).unwrap().replace('\\', "/");
        // The blocks at the end of a path that starts as `steps`.
        let held = |steps: &[&str], within: &str| {
            kept.lines()
                .filter(|l| {
                    let mut parts = l.split('\t');
                    parts.next().is_some_and(|p| p.starts_with("held "))
                        && steps.iter().all(|s| parts.next() == Some(s))
                        && l.contains(within)
                })
                .map(|l| l.split([' ', '\t']).nth(1).unwrap().parse::<u64>().unwrap())
                .sum::<u64>()
        };
        // A variable that is no longer used may still show one of them, which
        // is then nearer to the function than to the list, or the list itself.
        let nearly = |n: u64, all: u64| assert!((all - 5..=all).contains(&n), "{n} of {all}: {text}");
        nearly(held(&["[Item]", "[List<Item>]"], "\tkeep heap/holds.dovy:"), 20_000);
        nearly(held(&["[text or numbers of Item]", "[Item]", "[List<Item>]"], "\tkeep "), 20_000);
        nearly(held(&["[Item]", "[List<Item>]"], "\tcompute heap/holds.dovy:"), 700);
        nearly(held(&["[text or numbers of List<Entry>]", "[List<Entry>]"], ""), 3000);
        assert!(held(&["[List<Entry>]"], "(lazy let)") == 1 || held(&["[List<Entry>]"], "\tmain ") == 1, "{text}");
        // What a loop left in registers may still show one of the twins.
        assert!((98..=100).contains(&(held(&["[Twin]"], ""))), "{text}");
        assert!(held(&["[Twin]"], "(held only by each other)") >= 96, "{text}");
        assert!(text.contains("Item < List<Item> < ") && text.contains("keep (heap/holds.dovy:"), "{text}");
        // The blocks of every path are those the allocator counts.
        let (first, rest) = kept.split_once('\n').unwrap();
        let sum: u64 = rest.lines().map(|l| l.split(' ').nth(1).unwrap().parse::<u64>().unwrap()).sum();
        assert_eq!(first.split(' ').nth(1).unwrap(), sum.to_string(), "{first}");
        // The program goes on, and a second look says the same.
        run(&["profile", "heap", &pid, "--for", "200ms", "--all", "-o", "two.dovyrec"]);
        let text = run(&["profile", "diff", "one.dovyrec", "two.dovyrec"]);
        assert!(text.contains("live, by type"), "{text}");
        assert!(run(&["monitor", &pid, "--once"]).contains("Processor"));
    }
    let json = run(&["profile", "export", "one.dovyrec", "--format", "json", "-o", "-"]);
    for w in ["\"kind\":\"heap\"", "\"unit\":\"bytes\"", "\"unit\":\"blocks\"", "\"name\":\"[Shelf]\"", "Heap snapshot"]
    {
        assert!(json.contains(w), "no `{w}`: {json}");
    }
    let text = run(&["profile", "show", "one.dovyrec"]);
    assert!(text.contains("blocks live") && text.contains("Item < List<Item>"), "{text}");
}

/// The tool takes the place of `dovy`, so that what an editor or a terminal
/// sends to `dovy` reaches it, with the arguments as they were.
#[cfg(unix)]
#[test]
fn the_tool_takes_the_place_of_dovy() {
    use std::os::unix::fs::PermissionsExt;
    let tool = Path::new(env!("CARGO_TARGET_TMPDIR")).join("tells-its-id");
    std::fs::write(&tool, "#!/bin/sh\necho \"$$|$1|$2|$#\"\nexit 7\n").unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let child = dovy().args(["profile", "a b", ""]).env("DOVY_MONITOR", &tool).stdout(Stdio::piped()).spawn().unwrap();
    let id = child.id();
    let out = child.wait_with_output().unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), format!("{id}|profile|a b|3\n"));
    assert_eq!(out.status.code(), Some(7));
}

/// `[profile] flight-recorder` in `dovy.toml`: off, back on by the
/// environment for one run, and how often it looks; a changed setting is in
/// the next build.
#[test]
fn the_flight_recorder_follows_the_manifest() {
    let app = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recorder-settings");
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("src/main.dovy"),
        "fun main() {\n    print(\"started\")\n    async { sleep(60s) }\n    let end = Instant.now() + 60s\n    var x = 1\n    \
         while Instant.now() < end {\n        for i in 0..<100000 {\n            x = (x * 31 + i) % 1000003\n        }\n    }\n    \
         print(x)\n}\n"
            .replace("fun main", "import time.Instant\n\nfun main"),
    )
    .unwrap();
    let tool = build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor"), "dovy-monitor-settings");
    // The looks of the first 1.5 seconds or more, or what refused them.
    let dump = |setting: &str, env: Option<&str>| {
        std::fs::write(
            app.join("dovy.toml"),
            format!("[package]\nname = \"looked\"\nversion = \"0.1.0\"\n\n[profile]\n{setting}\n"),
        )
        .unwrap();
        let looked = format!("looked{}", std::env::consts::EXE_SUFFIX);
        let built = dovy().args(["build", "-o", &looked]).current_dir(&app).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let mut c = Command::new(app.join(&looked));
        c.env_remove("DOVY_FLIGHT_RECORDER").stdout(Stdio::piped());
        if let Some(v) = env {
            c.env("DOVY_FLIGHT_RECORDER", v);
        }
        let mut child = Running(c.spawn().unwrap());
        // The time counts from when it runs: macOS may hold back the first
        // start of a new executable for seconds.
        let mut line = String::new();
        std::io::BufReader::new(child.0.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line, "started\n");
        std::thread::sleep(std::time::Duration::from_millis(1600));
        let to = app.join("looked.dovyrec");
        let _ = std::fs::remove_file(&to);
        let out = dovy()
            .env("DOVY_MONITOR", &tool)
            .args(["profile", "dump", &child.0.id().to_string(), "-o"])
            .arg(&to)
            .output()
            .unwrap();
        let text = std::fs::read_to_string(&to).unwrap_or_default();
        // How long ago each look found `main` running, and the shortest
        // time between two of them, in milliseconds.
        let at: Vec<i64> = text
            .lines()
            .filter(|l| l.starts_with("cpu ") && l.contains("\tmain "))
            .map(|l| l.split([' ', '\t']).nth(1).unwrap().parse().unwrap())
            .collect();
        let gap = at.windows(2).map(|w| (w[0] - w[1]) / 1_000_000).min();
        (at.len(), gap, String::from_utf8_lossy(&out.stderr).into_owned())
    };
    let (n, _, said) = dump("flight-recorder = false", None);
    assert!(n == 0 && said.contains("the flight recorder is off"), "{n} {said}");
    let (n, _, said) = dump("flight-recorder = false", Some("on"));
    assert!(n > 0, "{said}");
    // A look may be late on a busy machine, never early.
    let (n, gap, said) = dump("flight-recorder = { rate = 2, size = \"1 MB\" }", None);
    assert!(n > 1 && gap >= Some(400), "{n} {gap:?} {said}");
    let (n, gap, said) = dump("flight-recorder = { rate = 100 }", None);
    assert!(n > 1 && gap < Some(40), "{n} {gap:?} {said}");
}

/// `[profile] monitor = false` in `dovy.toml` (chapter 20.6): the program
/// is built without what answers `dovy monitor`, is smaller for it, runs
/// the same and is told apart; without the setting it answers.
#[test]
fn a_program_is_built_without_the_monitor_when_asked() {
    let app = Path::new(env!("CARGO_TARGET_TMPDIR")).join("monitor-setting");
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(app.join("src/main.dovy"), "fun main() {\n    print(\"started\")\n    sleep(60s)\n}\n").unwrap();
    let tool = build(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tools/monitor"), "dovy-monitor-setting");
    // The size of the program built with `setting`, and what
    // `dovy monitor` says of it while it runs.
    let watched = |setting: &str| {
        std::fs::write(
            app.join("dovy.toml"),
            format!("[package]\nname = \"quiet\"\nversion = \"0.1.0\"\n\n[profile]\n{setting}\n"),
        )
        .unwrap();
        let quiet = format!("quiet{}", std::env::consts::EXE_SUFFIX);
        let built = dovy().args(["build", "--release", "-o", &quiet]).current_dir(&app).output().unwrap();
        assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
        let size = std::fs::metadata(app.join(&quiet)).unwrap().len();
        let mut c = Command::new(app.join(&quiet));
        c.env_remove("DOVY_DIAGNOSTICS").stdout(Stdio::piped());
        let mut child = Running(c.spawn().unwrap());
        let mut line = String::new();
        std::io::BufReader::new(child.0.stdout.as_mut().unwrap()).read_line(&mut line).unwrap();
        assert_eq!(line, "started\n");
        let pid = child.0.id().to_string();
        let out = dovy().env("DOVY_MONITOR", &tool).args(["monitor", &pid, "--once"]).output().unwrap();
        assert!(child.0.try_wait().unwrap().is_none(), "attaching ended the program built with `{setting}`");
        (size, String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr))
    };
    let (with, said) = watched("monitor = true");
    assert!(said.contains("Fibers"), "{said}");
    let (without, said) = watched("monitor = false");
    assert!(said.contains("does not answer") && said.contains("monitor = false"), "{said}");
    assert!(without + 30_000 < with, "{without} bytes without the monitor, {with} with it");
    std::fs::write(
        app.join("dovy.toml"),
        "[package]\nname = \"quiet\"\nversion = \"0.1.0\"\n\n[profile]\nmonitor = 1\n",
    )
    .unwrap();
    let refused = dovy().arg("build").current_dir(&app).output().unwrap();
    assert!(String::from_utf8_lossy(&refused.stderr).contains("monitor = 1: write true or false"));
}
