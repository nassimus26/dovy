// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --costs NAME` (chapter 33.1): what it says of each function
//! of costs/report.dovy, in costs/report.txt (`DOVY_BLESS=1` writes it).
//! That `dovyc` says the same is checked in selfhost_unit.rs.

use std::path::Path;
use std::process::Command;

const ASKED: [&[&str]; 20] = [
    &["append"],
    &["all"],
    &["total"],
    &["More"],
    &["plain"],
    &["trims"],
    &["unread"],
    &["tell"],
    &["even", "--deep"],
    &["diamond", "--deep"],
    &["keyed"],
    &["spots"],
    &["Spot.show"],
    &["halved"],
    &["checks"],
    &["early"],
    &["nope"],
    &["append", "--counts"],
    &["trims", "--counts"],
    &["List.map", "--counts"],
];

#[test]
fn costs_are_reported_line_by_line() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/costs");
    let mut actual = String::new();
    for args in ASKED {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["check", "report.dovy", "--costs"])
            .args(args)
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        actual += &format!("$ dovy check report.dovy --costs {}\n", args.join(" "));
        actual += &String::from_utf8_lossy(&out.stdout);
    }
    let file = dir.join("report.txt");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it says:\n{actual}\nnot:\n{expected}");
}

#[test]
fn deep_needs_costs() {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["check", "--deep"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}
