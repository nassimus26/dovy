// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The lints of the checker (chapters 11.4, 18.4 and 33.3) warn on the lines
//! that end in `// warned` of their programs, and on no other. That the
//! compiler written in Dovy gives the same warnings, word for word, is
//! `selfhost.rs`'s `the_dovy_compiler_warns_as_the_rust_compiler_does`.

use std::path::Path;
use std::process::Command;

#[test]
fn the_lints_warn_where_the_programs_say() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/warnings");
    for lint in ["check-then-act", "unresponsive-cancellation", "known-condition"] {
        let name = format!("{}.dovy", lint.replace('-', "_"));
        let text = std::fs::read_to_string(dir.join(&name)).unwrap();
        let marked: Vec<usize> =
            text.lines().enumerate().filter(|(_, l)| l.ends_with("// warned")).map(|(i, _)| i + 1).collect();
        assert!(marked.len() > 5, "{name} marks {} lines", marked.len());
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["check", &name])
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovy");
        let report = String::from_utf8_lossy(&out.stderr).into_owned();
        assert!(out.status.success(), "{report}");
        let lines: Vec<&str> = report.lines().collect();
        let mut warned: Vec<usize> = Vec::new();
        for (i, l) in lines.iter().enumerate().filter(|(_, l)| l.starts_with("warning: ")) {
            assert!(l.starts_with(&format!("warning: {lint}: ")), "{name} has another warning: {l}");
            let at = lines[i + 1].trim_start().trim_start_matches("--> ").trim_start_matches(name.as_str());
            warned.push(at.split(':').nth(1).unwrap().parse().unwrap());
        }
        warned.sort_unstable();
        assert_eq!(warned, marked, "{name}: the lines warned about, and those marked");
        if lint == "known-condition" {
            // Of a text, a reason says what the program wrote.
            for (why, code) in [
                ("`word == \"rose\"` is known", "word == \"tulip\""),
                ("`given == \"abc\"` is known", "given.byteCount == 3"),
                ("`given == \"abc\"` is known", "given.isEmpty { print(\"never\")"),
                ("`not given.isEmpty` is known", "given == \"\""),
            ] {
                let said = lines.windows(4).any(|l| l[0].contains(why) && l[3].contains(code));
                assert!(said, "no reason {why} at {code}: {report}");
            }
        }
    }
}

/// What `known-condition` says of a condition with `not`, `and` or `or`, and
/// what it tells to remove, at the end of each line of the program.
#[test]
fn a_negated_condition_is_told_as_it_is() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/warnings");
    let name = "negated_condition.dovy";
    let text = std::fs::read_to_string(dir.join(name)).unwrap();
    let marked = |l: &str| l.split_once(" // ").filter(|(code, _)| !code.is_empty()).map(|(_, says)| says.to_string());
    let wanted: Vec<(usize, String)> =
        text.lines().enumerate().filter_map(|(i, l)| marked(l).map(|says| (i + 1, says))).collect();
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["check", name])
        .current_dir(&dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("runs dovy");
    let report = String::from_utf8_lossy(&out.stderr).into_owned();
    let mut said: Vec<(usize, String)> = Vec::new();
    for l in report.lines() {
        if let Some(what) = l.strip_prefix("warning: known-condition: this ") {
            said.push((0, what.split(": ").next().unwrap().to_string()));
        } else if let Some(at) = l.trim_start().strip_prefix("--> ") {
            said.last_mut().unwrap().0 = at.split(':').nth(1).unwrap().parse().unwrap();
        } else if let Some(help) = l.strip_prefix("help: remove ") {
            let goes = if help.starts_with("the code it guards") { "the code it guards" } else { "the test" };
            let last = &mut said.last_mut().unwrap().1;
            *last = format!("{last}: {goes}");
        }
    }
    said.sort();
    assert_eq!(said, wanted, "{report}");
}

/// `[lints] unproved-condition` (chapter 32.8): "warn" and "deny" report the
/// lines that end in `// checked`, "allow" and no setting nothing.
#[test]
fn unproved_conditions_are_reported_as_the_manifest_says() {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/warnings/unproved_condition.txt");
    let text = std::fs::read_to_string(from).unwrap();
    let marked: Vec<usize> =
        text.lines().enumerate().filter(|(_, l)| l.ends_with("// checked")).map(|(i, _)| i + 1).collect();
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.dovy"), &text).unwrap();
    for (level, starts) in [("", None), ("allow", None), ("warn", Some("warning: ")), ("deny", Some("error: "))] {
        let lints =
            if level.is_empty() { String::new() } else { format!("[lints]\nunproved-condition = \"{level}\"\n") };
        let manifest = format!("[package]\nname = \"unproved\"\nversion = \"0.1.0\"\n\n{lints}");
        std::fs::write(dir.path().join("dovy.toml"), manifest).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("check")
            .current_dir(dir.path())
            .env("NO_COLOR", "1")
            .output()
            .expect("runs dovy");
        let report = String::from_utf8_lossy(&out.stderr).into_owned();
        assert_eq!(out.status.success(), level != "deny", "{level}: {report}");
        let Some(starts) = starts else {
            assert_eq!(report, "", "{level}");
            continue;
        };
        let lines: Vec<&str> = report.lines().collect();
        let mut found: Vec<usize> = Vec::new();
        for (i, _) in lines.iter().enumerate().filter(|(_, l)| l.starts_with(&format!("{starts}unproved-condition: ")))
        {
            found.push(lines[i + 1].split(':').nth(1).unwrap().parse().unwrap());
        }
        found.dedup();
        assert_eq!(found, marked, "{level}: {report}");
    }
}
