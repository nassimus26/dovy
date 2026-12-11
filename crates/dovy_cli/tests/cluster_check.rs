// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! The cluster manifest and `dovy cluster check` (chapter 29.8): two
//! builds are compared before a rolling upgrade.

use std::path::Path;
use std::process::{Command, Output};

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

const OLD: &str = r#"import cluster
import cluster.{Cluster, Node}

value Order(item: String, quantity: Int)

enum Status { Open, Shipped(at: Int) }

shared class Book {
    var orders: List<Order> = []

    pub fun place(order: Order): Int {
        orders.add(order)
        return orders.count
    }

    pub fun status(): Status = Status.Open

    pub fun total(): Int = orders.count
}

fun count(on: Cluster, node: Node): Int = on.run(node) { 1 }.ok() ?? 0

fun main() {}
"#;

#[test]
fn manifests_compare_two_builds() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::write(dir.join("old.dovy"), OLD).unwrap();
    let new = OLD
        .replace("value Order(item: String, quantity: Int)", "value Order(item: String, quantity: Int, rush: Bool)")
        .replace("Shipped(at: Int) }", "Shipped(at: Int), Lost }")
        .replace("pub fun total(): Int = orders.count", "pub fun count(): Int = orders.count");
    std::fs::write(dir.join("new.dovy"), new).unwrap();

    let out = dovy(dir, &["cluster", "manifest", "old.dovy"]);
    assert!(out.status.success(), "{}", text(&out.stderr));
    assert_eq!(
        text(&out.stdout),
        "dovy-cluster-manifest 1\nmethod Book.place(order: Order) -> Int\nmethod Book.status() -> Status\nmethod Book.total() -> Int\ntask t0() -> Int\ntype Order = value(item: String, quantity: Int)\ntype Status = enum(Open, Shipped(at: Int))\n"
    );
    std::fs::write(dir.join("old.manifest"), &out.stdout).unwrap();

    // A saved manifest against a build.
    let out = dovy(dir, &["cluster", "check", "old.manifest", "new.dovy"]);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out.stderr));
    let report = text(&out.stdout);
    let lines: Vec<&str> = report.lines().collect();
    assert_eq!(lines.len(), 4, "{report}");
    assert!(lines[0].starts_with("method `Book.total` is gone in the new build"), "{report}");
    assert!(lines[1].starts_with("type `Order` changed"), "{report}");
    assert!(lines[2].starts_with("type `Status` gained `Lost`: old to new is compatible"), "{report}");
    assert!(lines[3].starts_with("method `Book.count` is new"), "{report}");

    let out = dovy(dir, &["cluster", "check", "old.dovy", "old.manifest"]);
    assert!(out.status.success(), "{}", text(&out.stdout));
    assert!(text(&out.stdout).contains("agree"));
}
