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
fn package_cycles_work_and_unused_imports_warn() {
    // `orders` and `storage.postgres` import each other: allowed in a project.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, SHOP);
    write_tree(
        root,
        &[("src/orders/back.dovy", "import storage.postgres.Repo\n\npub fun saved(x: Repo): Int = x.name.byteCount\n")],
    );
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));

    // A value needing itself through another package is an error that shows the chain.
    write_tree(
        root,
        &[
            ("src/orders/limits.dovy", "import storage.postgres.cap\n\npub const limit: Int = cap + 1\n"),
            ("src/storage/postgres/cap.dovy", "import orders.limit\n\npub const cap: Int = limit * 2\n"),
        ],
    );
    let check = dovy(root, &["check"]);
    assert!(!check.status.success());
    let err = stderr(&check);
    assert!(err.contains("needs its own value to be computed"), "{err}");

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(root, SHOP);
    write_tree(
        root,
        &[("src/math/m.dovy", "pub fun sq(x: Int): Int = x * x\n"), ("src/extra.dovy", "import math.*\n")],
    );
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert!(stderr(&run).contains("warning: nothing from `math` is used"), "{}", stderr(&run));
}

fn dovy_home(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .env("DOVY_HOME", home)
        .output()
        .expect("dovy runs")
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

/// A tagged release of a library in a new repository.
fn library(root: &Path, name: &str, version: &str, files: &[(&str, &str)]) -> String {
    let dir = root.join(name);
    write_tree(&dir, files);
    git(&dir, &["init", "-q", "-b", "main"]);
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", version]);
    git(&dir, &["tag", &format!("v{version}")]);
    file_url(&dir)
}

#[test]
fn git_dependencies_build_lock_and_work_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let t = tmp.path();
    let home = t.join("home");
    let util = library(
        t,
        "util",
        "0.3.1",
        &[
            ("dovy.toml", "[package]\nname = \"util\"\nversion = \"0.3.1\"\n"),
            ("src/lib.dovy", "pub fun twice(x: Int): Int = x * 2\n"),
        ],
    );
    let lib = library(
        t,
        "lib",
        "1.2.0",
        &[
            (
                "dovy.toml",
                &format!("[package]\nname = \"lib\"\nversion = \"1.2.0\"\n\n[dependencies]\nutil = \"{util}@0.3\"\n"),
            ),
            (
                "src/lib.dovy",
                "import inner.helper\nimport util.twice\n\npub fun answer(): Int = twice(helper())\n\npub fun Int.doubled(): Int = twice(self)\n",
            ),
            ("src/inner/h.dovy", "pub fun helper(): Int = 21\n"),
        ],
    );
    let app = t.join("app");
    write_tree(
        &app,
        &[
            ("dovy.toml", "[package]\nname = \"app\"\n"),
            (
                "src/main.dovy",
                "import lib.{answer, doubled}\nimport lib.inner\n\nfun main() {\n    print(answer())\n    print(inner.helper())\n    print(5.doubled())\n}\n",
            ),
        ],
    );
    let add = dovy_home(&app, &home, &["add", &lib]);
    assert!(add.status.success(), "{}", stderr(&add));
    let manifest = std::fs::read_to_string(app.join("dovy.toml")).unwrap();
    assert!(manifest.contains(&format!("lib = \"{lib}@1.2\"")), "{manifest}");
    let run = dovy_home(&app, &home, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "42\n21\n10\n");
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
    assert!(lock.contains("version  = \"1.2.0\"") && lock.contains("version  = \"0.3.1\""), "{lock}");

    // The graph, and why a package is in it.
    let tree = dovy_home(&app, &home, &["tree"]);
    assert!(
        stdout(&tree).contains("└── lib v1.2.0") && stdout(&tree).contains("    └── util v0.3.1"),
        "{}",
        stdout(&tree)
    );
    assert_eq!(stdout(&dovy_home(&app, &home, &["why", "util"])), "app -> lib -> util\n");

    // Offline, from the cache; then from `vendor/` alone.
    let off = dovy_home(&app, &home, &["--offline", "run"]);
    assert!(off.status.success(), "{}", stderr(&off));
    assert!(dovy_home(&app, &home, &["vendor"]).status.success());
    let empty = t.join("empty-home");
    let vendored = dovy_home(&app, &empty, &["--offline", "run"]);
    assert!(vendored.status.success(), "{}", stderr(&vendored));
    std::fs::remove_dir_all(app.join("vendor")).unwrap();
    let missing = dovy_home(&app, &empty, &["--offline", "run"]);
    assert!(stderr(&missing).contains("offline"), "{}", stderr(&missing));

    // A dependency's own dependencies are not the root's to import.
    write_tree(&app, &[("src/main.dovy", "import util.twice\n\nfun main() = print(twice(1))\n")]);
    let check = dovy_home(&app, &home, &["check"]);
    assert!(stderr(&check).contains("there is no package `util`"), "{}", stderr(&check));

    let remove = dovy_home(&app, &home, &["remove", "lib"]);
    assert!(remove.status.success(), "{}", stderr(&remove));
    assert!(!std::fs::read_to_string(app.join("dovy.lock")).unwrap().contains("lib"));
}

/// A `file://` URL for a local repository, on every platform.
fn file_url(dir: &Path) -> String {
    let p = dir.display().to_string().replace('\\', "/");
    if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") }
}

#[test]
fn dovy_test_runs_tests_with_test_access() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"shop\"\n"),
            ("src/main.dovy", "fun main() {\n    print(\"shop\")\n}\n\ntest \"inline\" {\n    assert 1 + 1 == 2\n}\n"),
            (
                "src/orders/pricing.dovy",
                "class Book() {\n    var hits = 0\n    fun lookup(): Int {\n        hits += 1\n        return 5\n    }\n}\n\nfun double(x: Int): Int = x * 2\n",
            ),
            (
                "src/orders/pricing_test.dovy",
                "test \"private members are reachable\" {\n    let b = Book()\n    assert b.lookup() == 5\n    assert b.hits == 1\n    b.hits = 0\n}\n\ntest \"wrong on purpose\" {\n    assert double(3) == 7\n}\n\n@Ignore(\"later\")\ntest \"ignored\" {\n    assert false\n}\n\n@Timeout(30ms)\n@Tag(\"slow\")\ntest \"too slow\" {\n    sleep(2s)\n}\n",
            ),
            (
                "tests/errors_test.dovy",
                "value Bad(pub message: String) : Error\n\nfun parse(s: String): Result<Int, Bad> {\n    if s == \"x\" {\n        return Err(Bad(\"bad input\"))\n    }\n    return Ok(1)\n}\n\ntest \"fallible\" {\n    let v = parse(\"x\")?\n    assert v == 1\n}\n",
            ),
        ],
    );
    // A normal build skips test code.
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "shop\n");

    let t = dovy(root, &["test"]);
    let err = stderr(&t);
    assert!(!t.status.success());
    assert!(err.contains("2 passed, 3 failed, 1 ignored"), "{err}");
    assert!(err.contains("assertion failed: double(3) == 7\n    left:  6\n    right: 7"), "{err}");
    assert!(err.contains("timed out after 30 ms"), "{err}");
    assert!(err.contains("FAIL test \"fallible\"") && err.contains("error: bad input"), "{err}");
    assert!(!err.contains("<test runner>"), "{err}");
    let xml = std::fs::read_to_string(root.join("target/test/junit.xml")).unwrap();
    assert!(xml.contains("<skipped message=\"later\"/>"), "{xml}");

    let one = dovy(root, &["test", "private members are reachable"]);
    assert!(one.status.success(), "{}", stderr(&one));
    assert!(stderr(&one).contains("1 passed, 0 failed, 5 filtered out"), "{}", stderr(&one));
    let tagged = dovy(root, &["test", "--skip-tag", "slow", "orders"]);
    assert!(stderr(&tagged).contains("1 passed, 1 failed, 1 ignored, 3 filtered out"), "{}", stderr(&tagged));

    // Program code cannot use test code.
    std::fs::write(root.join("src/leak.dovy"), "fun leak(): Int = parse(\"1\") ?? 0\n").unwrap();
    let leak = dovy(root, &["test"]);
    assert!(stderr(&leak).contains("cannot find `parse`"), "{}", stderr(&leak));
}

#[test]
fn dovy_fmt_formats_and_checks() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"tidy\"\n"),
            ("src/main.dovy", "fun main( ) {\n  print( 1+2 )\n}\n"),
            ("tests/a_test.dovy", "test \"t\" {\n    assert 1 == 1\n}\n"),
        ],
    );
    let check = dovy(root, &["fmt", "--check"]);
    assert!(!check.status.success());
    assert!(stdout(&check).contains("main.dovy") && !stdout(&check).contains("a_test"), "{}", stdout(&check));
    let fmt = dovy(root, &["fmt"]);
    assert!(fmt.status.success(), "{}", stderr(&fmt));
    assert_eq!(std::fs::read_to_string(root.join("src/main.dovy")).unwrap(), "fun main() {\n    print(1 + 2)\n}\n");
    assert!(dovy(root, &["fmt", "--check"]).status.success());
    std::fs::write(root.join("src/bad.dovy"), "fun (\n").unwrap();
    let bad = dovy(root, &["fmt"]);
    assert!(!bad.status.success() && stderr(&bad).contains("syntax errors"), "{}", stderr(&bad));
}
