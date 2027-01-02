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
