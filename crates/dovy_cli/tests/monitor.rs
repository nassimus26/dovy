// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy monitor` and `dovy profile` (chapters 20.6 and 20.9) on a program
//! that runs: its figures, its fibers' stacks, and the three profilers,
//! which must find where the program spends its time, waits and allocates.

#![cfg(any(target_os = "macos", target_os = "linux", windows))]

use std::env::consts::EXE_SUFFIX;
use std::io::{BufRead as _, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::OnceLock;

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
    // Two builds of one project at once write the same objects.
    static BUILDING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}{EXE_SUFFIX}"));
    let built = dovy().arg("build").arg(source).arg("-o").arg(&out).output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    out
}

/// `dovy-monitor`, built once: the tests run side by side, and two builds of
/// one project write the same object file.
fn tool() -> PathBuf {
    static TOOL: OnceLock<PathBuf> = OnceLock::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/monitor");
    TOOL.get_or_init(|| build(&source, "dovy-monitor")).clone()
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
    let tool = tool();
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
    // Each fiber under the one that started it, and what it does.
    let text = ok(&["monitor", &pid, "--tasks"], &["4 fibers: ", " sleeping", "\nmain (running)"]);
    let arms: Vec<&str> =
        text.lines().filter(|l| l.starts_with("├─ main.<lambda:") || l.starts_with("└─ main.<lambda:")).collect();
    assert_eq!(arms.len(), 3, "the tasks of `main` are not under it: {text}");
    ok(&["monitor", &pid, "--memory"], &[" live blocks, ", "Item < List<Item> < "]);
    let recording = tmp.join("tasks.dovyrec");
    let recording = recording.to_str().unwrap();
    ok(&["profile", "tasks", &pid, "--for", "1s", "-o", recording], &["at a time", "sleeping", "└─ main.<lambda:"]);
    let folded = tmp.join("tasks.folded");
    ok(&["profile", "export", recording, "--format", "folded", "-o", folded.to_str().unwrap()], &[]);
    let folded = std::fs::read_to_string(folded).unwrap();
    assert!(folded.lines().any(|l| l.starts_with("main;main.<lambda:") && l.contains("compete;Box.")), "{folded}");
    let recording = tmp.join("watched.dovyrec");
    let recording = recording.to_str().unwrap();
    let text = ok(&["profile", "cpu", &pid, "--for", "1s", "-o", recording], &["hot", "Box.slow", "samples"]);
    let first: Vec<&str> = text.lines().filter(|l| l.contains('%')).take(2).collect();
    assert!(first.iter().any(|l| l.ends_with(" hot")), "`hot` is not among the first two: {text}");
    assert!(first.iter().any(|l| l.ends_with(" Box.slow")), "`Box.slow` is not among the first two: {text}");
    ok(&["profile", "show", recording], &["hot"]);
    // Another tool that looks and leaves does not end the recording.
    let both = tmp.join("both.dovyrec");
    let mut cpu = dovy();
    cpu.env("DOVY_MONITOR", &tool).args(["profile", "cpu", &pid, "--for", "1s", "-o"]).arg(&both);
    let cpu = cpu.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    for _ in 0..3 {
        std::thread::sleep(std::time::Duration::from_millis(200));
        ok(&["monitor", &pid, "--stacks"], &["main ("]);
    }
    let out = cpu.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let ran = text.lines().find(|l| l.contains(" samples in ")).unwrap_or_else(|| panic!("{text}"));
    assert!(ran.ends_with(" s") && !ran.ends_with(" ms"), "the recording ended with another tool: {text}");
    // The source with the share of each line: the loop of `hot` has most.
    let text = ok(&["profile", "annotate", recording, "watched.dovy"], &["watched.dovy\n", "own   total", "..."]);
    let hot = PROGRAM.lines().position(|l| l.contains("1103515245")).unwrap() + 1;
    let line = text.lines().find(|l| l.contains(&format!(" {hot}  "))).unwrap_or_else(|| panic!("{text}"));
    assert!(line.contains("1103515245") && line.contains('%'), "{line}");
    ok(&["profile", "annotate", recording, "--source", "/nowhere"], &["watched.dovy"]);
    assert!(!run(&["profile", "annotate", recording, "other.dovy"]).0);
    // Every live block by its type, and what holds it.
    let heap = tmp.join("heap.dovyrec");
    let heap = heap.to_str().unwrap();
    ok(&["profile", "heap", &pid, "-o", heap], &[" live blocks, ", "  Item\n", "Item < List<Item> < "]);
    ok(&["profile", "show", heap], &["Item < List<Item> < "]);
    let later = tmp.join("later.dovyrec");
    let later = later.to_str().unwrap();
    ok(&["profile", "heap", &pid, "-o", later], &[]);
    ok(&["profile", "diff", heap, later], &[]);
    assert!(!run(&["profile", "diff", recording, heap]).0, "a heap was compared with a recording of the processor");
    let folded = tmp.join("watched.folded");
    ok(&["profile", "export", recording, "--format", "folded", "-o", folded.to_str().unwrap()], &[]);
    assert!(std::fs::read_to_string(folded).unwrap().contains("main;hot "));
    let page = tmp.join("watched.html");
    let page = page.to_str().unwrap();
    ok(&["profile", "locks", &pid, "--for", "1s", "-o", page], &["lock: Box.", "lock held by", "Box.rest ("]);
    let locks = tmp.join("watched.dovyrec");
    ok(&["profile", "show", locks.to_str().unwrap()], &["lock: Box.", "lock held by"]);
    let wall = tmp.join("wall.dovyrec");
    let wall = wall.to_str().unwrap();
    ok(&["profile", "wall", &pid, "--for", "1s", "-o", wall], &["(sleeping)", "hot"]);
    ok(&["profile", "show", wall], &["(sleeping)"]);
    // Every allocation: on a busy machine the few samples of a second may
    // all fall on the texts.
    ok(&["profile", "memory", &pid, "--for", "1s", "--all", "-o", page], &["build (", "Item"]);
    assert!(std::fs::read_to_string(page).unwrap().contains("build"));
    let memory = tmp.join("watched.dovyrec");
    let memory = memory.to_str().unwrap();
    ok(&["profile", "show", memory], &["still live, by type", "Item"]);
    let text = ok(&["profile", "diff", memory, memory], &["change"]);
    assert!(!text.contains("Item"), "a recording differs from itself: {text}");
    assert!(!run(&["profile", "diff", memory, wall]).0, "a memory recording was compared with another kind");
    ok(&["monitor", &pid, "--once"], &["Processor"]);
    the_page_shows_the_program(&tool, &pid);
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

    // One that refuses goes on, and a process that is none is told apart.
    let mut closed = start(&program, "off");
    let pid = closed.0.id().to_string();
    let (done, text) = run(&["monitor", &pid, "--once"]);
    assert!(!done && text.contains("does not answer"), "{text}");
    assert!(closed.0.try_wait().unwrap().is_none(), "attaching ended the program");
}

/// `dovy monitor PID --web`: the figures, two snapshots of the heap
/// compared, the tasks and a profile, and nothing for another site.
fn the_page_shows_the_program(tool: &Path, pid: &str) {
    // Not through `dovy`, which it would outlive.
    let mut page = Command::new(tool).args(["monitor", pid, "--web"]).stdout(Stdio::piped()).spawn().unwrap();
    let mut address = String::new();
    std::io::BufReader::new(page.stdout.take().unwrap()).read_line(&mut address).unwrap();
    let page = Running(page);
    let host = address.trim().strip_prefix("http://").unwrap().to_string();
    let ask = |method: &str, path: &str, head: &str| {
        let mut s = std::net::TcpStream::connect(&host).unwrap();
        write!(s, "{method} {path} HTTP/1.1\r\n{head}Content-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        let mut text = String::new();
        s.read_to_string(&mut text).unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (head.split(' ').nth(1).unwrap().to_string(), body.replace("\\u003c", "<"))
    };
    let own = format!("Host: {host}\r\n");
    let does = format!("{own}X-Dovy-Monitor: 1\r\n");
    let get = |path: &str, wanted: &str| {
        let (status, body) = ask("GET", path, &own);
        assert!(status == "200" && body.contains(wanted), "{path}: {status} {body}");
        body
    };
    let post = |path: &str| assert_eq!(ask("POST", path, &does).0, "200", "{path}");
    get("/", "Take a snapshot");
    get("/stats", "scheduler.switches");
    get("/tasks", "\"name\":\"main.<lambda:");
    post("/heap");
    post("/heap");
    get("/heap?of=1", "Item < List<Item> < ");
    get("/heap?of=2&since=1", "live, by type");
    get("/heap.dovyrec?of=2", "heap ");
    for (what, wanted) in [("cpu", "hot"), ("tasks", "sleeping"), ("locks", "lock: Box."), ("memory", "build (")] {
        post(&format!("/profile/start?what={what}"));
        std::thread::sleep(std::time::Duration::from_secs(1));
        get("/profile", "\"running\":true");
        post("/profile/stop");
        get("/profile", wanted);
        get("/profile.dovyrec", "\n");
    }
    // Another site may reach the port, by its own name or without a header
    // that a page of its own cannot send.
    assert_eq!(ask("GET", "/stats", "Host: other.test\r\n").0, "403");
    assert_eq!(ask("POST", "/heap", &own).0, "403");
    drop(page);
}

/// `--remote` (chapter 20.6): a program that serves its diagnostics is
/// watched and profiled over the network, by whoever has the token or a
/// certificate, and by nobody else.
#[test]
fn a_program_is_watched_over_the_network() {
    let tmp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("remote");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    // The certificates of the test of mutual TLS, as files.
    let made = include_str!("../../../tests/conformance/run/security_mutual_tls.dovy");
    let pem = |name: &str, of: &str, kind: &str| {
        let start = format!("const {of} = \"");
        let hex = made.lines().find_map(|l| l.strip_prefix(&start)).unwrap().trim_end_matches('"');
        let der: Vec<u8> =
            (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap()).collect();
        const DIGITS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut text = String::new();
        for part in der.chunks(3) {
            let n = part.iter().fold(0u32, |n, b| n << 8 | u32::from(*b)) << (8 * (3 - part.len()));
            for i in 0..4 {
                let digit = DIGITS[(n >> (18 - 6 * i)) as usize & 63] as char;
                text.push(if i <= part.len() { digit } else { '=' });
            }
        }
        let path = tmp.join(name);
        std::fs::write(&path, format!("-----BEGIN {kind}-----\n{text}\n-----END {kind}-----\n")).unwrap();
        path.to_str().unwrap().to_string()
    };
    let (ca, cert) = (pem("ca.pem", "OURS", "CERTIFICATE"), pem("client.pem", "BILLING", "CERTIFICATE"));
    let key = pem("client.key", "BILLING_KEY", "PRIVATE KEY");
    pem("server.pem", "SERVER", "CERTIFICATE");
    pem("server.key", "SERVER_KEY", "PRIVATE KEY");
    let token = tmp.join("token");
    std::fs::write(&token, "5f1d0c8e7b6a493827160594837261f0\n").unwrap();
    let token = token.to_str().unwrap();
    let source = tmp.join("served.dovy");
    std::fs::write(
        &source,
        r#"import fs
import net.tls.{TlsServerConfig, TrustStore}
import runtime.remote

fun busy() {
    var x = 1
    while true {
        for i in 0..<3000000 {
            x = (x * 31 + i) % 1000003
        }
        sleep(1ms)
    }
}

fun text(path: String): String = fs.readText(path).ok() ?? fail("no $path")

fun main(args: List<String>) {
    let tls = TlsServerConfig.fromPem(text("${args[0]}/server.pem"), text("${args[0]}/server.key")).ok() ?? fail("tls")
    let clients = TrustStore.fromPem(text("${args[0]}/ca.pem"))
    async { busy() }
    async { remote.serve(args[1].toInt() ?? 0, token = text("${args[0]}/token").trim()) }
    _ = remote.serve(args[2].toInt() ?? 0, tls = tls.copy(clients = clients))
}
"#,
    )
    .unwrap();
    let program = build(&source, "remote/served");
    let tool = tool();
    // Two ports that are free now.
    let free = || std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port().to_string();
    let (plain, mutual) = (free(), free());
    let child = Command::new(&program).arg(&tmp).args([&plain, &mutual]).spawn().unwrap();
    let served = Running(child);
    for port in [&plain, &mutual] {
        let up = || std::net::TcpStream::connect(format!("127.0.0.1:{port}")).is_ok();
        assert!((0..100).any(|_| up() || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            false
        }));
    }
    let run = |args: &[&str]| {
        let out = Command::new(&tool).args(args).current_dir(&tmp).env_remove("DOVY_MONITOR_TOKEN").output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr))
    };
    let (plain, mutual) = (format!("http://localhost:{plain}"), format!("https://localhost:{mutual}"));
    let token = ["--remote", &plain, "--token-file", token];
    let certificate = ["--remote", &mutual, "--ca", &ca, "--cert", &cert, "--key", &key];
    for access in [&token[..], &certificate[..]] {
        for (what, wanted) in [
            (&["monitor", "--once"][..], "The program at localhost:"),
            (&["monitor", "--tasks"], "main.<lambda:"),
            (&["monitor", "--memory"], " live blocks, "),
            (&["profile", "cpu", "--for", "1s"], " busy"),
            (&["profile", "heap"], " live blocks, "),
        ] {
            let (done, text) = run(&[what, access].concat());
            assert!(done && text.contains(wanted), "{what:?} {access:?}: {text}");
        }
    }
    let refused = |args: &[&str], why: &str| {
        let (done, text) = run(&[&["monitor", "--once"], args].concat());
        assert!(!done && text.contains(why), "{args:?}: {text}");
    };
    refused(&token[..2], "asks for a token");
    refused(&["--remote", &plain, "--token-file", &key], "not one word");
    let wrong = tmp.join("wrong");
    std::fs::write(&wrong, "5f1d0c8e7b6a493827160594837261f1\n").unwrap();
    refused(&["--remote", &plain, "--token-file", wrong.to_str().unwrap()], "refused the token");
    refused(&certificate[..4], "bad_certificate");
    refused(&["--remote", &mutual], "trusted root");
    refused(&["--remote", "http://192.0.2.1:9465"], "is not encrypted");
    drop(served);
}

/// A program that records itself, until a file is there: the samples that
/// it kept are written to another.
const RECORDS_ITSELF: &str = r#"import fs
import os
import perf.{profile}

fun work(n: Int): Int {
    var s = 0
    for i in 0..<n {
        s = (s * 31 + i) % 1000003
    }
    return s
}

fun main() {
    let dir = os.env("DOVY_TEST_DIR") ?? ""
    let p = profile(rate = 1000) {
        _ = fs.writeText("$dir/started", "")
        while not fs.exists("$dir/enough") {
            _ = work(1000000)
        }
        for _ in 0..<50 {
            _ = work(3000000)
        }
    }
    _ = fs.writeText("$dir/kept.new", "${p.samples} ${p.share("work") > 90.0}")
    _ = fs.rename("$dir/kept.new", "$dir/kept")
    while true {
        _ = work(1000000)
    }
}
"#;

/// A tool does not take over the recording that a program makes of itself
/// (chapter 19.14), nor stop it as it leaves, and records once that ended.
#[test]
fn a_tool_leaves_a_programs_own_profile_alone() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("records-itself");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let source = dir.join("itself.dovy");
    std::fs::write(&source, RECORDS_ITSELF).unwrap();
    let program = build(&source, "itself");
    let child = Command::new(&program)
        .env("DOVY_TEST_DIR", &dir)
        .env("DOVY_DIAGNOSTICS", "on")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let child = Running(child);
    let pid = child.0.id().to_string();
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !dir.join("started").exists() {
        assert!(std::time::Instant::now() < until, "the program did not start");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let tool = tool();
    let cpu = || {
        let args = ["profile", "cpu", &pid, "--for", "1s", "-o", "of-itself.dovyrec"];
        let out = dovy().args(args).env("DOVY_MONITOR", &tool).output().unwrap();
        (out.status.success(), String::from_utf8(out.stdout).unwrap() + &String::from_utf8_lossy(&out.stderr))
    };
    let (done, text) = cpu();
    assert!(!done && text.contains("the program is recording itself"), "{text}");
    std::fs::write(dir.join("enough"), "").unwrap();
    let kept = dir.join("kept");
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !kept.exists() {
        assert!(std::time::Instant::now() < until, "the program did not end its profile");
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let kept = std::fs::read_to_string(&kept).unwrap();
    let (samples, right) = kept.split_once(' ').unwrap();
    assert!(samples.parse::<u32>().unwrap() > 300 && right == "true", "the program's profile was cut short: {kept}");
    let (done, text) = cpu();
    assert!(done && text.contains(" work"), "{text}");
}

/// `[profile] flight-recorder` in `dovy.toml`: off, back on by the
/// environment for one run, and how often it looks; a changed setting is in
/// the next build.
#[test]
fn the_flight_recorder_follows_the_manifest() {
    let app = Path::new(env!("CARGO_TARGET_TMPDIR")).join("recorder-settings");
    let looked = format!("looked{EXE_SUFFIX}");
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
    let tool = tool();
    // The looks of the first 1.5 seconds or more, or what refused them.
    let dump = |setting: &str, env: Option<&str>| {
        std::fs::write(
            app.join("dovy.toml"),
            format!("[package]\nname = \"looked\"\nversion = \"0.1.0\"\n\n[profile]\n{setting}\n"),
        )
        .unwrap();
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
    let quiet = format!("quiet{EXE_SUFFIX}");
    let _ = std::fs::remove_dir_all(&app);
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(app.join("src/main.dovy"), "fun main() {\n    print(\"started\")\n    sleep(60s)\n}\n").unwrap();
    let tool = tool();
    // The size of the program built with `setting`, and what
    // `dovy monitor` says of it while it runs.
    let watched = |setting: &str| {
        std::fs::write(
            app.join("dovy.toml"),
            format!("[package]\nname = \"quiet\"\nversion = \"0.1.0\"\n\n[profile]\n{setting}\n"),
        )
        .unwrap();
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
