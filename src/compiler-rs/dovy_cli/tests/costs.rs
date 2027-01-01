// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovy check --costs NAME` (chapter 33.1): what it says of each function
//! of costs/report.dovy, in costs/report.txt (`DOVY_BLESS=1` writes it).
//! That `dovyc` says the same is checked in selfhost_unit.rs.

use std::path::Path;
use std::process::Command;

const ASKED: [&[&str]; 23] = [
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
    &["below"],
    &["nope"],
    &["append", "--counts"],
    &["trims", "--counts"],
    &["guarded"],
    &["counted"],
    &["List.map", "--counts"],
];

/// The report of a function of the prelude, with its lines counted from the
/// one that declares it, so that a change above it is none here.
fn counted_from_the_function(report: &str) -> String {
    let Some((name, rest)) = report.split_once(" (<prelude>:") else {
        return report.to_string();
    };
    let Some((first, rest)) = rest.split_once(")\n") else {
        return report.to_string();
    };
    let first: usize = first.parse().unwrap();
    let mut said = format!("{name} (<prelude>)\n");
    for line in rest.lines() {
        let number = line.trim_start().split("  ").next().unwrap_or("");
        let line = match number.parse::<usize>() {
            Ok(n) => line.replacen(number, &format!("{:>+1$}", n - first, number.len()), 1),
            Err(_) => match line.split_once("in the loop of line ") {
                Some((before, after)) => {
                    let (n, after) = after.split_once(':').unwrap();
                    let n: usize = n.parse().unwrap();
                    format!("{before}in the loop of line +{}:{after}", n - first)
                }
                None => line.to_string(),
            },
        };
        said += &line;
        said.push('\n');
    }
    said
}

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
        actual += &counted_from_the_function(&String::from_utf8_lossy(&out.stdout));
    }
    let file = dir.join("report.txt");
    if std::env::var_os("DOVY_BLESS").is_some() {
        std::fs::write(&file, &actual).unwrap();
    }
    let expected = std::fs::read_to_string(&file).unwrap().replace("\r\n", "\n");
    assert!(actual == expected, "it says:\n{actual}\nnot:\n{expected}");
}

/// The code an annotation makes is where the trait, the method or the
/// annotation is, and a line is shown as it was written.
#[test]
fn generated_code_is_where_it_was_asked_for() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../tests/conformance/run");
    for (file, name, at, line) in [
        ("security_owned.dovy", "countByItem", "OrdersImpl.countByItem", "trait Orders : Paging<Order, Int> {"),
        ("transactional_events.dovy", "place", "Orders.place", "pub fun place(id: Int, fail: Bool): Result<Unit"),
        ("type_wraps.dovy", "cancel", "OrderService.cancel", "@Logged(tag = \"own\")"),
        ("autodiff_budget.dovy", "main", "main", "let (v, g) = valueAndGrad(unlimited)(x, w1, w2)"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["check", file, "--costs", name])
            .current_dir(&dir)
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stdout);
        let text = std::fs::read_to_string(dir.join(file)).unwrap();
        let number = text.lines().position(|l| l.trim().starts_with(line)).unwrap() + 1;
        assert!(said.contains(&format!("{at} ({file}:")), "{said}");
        assert!(said.lines().any(|l| l.trim_start().starts_with(&format!("{number}  {line}"))), "{line}:\n{said}");
    }
}

/// The code of `made.dovy` that annotations make, line by line.
#[test]
fn made_code_costs_at_the_lines_that_ask_for_it() {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(["check", "made.dovy", "--costs", "all", "--deep"])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/costs"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    for line in [
        "@Logged<Int, Int> (made.dovy:10)",
        "11  print(\"> ${target.name}\")  allocation always: a new string",
        "Person.show (made.dovy:28)",
        "Plain.label (made.dovy:31)",
        "19  fun label(): String",
        "SentBuilder.build (made.dovy:34)",
        "cube__valueAndGrad (made.dovy:38)",
    ] {
        assert!(said.contains(line), "{line}:\n{said}");
    }
}

#[test]
fn deep_needs_costs() {
    let out = Command::new(env!("CARGO_BIN_EXE_dovy")).args(["check", "--deep"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
}
