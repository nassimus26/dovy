// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4), stage 2: the order of the ordered
//! operations. A program of several fibers, whose lines come out in an
//! order that changes from run to run, is recorded once and replays to
//! the same lines in the same order, on one carrier. `dovy replay --until
//! N` stops at an operation; timeouts fire where they fired; atomics and
//! lock-free collections replay step by step.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A program may hang: none runs without a limit.
const LIMIT: Duration = Duration::from_secs(600);

fn finish(mut command: Command) -> Output {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("dovy starts");
    // Read while it runs: a pipe that is full stops a program that prints.
    let reading = [
        read_all(child.stdout.take().expect("its output is a pipe")),
        read_all(child.stderr.take().expect("its errors are a pipe")),
    ];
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
    let [stdout, stderr] = reading.map(|r| r.join().expect("the output can be read"));
    Output { status, stdout, stderr }
}

fn read_all(mut from: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut all = Vec::new();
        from.read_to_end(&mut all).expect("the output can be read");
        all
    })
}

fn dovy(dir: &Path, words: &[&str]) -> Output {
    dovy_with(dir, words, &[])
}

fn dovy_with(dir: &Path, words: &[&str], env: &[(&str, &str)]) -> Output {
    let mut c = Command::new(option_env!("DOVY_RECORDER").unwrap_or(env!("CARGO_BIN_EXE_dovy")));
    c.args(words).current_dir(dir).env("NO_COLOR", "1").envs(env.iter().copied());
    finish(c)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

fn project(name: &str, program: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dovy-recorded-order-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), program).unwrap();
    dir
}

/// Record the program, then replay it twice: the same lines, in the same
/// order, and the same status. The recorded lines.
fn replays(dir: &Path, status: i32) -> String {
    replays_with(dir, status, &[])
}

fn replays_with(dir: &Path, status: i32, env: &[(&str, &str)]) -> String {
    let first = dovy_with(dir, &["run", "--record", "t.dovytrace", "t.dovy"], env);
    let (out, err) = (text(&first.stdout), text(&first.stderr));
    assert_eq!(first.status.code(), Some(status), "{err}");
    assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
    for _ in 0..2 {
        let again = dovy_with(dir, &["replay", "t.dovytrace"], env);
        let err = text(&again.stderr);
        assert_eq!(again.status.code(), Some(status), "{err}");
        assert_eq!(text(&again.stdout), out, "{err}");
        assert!(err.contains("Replayed "), "{err}");
    }
    out
}

/// The kinds of ordered operation the tests look for, as
/// `src/compiler-rs/dovy_runtime/src/record.rs` numbers them.
const CANCEL: u8 = 0x45;
const FAILED: u8 = 0x46;
const DEADLOCK: u8 = 0x61;
const ARM: u8 = 0x68;
const DISARM: u8 = 0x69;
const FIRE: u8 = 0x6A;

/// An ordered operation of a recording, with its number, from 1.
#[derive(Debug, Clone, Copy)]
struct Step {
    number: usize,
    kind: u8,
    fiber: u64,
    object: u64,
    value: u64,
}

/// The ordered operations of the recording, which say what a run did where
/// its output does not. The inputs are counted and left out.
fn steps(dir: &Path) -> Vec<Step> {
    let bytes = std::fs::read(dir.join("t.dovytrace")).unwrap();
    // The magic, the format, the stage, the hash keys, the key's digest.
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
    let mut out = Vec::new();
    let mut count = 0;
    while at < bytes.len() {
        let kind = bytes[at];
        at += 1;
        count += 1;
        let (fiber, object) = (number(&mut at), number(&mut at));
        if (0x40..0xf0).contains(&kind) {
            let value = number(&mut at);
            out.push(Step { number: count, kind, fiber, object, value });
        } else {
            at += 8;
            at += number(&mut at) as usize;
        }
    }
    out
}

/// Six fibers and a reader: each line a fiber prints holds its turn on a
/// shared counter, so the lines and their order change from run to run.
const WORKERS: &str = "shared class Board {
    var turns = 0

    pub fun add(): Int {
        turns += 1
        return turns
    }

    pub get total: Int = turns
}

fun work(n: Int): Int {
    var x = n
    for i in 0..<20000 {
        x = (x * 31 + i) % 1000003
    }
    return x
}

fun main() {
    let board = Board()
    let results = Channel<String>(capacity = 3)
    var tasks: List<Task<Unit>> = []
    for w in 0..<6 {
        tasks.add(async {
            for step in 0..<5 {
                let x = work(w * 100 + step)
                let turn = board.add()
                print(\"worker $w step $step turn $turn x $x\")
                results.send(\"w$w s$step t$turn\")
                if step % 2 == 0 {
                    sleep(1ms)
                }
            }
        })
    }
    let reader = async {
        var seen = 0
        while seen < 30 {
            let r = results.receive() ?? break
            seen += 1
            print(\"got $r\")
        }
        seen
    }
    for t in tasks {
        await t
    }
    print(\"read ${await reader} total ${board.total}\")
}
";

#[test]
fn fibers_replay_in_the_recorded_order() {
    let dir = project("workers", WORKERS);
    // Two recordings: each replays to its own lines.
    for _ in 0..2 {
        let out = replays(&dir, 0);
        assert_eq!(out.lines().count(), 61, "{out}");
        assert!(out.ends_with("read 30 total 30\n"), "{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// The other ordered operations: `locked(a, b)` from two fibers in
/// opposite orders, a `lazy let` four fibers read at once, `waitUntil`
/// on both sides of a box, and a task whose failure cancels its sibling
/// in its sleep.
const WAITS: &str = "shared class Account(var balance: Int) {
    pub get amount: Int = balance

    pub fun move(n: Int) {
        balance += n
    }
}

shared class Box {
    var value = 0

    pub fun put(v: Int) {
        waitUntil { value == 0 }
        value = v
    }

    pub fun take(): Int {
        waitUntil { value > 0 }
        let v = value
        value = 0
        return v
    }
}

fun slow(): Int {
    sleep(2ms)
    print(\"computed once\")
    return 42
}

lazy let answer = slow()

fun parse(text: String): Int {
    if text.byteCount > 3 {
        fail(\"cannot parse $text\")
    }
    return text.byteCount
}

fun main() {
    let a = Account(1000)
    let b = Account(1000)
    let there = async {
        for i in 0..<200 {
            locked(a, b) {
                a.move(-1)
                b.move(1)
            }
        }
        print(\"there done, a holds ${a.amount}\")
    }
    let back = async {
        for i in 0..<200 {
            locked(b, a) {
                b.move(-2)
                a.move(2)
            }
        }
        print(\"back done, a holds ${a.amount}\")
    }
    await there
    await back
    print(\"${a.amount} ${b.amount}\")

    var readers: List<Task<Int>> = []
    for i in 0..<4 {
        readers.add(async { answer + i })
    }
    for r in readers {
        print(\"answer ${await r}\")
    }

    let box = Box()
    let taker = async {
        var sum = 0
        for _ in 0..<20 {
            sum += box.take()
        }
        sum
    }
    let putter = async {
        for i in 1..10 {
            box.put(i)
        }
        print(\"first putter done\")
    }
    for i in 11..20 {
        box.put(i)
    }
    print(\"main put its ten\")
    await putter
    print(\"taken ${await taker}\")

    let r = catchFailure {
        let sleeper = async {
            sleep(30s)
            1
        }
        let failing = async { parse(\"abcdef\") }
        (await sleeper) + (await failing)
    }
    match r {
        Ok(v) -> print(\"ok $v\")
        Err(f) -> print(\"failed: ${f.message}\")
    }
}
";

#[test]
fn locks_conditions_lazy_values_and_cancellations_replay() {
    let dir = project("waits", WAITS);
    let out = replays(&dir, 0);
    assert!(out.contains("1200 800\n"), "{out}");
    assert_eq!(out.matches("computed once\n").count(), 1, "{out}");
    assert!(out.contains("taken 210\n"), "{out}");
    assert!(out.ends_with("failed: cannot parse abcdef\n"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Timeouts that fire and timeouts that do not: receivers that give up
/// after 300 microseconds while a sender sends in bursts, so that how
/// often each one timed out changes from run to run.
const TIMEOUTS: &str = "shared class Tally {
    var got = 0

    pub fun add() {
        got += 1
    }

    pub get count: Int = got
}

fun slow(label: String, steps: Int): String {
    for i in 1..steps {
        sleep(2ms)
    }
    return \"$label finished\"
}

fun main() {
    print(timeout(2s) { slow(\"quick\", 2) } ?? \"quick timed out\")
    print(timeout(10ms) { slow(\"long\", 50) } ?? \"long timed out\")
    let items = Channel<Int>(capacity = 2)
    let tally = Tally()
    var receivers: List<Task<Int>> = []
    for r in 0..<4 {
        receivers.add(async {
            var mine = 0
            var missed = 0
            while tally.count < 60 {
                let value = timeout(300us) { items.receive() ?? -1 } ?? -1
                if value >= 0 {
                    tally.add()
                    mine += 1
                } else {
                    missed += 1
                }
            }
            print(\"receiver $r took $mine and timed out $missed times\")
            mine
        })
    }
    let sender = async {
        for i in 0..<60 {
            items.send(i)
            if i % 7 == 0 {
                sleep(1ms)
            }
        }
    }
    await sender
    var total = 0
    for t in receivers {
        total += await t
    }
    print(\"received $total\")
    let nested = timeout(2s) {
        timeout(5ms) { slow(\"inner\", 100) } ?? \"inner timed out\"
    }
    print(nested ?? \"outer timed out\")
}
";

#[test]
fn timeouts_fire_in_a_replay_where_they_fired_in_the_recorded_run() {
    let dir = project("timeouts", TIMEOUTS);
    for _ in 0..2 {
        let out = replays(&dir, 0);
        assert!(out.starts_with("quick finished\nlong timed out\n"), "{out}");
        assert!(out.ends_with("received 60\ninner timed out\n"), "{out}");
        assert_eq!(out.matches("receiver ").count(), 4, "{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Waits whose outcome arrival does not decide. First two waiters, each
/// known to wait before the next step, since the count changes under the
/// lock that the wait lets go: the first needs more than the balance gets,
/// so the second is the one woken. Then eight fibers that wait for
/// different amounts, woken in an order that changes from run to run.
const CHOSEN: &str = "shared class Pot {
    var balance = 0
    var arrived = 0

    pub fun put(n: Int) {
        balance += n
    }

    pub fun take(n: Int): Int {
        arrived += 1
        waitUntil { balance >= n }
        balance -= n
        return balance
    }

    pub get waiting: Int = arrived
}

fun until(pot: Pot, n: Int) {
    while pot.waiting < n {
        sleep(1ms)
    }
}

fun main() {
    let two = Pot()
    let large = async {
        print(\"large leaves ${two.take(100)}\")
    }
    until(two, 1)
    let small = async {
        print(\"small leaves ${two.take(10)}\")
    }
    until(two, 2)
    two.put(20)
    await small
    two.put(90)
    await large

    let pot = Pot()
    var takers: List<Task<Unit>> = []
    for i in 0..<8 {
        takers.add(async {
            for _ in 0..<5 {
                let left = pot.take((8 - i) * 10)
                print(\"taker $i leaves $left\")
            }
        })
    }
    for _ in 0..<180 {
        pot.put(10)
        sleep(50us)
    }
    for t in takers {
        await t
    }
}
";

#[test]
fn the_waiter_chosen_replays() {
    let dir = project("chosen", CHOSEN);
    let out = replays(&dir, 0);
    assert!(out.starts_with("small leaves 10\nlarge leaves 0\n"), "{out}");
    assert_eq!(out.matches("taker ").count(), 40, "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The conformance program of late cancellations, whose output alone does
/// not say that a request nobody sees was made: a runtime that never made
/// it would print the same. Its recording says it. On one carrier, where
/// the program's other fiber makes the scheduler run while a block
/// computes, each request is made inside the block it is meant for, and
/// the replay makes it there again.
#[test]
fn cancellations_seen_late_or_never_are_recorded_and_replayed() {
    let dir = project("late", include_str!("../../../../tests/conformance/run/late_cancellation.dovy"));
    let env = [("DOVY_THREADS", "1")];
    let out = replays_with(&dir, 0, &env);
    let expected = include_str!("../../../../tests/conformance/run/late_cancellation.out").replace("\r\n", "\n");
    assert_eq!(out, expected);

    let all = steps(&dir);
    let shown: Vec<Step> =
        all.iter().filter(|s| [CANCEL, FAILED, ARM, DISARM, FIRE].contains(&s.kind)).copied().collect();
    let find = |after: usize, what: &str, wanted: &dyn Fn(&Step) -> bool| {
        *shown.iter().find(|s| s.number > after && wanted(s)).unwrap_or_else(|| panic!("no {what}: {shown:?}"))
    };
    // A timeout that nobody sees fires on `main` before it is disarmed.
    let armed = find(0, "timeout", &|s| s.kind == ARM);
    let unseen = find(armed.number, "firing of the first timeout", &|s| s.kind == FIRE && s.value == armed.value);
    let left = find(armed.number, "end of the first timeout", &|s| s.kind == DISARM);
    assert!(unseen.object == 0 && unseen.number < left.number, "{shown:?}");

    // The outer timeout fires inside the inner one.
    let outer = find(left.number, "outer timeout", &|s| s.kind == ARM);
    let inner = find(outer.number, "inner timeout", &|s| s.kind == ARM);
    let fired = find(outer.number, "firing of the outer timeout", &|s| s.kind == FIRE && s.value == outer.value);
    let left = find(inner.number, "end of the inner timeout", &|s| s.kind == DISARM);
    assert!(inner.number < fired.number && fired.number < left.number, "{shown:?}");

    // `cancel()` comes while the task is inside its timeout.
    let nested = find(left.number, "timeout of a task", &|s| s.kind == ARM && s.fiber != 0);
    let asked = find(nested.number, "cancellation of that task", &|s| s.kind == CANCEL && s.object == nested.fiber);
    let left = find(nested.number, "end of its timeout", &|s| s.kind == DISARM && s.fiber == nested.fiber);
    assert!(asked.fiber == 0 && asked.number < left.number, "{shown:?}");

    // The task that fails has failed when `main` cancels it.
    let failed = find(left.number, "failure of a task", &|s| s.kind == FAILED);
    let asked = find(0, "cancellation of that task", &|s| s.kind == CANCEL && s.object == failed.fiber);
    assert!(asked.fiber == 0 && failed.number < asked.number, "{shown:?}");

    // The replay makes the request nobody sees, as that operation.
    let n = unseen.number.to_string();
    let part = dovy_with(&dir, &["replay", "t.dovytrace", "--until", &n], &env);
    let err = text(&part.stderr);
    assert!(part.status.success(), "{err}");
    assert!(err.contains(&format!("dovy replay: reached operation {n}: a timeout firing")), "{err}");
    assert!(part.stdout.is_empty(), "the block has not ended: {}", text(&part.stdout));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every fiber waits and no lock is held in a cycle: the replay fails as
/// the recorded run did, with the same message, said once. Two carriers
/// could both find the deadlock, about one run in ten: hence several runs.
#[test]
fn a_program_where_every_fiber_waits_replays_its_deadlock() {
    let program = "fun main() {
    let a = Channel<Int>()
    let b = Channel<Int>()
    let other = async { b.receive() }
    print(\"both wait\")
    print(a.receive() ?? -1)
    print(await other)
}
";
    let dir = project("deadlock", program);
    // What the program wrote, without the line `dovy` adds after it.
    let failure = |err: &str| {
        let lines = err.lines().filter(|l| !l.starts_with("Recorded ") && !l.starts_with("Replayed "));
        lines.collect::<Vec<_>>().join("\n")
    };
    for _ in 0..20 {
        let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
        let err = text(&first.stderr);
        assert_eq!(first.status.code(), Some(70), "{err}");
        assert_eq!(text(&first.stdout), "both wait\n");
        assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
        let message = failure(&err);
        assert_eq!(message, "failure: deadlock: every fiber is waiting, and nothing can wake one");
        // The deadlock is the last thing the recording holds, once.
        let all = steps(&dir);
        assert_eq!(all.iter().filter(|s| s.kind == DEADLOCK).count(), 1, "{all:?}");
        assert_eq!(all.last().unwrap().kind, DEADLOCK, "{all:?}");

        let again = dovy(&dir, &["replay", "t.dovytrace"]);
        let err = text(&again.stderr);
        assert_eq!(again.status.code(), Some(70), "{err}");
        assert_eq!(text(&again.stdout), "both wait\n");
        assert!(err.contains("Replayed "), "{err}");
        assert_eq!(failure(&err), message, "{err}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_recording_without_a_name_has_the_one_of_the_program() {
    let program = "import math.{Random}\n\nfun main() {\n    print(Random().long())\n}\n";
    let dir = project("unnamed", program);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::rename(dir.join("t.dovy"), dir.join("src/main.dovy")).unwrap();
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"dice\"\nversion = \"0.1.0\"\n").unwrap();
    let first = dovy(&dir, &["run", "--record"]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let again = dovy(&dir, &["replay", "dice.dovytrace"]);
    assert_eq!(text(&again.stdout), text(&first.stdout), "{}", text(&again.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_task_that_fails_the_program_replays_with_its_status() {
    let program = "fun parse(text: String): Int {
    if text.byteCount > 3 {
        fail(\"cannot parse $text\")
    }
    return text.byteCount
}

fun main() {
    let short = async { parse(\"abc\") }
    let long = async {
        sleep(5ms)
        parse(\"abcdef\")
    }
    print(await short)
    print(await long)
    print(\"not reached\")
}
";
    let dir = project("fails", program);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
    let err = text(&first.stderr);
    assert_eq!(first.status.code(), Some(70), "{err}");
    assert!(err.contains("cannot parse abcdef"), "{err}");
    let again = dovy(&dir, &["replay", "t.dovytrace"]);
    let err = text(&again.stderr);
    assert_eq!(again.status.code(), Some(70), "{err}");
    assert_eq!(text(&again.stdout), text(&first.stdout));
    assert!(err.contains("cannot parse abcdef") && err.contains("Replayed "), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn until_stops_the_replay_at_an_operation() {
    let dir = project("until", WORKERS);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
    let out = text(&first.stdout);
    assert!(first.status.success(), "{}", text(&first.stderr));

    let mut shorter = String::new();
    for n in ["60", "200"] {
        let part = dovy(&dir, &["replay", "t.dovytrace", "--until", n]);
        let (lines, err) = (text(&part.stdout), text(&part.stderr));
        assert!(part.status.success(), "{err}");
        assert!(err.contains(&format!("dovy replay: reached operation {n}: ")), "{err}");
        assert!(err.contains(", by fiber ") && err.contains("t.dovy:"), "which fiber, and where: {err}");
        assert!(!err.contains("Replayed "), "{err}");
        // What ran is the start of the recorded run, and a later stop
        // holds an earlier one.
        assert!(out.starts_with(&lines) && lines.len() < out.len(), "{lines}");
        assert!(lines.starts_with(&shorter) && lines.len() > shorter.len(), "{lines}");
        shorter = lines;
    }
    // Past the last operation, the replay runs to its end.
    let whole = dovy(&dir, &["replay", "t.dovytrace", "--until", "1000000"]);
    assert!(whole.status.success(), "{}", text(&whole.stderr));
    assert_eq!(text(&whole.stdout), out);

    let none = dovy(&dir, &["replay", "t.dovytrace", "--until", "0"]);
    assert!(!none.status.success());
    assert!(text(&none.stderr).contains("operations are numbered from 1"), "{}", text(&none.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Atomics and lock-free collections: three producers and three consumers
/// on a queue, each consumer's digest made of what it took and of its
/// turns on an atomic counter, and a copy-on-write list that retires its
/// old contents. A program recorded or replayed is built so that the
/// runtime sees each atomic step.
const ATOMICS: &str = "import sync.*

shared class Item(pub let n: Int)

fun main() {
    let queue = ConcurrentQueue<Item>()
    let turn = Atomic<Int>(0)
    let log = CopyOnWriteList<Int>()
    var tasks: List<Task<Unit>> = []
    for p in 0..<3 {
        tasks.add(async {
            for i in 0..<40 {
                queue.push(Item(p * 100 + i))
                if i % 8 == 0 {
                    sleep(200us)
                }
            }
        })
    }
    for c in 0..<3 {
        tasks.add(async {
            var got = 0
            var mine = 0
            var spins = 0
            while got < 40 and spins < 2000000 {
                let x = queue.pop()
                if x == null {
                    spins += 1
                } else {
                    got += 1
                    mine = (mine * 31 + x.n + turn.add(1)) % 1000003
                    if got % 10 == 0 {
                        log.add(c)
                    }
                }
            }
            print(\"consumer $c took $got, digest $mine\")
        })
    }
    for t in tasks {
        await t
    }
    print(\"turns ${turn.load()}, left ${queue.count}, log ${log.snapshot()}\")
}
";

#[test]
fn atomics_and_lock_free_collections_replay() {
    let dir = project("atomics", ATOMICS);
    for _ in 0..2 {
        let out = replays(&dir, 0);
        assert_eq!(out.matches("consumer ").count(), 3, "{out}");
        assert!(out.contains("turns 120, left 0, log ["), "{out}");
    }
    // Built for recording, the program is not the one `dovy run` builds:
    // a plain run after it still runs, with its atomics as instructions.
    let plain = dovy(&dir, &["run", "t.dovy"]);
    assert!(plain.status.success(), "{}", text(&plain.stderr));
    assert!(text(&plain.stdout).contains("turns 120, left 0, log ["));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_replay_whose_order_is_not_the_recorded_one_says_it_diverged() {
    let dir = project("diverged", WORKERS);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    // A line printed is recorded by its digest: the first one of the
    // recording is given another digest, as if another line had been
    // printed there.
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
    let line = loop {
        let kind = bytes[at];
        at += 1;
        let (_fiber, _object) = (number(&mut at), number(&mut at));
        if kind == 0x60 {
            break at;
        }
        if (0x40..0xf0).contains(&kind) {
            number(&mut at);
        } else {
            at += 8;
            at += number(&mut at) as usize;
        }
    };
    bytes[line] ^= 1;
    std::fs::write(&file, &bytes).unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace"]);
    let err = text(&again.stderr);
    assert_eq!(again.status.code(), Some(71), "{err}");
    assert!(err.contains("dovy replay: diverged at operation "), "{err}");
    assert!(err.contains("a line printed"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_replay_with_another_key_names_the_key() {
    let dir = project("key", WORKERS);
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
    assert!(first.status.success(), "{}", text(&first.stderr));
    let mut key = std::fs::read(dir.join("t.dovytrace.key")).unwrap();
    key[3] ^= 0x55;
    std::fs::write(dir.join("t.dovytrace.key"), &key).unwrap();
    let again = dovy(&dir, &["replay", "t.dovytrace"]);
    let (out, err) = (text(&again.stdout), text(&again.stderr));
    assert!(!again.status.success() && out.is_empty(), "nothing runs: {out}{err}");
    assert!(err.contains("t.dovytrace.key is not this recording's"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What still runs when `main` returns, and what a `close()` starts after
/// it, ends in a replay as in the recording (chapter 11.2).
#[test]
fn the_end_of_a_program_replays() {
    let run = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run");
    for name in [
        "root_scope_ends",
        "root_scope_ends_events",
        "root_scope_ends_atomic",
        "root_scope_ends_close",
        "root_scope_ends_again",
        "root_scope_held",
    ] {
        let program = std::fs::read_to_string(run.join(name).with_extension("dovy")).unwrap();
        let dir = project(name, &program);
        for _ in 0..4 {
            replays(&dir, 0);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// What a `close()` at the end removes from a collection is released in a
/// round of its own, after the values of `lazy let`.
const ROUNDS: &str = "import sync.{ConcurrentMap}

lazy let kept: ConcurrentMap<Int, Item> = ConcurrentMap()
lazy let first: Last = Last(\"first\")
lazy let last: Last = Last(\"last\")

shared class Item(left: Int) : Closeable {
    pub fun close() {
        print(\"closed $left\")
        if left > 0 {
            let next = left - 1
            await async { swap(next) }
        }
    }
}

fun swap(left: Int) {
    let items = ConcurrentMap<Int, Item>()
    items[0] = Item(left)
    _ = items.remove(0)
}

shared class Last(name: String) : Closeable {
    pub fun hello(): String = \"hello from $name\"

    pub fun close() {
        print(\"$name closed\")
    }
}

fun main() {
    print(first.hello())
    print(last.hello())
    kept[0] = Item(3)
    _ = kept.remove(0)
    print(\"end\")
}
";

#[test]
fn each_round_of_releases_at_the_end_replays_in_its_place() {
    let dir = project("rounds", ROUNDS);
    let lines = replays(&dir, 0);
    let at = |line: &str| lines.lines().position(|l| l == line).unwrap_or_else(|| panic!("no `{line}`: {lines}"));
    assert!(at("closed 3") < at("first closed") && at("first closed") < at("closed 2"), "{lines}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Tasks that a `lazy let` holds and that still run as `main` returns: the
/// end of the program lets go of the `lazy let`s while they read them and
/// compute them again.
const HELD_TASKS: &str = r#"import sync.{Atomic}

shared class Crew(pub name: String) : Closeable {
    let scope: TaskScope = TaskScope()
    pub get tasks: TaskScope = scope
    pub fun close() {
        print("crew $name closed, ${words.count} words")
    }
}

lazy let words: List<String> = List.generate(40) { "a word that is long enough for the heap $it" }
lazy let total: Atomic<Int> = Atomic(0)
lazy let first: TaskScope = TaskScope()
lazy let second: Crew = Crew("second")

fun work(who: Int, told: Channel<Int>) {
    told.send(who)
    for i in 0..<60 {
        _ = total.update { it + words[i % 40].byteCount }
        if i % 20 == who {
            second.tasks.spawn { _ = total.update { it + who } }
        }
        sleep(100us)
    }
    print("$who done, $total")
}

fun main() {
    let told = Channel<Int>(0)
    first.spawn { work(0, told) }
    first.spawn { work(1, told) }
    second.tasks.spawn { work(2, told) }
    second.tasks.spawn { work(3, told) }
    for _ in 0..<4 {
        print("started ${told.receive()}")
    }
    print("end")
}
"#;

#[test]
fn tasks_held_by_a_lazy_let_replay_at_the_end_of_the_program() {
    let dir = project("held", HELD_TASKS);
    for carriers in ["1", "2", "4", "4"] {
        let out = replays_with(&dir, 0, &[("DOVY_THREADS", carriers)]);
        assert!(out.contains("end\n") && out.contains("crew second closed, 40 words\n"), "{out}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn what_a_task_prints_as_the_program_fails_replays() {
    let program = "lazy let crew: TaskScope = TaskScope()\n\n\
        fun main() {\n    let told = Channel<Int>()\n    for who in 0..<4 {\n        crew.spawn {\n            \
        told.send(who)\n            for i in 0..<100000 {\n                print(\"$who $i\")\n            }\n        }\n    }\n    \
        for _ in 0..<4 {\n        _ = told.receive()\n    }\n    fail(\"main stops\")\n}\n";
    let dir = project("printing", program);
    for _ in 0..5 {
        replays_with(&dir, 70, &[("DOVY_THREADS", "4")]);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
