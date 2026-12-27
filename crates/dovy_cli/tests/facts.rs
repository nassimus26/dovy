// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --facts` (chapter 32.12): what it says of the functions of
//! facts/listing.dovy, in facts/listing.txt (`DOVY_BLESS=1` writes it).

use std::path::Path;
use std::process::Command;

#[test]
fn facts_are_listed_with_their_lines() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let mut actual = String::new();
    for args in [&[][..], &["sort"], &["nope"]] {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["check", "listing.dovy", "--facts"])
            .args(args)
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        actual += &format!("$ {}\n", [&["dovy check listing.dovy --facts"], args].concat().join(" "));
        actual += &String::from_utf8_lossy(&out.stdout);
    }
    let file = dir.join("listing.txt");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it says:\n{actual}\nnot:\n{expected}");
}

/// `--facts --json` on facts/data.dovy gives facts/data.json, laid out here
/// for reading.
#[test]
fn the_conditions_are_given_as_data() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["check", "data.dovy", "--facts", "--json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let actual = format!("{data:#}\n");
    let file = dir.join("data.json");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it gives:\n{actual}\nnot:\n{expected}");
}

/// Each limit of a proof (32.9) from both sides, and the shapes of code the
/// facts pass through: what is proved in facts/limits.dovy, and the limit
/// that stopped a proof, in facts/limits.txt.
#[test]
fn a_proof_stops_at_its_limits() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["check", "limits.dovy", "--facts", "--json"])
        .current_dir(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let data: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let mut actual = String::new();
    for c in data["conditions"].as_array().unwrap() {
        let word = |key: &str| c[key].as_str().unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
        let limit = c["limit"].as_str().map(|l| format!(" (limit: {l})")).unwrap_or_default();
        actual += &format!("{} {}: {}{limit}\n", word("function"), word("value"), word("outcome"));
    }
    let file = dir.join("limits.txt");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it gives:\n{actual}\nnot:\n{expected}");
}
