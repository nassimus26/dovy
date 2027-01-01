// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy bind svd` (chapter 23.8): the package made of `tests/board/chip.svd`
//! is the one recorded beside it, is formatted, and a program can use it.
//! `tests/board.rs` runs that program on the board QEMU emulates.

use std::path::Path;
use std::process::{Command, Output};

fn dovy(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).env("NO_COLOR", "1").output().expect("dovy runs")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn the_registers_of_a_chip_become_a_package() {
    let board = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/board").canonicalize().unwrap();
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("svd");
    let _ = std::fs::remove_dir_all(&dir);
    let out = dir.join("src/chip");
    std::fs::create_dir_all(&out).unwrap();
    let svd = board.join("chip.svd");
    let o = dovy(&["bind", "svd", svd.to_str().unwrap(), "-o", out.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    assert!(text(&o.stdout).contains("with 3 peripherals, without one register"), "{}", text(&o.stdout));
    let made = std::fs::read_to_string(out.join("chip.dovy")).unwrap();
    let recorded = board.join("chip.dovy.expected");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&recorded, &made).unwrap();
    }
    assert_eq!(made, std::fs::read_to_string(&recorded).unwrap(), "DOVY_BLESS=1 records it");
    let o = dovy(&["fmt", "--check", out.join("chip.dovy").to_str().unwrap()]);
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    std::fs::copy(board.join("bound.dovy"), dir.join("src/main.dovy")).unwrap();
    std::fs::write(dir.join("dovy.toml"), "[package]\nname = \"bound\"\nversion = \"0.1.0\"\n").unwrap();
    let o = dovy(&["check", dir.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
}

#[test]
fn a_file_that_is_not_an_svd_file_is_refused() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("svd-wrong");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, body, says) in [
        ("open.svd", "<device><name>A</name>", "is not XML"),
        ("crossed.svd", "<device><a></device></a>", "is not XML"),
        ("other.svd", "<package/>", "is not an SVD file"),
    ] {
        let file = dir.join(name);
        std::fs::write(&file, body).unwrap();
        let o = dovy(&["bind", "svd", file.to_str().unwrap(), "-o", dir.to_str().unwrap()]);
        assert!(!o.status.success() && text(&o.stderr).contains(says), "{name}: {}", text(&o.stderr));
    }
}
