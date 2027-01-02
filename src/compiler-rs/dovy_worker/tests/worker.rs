// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy-script-worker` answers a host as `dovy script-worker` does: it
//! checks a script with the whole language, runs it within its limits, and
//! reports a mistake in `dovy check`'s words.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// The worker's answers to `requests`, one for each.
fn ask(requests: &[Value]) -> Vec<Value> {
    let mut worker = Command::new(env!("CARGO_BIN_EXE_dovy-script-worker"))
        .arg("script-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("the worker starts");
    let mut stdin = worker.stdin.take().unwrap();
    let mut stdout = BufReader::new(worker.stdout.take().unwrap());
    let mut answers = Vec::new();
    for r in requests {
        writeln!(stdin, "{r}").unwrap();
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        answers.push(serde_json::from_str(line.trim()).unwrap_or_else(|e| panic!("not JSON ({e}): {line}")));
    }
    drop(stdin);
    let _ = worker.wait();
    answers
}

fn compile(source: &str, allow: &[&str]) -> Value {
    json!({"op": "compile", "name": "s.dovy", "source": source, "api": "", "apis": [], "allow": allow})
}

fn run(id: u64, time_ms: u64, memory: u64) -> Value {
    json!({"op": "run", "id": id, "limits": {"timeMs": time_ms, "depth": 64, "output": 65536, "memory": memory, "tasks": 0}})
}

#[test]
fn a_program_with_traits_and_a_package_runs() {
    let source = "import collections.{Deque}\n\ntrait Named {\n    fun name(): String\n}\n\nvalue Dog(n: String) : Named {\n    fun name(): String = n\n}\n\nfun main() {\n    let d: any Named = Dog(\"Rex\")\n    var q = Deque<Int>()\n    q.addLast(4)\n    print(\"${d.name()} ${q.count}\")\n}\n";
    let a = ask(&[compile(source, &["collections"]), run(1, 5000, 64 << 20)]);
    assert_eq!(a[0]["id"], 1, "{}", a[0]);
    assert_eq!(a[1]["out"], "Rex 1\n", "{}", a[1]);
}

/// The names under the root `dovy` (17.2) are the packages' own names.
#[test]
fn packages_are_allowed_under_their_dovy_name() {
    let source = "import dovy.collections.{Deque}\nimport dovy.format.json\nimport dovy.sync.{Counter}\n\nfun main() {\n    var q = Deque<Int>()\n    q.addLast(4)\n    let c = Counter()\n    c.add(2)\n    print(\"${q.count} ${c.sum()} ${json.encode([1, 2])}\")\n}\n";
    let a = ask(&[compile(source, &["collections", "json", "sync"]), run(1, 5000, 64 << 20)]);
    assert_eq!(a[0]["id"], 1, "{}", a[0]);
    assert_eq!(a[1]["out"], "1 2 [1,2]\n", "{}", a[1]);
}

#[test]
fn a_mistake_is_reported_as_dovy_check_does() {
    let a = ask(&[compile("fun main() {\n    print(1 + \"a\")\n}\n", &[])]);
    let error = a[0]["error"].as_str().unwrap_or_default();
    assert!(error.contains("`+` cannot combine `Int` and `String`"), "{error}");
    assert!(error.contains("--> s.dovy:2:"), "{error}");
}

#[test]
fn what_reaches_the_machine_is_refused() {
    for (source, why) in [
        ("import fs\nfun main() {\n}\n", "a script cannot import `fs`"),
        ("import collections\nfun main() {\n}\n", "the host does not allow `collections`"),
        ("import dovy.fs\nfun main() {\n}\n", "a script cannot import `fs`"),
        ("import dovy.os.{env}\nfun main() {\n}\n", "a script cannot import `os`"),
        ("import dovy.collections\nfun main() {\n}\n", "the host does not allow `collections`"),
        ("import c \"math.h\"\nfun main() {\n}\n", "a script cannot import code of another language"),
    ] {
        let a = ask(&[compile(source, &[])]);
        assert!(a[0]["error"].as_str().unwrap_or_default().contains(why), "{source}: {}", a[0]);
    }
}

#[test]
fn the_limits_stop_a_script() {
    let spin = "value A() {\n    pub fun spin(): Int {\n        var n = 0\n        while true {\n            n += 1\n        }\n        return n\n    }\n}\nfun main() {\n    print(A().spin())\n}\n";
    let a = ask(&[compile(spin, &[]), run(1, 200, 64 << 20)]);
    assert_eq!(a[1]["kind"], "time", "{}", a[1]);
    let grow = "value A() {\n    pub fun fill(): Int {\n        var l: List<Int> = []\n        while true {\n            l.add(1)\n        }\n        return l.count\n    }\n}\nfun main() {\n    print(A().fill())\n}\n";
    let a = ask(&[compile(grow, &[]), run(1, 20000, 8 << 20)]);
    assert_eq!(a[1]["kind"], "memory", "{}", a[1]);
}
