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
    assert!(lines[1].contains("old to new is not, since the reader needs field `rush`"), "{report}");
    assert!(lines[2].starts_with("type `Status` changed: old to new is compatible"), "{report}");
    assert!(lines[3].starts_with("method `Book.count` is new"), "{report}");

    let out = dovy(dir, &["cluster", "check", "old.dovy", "old.manifest"]);
    assert!(out.status.success(), "{}", text(&out.stdout));
    assert!(text(&out.stdout).contains("agree"));
}

const SERVER: &str = r#"import cluster
import cluster.{ClusterConfig}
import fs

value Order(item: String, quantity: Int)

shared class Book {
    var placed = 0

    pub fun place(order: Order): Int {
        placed += order.quantity
        return placed
    }
}

fun main(args: List<String>): Result<Unit> {
    let c = cluster.join(ClusterConfig(name = "old")).ok() ?? fail("join")
    cluster.publish(c, "book", Book())
    fs.writeText(args[0], "${c.node.port}")?
    while not fs.exists(args[1]) {
        sleep(Duration(50000000))
    }
    c.close()
    return Ok(())
}
"#;

const CLIENT: &str = r#"import cluster
import cluster.{ClusterConfig, RemoteErrorKind}

value Order(item: String, quantity: Int)

shared class Book {
    var placed = 0

    pub fun place(order: Order): Int {
        placed += order.quantity
        return placed
    }
}

fun main(args: List<String>) {
    let c = cluster.join(ClusterConfig(name = "new", seeds = ["127.0.0.1:${args[0]}"])).ok() ?? fail("join")
    let book = cluster.lookup<Book>(c, "book").ok() ?? fail("lookup")
    match book.place(Order("pen", 2)) {
        Ok(n) -> print("placed $n")
        Err(e) -> print("${e.kind == RemoteErrorKind.Incompatible}: ${e.detail}")
    }
    c.close()
}
"#;

/// Two builds of one program in a cluster: a call between them goes
/// through only if they agree on its method and on the fields both know
/// of the values it sends; a field one lacks is skipped or defaulted.
#[test]
fn builds_that_disagree_refuse_calls() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    std::fs::write(dir.join("server.dovy"), SERVER).unwrap();
    std::fs::write(dir.join("same.dovy"), CLIENT).unwrap();
    std::fs::write(
        dir.join("changed.dovy"),
        CLIENT.replace(
            "value Order(item: String, quantity: Int)",
            "value Order(item: String, quantity: Int, rush: Bool = false)",
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("clash.dovy"),
        CLIENT
            .replace("value Order(item: String, quantity: Int)", "value Order(item: String, quantity: String)")
            .replace("Order(\"pen\", 2)", "Order(\"pen\", \"2\")")
            .replace("placed += order.quantity", "placed += 1"),
    )
    .unwrap();
    for name in ["server", "same", "changed", "clash"] {
        let out = dovy(dir, &["build", &format!("{name}.dovy")]);
        assert!(out.status.success(), "{}", text(&out.stderr));
    }
    let port_file = dir.join("port");
    let stop_file = dir.join("stop");
    let exe = |name: &str| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    let mut server = Command::new(exe("server"))
        .args([port_file.to_str().unwrap(), stop_file.to_str().unwrap()])
        .current_dir(dir)
        .spawn()
        .expect("the server starts");
    let mut port = String::new();
    for _ in 0..400 {
        if let Ok(p) = std::fs::read_to_string(&port_file)
            && !p.is_empty()
        {
            port = p;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let run = |name: &str| {
        let out = Command::new(exe(name)).arg(&port).current_dir(dir).output().expect("the client runs");
        format!("{}{}", text(&out.stdout), text(&out.stderr))
    };
    let same = run("same");
    let changed = run("changed");
    let clash = run("clash");
    std::fs::write(&stop_file, "").unwrap();
    let _ = server.wait();
    assert_eq!(same, "placed 2\n");
    // A field with a default is filled in by the reader: the builds agree.
    assert_eq!(changed, "placed 4\n");
    assert_eq!(clash, "true: `Order`: field `quantity` is a `Int` in the other build and a `String` here\n");
}
