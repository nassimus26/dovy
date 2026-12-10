// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The end of `main` (chapter 10.12): what only frees memory is left to
//! the operating system, and everything else still happens, in order:
//! every `close()` runs and every task is waited for. The conformance
//! suite runs with the leak check, which frees everything, so this test
//! runs the program both ways and expects the same output.

use std::process::Command;

const PROGRAM: &str = "class Res(name: String) : Closeable {
    pub fun close() {
        print(\"close $name\")
    }
}

class Node(pub let id: Int, pub let next: Node?)

class Holder(let res: Res, let nodes: List<Node>) : Closeable {
    pub fun close() {
        print(\"holder closes with ${nodes.count} nodes, last ${nodes[nodes.count - 1].id}\")
    }
}

fun chain(n: Int): Node {
    var head = Node(0, null)
    for i in 1..n {
        head = Node(i, head)
    }
    return head
}

fun early() {
    let r = Res(\"early\")
    print(\"early made\")
}

fun main() {
    early()
    let plain = chain(1000)
    var nodes: List<Node> = []
    for i in 0..<100 {
        nodes.add(Node(i, null))
    }
    let a = Res(\"a\")
    let holder = Holder(Res(\"inner\"), nodes)
    let list = [Res(\"x\"), Res(\"y\")]
    let t = async {
        sleep(30ms)
        print(\"task done\")
        7
    }
    print(\"end of main ${plain.id}\")
}
";

const EXPECTED: &str = "early made
close early
end of main 1000
task done
close x
close y
holder closes with 100 nodes, last 99
close inner
close a
";

#[test]
fn the_end_of_main_closes_and_waits_but_leaves_memory() {
    let dir = std::env::temp_dir().join(format!("dovy-exit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), PROGRAM).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "t.dovy"])
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .env("DOVY_MIXED", "0")
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let exe = dir.join(if cfg!(windows) { "t.exe" } else { "t" });
    for leaks in [false, true] {
        let mut run = Command::new(&exe);
        run.env_remove("DOVY_CHECK_LEAKS");
        if leaks {
            run.env("DOVY_CHECK_LEAKS", "1");
        }
        let out = run.output().unwrap();
        assert!(out.status.success(), "leak check {leaks}: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n"), EXPECTED, "leak check {leaks}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
