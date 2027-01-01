// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `dovyc cluster manifest` and `dovyc cluster check`
//! (`src/compiler/src/clustercmd.dovy`, chapter 29.8) against `dovy cluster`:
//! the same manifest of each build, and the same report, line for line
//! and with the same status, for every pair of builds compared.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// Build `src/compiler/` with this compiler and give the executable.
fn dovyc(dir: &Path) -> PathBuf {
    let exe = dir.join(if cfg!(windows) { "dovyc.exe" } else { "dovyc" });
    let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .env("DOVY_VERIFY_MIR", "0")
        .current_dir(root())
        .arg("build")
        .arg(root().join("src/compiler"))
        .arg("-o")
        .arg(&exe)
        .output()
        .expect("runs dovy");
    assert!(
        out.status.success(),
        "the compiler written in Dovy does not build:\n{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    exe
}

fn run(exe: &Path, dir: &Path, args: &[&str]) -> Output {
    Command::new(exe)
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_STD", root().join("src/std"))
        .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
        .output()
        .expect("the compiler runs")
}

const OLD: &str = r#"import cluster
import cluster.{Cluster, Node}
import encoding.binary.{Id}

value Order(item: String, quantity: Int)

value Note(@Id(1) text: String, @Id(2) stars: Int = 0)

enum Status { Open, Shipped(at: Int) }

shared class Book {
    var orders: List<Order> = []

    pub fun place(order: Order): Int {
        orders.add(order)
        return orders.count
    }

    pub fun status(): Status = Status.Open

    pub fun total(): Int = orders.count

    pub fun note(n: Note): Int = n.stars
}

fun count(on: Cluster, node: Node): Int = on.run(node) { 1 }.ok() ?? 0

fun main() {}
"#;

#[test]
fn the_dovy_compiler_compares_builds_as_the_rust_one_does() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let exe = dovyc(dir);
    let versions = [
        ("old.dovy", OLD.to_string()),
        (
            "new.dovy",
            OLD.replace(
                "value Order(item: String, quantity: Int)",
                "value Order(item: String, quantity: Int, rush: Bool)",
            )
            .replace("Shipped(at: Int) }", "Shipped(at: Int), Lost }")
            .replace("pub fun total(): Int = orders.count", "pub fun count(): Int = orders.count"),
        ),
        (
            "retyped.dovy",
            OLD.replace("value Order(item: String, quantity: Int)", "value Order(item: String, quantity: f64)")
                .replace("@Id(2) stars: Int = 0", "@Id(2) stars: Int = 0, @Id(3) author: String = \"\", count: Int")
                .replace("enum Status { Open, Shipped(at: Int) }", "value Status(open: Bool)")
                .replace("pub fun status(): Status = Status.Open", "pub fun status(): Status = Status(true)")
                .replace("pub fun total(): Int", "pub fun total(): String")
                .replace("= orders.count\n\n    pub fun note", "= \"${orders.count}\"\n\n    pub fun note")
                .replace("on.run(node) { 1 }", "on.run(node) { 2 }"),
        ),
    ];
    for (name, text) in &versions {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let dovy = Path::new(env!("CARGO_BIN_EXE_dovy"));
    for (name, _) in &versions {
        let rust = run(dovy, dir, &["cluster", "manifest", name]);
        let ours = run(&exe, dir, &["cluster", "manifest", name]);
        assert!(rust.status.success(), "{name}: {}", String::from_utf8_lossy(&rust.stderr));
        assert_eq!(
            String::from_utf8_lossy(&ours.stdout),
            String::from_utf8_lossy(&rust.stdout),
            "the manifest of {name}: {}",
            String::from_utf8_lossy(&ours.stderr)
        );
        assert_eq!(ours.status.code(), rust.status.code(), "{name}");
        let saved = Path::new(name).with_extension("manifest");
        std::fs::write(dir.join(&saved), &rust.stdout).unwrap();
    }
    let mut compared = 0;
    for (a, _) in &versions {
        for (b, _) in &versions {
            // A build against a build, and a saved manifest against a build.
            let saved = Path::new(a).with_extension("manifest");
            for old in [a.to_string(), saved.to_string_lossy().into_owned()] {
                let rust = run(dovy, dir, &["cluster", "check", &old, b]);
                let ours = run(&exe, dir, &["cluster", "check", &old, b]);
                assert_eq!(
                    String::from_utf8_lossy(&ours.stdout),
                    String::from_utf8_lossy(&rust.stdout),
                    "cluster check {old} {b}: {}",
                    String::from_utf8_lossy(&ours.stderr)
                );
                assert_eq!(ours.status.code(), rust.status.code(), "cluster check {old} {b}");
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 18);
}
