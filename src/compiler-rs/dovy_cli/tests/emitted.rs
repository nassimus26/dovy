// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `emitResource` (chapter 13.9): the files annotations emit are written
//! beside the program, listed with the build's outputs, and removed when
//! they are emitted no more.

use std::path::Path;
use std::process::Command;

const PROGRAM: &str = r#"annotation Page(path: String) on Function {
    comptime fun finish(uses: List<Use<Page, FunctionDecl>>) {
        emitResource("pages/index.txt", uses.map { u -> "${u.args.path} ${u.target.name}" }.join("\n"))
    }
}

@Page("/")
fun home(): String = "home"

@Page("/about")
fun about(): String = "about"

fun main() { print(home() + about()) }
"#;

fn build(dir: &Path) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["build"])
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs");
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{err}");
    err
}

#[test]
fn emitted_files_are_written_listed_and_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::create_dir(dir.join("src")).unwrap();
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"site\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dir.join("src/main.dovy"), PROGRAM).unwrap();

    let first = build(dir);
    let line = first.lines().find(|l| l.ends_with("index.txt")).unwrap_or_else(|| panic!("{first}"));
    let file = dir.join(line.trim_start_matches("Built "));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "/ home\n/about about");

    // An unchanged build lists it again, and writes it again when it is gone.
    assert_eq!(build(dir), first);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(build(dir), first);
    assert!(file.is_file());

    // What the user put there stays; what is emitted no more goes.
    let own = file.with_file_name("own.txt");
    std::fs::write(&own, "mine").unwrap();
    std::fs::write(dir.join("src/main.dovy"), "fun main() { print(1) }\n").unwrap();
    assert!(!build(dir).contains("index.txt"));
    assert!(!file.exists());
    assert!(own.is_file());
}
