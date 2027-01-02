// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! End-to-end: `dovy` builds native executables that run.

use std::io::Write as _;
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

    // Hello world stays small (chapter 23.7 aims for under 500 KB). What
    // answers `dovy monitor` and `dovy profile` is in every program since
    // 0.5.4, about 155 KB; on Linux arm the parts of the file also start at
    // multiples of 64 KB, which takes it to 507 KB.
    let limit = if cfg!(all(target_os = "linux", target_arch = "aarch64")) { 560 } else { 500 };
    let size = std::fs::metadata(&exe).unwrap().len();
    assert!(size < limit * 1024, "hello world is {size} bytes");

    // An IDE wizard makes the directory first; a project there is refused.
    let made = tmp.path().join("made");
    std::fs::create_dir_all(made.join(".idea")).unwrap();
    let into = dovy(tmp.path(), &["new", "made"]);
    assert!(into.status.success(), "{}", stderr(&into));
    assert!(made.join("src/main.dovy").is_file());
    let again = dovy(tmp.path(), &["new", "made"]);
    assert!(stderr(&again).contains("already exists"), "{}", stderr(&again));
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

/// A program that a signal stops: `dovy run` names the signal, and gives
/// the status a shell gives (18.1).
#[cfg(unix)]
#[test]
fn run_names_the_signal_that_stopped_the_program() {
    let tmp = tempfile::tempdir().unwrap();
    for (n, name) in [(11, "SIGSEGV (segmentation fault)"), (6, "SIGABRT (aborted)")] {
        let program = "@Foreign(\"raise\", writes = false)\nunsafe fun cRaise(n: c.Int): c.Int\n\nfun main() {\n    let _ = unsafe { cRaise(NUMBER) }\n}\n";
        std::fs::write(tmp.path().join("t.dovy"), program.replace("NUMBER", &n.to_string())).unwrap();
        let run = dovy(tmp.path(), &["run", "t.dovy"]);
        assert_eq!(stderr(&run), format!("error: the program was stopped by {name}\n"));
        assert_eq!(run.status.code(), Some(128 + n));
    }
}

/// `--timings` names each phase of the build, with its share (chapter
/// 21.3), on the standard error, leaving the program's output alone.
#[test]
fn timings_name_each_phase() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("t.dovy"), "fun main() = print(\"timed\")\n").unwrap();
    let run = dovy(tmp.path(), &["run", "--timings", "t.dovy"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "timed\n");
    let err = stderr(&run);
    assert!(err.contains("Timings of `t`:"), "{err}");
    for phase in ["load", "check", "lower", "codegen", "link", "total"] {
        assert!(err.lines().any(|l| l.trim_start().starts_with(phase) && l.ends_with('%')), "{phase}: {err}");
    }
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

/// A directory under `src/` named unlike a package is data when it holds
/// no Dovy source (chapter 12.1), and an error when it does.
#[test]
fn data_directories_need_no_package_name() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"words\"\n"),
            ("src/main.dovy", "fun main() {\n    print(\"ok\")\n}\n"),
            ("src/EN/strings.txt", "hello\n"),
            ("src/Data Files/deep/more.txt", "x\n"),
        ],
    );
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "ok\n");
    write_tree(root, &[("src/EN/greet.dovy", "pub fun hi(): String = \"hi\"\n")]);
    let run = dovy(root, &["run"]);
    assert!(!run.status.success());
    assert!(stderr(&run).contains("cannot be a package"), "{}", stderr(&run));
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
fn a_dependency_imports_the_standard_library_beside_a_root_package_of_its_name() {
    // The root's own `json` package hides `std.json` from the root only.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("lib/dovy.toml", "[package]\nname = \"lib\"\nversion = \"0.1.0\"\n"),
            ("lib/src/lib.dovy", "import json\n\npub fun encoded(n: Int): String = json.encode(n)\n"),
            ("app/dovy.toml", "[package]\nname = \"app\"\n\n[dependencies]\nlib = { path = \"../lib\" }\n"),
            ("app/src/json/mine.dovy", "pub fun mine(): Int = 7\n"),
            (
                "app/src/main.dovy",
                "import lib\nimport json\n\nfun main() {\n    print(lib.encoded(3))\n    print(json.mine())\n}\n",
            ),
        ],
    );
    let run = dovy(&root.join("app"), &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "3\n7\n");
}

#[test]
fn embed_places_a_project_file_in_the_program() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("app");
    write_tree(
        &root,
        &[
            ("dovy.toml", "[package]\nname = \"app\"\n"),
            ("src/data/schema.sql", "create table t (id int);\n"),
            (
                "src/main.dovy",
                "const SCHEMA = embed(\"data/schema.sql\")\n\nfun main() {\n    print(SCHEMA.trim())\n    print(embedBytes(\"data/schema.sql\").count)\n}\n",
            ),
        ],
    );
    std::fs::write(tmp.path().join("secret.txt"), "outside").unwrap();
    let run = dovy(&root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "create table t (id int);\n25\n");
    write_tree(&root, &[("src/main.dovy", "fun main() {\n    print(embed(\"../../secret.txt\"))\n}\n")]);
    let check = dovy(&root, &["check"]);
    assert!(!check.status.success());
    assert!(
        stderr(&check).contains("cannot embed `../../secret.txt`: it is outside the project"),
        "{}",
        stderr(&check)
    );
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

/// `@Experimental` (chapter 26.5): refused outside the project that
/// declares it, until the package or what uses it says so.
#[test]
fn experimental_apis_ask_first() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let manifest = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlib = { path = \"lib\" }\n";
    write_tree(
        root,
        &[
            ("dovy.toml", manifest),
            (
                "src/main.dovy",
                "import lib.{fast, plain, Mode}\n\nfun main() {\n    print(fast(2) + plain(1))\n    print(Mode.Quick)\n}\n",
            ),
            ("lib/dovy.toml", "[package]\nname = \"lib\"\nversion = \"0.1.0\"\n"),
            (
                "lib/src/lib.dovy",
                "@Experimental(\"lanes\")\npub fun fast(x: Int): Int = x * 2\n\npub fun plain(x: Int): Int = fast(x) + 1\n\n\
                 pub enum Mode {\n    Slow\n    @Experimental(\"modes\")\n    Quick\n}\n",
            ),
        ],
    );
    let refused = dovy(root, &["run"]);
    let err = stderr(&refused);
    assert!(!refused.status.success());
    assert!(err.contains("`fast` is experimental: it may change or go in any minor release"), "{err}");
    assert!(err.contains("add `lanes` to `[experimental] features = [...]` of dovy.toml"), "{err}");
    assert!(err.contains("`Mode.Quick` is experimental"), "{err}");
    assert!(!err.contains("`plain` is"), "{err}");

    // The package opts in, by name.
    write_tree(root, &[("dovy.toml", &format!("{manifest}\n[experimental]\nfeatures = [\"lanes\"]\n"))]);
    let err = stderr(&dovy(root, &["run"]));
    assert!(!err.contains("`fast` is experimental") && err.contains("`Mode.Quick` is experimental"), "{err}");
    write_tree(root, &[("dovy.toml", &format!("{manifest}\n[experimental]\nfeatures = [\"lanes\", \"modes\"]\n"))]);
    let run = dovy(root, &["run"]);
    assert_eq!(stdout(&run), "7\nQuick\n", "{}", stderr(&run));

    // Or what uses it is experimental too.
    let marked = "import lib.fast\n\n@Experimental(\"lanes\")\nfun twice(x: Int): Int = fast(fast(x))\n\nfun main() {\n    print(twice(3))\n}\n";
    write_tree(root, &[("dovy.toml", manifest), ("src/main.dovy", marked)]);
    let run = dovy(root, &["run"]);
    assert_eq!(stdout(&run), "12\n", "{}", stderr(&run));

    write_tree(root, &[("dovy.toml", &format!("{manifest}\n[experimental]\nlanes = true\n"))]);
    assert!(stderr(&dovy(root, &["run"])).contains("[experimental] lists the experimental features used"));
}

#[test]
fn lints_warn_without_stopping_the_build() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let program = "@Data\nvalue Point(x: Int)\n\n@Derive(Eq, Hash)\nclass Order(@Key var id: Int)\n\n\
                   @Deprecated(\"use b\")\nfun a(): Int = 1\n\nfun main() {\n    print(a())\n}\n";
    write_tree(root, &[("lint.dovy", program)]);
    let run = dovy(root, &["run", "lint.dovy"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let err = stderr(&run);
    assert!(err.contains("warning: `@Data` is redundant on a value"), "{err}");
    assert!(err.contains("warning: the key field `id` is a `var`"), "{err}");
    assert!(err.contains("warning: `a` is deprecated: use b"), "{err}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "1\n");
}

/// A task started in a loop's body and not awaited there (11.3) is
/// awaited by the turn: the warning names what starts them together.
#[test]
fn a_task_left_in_a_loop_body_is_warned_about() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let program = "fun main() {\n    for i in 0..<3 {\n        async { print(i) }\n    }\n    \
                   for i in 0..<2 {\n        let a = async { i + 1 }\n        print(await a)\n    }\n}\n";
    write_tree(root, &[("tasks.dovy", program)]);
    let run = dovy(root, &["run", "tasks.dovy"]);
    assert!(run.status.success(), "{}", stderr(&run));
    let err = stderr(&run);
    assert_eq!(err.matches("warning: this task belongs to one turn of the loop").count(), 1, "{err}");
    assert!(err.contains("`parEach` or `parMap`"), "{err}");
    assert_eq!(String::from_utf8_lossy(&run.stdout), "0\n1\n2\n1\n2\n");
}

/// A release build in parts whose objects go to the linker one by one,
/// as on Windows, where objects cannot be combined into one (21.8): the
/// program is the same, and a whole build after it forgets the list.
#[test]
fn a_release_build_in_parts_links_its_objects_one_by_one() {
    if Command::new("clang").arg("--version").output().is_err() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let program = "fun square(x: Int): Int = x * x\n\nfun total(xs: List<Int>): Int {\n    var sum = 0\n    \
                   for x in xs {\n        sum += square(x)\n    }\n    return sum\n}\n\n\
                   fun main() {\n    let words = \"a b c\".split(\" \")\n    print(total([1, 2, 3]) + words.count)\n}\n";
    write_tree(root, &[("parts.dovy", program)]);
    let name = if cfg!(windows) { "parts.exe" } else { "parts" };
    let build = |parts: bool| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        c.current_dir(root).args(["build", "--release", "parts.dovy", "-o", name]);
        if parts {
            c.env("DOVY_LINK_PARTS", "1").env("DOVY_UNIT_MIN", "2").env("DOVY_UNITS", "3");
        } else {
            c.env("DOVY_UNITS", "1");
        }
        let out = c.output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        let run = Command::new(root.join(name)).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&run.stdout), "17\n", "{}", stderr(&run));
    };
    let listed = || {
        std::fs::read_dir(root.join(".dovy-build").join("release"))
            .unwrap()
            .flatten()
            .any(|e| e.path().extension().is_some_and(|x| x == "parts"))
    };
    build(true);
    assert!(listed(), "the parts were combined, not listed");
    build(false);
    assert!(!listed(), "a whole build kept the list of an earlier one");
}

/// The trace tables of a release build in parts: only the first names every
/// function, the others those of their own code, and each says where its
/// code lies just before its header. A failure shows the same stack as in a
/// build in one piece, whichever parts its frames are in.
#[test]
#[cfg(target_os = "linux")]
fn the_trace_tables_of_a_build_in_parts_repeat_nothing() {
    use object::{Object, ObjectSection, ObjectSymbol};
    if Command::new("clang").arg("--version").output().is_err() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let mut program = String::from("@NoInline\nfun step0(xs: List<Int>, i: Int): Int = xs[i]\n\n");
    for k in 1..30 {
        let inline = if k % 3 == 0 { "" } else { "@NoInline\n" };
        program += &format!(
            "{inline}fun step{k}(xs: List<Int>, i: Int): Int {{\n    let a = step{}(xs, i)\n    return a ^ {k}\n}}\n\n",
            k - 1
        );
    }
    program += "fun main() {\n    print(step29([1, 2], 1))\n    print(step29([1, 2], 7))\n}\n";
    write_tree(root, &[("parts.dovy", &program)]);
    let build = |parts: &str| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        c.current_dir(root).args(["build", "--release", "parts.dovy", "-o", "parts"]);
        let out = c.env("DOVY_UNIT_MIN", "2").env("DOVY_UNITS", parts).output().unwrap();
        assert!(out.status.success(), "{}", stderr(&out));
        let run = Command::new(root.join("parts")).output().unwrap();
        assert!(!run.status.success());
        stderr(&run)
    };
    let whole = build("1");
    assert!(whole.contains("step0") && whole.contains("step15") && whole.contains("step29"), "{whole}");
    assert_eq!(build("3"), whole);

    let bytes = std::fs::read(root.join("parts")).unwrap();
    let file = object::File::parse(&*bytes).unwrap();
    let table = |name: &str| {
        let at = file.symbol_by_name(name).unwrap_or_else(|| panic!("no {name}")).address();
        let section = file.sections().find(|s| s.address() <= at && at < s.address() + s.size()).unwrap();
        (section.data().unwrap(), (at - section.address()) as usize)
    };
    let word = |(data, at): (&[u8], usize), i: usize| {
        u32::from_le_bytes(data[at + i * 4..at + i * 4 + 4].try_into().unwrap()) as usize
    };
    let first = table("dovy_trace_table");
    for name in ["dovy_trace_table$1", "dovy_trace_table$2"] {
        let t = table(name);
        assert!(word(t, 0) * 4 < word(first, 0) * 3, "{name}: {} of {} entries", word(t, 0), word(first, 0));
        // Two ends for each section of its code, each a distance from there.
        let ends = word(t, 5);
        assert!(ends >= 2 && ends.is_multiple_of(2), "{name}: {ends} ends");
        for i in 1..=ends {
            assert!(word((t.0, t.1 - i * 16), 2) > 0, "{name}: an end without code");
        }
    }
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
    let json: serde_json::Value = serde_json::from_str(&stdout(&dovy_home(&app, &home, &["tree", "--json"]))).unwrap();
    let names: Vec<(&str, &str)> = json
        .as_array()
        .unwrap()
        .iter()
        .map(|p| (p["name"].as_str().unwrap(), p["version"].as_str().unwrap()))
        .collect();
    assert_eq!(names, [("lib", "1.2.0"), ("util", "0.3.1")], "{json}");
    for p in json.as_array().unwrap() {
        assert!(Path::new(p["root"].as_str().unwrap()).join("dovy.toml").is_file(), "{p}");
    }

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

/// The fakes of `test` (chapter 19.7): each test gets its own clock,
/// virtual from the first `test.clock`, and its own database with the
/// project's migrations; `test.conflict(db)` makes writes conflict.
#[test]
fn dovy_test_gives_each_test_its_fakes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"tk\"\nversion = \"0.1.0\"\n"),
            ("migrations/0001_items.sql", "create table items (id integer primary key, name text)\n"),
            // A migration with a `-- down` part: only the part above it runs.
            (
                "migrations/0002_owner.sql",
                "alter table items add column owner text\n\n-- down\nalter table items drop column owner\ndrop table items\n",
            ),
            (
                "src/main.dovy",
                "import sql\nimport sql.{database, conflict}\nimport time.{Instant}\n\nfun main() {}\n\ntest \"the clock is virtual once asked for\" {\n    let clock = test.clock\n    let start = Instant.now()\n    assert start == Instant.parse(\"2026-01-01T00:00:00Z\")\n    let done = async {\n        sleep(1h)\n        Instant.now()\n    }\n    clock.advance(1h)\n    let end = await done\n    assert end - start == 1h\n}\n\ntest \"a test that never asks keeps the real clock\" {\n    let a = Instant.now()\n    sleep(5ms)\n    assert Instant.now() - a >= 5ms\n}\n\ntest \"each test has its own database, with the migrations\" {\n    let db = test.database()\n    db.execute(\"insert into items (id, name, owner) values (1, 'a', 'ada')\", [])?\n    assert sql.number(db, \"select count(*) from items\", [])? == 1\n    let other = test.database()\n    assert sql.number(other, \"select count(*) from items\", [])? == 0\n}\n\ntest \"a forced conflict\" {\n    let db = test.database()\n    test.conflict(db)\n    let r = db.execute(\"insert into items (id, name) values (2, 'b')\", [])\n    assert r.ok() == null\n    assert db.execute(\"insert into items (id, name) values (2, 'b')\", []).ok() != null\n}\n",
            ),
            (
                "src/net_test.dovy",
                "import http\nimport net.{TcpStream, TcpListener}\nimport net\n\ntest \"a faked HTTP answer\" {\n    test.http.on(\"GET\", \"https://api.example.com/rates\").returns(200, \"{\\\"eur\\\": 1.1}\", headers = [\"Content-Type\": \"application/json\"])\n    test.http.on(\"POST\", \"https://api.example.com/orders/*\").fails(\"connection reset\")\n    let r = http.get(\"https://api.example.com/rates\")?\n    assert r.status == 200\n    assert r.body.decodeUtf8() == \"{\\\"eur\\\": 1.1}\"\n    assert r.headers.get(\"content-type\") == \"application/json\"\n    let failed = http.postText(\"https://api.example.com/orders/7\", \"x\")\n    assert failed.ok() == null\n    assert test.http.requests.count == 2\n    assert test.http.requests[1].text == \"x\"\n    let client = http.Client()\n    let again = client.get(\"https://api.example.com/rates\")?\n    assert again.status == 200\n    assert client.opened == 0\n}\n\ntest \"outgoing network access is refused\" {\n    let r = http.get(\"https://example.com/\")\n    assert r.ok() == null\n    let c = TcpStream.connect(\"203.0.113.9\", 5432)\n    match c {\n        Ok(_) -> { assert false }\n        Err(e) -> { assert e.message.contains(\"refused in a test\") }\n    }\n    assert net.resolve(\"example.com\").ok() == null\n}\n\ntest \"the test's own machine is reachable, unless refused\" {\n    let l = TcpListener.bind(\"127.0.0.1\", 0)?\n    let address = l.localAddress()?\n    let port = address.port\n    let c = TcpStream.connect(\"127.0.0.1\", port)\n    assert c.ok() != null\n    test.network.refuse(\"127.0.0.1:$port\")\n    assert TcpStream.connect(\"127.0.0.1\", port).ok() == null\n    test.network.allow(\"127.0.0.1:$port\")\n    assert TcpStream.connect(\"127.0.0.1\", port).ok() != null\n}\n",
            ),
            (
                "src/fs_test.dovy",
                "import fs\nimport fs.{disk, realDisk}\n\ntest \"the test's own file system\" {\n    test.disk.write(\"conf/app.toml\", \"port = 9090\\n\")\n    assert fs.readText(\"conf/app.toml\")? == \"port = 9090\\n\"\n    fs.writeText(\"out.txt\", \"done\")?\n    assert test.disk.read(\"out.txt\") == \"done\"\n    let seen = async { fs.exists(\"out.txt\") }\n    assert await seen\n    assert not fs.exists(\"/etc/hostname\")\n    test.realDisk()\n    assert not fs.exists(\"out.txt\")\n}\n\ntest \"another test never sees those files\" {\n    assert not fs.exists(\"conf/app.toml\")\n}\n",
            ),
            (
                "src/fakes_test.dovy",
                "import math.{Random}\nimport os\nimport uuid.{Uuid}\nimport crypto\n\ntest \"the environment of a test\" {\n    assert os.env(\"PATH\") != null\n    test.env.set(\"PORT\", \"9090\")\n    test.env.remove(\"PATH\")\n    assert os.env(\"PORT\") == \"9090\"\n    assert os.env(\"PATH\") == null\n    let seen = async { os.env(\"PORT\") }\n    assert await seen == \"9090\"\n    test.env.set(\"PATH\", \"/x\")\n    test.env.clear()\n    assert os.env(\"PORT\") == null\n    assert os.env(\"PATH\") == null\n}\n\ntest \"another test sees the real environment\" {\n    assert os.env(\"PORT\") == null\n    assert os.env(\"PATH\") != null\n}\n\ntest \"a seeded test repeats its numbers\" {\n    test.random(seed = 42)\n    let a = Random().long()\n    let id = Uuid.v4()\n    test.random(seed = 42)\n    assert Random().long() == a\n    assert Uuid.v4() == id\n    assert crypto.random(16) != crypto.random(16)\n    test.random(seed = 42, crypto = true)\n    let key = crypto.random(16)\n    test.random(seed = 42, crypto = true)\n    assert crypto.random(16) == key\n}\n\ntest \"an unseeded test draws from the system\" {\n    assert Uuid.v4() != Uuid.v4()\n    assert Random().startSeed != Random().startSeed\n}\n",
            ),
        ],
    );
    if cfg!(unix) {
        // A program the test starts sees the test's environment.
        std::fs::write(
            root.join("src/child_env_test.dovy"),
            "import os\n\ntest \"a started program gets the test's environment\" {\n    test.env.set(\"GREETING\", \"hi\")\n    let out = os.run(\"sh\", [\"-c\", \"echo \\$GREETING\"])?\n    assert out.stdout == \"hi\\n\"\n}\n",
        )
        .unwrap();
    }
    let t = dovy(root, &["test"]);
    assert!(t.status.success(), "{}", stderr(&t));
    let passed = if cfg!(unix) { "14 passed, 0 failed" } else { "13 passed, 0 failed" };
    assert!(stderr(&t).contains(passed), "{}", stderr(&t));
}

/// Test doubles (chapter 19.7): mocks of traits and of classes, spies,
/// stubs of functions and of `lazy let`s, and `http.StubServer`. A normal
/// build has none of them, and the program runs as written.
#[test]
fn dovy_test_makes_mocks_spies_and_stubs() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", include_str!("doubles/dovy.toml")),
            ("src/main.dovy", include_str!("doubles/src/main.dovy")),
            ("src/main_test.dovy", include_str!("doubles/src/main_test.dovy")),
            ("src/mail/mailer.dovy", include_str!("doubles/src/mail/mailer.dovy")),
            ("src/signup/signup.dovy", include_str!("doubles/src/signup/signup.dovy")),
            ("src/signup/more_test.dovy", include_str!("doubles/src/signup/more_test.dovy")),
            ("src/store/store.dovy", include_str!("doubles/src/store/store.dovy")),
            ("src/rates/rates.dovy", include_str!("doubles/src/rates/rates.dovy")),
            ("src/api/api_test.dovy", include_str!("doubles/src/api/api_test.dovy")),
        ],
    );
    let t = dovy(root, &["test"]);
    assert!(t.status.success(), "{}", stderr(&t));
    assert!(stderr(&t).contains("17 passed, 0 failed"), "{}", stderr(&t));
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "30\n");
}

/// A program's own `stub`, `mock` and `spy` are its own, in its code and in
/// its tests; a `test` block beside the code makes doubles.
#[test]
fn a_program_may_call_its_functions_stub_and_mock() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"own\"\nversion = \"0.1.0\"\n"),
            (
                "src/main.dovy",
                "class Press(let ink: Int) {\n    internal fun stub(name: String): String = \"$name $ink\"\n}\n\n\
                 extend Press {\n    internal fun twice(): String = stub(\"a\") + stub(\"b\")\n}\n\n\
                 fun rate(): Int = 3\n\ntest \"beside the code\" {\n    stub(rate) { 4 }\n    assert rate() == 4\n}\n\n\
                 fun main() {\n    print(Press(1).twice())\n}\n",
            ),
            ("src/main_test.dovy", "test \"its own\" {\n    assert Press(2).twice() == \"a 2b 2\"\n}\n"),
            ("src/mine/mine.dovy", "pub fun mock<T>(x: T): T = x\npub fun spy(x: Int): Int = x + 1\n"),
            (
                "src/mine/mine_test.dovy",
                "test \"its own in its tests\" {\n    assert mock<Int>(2) == 2\n    assert spy(Int(\"2\".byteCount)) == 2\n}\n",
            ),
        ],
    );
    let t = dovy(root, &["test"]);
    assert!(t.status.success() && stderr(&t).contains("3 passed, 0 failed"), "{}", stderr(&t));
    let run = dovy(root, &["run"]);
    assert_eq!(stdout(&run), "a 1b 1\n", "{}", stderr(&run));
}

/// A double asked for where there is none to make says why.
#[test]
fn doubles_say_what_they_cannot_be() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"nd\"\nversion = \"0.1.0\"\n"),
            (
                "src/main.dovy",
                "trait Mailer {\n    fun send(to: String): Int\n}\n\nvalue Row(id: Int)\n\nfun main() {\n    let m = mock<Mailer>()\n}\n",
            ),
            (
                "src/main_test.dovy",
                "test \"data is never mocked\" {\n    let r = mock<Row>()\n}\n\ntest \"a mock has the type it stands for\" {\n    let n: Int = mock<Mailer>()\n}\n",
            ),
        ],
    );
    let check = dovy(root, &["check"]);
    assert!(!check.status.success());
    assert!(stderr(&check).contains("`mock` makes a test double, and exists only in test code"), "{}", stderr(&check));
    std::fs::write(
        root.join("src/main.dovy"),
        "trait Mailer {\n    fun send(to: String): Int\n}\n\nvalue Row(id: Int)\n\nfun main() {}\n",
    )
    .unwrap();
    let t = dovy(root, &["test"]);
    assert!(!t.status.success());
    let err = stderr(&t);
    assert!(err.contains("`Row` is data, and values and enums are never mocked: build a real one"), "{err}");
    assert!(err.contains("src/main_test.dovy:6:18"), "{err}");
}

/// Run-time reflection (chapter 13.5) across the packages of a project: each
/// type tells what its author chose, and `test.reflect` tells everything, of
/// the project's types and only in its tests.
#[test]
fn run_time_reflection_reaches_what_authors_chose() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", include_str!("reflect_run_time/dovy.toml")),
            ("src/main.dovy", include_str!("reflect_run_time/src/main.dovy")),
            ("src/main_test.dovy", include_str!("reflect_run_time/src/main_test.dovy")),
            ("src/items/items.dovy", include_str!("reflect_run_time/src/items/items.dovy")),
        ],
    );
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), include_str!("reflect_run_time/expected.out"));
    let t = dovy(root, &["test"]);
    assert!(stderr(&t).contains("3 passed, 0 failed"), "{}", stderr(&t));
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

    // The IDE test tree: one suite per file, one node per test.
    let tree = dovy(root, &["test", "--format", "teamcity", "--skip-tag", "slow"]);
    let out = stdout(&tree);
    assert!(out.starts_with("##teamcity[enteredTheMatrix]\n##teamcity[testingStarted]\n"), "{out}");
    assert!(out.contains("testSuiteStarted nodeId='1' parentNodeId='0' name='src/"), "{out}");
    let started = out.lines().find(|l| l.contains("testStarted") && l.contains("name='wrong on purpose'")).unwrap();
    assert!(started.contains("locationHint='dovy://") && started.ends_with("pricing_test.dovy:8']"), "{started}");
    assert!(
        out.contains("message='assertion failed: double(3) == 7' details='assertion failed: double(3) == 7|n"),
        "{out}"
    );
    assert!(out.contains("testIgnored") && out.contains("message='later'"), "{out}");
    assert_eq!(out.matches("testStarted").count(), 5, "{out}");
    assert_eq!(out.matches("testSuiteStarted").count(), out.matches("testSuiteFinished").count(), "{out}");
    assert!(out.ends_with("##teamcity[testingFinished]\n"), "{out}");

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
fn dovy_test_race_finds_and_replays_a_schedule() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"racy\"\n"),
            (
                "src/main.dovy",
                "shared class Counter() {\n    var n = 0\n\n    fun get(): Int = n\n\n    fun put(v: Int) {\n        n = v\n    }\n}\n\nfun main() {\n    print(\"racy\")\n}\n\ntest \"two increments count two\" {\n    let c = Counter()\n    let a = async {\n        c.put(c.get() + 1)\n    }\n    let b = async {\n        let v = c.get()\n        sleep(Duration(0))\n        c.put(v + 1)\n    }\n    await a\n    await b\n    assert c.get() == 2\n}\n",
            ),
        ],
    );
    // In order, the lost update does not happen; one of the explored
    // schedules makes it, and its seed replays it.
    let plain = dovy(root, &["test", "--schedule", "0"]);
    assert!(plain.status.success() || stderr(&plain).contains("under schedule 0"), "{}", stderr(&plain));
    let race = dovy(root, &["test", "--race"]);
    let err = stderr(&race);
    assert!(!race.status.success(), "{err}");
    assert!(err.contains("assertion failed: c.get() == 2"), "{err}");
    let seed = err.split("dovy test --schedule ").nth(1).and_then(|r| r.split('`').next()).expect("a seed").to_string();
    let again = dovy(root, &["test", "--schedule", &seed]);
    assert!(
        !again.status.success() && stderr(&again).contains(&format!("under schedule {seed}")),
        "{}",
        stderr(&again)
    );
}

#[test]
fn dovy_test_race_gives_each_schedule_its_own_fakes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"fresh\"\n"),
            ("src/main.dovy", "fun main() {}\n"),
            // What one schedule sent, set or wrote is not there under the
            // next: each is the test run anew.
            (
                "src/fakes_test.dovy",
                "import http\nimport os\n\ntest \"one request is listed\" {\n    test.http.on(\"GET\", \"http://rates.test/latest\").returns(200, \"1.1\")\n    assert http.get(\"http://rates.test/latest\").ok() != null\n    assert test.http.requests.count == 1\n}\n\ntest \"a variable is not set yet\" {\n    assert os.env(\"FRESH_SEEN\") == null\n    test.env.set(\"FRESH_SEEN\", \"yes\")\n    assert os.env(\"FRESH_SEEN\") == \"yes\"\n}\n",
            ),
        ],
    );
    let race = dovy(root, &["test", "--race", "5"]);
    assert!(race.status.success(), "{}", stderr(&race));
    assert!(stderr(&race).contains("2 passed, 0 failed"), "{}", stderr(&race));
}

#[test]
fn dovy_test_measures_line_coverage() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"cover\"\n"),
            (
                "src/main.dovy",
                "fun classify(n: Int): String {\n    if n < 0 {\n        return \"negative\"\n    }\n    if n == 0 {\n        return \"zero\"\n    }\n    return \"positive\"\n}\n\nfun unused(x: Int): Int {\n    let y = x * 2\n    return y + 1\n}\n\nfun main() {\n    print(classify(5))\n}\n",
            ),
            (
                "tests/classify_test.dovy",
                "test \"signs\" {\n    assert classify(-1) == \"negative\"\n    assert classify(7) == \"positive\"\n}\n",
            ),
        ],
    );
    let t = dovy(root, &["test", "--coverage"]);
    let err = stderr(&t);
    assert!(t.status.success(), "{err}");
    assert!(err.contains("coverage: 50.0% of lines (4 of 8)"), "{err}");
    assert!(err.contains("src/main.dovy") && err.contains("not run: 6, 12-13, 17"), "{err}");
    let lcov = std::fs::read_to_string(root.join("target/test/lcov.info")).unwrap().replace('\\', "/");
    assert!(
        lcov.starts_with("SF:src/main.dovy\nDA:2,1\n") && lcov.contains("DA:6,0\n") && lcov.contains("LH:4\n"),
        "{lcov}"
    );
    let min = dovy(root, &["test", "--coverage-min", "75"]);
    assert!(!min.status.success());
    assert!(stderr(&min).contains("coverage 50.0% is below the minimum of 75%"), "{}", stderr(&min));
    // Without the flag, nothing is measured.
    let plain = dovy(root, &["test"]);
    assert!(plain.status.success() && !stderr(&plain).contains("coverage"), "{}", stderr(&plain));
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

/// `import c` reads headers with clang, so this needs clang on the PATH.
#[test]
#[cfg(not(windows))]
fn c_headers_are_imported_and_their_libraries_linked() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            (
                "dovy.toml",
                "[package]\nname = \"cmath\"\n\n[c-dependencies]\nm = { system = \"m\", header = \"math.h\", install = { apt = \"libc6-dev\" } }\n",
            ),
            ("native/shapes.h", "#define SIDES 4\ndouble cbrt(double x);\n"),
            (
                "src/main.dovy",
                "import c \"native/shapes.h\" as shapes\nimport geometry.root\n\nfun main() {\n    print(shapes.SIDES)\n    print(unsafe { shapes.cbrt(27.0) })\n    print(root(2.0) > 1.41)\n}\n",
            ),
            ("src/geometry/root.dovy", "import c \"math.h\"\n\npub fun root(x: f64): f64 = unsafe { math.sqrt(x) }\n"),
        ],
    );
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "4\n3\ntrue\n");
    assert!(root.join("target/dev/c/__c_native_shapes_h.dovy").is_file());

    // The bindings are made again when the header changes.
    std::thread::sleep(std::time::Duration::from_millis(20));
    write_tree(root, &[("native/shapes.h", "#define SIDES 6\ndouble cbrt(double x);\n")]);
    let run = dovy(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "6\n3\ntrue\n");

    // A missing header says which library may be missing.
    write_tree(root, &[("src/geometry/root.dovy", "import c \"nosuch.h\"\n\npub fun root(x: f64): f64 = x\n")]);
    let check = dovy(root, &["check"]);
    assert!(!check.status.success());
    assert!(stderr(&check).contains("`import c \"nosuch.h\"`: clang could not read the header"), "{}", stderr(&check));
}

/// A C library (chapter 15.2): a static archive, a shared library and a
/// header, called from C's main thread and from threads Dovy did not start.
#[test]
#[cfg(unix)]
fn c_libraries_are_built_with_a_header_and_called_from_c_threads() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"mathlib\"\n\n[lib]\ntype = \"c\"\n"),
            (
                "src/lib.dovy",
                "import c \"shapes.h\"\n\n@Export\nfun add(a: Int, b: Int): Int = a + b\n\n@Export(\"ml_length\")\nfun length(text: c.Str): c.Int {\n    var n = 0\n    unsafe {\n        let p = text.bytes()\n        while p.offset(n).read() != 0 {\n            n += 1\n        }\n    }\n    return i32(n)\n}\n\n// Parks, on a fiber of the pool when the caller is a C thread.\n@Export\nfun total(n: Int): Int {\n    var sum = 0\n    for i in 0..<n {\n        sum = sum + i\n    }\n    sleep(1ms)\n    return sum\n}\n\n@Layout(C)\nvalue Stats(count: i64, mean: f64)\n\n@Export\nfun stats(a: f64, b: f64): Stats = Stats(2, (a + b) / 2.0)\n\n// Structs by value both ways, through a C function pointer too.\n@Export\nfun scale(v: shapes.vec3, k: f64): shapes.vec3 {\n    sleep(1ms)\n    return shapes.vec3(v.x * k, v.y * k, v.z * k)\n}\n\n@Export\nfun apply(f: (@Convention(C) (shapes.vec3) -> shapes.vec3)?, v: shapes.vec3): shapes.vec3 {\n    if f != null {\n        return unsafe { f(v) }\n    }\n    return v\n}\n\n// Enums both ways: a C one, and one of the library's.\n@Export\nfun next(c: shapes.color): shapes.color = match c {\n    shapes.color.RED -> shapes.color.BLUE\n    shapes.color.BLUE -> shapes.color.RED\n}\n\n@Layout(C)\npub enum Speed: u8 {\n    Fast = 1\n    Slow = 4\n}\n\n@Export\nfun slower(s: Speed): Speed = Speed.Slow\n",
            ),
            (
                "shapes.h",
                "typedef struct { double x, y, z; } vec3;\nvec3 vec3_add(vec3 a, vec3 b);\ntypedef enum { RED = 1, BLUE = 7 } color;\n",
            ),
            (
                "main.c",
                "#include <pthread.h>\n#include <stdio.h>\n#include \"mathlib.h\"\n\nstatic int64_t results[4];\n\nstatic double scaled[4];\n\nstatic vec3 neg(vec3 v) { return (vec3){-v.x, -v.y, -v.z}; }\n\nstatic void *worker(void *arg) {\n    intptr_t i = (intptr_t)arg;\n    results[i] = mathlib_total(10 * (i + 1));\n    scaled[i] = mathlib_scale((vec3){1, 2, 3}, (double)i).z;\n    return NULL;\n}\n\nint main(void) {\n    printf(\"%lld %d\\n\", (long long)mathlib_add(40, 2), ml_length(\"hello\"));\n    pthread_t t[4];\n    for (intptr_t i = 0; i < 4; i++) pthread_create(&t[i], NULL, worker, (void *)i);\n    for (int i = 0; i < 4; i++) pthread_join(t[i], NULL);\n    for (int i = 0; i < 4; i++) printf(\"%lld\\n\", (long long)results[i]);\n    printf(\"%lld\\n\", (long long)mathlib_total(100));\n    for (int i = 0; i < 4; i++) printf(\"%g \", scaled[i]);\n    Stats s = mathlib_stats(1.0, 2.0);\n    vec3 v = mathlib_apply(neg, (vec3){1, 2, 3});\n    vec3 w = mathlib_apply(NULL, (vec3){4, 5, 6});\n    printf(\"%lld %g %g %g %g %g\\n\", (long long)s.count, s.mean, v.x, v.z, w.x, w.z);\n    printf(\"%d %d %d\\n\", mathlib_next(RED), mathlib_next(BLUE), mathlib_slower(Speed_Fast));\n    return 0;\n}\n",
            ),
        ],
    );
    let build = dovy(root, &["build"]);
    assert!(build.status.success(), "{}", stderr(&build));
    let dev = root.join("target/dev");
    let header = std::fs::read_to_string(dev.join("include/mathlib.h")).unwrap();
    assert!(header.contains("int64_t mathlib_add(int64_t a, int64_t b);"), "{header}");
    assert!(header.contains("int32_t ml_length(const char *text);"), "{header}");
    assert!(header.contains("#include \"shapes.h\""), "{header}");
    assert!(header.contains("typedef struct Stats {\n    int64_t count;\n    double mean;\n} Stats;"), "{header}");
    assert!(header.contains("vec3 mathlib_apply(vec3 (*f)(vec3), vec3 v);"), "{header}");
    assert!(header.contains("color mathlib_next(color c);"), "{header}");
    assert!(
        header.contains("typedef uint8_t Speed;\nenum {\n    Speed_Fast = 1,\n    Speed_Slow = 4,\n};"),
        "{header}"
    );
    let shared = dev.join(if cfg!(target_os = "macos") { "libmathlib.dylib" } else { "libmathlib.so" });
    assert!(shared.is_file());

    let expected = "42 5\n45\n190\n435\n780\n4950\n0 3 6 9 2 1.5 -1 -3 4 6\n7 1 4\n";
    let include = format!("-I{}", dev.join("include").display());
    let root_include = format!("-I{}", root.display());
    let static_exe = root.join("static_main");
    let mut cc = std::process::Command::new("cc");
    cc.arg(root.join("main.c"))
        .arg(&include)
        .arg(&root_include)
        .arg(dev.join("libmathlib.a"))
        .arg("-o")
        .arg(&static_exe);
    if cfg!(target_os = "linux") {
        cc.args(["-lpthread", "-ldl", "-lm"]);
    }
    let out = cc.output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let run = std::process::Command::new(&static_exe).output().unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), expected);

    let shared_exe = root.join("shared_main");
    let out = std::process::Command::new("cc")
        .arg(root.join("main.c"))
        .arg(&include)
        .arg(&root_include)
        .arg(format!("-L{}", dev.display()))
        .arg("-lmathlib")
        .arg(format!("-Wl,-rpath,{}", dev.display()))
        .arg("-lpthread")
        .arg("-o")
        .arg(&shared_exe)
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    let run = std::process::Command::new(&shared_exe).output().unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), expected);

    // The first call starts the pool, whose threads all set their slots at
    // once: one process in forty crashed there on macOS.
    for i in 0..200 {
        let run = std::process::Command::new(&shared_exe).output().unwrap();
        assert!(run.status.success(), "start {i}: {} {}", run.status, stderr(&run));
    }

    // A C library has nothing to run, and needs src/lib.dovy.
    let run = dovy(root, &["run"]);
    assert!(stderr(&run).contains("is a C library, which has nothing to run"), "{}", stderr(&run));
    std::fs::remove_file(root.join("src/lib.dovy")).unwrap();
    let build = dovy(root, &["build"]);
    assert!(stderr(&build).contains("has no src/lib.dovy"), "{}", stderr(&build));
}

/// C libraries that `dovy` builds itself (chapter 12.11): from Git
/// repositories, with CMake and its options and with Make, pinned in the
/// lock file until `dovy update`.
#[test]
#[cfg(unix)]
fn c_libraries_are_built_from_git_and_locked() {
    let have = |p: &str| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success());
    if !have("git") || !have("cmake") || !have("make") {
        eprintln!("skipped: git, cmake and make are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let git = |dir: &Path, args: &[&str]| {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(o.status.success(), "git {args:?}: {}", stderr(&o));
    };
    write_tree(
        root,
        &[
            (
                "adder/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.10)\nproject(adder C)\nadd_library(adder adder.c)\ntarget_compile_definitions(adder PRIVATE OFFSET=${ADDER_OFFSET})\ninstall(TARGETS adder ARCHIVE DESTINATION lib)\ninstall(FILES adder.h DESTINATION include)\n",
            ),
            ("adder/adder.h", "int adder_add(int a, int b);\n"),
            ("adder/adder.c", "#include \"adder.h\"\nint adder_add(int a, int b) { return a + b + OFFSET; }\n"),
            ("mul/mul.h", "long mul(long a, long b);\n"),
            ("mul/mul.c", "#include \"mul.h\"\nlong mul(long a, long b) { return a * b; }\n"),
            (
                "mul/Makefile",
                "all: libmul.a\nlibmul.a: mul.o\n\tar rcs libmul.a mul.o\nmul.o: mul.c\n\t$(CC) $(CFLAGS) -c mul.c -o mul.o\ninstall: all\n\tmkdir -p $(PREFIX)/lib $(PREFIX)/include\n\tcp libmul.a $(PREFIX)/lib/\n\tcp mul.h $(PREFIX)/include/\n",
            ),
        ],
    );
    for (dir, tag) in [("adder", "v1.0.0"), ("mul", "v0.1.0")] {
        let d = root.join(dir);
        git(&d, &["init", "-q"]);
        git(&d, &["add", "-A"]);
        git(&d, &["commit", "-qm", "first"]);
        git(&d, &["tag", tag]);
    }
    let url = |d: &str| format!("file://{}", root.join(d).display());
    write_tree(
        root,
        &[
            (
                "app/dovy.toml",
                &format!(
                    "[package]\nname = \"app\"\n\n[c-dependencies]\nadder = {{ git = \"{}\", tag = \"v1.0.0\", header = \"adder.h\", options = {{ ADDER_OFFSET = 100 }} }}\nmul = {{ git = \"{}\", header = \"mul.h\" }}\n",
                    url("adder"),
                    url("mul")
                ),
            ),
            (
                "app/src/main.dovy",
                "import c \"adder.h\"\nimport c \"mul.h\"\n\nfun main() {\n    unsafe {\n        print(adder.adder_add(1, 2))\n        print(mul.mul(6, 7))\n    }\n}\n",
            ),
        ],
    );
    let app = root.join("app");
    let home = root.join("home");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(args)
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", &home)
            .output()
            .unwrap()
    };
    let first = run(&["run"]);
    assert!(first.status.success(), "{}", stderr(&first));
    assert_eq!(stdout(&first), "103\n42\n");
    assert!(stderr(&first).contains("Building C library adder (cmake"), "{}", stderr(&first));
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
    assert!(lock.contains("[[foreign]]\nkind     = \"c\"\nname     = \"mul\""), "{lock}");
    assert!(lock.contains("tag      = \"v0.1.0\""), "{lock}");

    // A new tag is not taken until `dovy update`; the cached build is reused.
    std::fs::write(root.join("mul/mul.c"), "#include \"mul.h\"\nlong mul(long a, long b) { return 2 * a * b; }\n")
        .unwrap();
    git(&root.join("mul"), &["commit", "-qam", "second"]);
    git(&root.join("mul"), &["tag", "v0.2.0"]);
    let again = run(&["run", "--offline"]);
    assert!(again.status.success(), "{}", stderr(&again));
    assert_eq!(stdout(&again), "103\n42\n");
    assert!(!stderr(&again).contains("Building"), "{}", stderr(&again));
    let update = run(&["update"]);
    assert!(update.status.success(), "{}", stderr(&update));
    assert!(stderr(&update).contains("Updated C library mul v0.1.0 -> v0.2.0"), "{}", stderr(&update));
    let updated = run(&["run"]);
    assert_eq!(stdout(&updated), "103\n84\n", "{}", stderr(&updated));
}

/// A C library from Conan (chapter 12.11), here a recipe exported into
/// the cache `dovy` gives Conan, with an option, pinned by its revision.
#[test]
#[cfg(unix)]
fn c_libraries_come_from_conan() {
    let ok = |c: &mut Command| c.output().is_ok_and(|o| o.status.success());
    if !ok(Command::new("conan").arg("--version")) || !ok(Command::new("cmake").arg("--version")) {
        eprintln!("skipped: conan and cmake are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            (
                "recipe/conanfile.py",
                "from conan import ConanFile\nfrom conan.tools.cmake import CMake, cmake_layout\n\nclass Greet(ConanFile):\n    name = \"greet\"\n    version = \"1.2.0\"\n    settings = \"os\", \"arch\", \"compiler\", \"build_type\"\n    options = {\"shared\": [True, False], \"fPIC\": [True, False], \"excited\": [True, False]}\n    default_options = {\"shared\": False, \"fPIC\": True, \"excited\": False}\n    exports_sources = \"CMakeLists.txt\", \"src/*\"\n    generators = \"CMakeToolchain\"\n\n    def configure(self):\n        self.settings.rm_safe(\"compiler.libcxx\")\n        self.settings.rm_safe(\"compiler.cppstd\")\n\n    def layout(self):\n        cmake_layout(self)\n\n    def build(self):\n        cmake = CMake(self)\n        cmake.configure(variables={\"EXCITED\": \"1\" if self.options.excited else \"0\"})\n        cmake.build()\n\n    def package(self):\n        CMake(self).install()\n\n    def package_info(self):\n        self.cpp_info.libs = [\"greet\"]\n",
            ),
            (
                "recipe/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.15)\nproject(greet C)\nadd_library(greet src/greet.c)\ntarget_compile_definitions(greet PRIVATE EXCITED=${EXCITED})\ninstall(TARGETS greet ARCHIVE DESTINATION lib)\ninstall(FILES src/greet.h DESTINATION include)\n",
            ),
            ("recipe/src/greet.h", "int greet_level(void);\n"),
            ("recipe/src/greet.c", "#include \"greet.h\"\nint greet_level(void) { return EXCITED ? 11 : 1; }\n"),
            (
                "app/dovy.toml",
                "[package]\nname = \"app\"\n\n[c-dependencies]\ngreet = { conan = \"greet/1.2.0\", header = \"greet.h\", options = { excited = true } }\n",
            ),
            (
                "app/src/main.dovy",
                "import c \"greet.h\"\n\nfun main() {\n    unsafe {\n        print(greet.greet_level())\n    }\n}\n",
            ),
        ],
    );
    let home = root.join("home");
    let conan_home = home.join("cache/conan");
    let conan = |args: &[&str]| {
        let o = Command::new("conan")
            .args(args)
            .current_dir(root.join("recipe"))
            .env("CONAN_HOME", &conan_home)
            .output()
            .unwrap();
        assert!(o.status.success(), "conan {args:?}: {}", stderr(&o));
    };
    conan(&["profile", "detect"]);
    conan(&["remote", "disable", "*"]);
    conan(&["export", "."]);
    let app = root.join("app");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(args)
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", &home)
            .env_remove("CONAN_HOME")
            .output()
            .unwrap()
    };
    let first = run(&["run"]);
    assert!(first.status.success(), "{}", stderr(&first));
    assert_eq!(stdout(&first), "11\n");
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
    assert!(lock.contains("source   = \"conan\"\nversion  = \"1.2.0\"\nrequires = [\n    \"greet/1.2.0#"), "{lock}");
    let again = run(&["run", "--offline"]);
    assert_eq!(stdout(&again), "11\n", "{}", stderr(&again));
    assert!(!stderr(&again).contains("Building"), "{}", stderr(&again));
}

/// A C library from vcpkg (chapter 12.11), here an overlay port with its
/// sources beside it, pinned by the registry's baseline. Runs where
/// `VCPKG_ROOT` names a bootstrapped vcpkg.
#[test]
#[cfg(unix)]
fn c_libraries_come_from_vcpkg() {
    let Some(vcpkg) = std::env::var_os("VCPKG_ROOT").filter(|r| Path::new(r).join("vcpkg").is_file()) else {
        eprintln!("skipped: VCPKG_ROOT does not name a bootstrapped vcpkg");
        return;
    };
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            (
                "ports/greet/vcpkg.json",
                "{ \"name\": \"greet\", \"version\": \"1.2.0\", \"dependencies\": [{ \"name\": \"vcpkg-cmake\", \"host\": true }] }\n",
            ),
            (
                "ports/greet/portfile.cmake",
                "vcpkg_cmake_configure(SOURCE_PATH \"${CMAKE_CURRENT_LIST_DIR}/src\")\nvcpkg_cmake_install()\nfile(INSTALL \"${CMAKE_CURRENT_LIST_DIR}/src/greet.h\" DESTINATION \"${CURRENT_PACKAGES_DIR}/include\")\nfile(WRITE \"${CURRENT_PACKAGES_DIR}/share/${PORT}/copyright\" \"MIT\")\n",
            ),
            (
                "ports/greet/src/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.15)\nproject(greet C)\nadd_library(greet greet.c)\ninstall(TARGETS greet ARCHIVE DESTINATION lib)\n",
            ),
            ("ports/greet/src/greet.h", "int greet_level(void);\n"),
            ("ports/greet/src/greet.c", "#include \"greet.h\"\nint greet_level(void) { return 7; }\n"),
            (
                "app/dovy.toml",
                "[package]\nname = \"app\"\n\n[c-dependencies]\ngreet = { vcpkg = \"greet\", header = \"greet.h\" }\n",
            ),
            (
                "app/src/main.dovy",
                "import c \"greet.h\"\n\nfun main() {\n    unsafe {\n        print(greet.greet_level())\n    }\n}\n",
            ),
        ],
    );
    let app = root.join("app");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(args)
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", root.join("home"))
            .env("VCPKG_ROOT", &vcpkg)
            .env("VCPKG_OVERLAY_PORTS", root.join("ports"))
            .output()
            .unwrap()
    };
    let first = run(&["run"]);
    assert!(first.status.success(), "{}", stderr(&first));
    assert_eq!(stdout(&first), "7\n");
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
    assert!(lock.contains("source   = \"vcpkg\"\nversion  = \"1.2.0\"\nbaseline = \""), "{lock}");
    let again = run(&["run", "--offline"]);
    assert_eq!(stdout(&again), "7\n", "{}", stderr(&again));
    assert!(!stderr(&again).contains("Building"), "{}", stderr(&again));
}

/// A C library from a source archive (chapter 12.11): checked against
/// its `sha256`, unpacked without its top directory and built.
#[test]
#[cfg(unix)]
fn c_libraries_are_built_from_archives() {
    let have = |p: &str| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success());
    if !have("make") || !have("tar") {
        eprintln!("skipped: make and tar are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("mul-1.0/mul.h", "long mul(long a, long b);\n"),
            ("mul-1.0/mul.c", "#include \"mul.h\"\nlong mul(long a, long b) { return a * b; }\n"),
            (
                "mul-1.0/Makefile",
                "all: libmul.a\nlibmul.a: mul.o\n\tar rcs libmul.a mul.o\nmul.o: mul.c\n\t$(CC) $(CFLAGS) -c mul.c -o mul.o\ninstall: all\n\tmkdir -p $(PREFIX)/lib $(PREFIX)/include\n\tcp libmul.a $(PREFIX)/lib/\n\tcp mul.h $(PREFIX)/include/\n",
            ),
            (
                "app/src/main.dovy",
                "import c \"mul.h\"\n\nfun main() {\n    unsafe {\n        print(mul.mul(6, 7))\n    }\n}\n",
            ),
        ],
    );
    let o = Command::new("tar").args(["czf", "mul-1.0.tar.gz", "mul-1.0"]).current_dir(root).output().unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    let url = format!("file://{}", root.join("mul-1.0.tar.gz").display());
    let app = root.join("app");
    let manifest = |sum: &str| {
        std::fs::write(
            app.join("dovy.toml"),
            format!(
                "[package]\nname = \"app\"\n\n[c-dependencies]\nmul = {{ url = \"{url}\", header = \"mul.h\"{sum} }}\n"
            ),
        )
        .unwrap()
    };
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("run")
            .current_dir(&app)
            .env("NO_COLOR", "1")
            .env("DOVY_HOME", root.join("home"))
            .output()
            .unwrap()
    };
    manifest(&format!(", sha256 = \"{}\"", "0".repeat(64)));
    let wrong = run();
    assert!(!wrong.status.success());
    assert!(stderr(&wrong).contains("the archive changed"), "{}", stderr(&wrong));
    manifest("");
    let built = run();
    assert!(built.status.success(), "{}", stderr(&built));
    assert_eq!(stdout(&built), "42\n");
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
    assert!(lock.contains(&format!("source   = \"archive+{url}\"\nsha256   = \"sha256:")), "{lock}");
}

/// On Windows, with MSVC (chapter 12.11, 15.2): a C library built from Git
/// with CMake and linked into a program, and a C library written in Dovy,
/// as a static `.lib` and a DLL with its import library.
#[test]
#[cfg(windows)]
fn c_libraries_on_windows() {
    let have = |p: &str| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success());
    if !have("git") || !have("cmake") || !have("clang") {
        eprintln!("skipped: git, cmake and clang are needed");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            (
                "adder/CMakeLists.txt",
                "cmake_minimum_required(VERSION 3.10)\nproject(adder C)\nadd_library(adder adder.c)\ninstall(TARGETS adder ARCHIVE DESTINATION lib)\ninstall(FILES adder.h DESTINATION include)\n",
            ),
            ("adder/adder.h", "int adder_add(int a, int b);\n"),
            (
                "adder/adder.c",
                "#include \"adder.h\"\nint adder_add(int a, int b) { return a + b + (int)sizeof(long); }\n",
            ),
            (
                "app/src/main.dovy",
                "import c \"adder.h\"\n\nfun main() {\n    unsafe {\n        print(adder.adder_add(1, 2))\n    }\n}\n",
            ),
            ("mathlib/dovy.toml", "[package]\nname = \"mathlib\"\n\n[lib]\ntype = \"c\"\n"),
            ("mathlib/src/lib.dovy", "@Export\nfun add(a: Int, b: Int): Int = a + b\n"),
        ],
    );
    let adder = root.join("adder");
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "first"], &["tag", "v1.0.0"]] {
        let o = Command::new("git")
            .args(["-c", "user.email=t@example.com", "-c", "user.name=t", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(&adder)
            .output()
            .unwrap();
        assert!(o.status.success(), "{}", stderr(&o));
    }
    let url = file_url(&adder);
    write_tree(
        root,
        &[(
            "app/dovy.toml",
            &format!(
                "[package]\nname = \"app\"\n\n[c-dependencies]\nadder = {{ git = \"{url}\", tag = \"v1.0.0\", header = \"adder.h\" }}\n"
            ),
        )],
    );
    let run = Command::new(env!("CARGO_BIN_EXE_dovy"))
        .arg("run")
        .current_dir(root.join("app"))
        .env("NO_COLOR", "1")
        .env("DOVY_HOME", root.join("home"))
        .output()
        .unwrap();
    assert!(run.status.success(), "{}", stderr(&run));
    // `long` has 32 bits on Windows.
    assert_eq!(stdout(&run), "7\n");

    let lib = dovy(&root.join("mathlib"), &["build"]);
    assert!(lib.status.success(), "{}", stderr(&lib));
    let dev = root.join("mathlib/target/dev");
    for f in ["mathlib.lib", "mathlib.dll", "mathlib.dll.lib", "include/mathlib.h"] {
        assert!(dev.join(f).is_file(), "no {f}");
    }
}

#[test]
fn workspace_groups_choose_what_is_built_and_tested() {
    let tmp = tempfile::tempdir().unwrap();
    let ws = tmp.path();
    write_tree(
        ws,
        &[
            (
                "dovy.toml",
                "[workspace]\nmembers = [\"packages/*\", \"apps/*\"]\n\n[workspace.groups]\nlibs = [\"packages/*\"]\napps = [\"apps/hello\"]\ndefault = [\"apps\"]\n",
            ),
            ("packages/util/dovy.toml", "[package]\nname = \"util\"\n"),
            ("packages/util/src/lib.dovy", "pub fun twice(x: Int): Int = x * 2\n"),
            ("packages/util/src/lib_test.dovy", "test \"twice doubles\" {\n    assert twice(4) == 8\n}\n"),
            ("packages/extra/dovy.toml", "[package]\nname = \"extra\"\n"),
            ("packages/extra/src/lib.dovy", "pub fun three(): Int = 3\n"),
            (
                "apps/hello/dovy.toml",
                "[package]\nname = \"hello\"\n\n[dependencies]\nutil = { path = \"../../packages/util\" }\n",
            ),
            ("apps/hello/src/main.dovy", "import util.twice\n\nfun main() {\n    print(twice(21))\n}\n"),
        ],
    );
    // Without --group, the `default` group: the app, with its dependency
    // built as a dependency.
    let out = dovy(ws, &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("Built") && !stderr(&out).contains("Checked"), "{}", stderr(&out));
    // A package without main.dovy is checked.
    let out = dovy(ws, &["build", "--group", "libs"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("Checked package `util`") && stderr(&out).contains("Checked package `extra`"));
    assert!(!stderr(&out).contains("Built"));
    let out = dovy(ws, &["build", "--group", "all"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out).matches("Checked package").count(), 2);
    let out = dovy(ws, &["run", "-p", "hello"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out), "42\n");
    let out = dovy(ws, &["test", "-p", "util"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("1 passed") || stderr(&out).contains("1 passed"), "{}", stdout(&out));
    let out = dovy(ws, &["build", "--group", "nope"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("no group `nope`"), "{}", stderr(&out));
    // `check` covers the same members and builds nothing.
    let out = dovy(ws, &["check"]);
    assert!(out.status.success(), "{}", stderr(&out));
    let out = dovy(ws, &["check", "--group", "all"]);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stderr(&out).matches("Checking ").count(), 3, "{}", stderr(&out));
    assert!(!stderr(&out).contains("Built"), "{}", stderr(&out));
    let out = dovy(ws, &["check", "--group", "all", "--watch"]);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("choose a member of the workspace with `-p`"), "{}", stderr(&out));
    // A wrong name is not the whole workspace.
    for command in ["check", "build"] {
        let out = dovy(ws, &[command, "packages/utils"]);
        assert!(!out.status.success(), "{command}");
        assert!(stderr(&out).contains("cannot open packages/utils"), "{}", stderr(&out));
    }
    // A member is still a project of its own.
    let out = dovy(&ws.join("packages/extra"), &["build"]);
    assert!(out.status.success(), "{}", stderr(&out));
}

/// The first-party packages of the repository's workspace pass their own
/// tests (chapter 12.6); the ones that need a C library not installed
/// here are left to `build.sh`.
#[test]
fn the_keystore_packages_pass_their_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let out = dovy(&root, &["test", "--group", "keystores"]);
    assert!(out.status.success(), "{}{}", stdout(&out), stderr(&out));
    assert!(stdout(&out).contains("passed") || stderr(&out).contains("passed"), "{}{}", stdout(&out), stderr(&out));
}

/// Whether librdkafka is installed, with its headers.
fn has_librdkafka() -> bool {
    ["/usr/include", "/opt/homebrew/include", "/usr/local/include"]
        .iter()
        .any(|d| Path::new(d).join("librdkafka/rdkafka.h").is_file())
}

/// The Kafka client passes its tests against librdkafka's mock cluster
/// (Phase 3 step 9) where librdkafka is installed; elsewhere `build.sh
/// --test kafka` runs them.
#[test]
fn the_kafka_package_passes_its_tests() {
    if !has_librdkafka() {
        eprintln!("librdkafka is not installed: the kafka package's tests are skipped");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let out = dovy(&root, &["test", "--group", "kafka"]);
    assert!(out.status.success(), "{}{}", stdout(&out), stderr(&out));
    let both = stdout(&out) + &stderr(&out);
    assert!(both.contains("12 passed, 0 failed"), "{both}");
}

/// Whether the shared library `name` (`libxgboost`) is installed where
/// the linker looks by default.
fn has_shared_library(name: &str) -> bool {
    let dirs =
        ["/usr/lib", "/usr/local/lib", "/usr/lib/x86_64-linux-gnu", "/usr/lib/aarch64-linux-gnu", "/opt/homebrew/lib"];
    dirs.iter().any(|d| ["so", "dylib"].iter().any(|ext| Path::new(d).join(format!("{name}.{ext}")).is_file()))
}

/// The packages that bind XGBoost, LightGBM and ONNX Runtime through
/// their C APIs (roadmap 5.4) pass their tests where the library is
/// installed; elsewhere `build.sh --test ml-native` runs them.
#[test]
fn the_native_data_science_packages_pass_their_tests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for (package, library, count) in
        [("xgboost", "libxgboost", 5), ("lightgbm", "lib_lightgbm", 4), ("onnxruntime", "libonnxruntime", 7)]
    {
        if !has_shared_library(library) {
            eprintln!("{library} is not installed: the {package} package's tests are skipped");
            continue;
        }
        let out = dovy(&root.join("src/packages").join(package), &["test"]);
        let both = stdout(&out) + &stderr(&out);
        assert!(out.status.success(), "{package}: {both}");
        assert!(both.contains(&format!("{count} passed, 0 failed")), "{package}: {both}");
    }
}

/// A model trained with XGBoost's and LightGBM's Python packages, as in a
/// notebook, runs in a Dovy binary through their C APIs with the same
/// predictions: the native packages read the files Python writes.
#[test]
fn models_trained_in_python_run_in_a_dovy_binary() {
    if !has_shared_library("libxgboost") || !has_shared_library("lib_lightgbm") {
        return;
    }
    let python = Command::new("python3").args(["-c", "import xgboost, lightgbm"]).output();
    if !python.is_ok_and(|o| o.status.success()) {
        eprintln!("XGBoost or LightGBM is not installed for Python: skipped");
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let train = r#"
import numpy as np, xgboost as xgb, lightgbm as lgb
x = np.array([[(i % 20) / 20.0, (i // 20) / 10.0] for i in range(200)], dtype=np.float32)
y = (3 * x[:, 0] - 2 * x[:, 1] + np.sin(7 * x[:, 0])).astype(np.float32)
b = xgb.train({"max_depth": 4, "eta": 0.3, "seed": 1}, xgb.DMatrix(x, label=y), 30)
b.save_model("py.json")
np.savetxt("xgb.txt", b.predict(xgb.DMatrix(x)), fmt="%.9g")
l = lgb.train({"num_leaves": 8, "min_data_in_leaf": 5, "verbosity": -1, "deterministic": True, "num_threads": 1}, lgb.Dataset(x, label=y), 40)
l.save_model("py.txt")
np.savetxt("lgb.txt", l.predict(x), fmt="%.17g")
"#;
    let out = Command::new("python3").args(["-c", train]).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    std::fs::write(
        dir.join("dovy.toml"),
        format!(
            "[package]\nname = \"served\"\nversion = \"0.1.0\"\n\n[dependencies]\nxgboost = {{ path = \"{0}/packages/xgboost\" }}\nlightgbm = {{ path = \"{0}/packages/lightgbm\" }}\n",
            root.display()
        ),
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("src/main.dovy"),
        r#"import fs
import xgboost
import lightgbm
import tensor.{tensor}

fun expected(path: String): List<f64> = fs.readText(path).orFail(path).trim().split("\n").map({ it.toFloat() ?? fail(it) })

fun main() {
    var xs: List<f32> = []
    for i in 0..<200 {
        xs.add(f32(i % 20) / f32(20))
        xs.add(f32(i / 20) / f32(10))
    }
    let x = tensor(xs, [200, 2])
    let b = xgboost.load("py.json").orFail("load py.json")
    let p = b.predict(xgboost.Matrix.of(x).orFail("matrix")).orFail("predict")
    let want = expected("xgb.txt")
    var worst = 0.0
    for i in 0..<200 {
        let d = (f64(p[i]) - want[i]).abs()
        if d > worst {
            worst = d
        }
    }
    print("xgboost ${b.rounds} ${worst < 0.000001}")
    let l = lightgbm.load("py.txt").orFail("load py.txt")
    let q = l.predict(x).orFail("predict")
    let wantL = expected("lgb.txt")
    var worstL = 0.0
    for i in 0..<200 {
        let d = (q[i] - wantL[i]).abs()
        if d > worstL {
            worstL = d
        }
    }
    print("lightgbm ${l.rounds} ${worstL < 0.000000001}")
}
"#,
    )
    .unwrap();
    let out = dovy(dir, &["run"]);
    assert!(out.status.success(), "{}{}", stdout(&out), stderr(&out));
    assert_eq!(stdout(&out), "xgboost 30 true\nlightgbm 40 true\n", "{}", stderr(&out));
}

/// Dovy-DB's packages pass their tests (Phase 5): the storage engine's
/// recovery, snapshots, serializable commits, compaction and model check.
#[test]
fn the_database_packages_pass_their_tests() {
    if !module_selected("db") {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    // These tests check the database, not the compiler: the MIR verifier,
    // which a debug `dovy` runs on every function, would take over an
    // hour on the database's packages, and the conformance suite runs it.
    let run = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .arg("test")
            .args(args)
            .current_dir(&root)
            .env("NO_COLOR", "1")
            .env("DOVY_VERIFY_MIR", "0")
            // Where the time goes, for a slow runner's log.
            .env("DOVY_TEST_SLOWEST", "8")
            .output()
            .expect("dovy runs");
        (out.status.success(), stdout(&out) + &stderr(&out))
    };
    // `products/db/replicate-stream` links librdkafka: where it is missing, the
    // others are tested, one by one.
    let runs = if has_librdkafka() {
        vec![run(&["--group", "db"])]
    } else {
        let _ = writeln!(
            std::io::stderr(),
            "librdkafka is not installed: the tests of products/db/replicate-stream are skipped"
        );
        let mut names: Vec<String> = std::fs::read_dir(root.join("products/db"))
            .unwrap()
            .filter_map(|e| std::fs::read_to_string(e.unwrap().path().join("dovy.toml")).ok())
            .filter_map(|t| {
                let name = t.lines().find_map(|l| l.strip_prefix("name = \""))?;
                Some(name.trim_end_matches('"').to_string())
            })
            .filter(|n| n != "dovydb_replicate_stream")
            .collect();
        names.sort();
        assert!(names.len() > 10, "{names:?}");
        names.iter().map(|n| run(&["-p", n])).collect()
    };
    let failed: String = runs
        .iter()
        .filter(|(ok, text)| !ok || !text.contains("passed, 0 failed") || text.contains("FAILED"))
        .map(|(_, text)| text.as_str())
        .collect();
    assert!(failed.is_empty(), "{failed}");
}

/// Dovy-3D's packages pass their tests: the formats' round trips, the
/// rasterizer's golden images, and the viewport widget (its Vulkan test
/// runs only where a Vulkan driver is found).
#[test]
fn the_3d_packages_pass_their_tests() {
    if !module_selected("3d") {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for package in ["dovy3d", "dovy3dui"] {
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["test", "-p", package])
            .current_dir(&root)
            .env("NO_COLOR", "1")
            .env("DOVY_VERIFY_MIR", "0")
            .output()
            .expect("dovy runs");
        let both = stdout(&out) + &stderr(&out);
        assert!(out.status.success(), "{package}: {both}");
        assert!(both.contains("passed, 0 failed") && !both.contains("FAILED"), "{package}: {both}");
    }
}

/// Whether `DOVY_MODULES` (`core,db,...`) asks for the module `name`'s
/// tests; without it, every module is tested (docs/03-building-by-module.md).
fn module_selected(name: &str) -> bool {
    match std::env::var("DOVY_MODULES") {
        Ok(list) => list.split(',').any(|m| m.trim() == name || m.trim() == "all"),
        Err(_) => true,
    }
}

/// The modules each module may depend on besides `core`
/// (docs/03-building-by-module.md). A module not listed depends on `core`
/// only.
const MODULE_DEPENDENCIES: &[(&str, &[&str])] = &[
    ("db", &["db-drivers", "packages"]),
    ("cache", &["packages"]),
    ("ai", &["db"]),
    ("hosting", &["db-drivers"]),
    ("3d", &["ui"]),
];

/// The modules a module's tests may use besides those: only as
/// `[dev-dependencies]`, so that building the module never builds them.
/// Dovy-Broker is built on Dovy-DB, and the database's replication into
/// Kafka topics is tested against it. Dovy-Flow's web pages and its editor
/// are tested with the flows of a SQLite file.
const MODULE_TEST_DEPENDENCIES: &[(&str, &[&str])] = &[("db", &["stream"]), ("packages", &["db-drivers"])];

/// The module a path of this repository is in: its first directory, or
/// `packages` for the packaged drivers and clients.
fn module_of(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let at = |i: usize| parts.get(i).map(String::as_str);
    Some(
        match (at(0)?, at(1)) {
            ("src", Some("packages")) if at(2) == Some("drivers") => "db-drivers",
            ("src", Some(second)) => second,
            ("products", Some("broker")) => "stream",
            ("products", Some("flow")) => "packages",
            ("products", Some(second)) => second,
            (first, _) => first,
        }
        .to_string(),
    )
}

#[test]
fn modules_depend_only_on_what_they_declare() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    // `core` never reaches into another module (its integration tests,
    // which test every module, aside).
    for dir in ["src/compiler-rs", "src/std"] {
        let mut stack = vec![root.join(dir)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    if !p.ends_with("target")
                        && !p.ends_with("tests")
                        && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))
                    {
                        stack.push(p);
                    }
                    continue;
                }
                let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
                if !["rs", "dovy", "toml"].contains(&ext) {
                    continue;
                }
                // Where the drivers are built from is the one place `dovy` names.
                let text = std::fs::read_to_string(&p).unwrap_or_default().replace("../packages/drivers\"", "");
                for needle in ["../products/", "../packages/", "../ai/"] {
                    assert!(
                        !text.contains(needle),
                        "{} (core) refers to another module's files ({needle})",
                        p.strip_prefix(&root).unwrap().display()
                    );
                }
            }
        }
    }
    // Every other module's packages depend on their own module and on the
    // modules declared for it.
    let workspace: toml::Table = std::fs::read_to_string(root.join("dovy.toml")).unwrap().parse().unwrap();
    let members = workspace["workspace"]["members"].as_array().unwrap();
    for pattern in members {
        let pattern = pattern.as_str().unwrap();
        let parent = root.join(pattern.trim_end_matches("/*"));
        let Ok(entries) = std::fs::read_dir(&parent) else { continue };
        for e in entries.flatten() {
            let manifest = e.path().join("dovy.toml");
            let Ok(text) = std::fs::read_to_string(&manifest) else { continue };
            let own = module_of(&root, &e.path()).unwrap();
            let allowed: Vec<&str> =
                MODULE_DEPENDENCIES.iter().find(|(m, _)| *m == own).map(|(_, deps)| deps.to_vec()).unwrap_or_default();
            let table: toml::Table = text.parse().unwrap();
            for section in ["dependencies", "dev-dependencies"] {
                let Some(deps) = table.get(section).and_then(|d| d.as_table()) else { continue };
                for (name, dep) in deps {
                    let Some(path) = dep.get("path").and_then(|p| p.as_str()) else { continue };
                    let target = e.path().join(path).canonicalize().unwrap_or_else(|_| e.path().join(path));
                    let Some(module) = module_of(&root, &target) else { continue };
                    let in_tests = section == "dev-dependencies"
                        && MODULE_TEST_DEPENDENCIES
                            .iter()
                            .any(|(m, deps)| *m == own && deps.contains(&module.as_str()));
                    assert!(
                        module == own || allowed.contains(&module.as_str()) || in_tests,
                        "{}: `{name}` is in the `{module}` module, which `{own}` does not declare \
                         (MODULE_DEPENDENCIES and MODULE_TEST_DEPENDENCIES in this test and docs/03-building-by-module.md)",
                        manifest.strip_prefix(&root).unwrap().display()
                    );
                }
            }
        }
    }
}

/// A linker that crashes, as GNU ld 2.42 has on large aarch64 programs,
/// is not the end of the build: `dovy` links again, with lld when it is
/// installed, and says so.
#[cfg(target_os = "linux")]
#[test]
fn a_crashing_linker_is_run_again() {
    use std::os::unix::fs::PermissionsExt;
    // Crashes the first time, then links as `cc`: killed by the signal
    // itself, or as GCC's driver reports a crash of the `ld` it ran.
    let crashes = [
        "kill -SEGV $$",
        "echo 'collect2: fatal error: ld terminated with signal 11 [Segmentation fault], core dumped' >&2; exit 1",
    ];
    for crash in crashes {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let script = root.join("crashing-cc");
        let mark = root.join("crashed");
        std::fs::write(
            &script,
            format!("#!/bin/sh\nif [ ! -e '{0}' ]; then touch '{0}'; {crash}; fi\nexec cc \"$@\"\n", mark.display()),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::write(root.join("main.dovy"), "fun main() {\n    print(\"linked\")\n}\n").unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .args(["run", "main.dovy"])
            .current_dir(root)
            .env("NO_COLOR", "1")
            .env("DOVY_LINKER", &script)
            .output()
            .unwrap();
        assert!(out.status.success(), "{crash}: {}", stderr(&out));
        assert_eq!(stdout(&out), "linked\n");
        assert!(
            stderr(&out).contains("warning: the linker crashed (signal 11); linking again"),
            "{crash}: {}",
            stderr(&out)
        );
    }
}

/// The lock file pins the dev-dependencies too: building after testing
/// leaves it as it is, and a dependency taken away leaves it.
#[test]
fn a_build_keeps_the_dev_dependencies_locked() {
    let dir = tempfile::tempdir().unwrap();
    let t = dir.path();
    write_tree(
        &t.join("util"),
        &[("dovy.toml", "[package]\nname = \"util\"\n"), ("src/lib.dovy", "pub fun twice(n: Int): Int = n * 2\n")],
    );
    write_tree(
        &t.join("checks"),
        &[
            ("dovy.toml", "[package]\nname = \"checks\"\n"),
            ("src/lib.dovy", "pub fun even(n: Int): Bool = n % 2 == 0\n"),
        ],
    );
    let app = t.join("app");
    let manifest = "[package]\nname = \"app\"\n\n[dependencies]\nutil = { path = \"../util\" }\n\n[dev-dependencies]\nchecks = { path = \"../checks\" }\n";
    write_tree(
        &app,
        &[
            ("dovy.toml", manifest),
            ("src/main.dovy", "import util.twice\n\nfun main() = print(twice(21))\n"),
            (
                "src/main_test.dovy",
                "import util.twice\nimport checks.even\n\ntest \"twice is even\" {\n    assert(even(twice(3)))\n}\n",
            ),
        ],
    );
    // A build alone locks both.
    let run = dovy(&app, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run), "42\n");
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
    assert!(lock.contains("name     = \"util\"") && lock.contains("name     = \"checks\""), "{lock}");
    // Testing and building in turn leave the file as it is.
    let test = dovy(&app, &["test"]);
    assert!(test.status.success(), "{}{}", stdout(&test), stderr(&test));
    assert_eq!(std::fs::read_to_string(app.join("dovy.lock")).unwrap(), lock);
    assert!(dovy(&app, &["build"]).status.success());
    assert_eq!(std::fs::read_to_string(app.join("dovy.lock")).unwrap(), lock);
    // A dev-dependency taken away leaves the lock at the next build.
    write_tree(
        &app,
        &[
            ("dovy.toml", "[package]\nname = \"app\"\n\n[dependencies]\nutil = { path = \"../util\" }\n"),
            ("src/main_test.dovy", "test \"nothing\" {\n    assert(true)\n}\n"),
        ],
    );
    assert!(dovy(&app, &["build"]).status.success());
    let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
    assert!(lock.contains("name     = \"util\"") && !lock.contains("checks"), "{lock}");
}

/// A lock file names a local package by its path from the project, so the
/// same file is right on every machine: none in the repository may hold
/// the path of the machine that wrote it.
#[test]
fn committed_lock_files_name_local_packages_by_relative_paths() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let listed = Command::new("git").current_dir(&root).args(["ls-files", "-z", "--", "*dovy.lock"]).output();
    let Ok(listed) = listed else { return };
    if !listed.status.success() {
        // A source archive has no repository to ask.
        return;
    }
    let mut seen = 0;
    for name in String::from_utf8_lossy(&listed.stdout).split('\0').filter(|n| !n.is_empty()) {
        let Ok(text) = std::fs::read_to_string(root.join(name)) else { continue };
        seen += 1;
        for line in text.lines() {
            let Some(path) = line.split("\"path+").nth(1) else { continue };
            let absolute = path.starts_with('/') || path.starts_with('\\') || path.as_bytes().get(1) == Some(&b':');
            assert!(!absolute, "{name} holds a path of the machine that wrote it: {line}");
        }
    }
    assert!(seen > 0, "no lock file found");
    // The repository is a workspace: one lock file at its root, which
    // names every local package its members depend on, and none beside
    // a member.
    let whole = std::fs::read_to_string(root.join("dovy.lock")).unwrap();
    assert!(whole.matches("\"path+").count() > 10, "{whole}");
    for name in String::from_utf8_lossy(&listed.stdout).split('\0') {
        // `products/db/bench/dovy.lock` is a member's; `products/db/stress/upgrade-node/` is a
        // project of its own, deeper than the root's `members` reach.
        let member = [
            "src/packages/",
            "src/packages/drivers/",
            "products/db/",
            "products/cache/",
            "products/broker/",
            "products/ui/examples/",
            "products/ui/",
            "ai/",
        ]
        .iter()
        .any(|m| name.strip_prefix(m).is_some_and(|rest| rest.matches('/').count() == 1));
        assert!(
            !(member && name.ends_with("/dovy.lock")),
            "{name}: a member of the workspace has no lock file of its own (12.6); a `dovy` built before the workspace's lock file wrote it: build `dovy` again and remove it"
        );
    }
}

/// A file under `tests/` marked `@PublicApiOnly` (19.2) is checked with
/// normal visibility: it fails to compile when it reaches a private
/// declaration, which an unmarked test file may.
#[test]
fn public_api_only_tests_see_only_the_public_api() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    write_tree(
        root,
        &[
            ("dovy.toml", "[package]\nname = \"shelf\"\n"),
            (
                "src/main.dovy",
                "pub class Shelf() {\n    var count = 0\n    pub fun add() {\n        count += 1\n    }\n    pub get size: Int = count\n}\n\nfun main() {\n    print(Shelf().size)\n}\n",
            ),
            (
                "tests/inside_test.dovy",
                "test \"private state\" {\n    let s = Shelf()\n    s.add()\n    assert s.count == 1\n}\n",
            ),
            (
                "tests/api_test.dovy",
                "@PublicApiOnly\ntest \"public api\" {\n    let s = Shelf()\n    s.add()\n    assert s.size == 1\n}\n",
            ),
        ],
    );
    let t = dovy(root, &["test"]);
    assert!(t.status.success(), "{}", stderr(&t));
    std::fs::write(
        root.join("tests/api_test.dovy"),
        "@PublicApiOnly\ntest \"public api\" {\n    let s = Shelf()\n    s.add()\n    assert s.count == 1\n}\n",
    )
    .unwrap();
    let t = dovy(root, &["test"]);
    let err = stderr(&t);
    assert!(!t.status.success(), "{err}");
    assert!(err.contains("api_test.dovy:5") && err.contains("private"), "{err}");
    assert!(!err.contains("inside_test.dovy"), "{err}");
}

/// The constraints of `src/packages/validators` (24.1), used from a program: the
/// package's own tests, and a country it does not know refused.
#[test]
fn the_validators_package_passes_its_tests() {
    let package = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/validators").canonicalize().unwrap();
    let read = |f: &str| std::fs::read_to_string(package.join(f)).unwrap();
    let sources = ["lib", "lib_test", "numbers", "postal", "identifiers", "phone"].map(|f| format!("src/{f}.dovy"));
    let tmp = tempfile::tempdir().unwrap();
    let copy = tmp.path().join("validators");
    let mut files = vec![("dovy.toml", read("dovy.toml"))];
    files.extend(sources.iter().map(|f| (f.as_str(), read(f))));
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (*p, t.as_str())).collect();
    write_tree(&copy, &files);
    let t = dovy(&copy, &["test"]);
    assert!(t.status.success(), "{}{}", String::from_utf8_lossy(&t.stdout), stderr(&t));

    let program = tmp.path().join("shop");
    let main = "import validators.{Iban, PostalCode}\n\nvalue Client(@Iban pub account: String, @PostalCode(\"ZZ\") pub code: String)\n\nfun main() {\n    print(Client(\"FR14\", \"75001\"))\n}\n";
    write_tree(
        &program,
        &[
            ("dovy.toml", "[package]\nname = \"shop\"\n\n[dependencies]\nvalidators = { path = \"../validators\" }\n"),
            ("src/main.dovy", main),
        ],
    );
    let refused = dovy(&program, &["check"]);
    assert!(!refused.status.success());
    let said = stderr(&refused);
    assert!(said.contains("@PostalCode does not know the country \"ZZ\""), "{said}");
    assert!(said.contains("this breaks a constraint of `Client`: account: must be an IBAN"), "{said}");
}

/// Batch jobs, the outbox, feature flags, the gateway, links in responses and
/// tools for agents (chapter 24): each package's own tests.
#[test]
fn the_service_packages_pass_their_tests() {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages").canonicalize().unwrap();
    for name in
        ["batch", "outbox", "kv", "vector", "geo", "graph", "timeseries", "flags", "gateway", "hypermedia", "mcp"]
    {
        let tmp = tempfile::tempdir().unwrap();
        let mut files = vec!["dovy.toml".to_string()];
        for f in std::fs::read_dir(packages.join(name).join("src")).unwrap().flatten() {
            files.push(format!("src/{}", f.file_name().to_string_lossy()));
        }
        let files: Vec<(String, String)> = files
            .into_iter()
            .map(|f| {
                let text = std::fs::read_to_string(packages.join(name).join(&f)).unwrap();
                (f, text)
            })
            .collect();
        let files: Vec<(&str, &str)> = files.iter().map(|(f, t)| (f.as_str(), t.as_str())).collect();
        write_tree(tmp.path(), &files);
        let t = dovy(tmp.path(), &["test"]);
        assert!(t.status.success(), "{name}: {}{}", String::from_utf8_lossy(&t.stdout), stderr(&t));
    }
}

/// Tools for agents (chapter 24.5): what an agent would say of who calls,
/// and what only a route checks, does not compile as a tool.
#[test]
fn the_mcp_package_refuses_what_an_agent_must_not_give() {
    let mcp = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/mcp").canonicalize().unwrap();
    let manifest =
        format!("[package]\nname = \"shop\"\n\n[dependencies]\nmcp = {{ path = {:?} }}\n", mcp.display().to_string());
    let who = Some("a parameter of a tool holds a `Principal`");
    let route = |a: &str| format!("`S.tried` cannot be a tool: `@{a}` on `p` is for a route");
    let (header, body, group) = (route("RequestHeader"), route("Body"), route("Validated"));
    let cases = [
        ("", "p: Principal", who),
        ("", "p: Principal?", who),
        ("", "p: List<Principal>", who),
        ("", "p: Map<String, Order>", who),
        ("", "p: Kept", who),
        ("", "p: Later", who),
        ("", "p: Asked?", who),
        ("", "p: Held", who),
        ("", "p: Box<Principal>", who),
        ("", "p: Request?", Some("a parameter of a tool holds a `Request`")),
        ("", "@RequestHeader(\"X-User\") p: String", Some(header.as_str())),
        ("", "@Body p: Box<Int>", Some(body.as_str())),
        ("", "@Validated(OnCreate) p: Box<Int>", Some(group.as_str())),
        ("@Allow(rule = \"even\")", "p: Int", Some("`@Allow` is checked on a route only")),
        ("", "p: Tree, q: Box<List<String>>, r: Instant?, s: JsonValue?", None),
    ];
    std::thread::scope(|scope| {
        for part in cases.chunks(4) {
            let manifest = &manifest;
            scope.spawn(move || {
                for (above, params, refused) in part {
                    let tmp = tempfile::tempdir().unwrap();
                    let main = format!(
                        r#"import http.{{Request}}
import json.{{JsonValue}}
import mcp.{{McpServer, Tool}}
import security.{{Allow, Principal}}
import time.{{Instant}}

type Admin = Principal where it.id.byteCount > 3
value Order(name: String, by: Principal?, parts: List<Order>)
value Held(by: Admin)
value Tree(name: String, kids: List<Tree>)
value Box<T>(x: T)
class Kept(by: Principal, pub n: Int)
@Derive(Json)
class Later(pub n: Int) {{
    var by: Principal? = null
    pub fun who(): String = by?.id ?? ""
}}
enum Asked {{
    By(who: Principal)
    Nobody
}}
const OnCreate: Group = Group("create")

fun even(who: Principal, p: Int): Bool = p % 2 == 0

shared class S() {{
    {above}
    @Tool("Tries")
    pub fun tried({params}): Int = 1
}}

fun main() {{
    print(McpServer("x").offer(S()).toolNames)
}}
"#
                    );
                    write_tree(tmp.path(), &[("dovy.toml", manifest), ("src/main.dovy", &main)]);
                    let o = dovy(tmp.path(), &["check"]);
                    match refused {
                        Some(said) => {
                            assert!(!o.status.success() && stderr(&o).contains(said), "{params}: {}", stderr(&o))
                        }
                        None => assert!(o.status.success(), "{params}: {}", stderr(&o)),
                    }
                }
            });
        }
    });
}

/// `[modules]` (chapter 12.3): a module imports the modules it lists, and
/// only their own package; the root package and tests import anything.
#[test]
fn modules_import_only_what_the_manifest_allows() {
    let tmp = tempfile::tempdir().unwrap();
    let manifest = |modules: &str| format!("[package]\nname = \"shop\"\n\n[modules]\n{modules}");
    let files = [
        (
            "src/main.dovy",
            "import billing.{bill}\nimport orders.storage.{rows}\n\nfun main() {\n    print(bill() + rows())\n}\n",
        ),
        ("src/orders/orders.dovy", "import orders.storage.{rows}\n\npub fun placed(): Int = rows()\n"),
        ("src/orders/storage/rows.dovy", "pub fun rows(): Int = 1\n"),
        ("src/billing/billing.dovy", "import orders.{placed}\n\npub fun bill(): Int = placed()\n"),
        (
            "src/billing/billing_test.dovy",
            "import orders.storage.{rows}\n\ntest \"rows\" {\n    assert rows() == bill()\n}\n",
        ),
        ("src/report/report.dovy", "import billing.{bill}\n\npub fun report(): Int = bill()\n"),
    ];
    write_tree(tmp.path(), &files);
    let check = |modules: &str| {
        write_tree(tmp.path(), &[("dovy.toml", &manifest(modules))]);
        let o = dovy(tmp.path(), &["check"]);
        (o.status.success(), stderr(&o))
    };
    let (ok, said) = check("orders = []\nbilling = [\"orders\"]\n");
    assert!(ok, "{said}");
    let t = dovy(tmp.path(), &["test"]);
    assert!(t.status.success(), "{}{}", stdout(&t), stderr(&t));

    let (ok, said) = check("orders = []\nbilling = [\"report\"]\n");
    assert!(!ok);
    assert!(
        said.contains("error: the module `billing` may not import `orders`\n --> src/billing/billing.dovy:1:16"),
        "{said}"
    );
    assert!(said.contains("say so in [modules] of dovy.toml: `billing = [\"report\", \"orders\"]`"), "{said}");
    assert_eq!(said.matches("error: ").count(), 2, "{said}");

    // What is inside a module is its own, for the modules that may import it
    // and for the code in none.
    write_tree(
        tmp.path(),
        &[("src/report/report.dovy", "import orders.storage.{rows}\n\npub fun report(): Int = rows()\n")],
    );
    let (ok, said) = check("orders = []\nbilling = [\"orders\"]\n");
    assert!(!ok && said.contains("`orders.storage` is inside the module `orders`"), "{said}");
    let (ok, said) = check("orders = []\nbilling = [\"orders\"]\nreport = [\"orders.storage\"]\n");
    assert!(ok, "{said}");

    let (ok, said) = check("ordres = []\n");
    assert!(!ok && said.contains("[modules] names `ordres`, and the project has no such package under src/"), "{said}");
    let (ok, said) = check("orders = 1\n");
    assert!(!ok && said.contains("[modules] orders lists the packages it may import, like `orders = []`"), "{said}");
}

/// A program long enough for the writing of its object to take a moment.
fn long_program(round: usize) -> String {
    let mut text = String::new();
    for i in 0..300 {
        text.push_str(&format!("fun step{i}(x: Int): Int = (x * {} + {i}) % 1000003\n", i + 3));
    }
    text.push_str("fun main() {\n    var x = 1\n");
    for i in 0..300 {
        text.push_str(&format!("    x = step{i}(x)\n"));
    }
    text.push_str(&format!("    print(\"round {round} ${{x > 0}}\")\n}}\n"));
    text
}

/// Builds of one project started at the same moment write the same objects
/// in its build directory: each holds the directory's lock while it writes
/// and links them, so none links the half-written object of another ("file
/// too short", "undefined reference to main").
#[test]
fn builds_of_one_project_at_once_all_succeed() {
    let tmp = tempfile::tempdir().unwrap();
    let new = dovy(tmp.path(), &["new", "crowd"]);
    assert!(new.status.success(), "{}", stderr(&new));
    let project = tmp.path().join("crowd");
    let exe = project.join("target/dev").join(if cfg!(windows) { "crowd.exe" } else { "crowd" });
    for round in 0..4 {
        std::fs::write(project.join("src/main.dovy"), long_program(round)).unwrap();
        let builds: Vec<_> = (0..4)
            .map(|_| {
                let project = project.clone();
                std::thread::spawn(move || dovy(&project, &["build"]))
            })
            .collect();
        for b in builds {
            let b = b.join().unwrap();
            assert!(b.status.success(), "round {round}:\n{}", stderr(&b));
        }
        let run = Command::new(&exe).output().unwrap();
        assert!(run.status.success(), "round {round}");
        assert_eq!(stdout(&run), format!("round {round} true\n"));
    }
}
