// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end: `dovy` builds native executables that run.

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

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n")
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).replace("\r\n", "\n")
}

#[test]
fn new_project_builds_and_prints_hello() {
    let tmp = tempfile::tempdir().unwrap();
    let new = dovy(tmp.path(), &["new", "hello"]);
    assert!(new.status.success(), "{}", stderr(&new));
    let project = tmp.path().join("hello");

    let build = dovy(&project, &["build"]);
    assert!(build.status.success(), "{}", stderr(&build));
    let exe = project.join("target/dev").join(if cfg!(windows) { "hello.exe" } else { "hello" });
    let run = Command::new(&exe).output().unwrap();
    assert!(run.status.success());
    assert_eq!(stdout(&run), "Hello, Dovy\n");

    // Windows debuggers read the PDB the linker writes beside the program.
    if cfg!(windows) {
        let pdb = project.join("target/dev/hello.pdb");
        assert!(std::fs::metadata(&pdb).is_ok_and(|m| m.len() > 0), "no {}", pdb.display());
    }

    // Hello world stays small (chapter 23.7 aims for under 500 KB).
    let size = std::fs::metadata(&exe).unwrap().len();
    assert!(size < 500 * 1024, "hello world is {size} bytes");
}

#[test]
fn packages_span_files_and_run_passes_through() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"multi\"\n").unwrap();
    std::fs::write(
        root.join("src/main.dovy"),
        "fun main() {\n    first()\n    print(\"tab\\there \\u{1F680}\")\n    second()\n}\n",
    )
    .unwrap();
    std::fs::write(root.join("src/parts.dovy"), "internal fun first() = print(\"one\")\n\ninternal fun second() {\n    print(\"\"\"\n        two\n          lines\n        \"\"\")\n}\n").unwrap();
    std::fs::write(root.join("src/parts_test.dovy"), "this is not compiled by build\n").unwrap();
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "one\ntab\there \u{1F680}\ntwo\n  lines\n");
}

#[test]
fn private_declarations_stay_in_their_file() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    std::fs::create_dir(root.join("src")).unwrap();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"vis\"\n").unwrap();
    std::fs::write(root.join("src/main.dovy"), "fun main() = helper()\n").unwrap();
    std::fs::write(root.join("src/parts.dovy"), "fun helper() = print(\"hidden\")\n").unwrap();
    let run = dovy(root, &["run"]);
    assert!(!run.status.success());
    let err = stderr(&run);
    assert!(err.contains("`helper` is private to the file that declares it"), "{err}");
    assert!(err.contains("mark it `internal`"), "{err}");
}

#[test]
fn single_file() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("script.dovy"), "fun main() = print(\"from a file\")\n").unwrap();
    let run = dovy(tmp.path(), &["run", "script.dovy"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "from a file\n");
}

#[test]
fn errors_point_at_the_source() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("bad.dovy"), "fun main() {\n    pritn(\"x\")\n}\n").unwrap();
    let out = dovy(tmp.path(), &["check", "bad.dovy"]);
    assert!(!out.status.success());
    assert_eq!(
        stderr(&out),
        "error: cannot find `pritn`\n --> bad.dovy:2:5\n  |\n2 |     pritn(\"x\")\n  |     ^^^^^\n  |\nhelp: did you mean `print`?\nerror: could not compile `bad`: 1 error\n"
    );
}

/// Write `files` (path, text) under `root`, creating directories.
fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

const SHOP: &[(&str, &str)] = &[
    ("dovy.toml", "[package]\nname = \"shop\"\n"),
    (
        "src/main.dovy",
        "import orders.{Order, total}\nimport storage.postgres as pg\nimport orders.second\n\nfun main() {\n    let o = Order(3, 250)\n    print(total(o))\n    let repo: pg.Repo = pg.open(\"db\")\n    repo.save(o)\n    print(pg.count(repo))\n    print(pg.Repo.named(\"x\").name)\n    print([1, 2, 3].second())\n    print(helper())\n}\n",
    ),
    ("src/util.dovy", "internal fun helper(): String = \"helped\"\n"),
    (
        "src/orders/order.dovy",
        "pub value Order(pub count: Int, pub price: Int)\n\npub fun total(o: Order): Int = o.count * price(o)\n\ninternal fun price(o: Order): Int = o.price\n\npub fun List<T>.second<T>(): T = self[1]\n",
    ),
    (
        "src/storage/postgres/repo.dovy",
        "import orders.Order\n\npub class Repo(pub name: String) {\n    var saved: Int = 0\n\n    pub fun save(o: Order) {\n        saved += o.count\n    }\n\n    internal get savedCount: Int = saved\n\n    pub static fun named(n: String): Repo = Repo(n)\n}\n\npub fun open(name: String): Repo = Repo(name)\n\npub fun count(r: Repo): Int = r.savedCount\n\n// The same name as in `orders`: each package has its own.\nfun price(): Int = 0\n",
    ),
];

#[test]
fn packages_are_directories_and_imports_name_their_declarations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, SHOP);
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "750\n3\nx\n2\nhelped\n");
    assert!(!stderr(&run).contains("warning"), "{}", stderr(&run));
}

#[test]
fn packages_see_only_what_others_export() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, SHOP);
    write_tree(
        root,
        &[(
            "src/main.dovy",
            "import orders.{Order, price}\nimport orders.missing\nimport ordrs.Thing\nimport storage.postgres as pg\n\nfun main() {\n    print(pg.nothing)\n    print(pg.open(\"a\").savedCount)\n}\n",
        )],
    );
    let check = dovy(root, &["check"]);
    assert!(!check.status.success());
    let err = stderr(&check);
    for expected in [
        "error: `price` is `internal` to package `orders`",
        "error: package `orders` has no `missing`",
        "error: there is no package `ordrs`",
        "help: did you mean `orders`?",
        "error: package `storage.postgres` has no `nothing`",
        "error: `savedCount` of `Repo` is `internal` to package `storage.postgres`",
    ] {
        assert!(err.contains(expected), "missing {expected:?} in\n{err}");
    }
}

#[test]
fn package_cycles_are_errors_and_unused_imports_warnings() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, SHOP);
    write_tree(root, &[("src/orders/back.dovy", "import storage.postgres.Repo\n\nfun r(x: Repo): Int = 1\n")]);
    let check = dovy(root, &["check"]);
    assert!(!check.status.success());
    let err = stderr(&check);
    assert!(err.contains("packages may not import each other in a cycle"), "{err}");

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, SHOP);
    write_tree(root, &[("src/math/m.dovy", "pub fun sq(x: Int): Int = x * x\n"), ("src/extra.dovy", "import math.*\n")]);
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert!(stderr(&run).contains("warning: nothing from `math` is used"), "{}", stderr(&run));
}
