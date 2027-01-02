// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy test --previews DIR` (chapter 30.8): every `@Preview` of a
//! Dovy-UI project drawn as a PNG file, for the editors' preview panels.

use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn dovy() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.env("DOVY_STD", root().join("src/std"))
        .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
        .env("NO_COLOR", "1");
    c
}

/// Whether the C libraries of `products/ui/shell-linux`, which the project's window
/// needs on X11 and Wayland, are installed with their headers.
fn has_window_libraries() -> bool {
    let files = [
        "X11/Xlib.h",
        "X11/extensions/XInput2.h",
        "X11/extensions/XTest.h",
        "wayland-client.h",
        "xkbcommon/xkbcommon.h",
    ];
    cfg!(target_os = "linux") && files.iter().all(|f| PathBuf::from("/usr/include").join(f).is_file())
}

#[test]
fn previews_are_drawn_as_png_files() {
    if !has_window_libraries() {
        eprintln!("previews: SKIPPED, the project is a Linux window that needs the headers of X11 and Wayland");
        return;
    }
    let out = tempfile::tempdir().unwrap();
    let dir = out.path().join("previews");
    let run = dovy()
        .args(["test", "--previews"])
        .arg(&dir)
        .current_dir(root().join("products/ui/examples/tasks"))
        .output()
        .unwrap();
    assert!(run.status.success(), "{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    let mut names: Vec<String> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["board-phone-dark.png", "board.png"]);
    // A phone preview at twice its size in dp, as a PNG.
    let png = std::fs::read(dir.join("board-phone-dark.png")).unwrap();
    assert_eq!(&png[1..4], b"PNG");
    let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
    assert_eq!(width, 780);
    // None of the project's own tests ran.
    let said = format!("{}{}", String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr));
    assert!(said.contains("1 passed, 0 failed, 4 filtered out"), "{said}");
}

#[test]
fn a_project_without_previews_is_told_so() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("dovy.toml"), "[package]\nname = \"plain\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dir.path().join("src/main.dovy"), "fun main() {\n    print(1)\n}\n").unwrap();
    let run = dovy().args(["test", "--previews", "out"]).current_dir(dir.path()).output().unwrap();
    assert!(!run.status.success());
    assert!(String::from_utf8_lossy(&run.stderr).contains("no function of the project is marked `@Preview`"));
}
