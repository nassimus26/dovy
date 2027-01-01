// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Lines printed at once by several tasks stay whole on a pipe, however
//! long they are: a system keeps only short writes in one piece.

use std::process::Command;

const PROGRAM: &str = r#"fun line(mark: String, size: Int): String = mark.repeat(size)

fun main() {
    var tasks: List<Task<Unit>> = []
    for (i, mark) in ["a", "b", "c", "d", "e", "f", "g", "h"].indexed() {
        tasks.add(async {
            for n in 0..<200 {
                print(line(mark, 700 + i * 200 + n))
            }
        })
    }
    for t in tasks {
        await t
    }
}
"#;

#[test]
fn long_lines_of_several_tasks_stay_whole() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("lines.dovy"), PROGRAM).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["run", "lines.dovy"])
        .current_dir(tmp.path())
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(text.lines().count(), 1600);
    for l in text.lines() {
        assert!(l.len() >= 700 && l.bytes().all(|b| b == l.as_bytes()[0]), "a line in pieces: {l}");
    }
}
