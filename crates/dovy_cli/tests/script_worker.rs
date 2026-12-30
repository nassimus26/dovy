// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The full script engine (31.10) runs scripts in `dovy script-worker`.
//! With no `dovy` on the `PATH`, none next to the program and no
//! `DOVY_SCRIPT_WORKER`, loading a script says what is missing.

use std::process::Command;

const PROGRAM: &str = "import script.{ScriptHost, ScriptApi, Engine}

fun main() {
    match ScriptHost(api = ScriptApi(\"t\"), engine = Engine.Full).compile(\"x.dovy\", \"print(1)\") {
        Ok(_) -> print(\"loaded\")
        Err(e) -> print(e.message)
    }
}
";

#[test]
fn the_full_engine_says_when_there_is_no_dovy() {
    let dir = std::env::temp_dir().join(format!("dovy-script-worker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.dovy"), PROGRAM).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build", "t.dovy"])
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let exe = dir.join(if cfg!(windows) { "t.exe" } else { "t" });
    let out = Command::new(&exe).env_remove("DOVY_SCRIPT_WORKER").env("PATH", dir.join("nothing")).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains("there is no `dovy` next to this program or on the `PATH`"),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A worker that its host stopped leaves its folder; the next one removes
/// it, and not that of a worker that still runs.
#[test]
#[cfg(unix)]
fn the_folders_of_ended_workers_are_removed() {
    use std::io::{BufRead, BufReader, Write};
    let temp = std::env::temp_dir().join(format!("dovy-script-left-{}", std::process::id()));
    std::fs::create_dir_all(&temp).unwrap();
    let start = || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("script-worker")
            .env("TMPDIR", &temp)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        // It has its folder once it answers.
        c.stdin.as_mut().unwrap().write_all(b"{}\n").unwrap();
        BufReader::new(c.stdout.as_mut().unwrap()).read_line(&mut String::new()).unwrap();
        c
    };
    let folders = || {
        let mut all: Vec<_> =
            std::fs::read_dir(&temp).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    };
    let of = |cs: &[&std::process::Child]| {
        let mut all: Vec<_> = cs.iter().map(|c| format!("dovy-script-{}", c.id())).collect();
        all.sort();
        all
    };
    let mut stopped = start();
    let mut runs = start();
    assert_eq!(folders(), of(&[&stopped, &runs]));
    stopped.kill().unwrap();
    stopped.wait().unwrap();
    let mut last = start();
    assert_eq!(folders(), of(&[&runs, &last]));
    for c in [&mut runs, &mut last] {
        c.kill().unwrap();
        c.wait().unwrap();
    }
    let _ = std::fs::remove_dir_all(&temp);
}
