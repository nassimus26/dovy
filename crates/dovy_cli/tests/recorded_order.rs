// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Recorded runs (chapter 33.4), stage 2: the order of the ordered
//! operations. A program of several fibers, whose lines come out in an
//! order that changes from run to run, is recorded once and replays to
//! the same lines in the same order, on one carrier. `dovy replay --until
//! N` stops at an operation; timeouts fire where they fired; atomics and
//! lock-free collections replay step by step.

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

fn dovy(dir: &Path, words: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.args(words).current_dir(dir).env("NO_COLOR", "1");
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
    let first = dovy(dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
    let (out, err) = (text(&first.stdout), text(&first.stderr));
    assert_eq!(first.status.code(), Some(status), "{err}");
    assert!(err.contains("Recorded ") && !err.contains("which stops"), "the recording is whole: {err}");
    for _ in 0..2 {
        let again = dovy(dir, &["replay", "t.dovytrace"]);
        let err = text(&again.stderr);
        assert_eq!(again.status.code(), Some(status), "{err}");
        assert_eq!(text(&again.stdout), out, "{err}");
        assert!(err.contains("Replayed "), "{err}");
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

/// Waits whose outcome arrival does not decide, and a timeout nobody sees:
/// eight fibers wait for different amounts of one balance, so that the one
/// woken is often not the first that came, and a `timeout` passes while its
/// block computes, whose value then comes late.
const CHOSEN: &str = "import time.*

shared class Pot {
    var balance = 0

    pub fun put(n: Int) {
        balance += n
    }

    pub fun take(n: Int): Int {
        waitUntil { balance >= n }
        balance -= n
        return balance
    }
}

fun compute(d: Duration): Int {
    let end = Instant.now() + d
    while Instant.now() < end {
    }
    return 42
}

fun main() {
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
    print(\"late ${timeout(5ms) { compute(30ms) } ?? -1}\")
    checkCancelled()
    print(\"done\")
}
";

#[test]
fn the_chosen_waiter_and_a_timeout_nobody_sees_replay() {
    let dir = project("chosen", CHOSEN);
    let out = replays(&dir, 0);
    assert_eq!(out.matches(" leaves ").count(), 40, "{out}");
    assert!(out.ends_with("late 42\ndone\n"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every fiber waits and no lock is held in a cycle: the replay fails as
/// the recorded run did, with the same message.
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
    let first = dovy(&dir, &["run", "--record", "t.dovytrace", "t.dovy"]);
    let failure = |err: &str| err.lines().find(|l| l.contains("deadlock")).map(str::to_string);
    let err = text(&first.stderr);
    assert_eq!(first.status.code(), Some(70), "{err}");
    let message = failure(&err);
    assert!(message.is_some(), "{err}");
    let again = dovy(&dir, &["replay", "t.dovytrace"]);
    let err = text(&again.stderr);
    assert_eq!(again.status.code(), Some(70), "{err}");
    assert_eq!(text(&again.stdout), text(&first.stdout));
    assert_eq!(failure(&err), message, "{err}");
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
