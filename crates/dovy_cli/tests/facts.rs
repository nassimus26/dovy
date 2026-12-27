// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --facts` (chapter 32.12): what it says of the functions of
//! facts/listing.dovy and of facts/callers.dovy, in the file of the same
//! name in `.txt` (`DOVY_BLESS=1` writes it).

use std::path::Path;
use std::process::Command;

#[test]
fn facts_are_listed_with_their_lines() {
    listed("listing", &[&[], &["sort"], &["nope"]]);
}

/// The checks of private functions that every call proves (32.6).
#[test]
fn a_check_that_every_call_proves_is_listed_as_proved() {
    listed("callers", &[&[]]);
}

/// What `--facts` says of `name`.dovy, with each of `all` after it.
fn listed(name: &str, all: &[&[&str]]) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/facts");
    let mut actual = String::new();
    let source = format!("{name}.dovy");
    for args in all {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["check", &source, "--facts"])
            .args(*args)
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        actual += &format!("$ {}\n", [&[format!("dovy check {source} --facts").as_str()], *args].concat().join(" "));
        actual += &String::from_utf8_lossy(&out.stdout);
    }
    let file = dir.join(format!("{name}.txt"));
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it says:\n{actual}\nnot:\n{expected}");
}

/// An index that is proved is read and written without a check, in a dev
/// build too (32.10): the program holds no `List.get` or `List.set`.
#[test]
fn a_proved_index_has_no_check() {
    let dir = std::env::temp_dir().join(format!("dovy-proved-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let symbols = |body: &str| -> [bool; 4] {
        let main = "fun main() { print(turned([1, 2, 3])) }";
        std::fs::write(
            dir.join("turned.dovy"),
            format!("fun turned(p: List<Int>): Int {{\n    var xs = p\n{body}\n    return xs.count\n}}\n\n{main}\n"),
        )
        .unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["build", "turned.dovy", "-o", "turned.bin"])
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        let binary = std::fs::read(dir.join("turned.bin")).unwrap();
        ["4List8get$$Int", "4List8set$$Int", "4List17getUnchecked$$Int", "4List19__setUnchecked$$Int"]
            .map(|name| binary.windows(name.len()).any(|w| w == name.as_bytes()))
    };
    let ends = "    let first = xs[0]\n    xs[0] = xs[xs.count - 1]\n    xs[xs.count - 1] = first";
    assert_eq!(symbols(&format!("    if xs.count < 2 {{ return 0 }}\n{ends}")), [false, false, true, true]);
    assert_eq!(symbols("    let first = xs[0]\n    xs[2] = first"), [true, true, false, false]);
    // In a private function, where every call proves it.
    let called = "    if xs.count < 2 { return 0 }\n    at(xs, 1)\n    return 1\n}\n\nfun at(xs: List<Int>, i: Int) {";
    assert_eq!(symbols(&format!("{called}\n    let x = xs[i]\n    print(x)")), [false, false, true, false]);
    let one_more = called.replace("return 1", "at(xs, 2)\n    return 1");
    assert_eq!(symbols(&format!("{one_more}\n    let x = xs[i]\n    print(x)")), [true, false, false, false]);
    std::fs::remove_dir_all(&dir).unwrap();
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
    // The arithmetic of the values is another matter.
    for c in data["conditions"].as_array().unwrap().iter().filter(|c| c["kind"] != "overflow") {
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
