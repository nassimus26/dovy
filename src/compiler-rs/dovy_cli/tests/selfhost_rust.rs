// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Rust crates (chapter 15.4), in both compilers: `import rust` of a local
//! crate of `[rust-dependencies]` and of a module inside it (numbers of
//! every width, `usize`, `bool`, `char`, `&str`, `&String`, `String`,
//! `Option`, `Result` with the error's `Display` and type, `()`, a panic
//! as a failure of the fiber), a crate with one of everything else the
//! bridge binds (`rustkit/`: structs, enums, methods, references, borrows,
//! collections, traits, closures, iterators, listed instances, `async`
//! and typed errors), Dovy's types given to serde, the crates Cargo resolved kept in
//! `dovy.lock`, a crate the manifest does not name refused, and `dovy add
//! --rust` and `dovy remove --rust`. `dovy` (src/compiler-rs/dovy_cli/src/
//! rustbridge.rs) and `dovyc` (src/compiler/src/driver/rustbridge.dovy) must
//! print the same and write the same files. Skipped where Cargo is not
//! installed.

#![cfg(any(target_os = "linux", target_os = "macos", windows))]

mod paths;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The end of a program's name.
const EXE: &str = std::env::consts::EXE_SUFFIX;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

fn have_cargo() -> bool {
    Command::new("cargo").arg("-V").output().is_ok_and(|o| o.status.success())
        && (cfg!(any(target_os = "macos", windows))
            || Command::new("objcopy").arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// `src/compiler/` built with this compiler, once per run.
fn dovyc(dir: &Path) -> PathBuf {
    static BUILDING: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mut built = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    if built.is_none() {
        let keep = std::env::temp_dir().join(format!("dovyc-rust-{}", std::process::id()));
        std::fs::create_dir_all(&keep).unwrap();
        let exe = keep.join(format!("dovyc{EXE}"));
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .env("DOVY_VERIFY_MIR", "0")
            .current_dir(root())
            .arg("build")
            .arg(root().join("src/compiler"))
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("runs dovy");
        assert!(out.status.success(), "the compiler written in Dovy does not build:\n{}", stderr(&out));
        *built = Some(exe);
    }
    let exe = dir.join(format!("dovyc{EXE}"));
    std::fs::copy(built.as_ref().unwrap(), &exe).unwrap();
    exe
}

/// The runtime library `dovy build` writes beside its objects, for
/// `dovyc` to link with: the directory that holds it.
fn runtime_dir(dir: &Path) -> PathBuf {
    let project = dir.join("runtime");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("hello.dovy"), "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    let out =
        Command::new(env!("CARGO_BIN_EXE_dovy")).arg("build").arg("hello.dovy").current_dir(&project).output().unwrap();
    assert!(out.status.success(), "{}", stderr(&out));
    project.join(".dovy-build")
}

fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let p = root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).replace('\r', "")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).replace('\r', "")
}

/// `dovy ARGS` or `dovyc ARGS` in `dir`, offline: the crates here are
/// local.
fn compiler(side: &str, dovyc: &Path, runtime: &Path, dir: &Path, args: &[&str]) -> Output {
    let mut c = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(dovyc) };
    c.args(args).current_dir(dir).env("NO_COLOR", "1");
    if side == "dovy" && args.first() == Some(&"build") {
        c.arg("--std")
            .arg(root().join("src/std"))
            .arg("--prelude")
            .arg(root().join("src/compiler-rs/dovy_hir/src"))
            .arg("--runtime")
            .arg(runtime);
    }
    c.output().expect("the compiler runs")
}

const TEXTKIT_TOML: &str = "[package]\nname = \"textkit\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

const TEXTKIT_RS: &str = r#"//! Text helpers.

/// Adds two numbers.
pub fn add(a: i64, b: i64) -> i64 {
    a + b
}

/// Shouts.
pub fn shout(s: &str) -> String {
    s.to_uppercase()
}

pub fn parse(s: &str) -> Result<i32, std::num::ParseIntError> {
    s.parse()
}

pub fn first(s: &str) -> Option<char> {
    s.chars().next()
}

/// Fails above 9.
pub fn digit(n: u8) -> u8 {
    if n > 9 {
        panic!("{n} is not a digit");
    }
    n
}

pub fn count(s: &String) -> usize {
    s.chars().count()
}

pub fn is_even(n: u32) -> bool {
    n % 2 == 0
}

pub fn nobody_calls(n: u32) -> String {
    format!("the text of a function without a caller: {n}")
}

pub fn half(x: f32) -> f32 {
    x / 2.0
}

pub fn greet(name: &str, loud: bool) {
    if loud {
        println!("HELLO {name}");
    } else {
        println!("hello {name}");
    }
}

pub fn checked(n: i64) -> Result<(), String> {
    if n < 0 { Err(format!("{n} is negative")) } else { Ok(()) }
}

pub fn lookup(n: i16) -> Option<String> {
    (n == 1).then(|| "one".to_string())
}

pub fn wide(a: u64, b: i8) -> i128 {
    a as i128 * b as i128
}

pub struct Point {
    pub x: i32,
}

pub fn raw(p: *const u8) -> bool {
    p.is_null()
}

pub mod geo {
    /// The area of a rectangle.
    pub fn area(w: f64, h: f64) -> f64 {
        w * h
    }
}
"#;

const MAIN_DOVY: &str = r#"import rust "textkit"
import rust "textkit::geo"

fun main() {
    print(textkit.add(2, 40))
    print(textkit.shout("hello, rust"))
    print(geo.area(2.5, 4.0))
    match textkit.parse("123") {
        Ok(n) -> print("parsed $n")
        Err(e) -> print("error $e")
    }
    match textkit.parse("12x") {
        Ok(n) -> print("parsed $n")
        Err(e) -> print("error: ${e.message} (${e.type})")
    }
    print(textkit.first("été") ?? 'x')
    print(textkit.first("") ?? 'x')
    print(textkit.digit(u8(7)))
    print(textkit.count("été"))
    print(textkit.is_even(u32(10)))
    print(textkit.half(f32(3.0)))
    textkit.greet("dovy", true)
    print(textkit.checked(-2))
    print(textkit.checked(2))
    print(textkit.lookup(i16(1)) ?? "none")
    print(textkit.lookup(i16(2)) ?? "none")
    print(textkit.digit(u8(12)))
}
"#;

const EXPECTED: &str = "42
HELLO, RUST
10
parsed 123
error: invalid digit found in string (core::num::error::ParseIntError)
é
x
7
3
true
1.5
HELLO dovy
Err(-2 is negative)
Ok(())
one
none
";

#[test]
fn both_compilers_call_rust() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\ntextkit = { path = \"crates/textkit\" }\n",
                ),
                ("crates/textkit/Cargo.toml", TEXTKIT_TOML),
                ("crates/textkit/src/lib.rs", TEXTKIT_RS),
                ("src/main.dovy", MAIN_DOVY),
            ],
        );
        let exe = base.join(format!("app-{side}{EXE}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let ran = Command::new(&exe).output().unwrap();
        assert_eq!(stdout(&ran), EXPECTED, "{side}: {}", stderr(&ran));
        // The panic fails the fiber, with where it happened.
        assert!(!ran.status.success(), "{side}");
        let err = stderr(&ran);
        assert!(err.contains("Rust panic: 12 is not a digit"), "{side}: {err}");
        assert!(err.replace('\\', "/").contains("crates/textkit/src/lib.rs:"), "{side}: {err}");
        // The bridge binds the whole crate; the program holds what it calls.
        let bytes = std::fs::read(&exe).unwrap();
        let holds = |text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
        assert!(holds("is_even") && !holds("nobody_calls"), "{side}: an unused function was compiled");
        if cfg!(target_os = "macos") {
            assert!(
                holds(" is not a digit") && !holds("function without a caller"),
                "{side}: unused Rust code was linked"
            );
        }
        let read = |p: &str| std::fs::read_to_string(app.join(p)).unwrap_or_else(|_| panic!("{side}: no {p}"));
        let binding = read("target/dev/rust/__rust_textkit.dovy");
        let geo = read("target/dev/rust/__rust_textkit__geo.dovy");
        let lock = read("dovy.lock");
        // A second build runs no Cargo command: the stamp holds.
        let object = app.join(if cfg!(windows) { "target/dev/rust/dovyrs.lib" } else { "target/dev/rust/dovyrs.o" });
        let stamp = std::fs::metadata(&object).unwrap().modified().unwrap();
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        assert_eq!(
            std::fs::metadata(&object).unwrap().modified().unwrap(),
            stamp,
            "{side}: the bridge was built again"
        );
        seen.push((binding, geo, lock));
    }
    assert_eq!(seen[0], seen[1], "the bindings and lock files of dovy, then dovyc");
    let (binding, geo, lock) = &seen[0];
    assert!(binding.contains("/// Adds two numbers.\npub fun add(a: Int, b: Int): Int = unsafe {"), "{binding}");
    assert!(
        binding
            .contains("pub fun parse(s: String): Result<i32, rustbridge.RustError<rustbridge.RustObject>> = unsafe {"),
        "{binding}"
    );
    assert!(binding.contains("// Not bound yet:\n// - `raw`: the Rust type `a raw pointer`\n"), "{binding}");
    assert!(binding.contains("pub fun nobody_calls("), "{binding}");
    assert!(geo.contains("/// The area of a rectangle.\npub fun area(w: f64, h: f64): f64 = unsafe {"), "{geo}");
    assert!(
        lock.contains(
            "[[foreign]]\nkind     = \"rust\"\nname     = \"textkit\"\nsource   = \"path\"\nversion  = \"0.1.0\"\n"
        ),
        "{lock}"
    );
}

/// One of everything the bridge binds (`rustkit/kit.rs`), used by
/// `rustkit/app/`, in both modes of a build.
#[test]
fn both_compilers_bind_types_traits_and_functions() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\nkit = { path = \"kit\" }\n\n[rust-instances]\nkit = [\"largest<i64>\", \"Floats = Stack<f64>\"]\n",
                ),
                ("kit/Cargo.toml", &TEXTKIT_TOML.replace("textkit", "kit")),
                ("kit/src/lib.rs", include_str!("rustkit/kit.rs")),
                ("src/main.dovy", include_str!("rustkit/app/main.dovy")),
                ("src/more.dovy", include_str!("rustkit/app/more.dovy")),
                ("src/bus.dovy", include_str!("rustkit/app/bus.dovy")),
                ("src/wide.dovy", include_str!("rustkit/app/wide.dovy")),
            ],
        );
        for mode in ["dev", "release"] {
            let exe = base.join(format!("app-{side}-{mode}{EXE}"));
            let mut args = vec!["build", ".", "-o", exe.to_str().unwrap()];
            if mode == "release" {
                args.push("--release");
            }
            let o = compiler(side, &dovyc, &runtime, &app, &args);
            assert!(o.status.success(), "{side} {mode}: {}", stderr(&o));
            // With one carrier too: a thread of Rust's calls Dovy back while
            // the only carrier waits for that thread (chapter 11.11).
            for threads in ["", "1"] {
                let ran = Command::new(&exe).env("DOVY_THREADS", threads).output().unwrap();
                let what = format!("{side} {mode}, DOVY_THREADS={threads}: {}", stderr(&ran));
                assert!(ran.status.success(), "{what}");
                assert_eq!(stdout(&ran), include_str!("rustkit/expected.txt"), "{what}");
            }
        }
        seen.push(std::fs::read_to_string(app.join("target/dev/rust/__rust_kit.dovy")).unwrap());
    }
    assert_eq!(seen[0], seen[1], "the bindings of dovy, then dovyc");
    assert!(seen[0].contains("pub fun largest<T>(xs: List<T>): T? {"), "{}", seen[0]);
    let unbound = seen[0].split("// Not bound yet:\n").nth(1).unwrap_or("");
    for line in [
        "// - `Place`: the trait `Place`, which needs `Sealed`\n",
        "// - `By_By_Utc.by_ref`: `By` inside itself, again and again\n",
        // The one that the Rust compiler refuses costs no other.
        "// - `marked`: the Rust compiler refuses the call: the trait bound `i64: Marked` is not satisfied\n",
    ] {
        assert!(unbound.contains(line), "{line}{unbound}");
    }
}

/// What `import rust` refuses: a crate the manifest does not name, and a
/// type that does not cross yet, the same from both compilers.
#[test]
fn both_compilers_refuse_what_rust_cannot_give() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust-dependencies]\ntextkit = { path = \"crates/textkit\" }\n",
                ),
                ("crates/textkit/Cargo.toml", TEXTKIT_TOML),
                ("crates/textkit/src/lib.rs", TEXTKIT_RS),
                ("src/main.dovy", "import rust \"regex\"\n\nfun main() {\n    print(regex.is_match())\n}\n"),
                (
                    "other/dovy.toml",
                    "[package]\nname = \"other\"\nversion = \"0.1.0\"\n\n[rust-dependencies]\ntextkit = { path = \"../crates/textkit\" }\n",
                ),
                ("other/src/main.dovy", "import rust \"textkit\"\n\nfun main() {\n    print(textkit.raw(1))\n}\n"),
            ],
        );
        let missing = compiler(side, &dovyc, &runtime, &app, &["build", "."]);
        assert!(!missing.status.success(), "{side}");
        let unbound = compiler(side, &dovyc, &runtime, &app.join("other"), &["build", "."]);
        assert!(!unbound.status.success(), "{side}");
        seen.push((stderr(&missing), stderr(&unbound)));
    }
    assert_eq!(seen[0], seen[1], "dovy, then dovyc");
    let (missing, unbound) = &seen[0];
    assert!(
        missing.contains("the crate `regex` is not in [rust-dependencies]; add it with `dovy add --rust regex`"),
        "{missing}"
    );
    assert!(unbound.contains("`raw`"), "{unbound}");
    assert!(
        unbound.contains(
            "help: the crate declares it, but it is not bound yet: the Rust type `a raw pointer` (chapter 15.4)"
        ),
        "{unbound}"
    );
}

#[test]
fn both_compilers_add_and_remove_a_rust_crate() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let version = String::from_utf8_lossy(&Command::new("rustc").arg("-V").output().unwrap().stdout)
        .split_whitespace()
        .nth(1)
        .unwrap()
        .to_string();
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                ("dovy.toml", "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n# The Rust code.\n"),
                ("crates/textkit/Cargo.toml", TEXTKIT_TOML),
                ("crates/textkit/src/lib.rs", TEXTKIT_RS),
            ],
        );
        let added = compiler(side, &dovyc, &runtime, &app, &["add", "--rust", "--path", "crates/textkit"]);
        assert!(added.status.success(), "{side}: {}", stderr(&added));
        let with = std::fs::read_to_string(app.join("dovy.toml")).unwrap();
        let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
        let again = compiler(side, &dovyc, &runtime, &app, &["add", "--rust", "--path", "crates/textkit"]);
        let removed = compiler(side, &dovyc, &runtime, &app, &["remove", "--rust", "textkit"]);
        assert!(removed.status.success(), "{side}: {}", stderr(&removed));
        let without = std::fs::read_to_string(app.join("dovy.toml")).unwrap();
        let lock_after = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
        let unknown = compiler(side, &dovyc, &runtime, &app, &["remove", "--rust", "textkit"]);
        seen.push((
            stderr(&added),
            with,
            lock,
            stderr(&again),
            stderr(&removed),
            without,
            lock_after,
            stderr(&unknown),
        ));
    }
    assert_eq!(seen[0], seen[1], "dovy, then dovyc");
    let (added, with, lock, again, removed, without, lock_after, unknown) = &seen[0];
    assert_eq!(
        added,
        &format!(
            "Added rust textkit crates/textkit\n  rust     {version} (pinned toolchain; none was set)\n  resolve  textkit 0.1.0\n  use      import rust \"textkit\"\n"
        )
    );
    assert!(with.contains("[rust-dependencies]\ntextkit = { path = \"crates/textkit\" }\n"), "{with}");
    assert!(with.contains(&format!("[rust]\nversion = \"{version}\"\n")), "{with}");
    assert!(lock.contains("name     = \"textkit\""), "{lock}");
    assert!(again.contains("`textkit` is already a Rust dependency"), "{again}");
    assert_eq!(removed, "Removed rust textkit\n");
    assert!(!without.contains("textkit"), "{without}");
    assert!(!lock_after.contains("textkit"), "{lock_after}");
    assert!(unknown.contains("`textkit` is not a Rust dependency"), "{unknown}");
}

/// The build script of a crate has no network (12.11): it finds nobody at
/// the port this test listens on.
#[test]
fn both_compilers_build_crates_without_a_network() {
    if !have_cargo() {
        return;
    }
    let confines = cfg!(target_os = "macos")
        || Command::new("unshare")
            .args(["--user", "--map-root-user", "--net", "--", "true"])
            .output()
            .is_ok_and(|o| o.status.success());
    if !confines {
        eprintln!("skipped: this system gives an unprivileged process no network of its own");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let exe = dovyc(tmp.path());
    let runtime = runtime_dir(tmp.path());
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let script = format!(
        "fn main() {{\n    let open = std::net::TcpStream::connect(\"127.0.0.1:{}\").is_ok();\n    \
         println!(\"cargo:rustc-env=NETWORK={{open}}\");\n}}\n",
        listener.local_addr().unwrap().port()
    );
    for side in ["rust", "dovy"] {
        let dir = tmp.path().join(side);
        write_tree(
            &dir,
            &[
                ("probe/Cargo.toml", "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
                ("probe/build.rs", &script),
                ("probe/src/lib.rs", "pub fn network() -> &'static str {\n    env!(\"NETWORK\")\n}\n"),
                (
                    "app/dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust-dependencies]\nprobe = { path = \"../probe\" }\n",
                ),
                ("app/src/main.dovy", "import rust \"probe\"\n\nfun main() {\n    print(probe.network())\n}\n"),
            ],
        );
        let app = dir.join("app");
        let built = compiler(side, &exe, &runtime, &app, &["build", ".", "-o", "app.exe"]);
        assert!(built.status.success(), "{side}: {}", stderr(&built));
        let ran = Command::new(app.join("app.exe")).output().unwrap();
        assert_eq!(stdout(&ran), "false\n", "{side}: {}", stderr(&ran));
    }
}

/// A crate named `tokio` with the part of Tokio's API the bridge calls:
/// enough to see that each call runs inside one runtime, offline.
const TOKIO_RS: &str = r#"pub mod runtime {
    thread_local!(static INSIDE: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });
    pub struct Builder(bool);
    pub struct Runtime(usize);
    pub struct EnterGuard<'a>(&'a Runtime);
    impl Builder {
        #[cfg(feature = "rt-multi-thread")]
        pub fn new_multi_thread() -> Builder { Builder(false) }
        pub fn enable_all(&mut self) -> &mut Builder { self.0 = true; self }
        pub fn build(&mut self) -> std::io::Result<Runtime> {
            static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
            assert!(self.0);
            Ok(Runtime(MADE.fetch_add(1, std::sync::atomic::Ordering::SeqCst)))
        }
    }
    impl Runtime {
        pub fn enter(&self) -> EnterGuard<'_> { INSIDE.set(self.0); EnterGuard(self) }
    }
    impl Drop for EnterGuard<'_> {
        fn drop(&mut self) { assert_eq!(INSIDE.get(), self.0.0); INSIDE.set(0); }
    }
    /// The number of the runtime the caller is in; 0 for none.
    pub fn current() -> usize { INSIDE.get() }
}
"#;

#[test]
fn both_compilers_run_calls_inside_tokio() {
    if !have_cargo() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let exe = dovyc(tmp.path());
    let runtime = runtime_dir(tmp.path());
    let mut written = Vec::new();
    for side in ["rust", "dovy"] {
        let dir = tmp.path().join(side);
        write_tree(
            &dir,
            &[
                (
                    "tokio/Cargo.toml",
                    "[package]\nname = \"tokio\"\nversion = \"1.0.0\"\nedition = \"2021\"\n\n[features]\nrt-multi-thread = []\ntime = []\n",
                ),
                ("tokio/src/lib.rs", TOKIO_RS),
                (
                    "probe/Cargo.toml",
                    "[package]\nname = \"probe\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\ntokio = { path = \"../tokio\" }\n",
                ),
                (
                    "probe/src/lib.rs",
                    "pub fn plain() -> usize {\n    tokio::runtime::current()\n}\n\npub async fn later() -> usize {\n    tokio::runtime::current()\n}\n",
                ),
                (
                    "app/dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust-dependencies]\nprobe = { path = \"../probe\" }\nrt = { package = \"tokio\", path = \"../tokio\", features = [\"time\"] }\n",
                ),
                (
                    "app/src/main.dovy",
                    "import rust \"probe\"\n\nfun main() {\n    print(probe.plain())\n    print(probe.later())\n    print(probe.plain())\n}\n",
                ),
            ],
        );
        let app = dir.join("app");
        let built = compiler(side, &exe, &runtime, &app, &["build", ".", "-o", "app.exe"]);
        assert!(built.status.success(), "{side}: {}", stderr(&built));
        let ran = Command::new(app.join("app.exe")).output().unwrap();
        assert_eq!(stdout(&ran), "1\n1\n1\n", "{side}: {}", stderr(&ran));
        // The package written to disk, to read it.
        let bound = compiler(side, &exe, &runtime, &app, &["bind", "rust", "probe", "--as", "own"]);
        assert_eq!(
            stdout(&bound).replace('\\', "/"),
            "Wrote bindings/own/own.dovy from the Rust module probe (0 not bound, listed at the end of the package)\n",
            "{side}: {}",
            stderr(&bound)
        );
        written.push(std::fs::read_to_string(app.join("bindings/own/own.dovy")).unwrap());
    }
    assert!(written[0].contains("fun later(): Int"));
    assert_eq!(written[0], written[1]);
}

/// A crate over serde's traits: a method, two types at once, a borrowed
/// value, an `impl Serialize`, and an `async fn`.
const SERDE_RS: &str = r#"use serde::{de::DeserializeOwned, Deserialize, Serialize};

#[derive(Default)]
pub struct Store {
    rows: Vec<String>,
}

impl Store {
    pub fn new() -> Store {
        Store::default()
    }

    pub fn put<V: Serialize + ?Sized>(&mut self, v: &V) -> Result<usize, serde_json::Error> {
        self.rows.push(serde_json::to_string(v)?);
        Ok(self.rows.len())
    }

    pub fn all<V>(&self) -> Result<Vec<V>, serde_json::Error>
    where
        V: DeserializeOwned,
    {
        self.rows.iter().map(|r| serde_json::from_str(r)).collect()
    }
}

pub fn convert<A: Serialize, B: for<'a> Deserialize<'a>>(a: A) -> Option<B> {
    serde_json::from_value(serde_json::to_value(a).ok()?).ok()
}

pub fn width(v: impl Serialize) -> usize {
    serde_json::to_vec(&v).map_or(0, |v| v.len())
}

pub async fn later<T: Serialize + DeserializeOwned + Send + 'static>(v: T) -> Result<T, serde_json::Error> {
    let text = serde_json::to_string(&v)?;
    serde_json::from_str(&text)
}
"#;

const SERDE_APP: &str = r##"import rust "serde_json"
import rust "toml"
import rust "docs"
import rustbridge

enum Role {
    Admin
    Guest(until: Int)
}

value Address(street: String, zip: String?)

value Id(n: Int)

@Naming(NamingStyle.Snake)
value Person(id: Id, fullName: String, age: u8, score: f64, role: Role, homes: List<Address>, tags: Map<String, i32>, @Skip secret: String = "none")

@Strict
value Exact(a: Int, b: (Bool, Char))

class Node(pub let name: String, pub let next: List<Node>)

fun shown<T>(r: Result<T, rustbridge.RustError<serde_json.Error>>) {
    match r {
        Ok(x) -> print("read $x")
        Err(e) -> print(e.message)
    }
}

fun main() {
    let p = Person(Id(4), "Ada \"L\"\n", 36, 1.5, Role.Guest(7), [Address("Rue 1", null)], ["a": 1], "hidden")
    let text = serde_json.to_string(p).orFail("text")
    print(text)
    print(toml.to_string(p).orFail("toml"))
    shown(serde_json.from_str<Person>(text))
    shown(serde_json.from_str<Person>("{\"full_name\": \"x\",\n \"age\": 300}"))
    shown(serde_json.from_str<Address>("{\"zip\": \"1\"}"))
    shown(serde_json.from_str<Role>("\"Admin\""))
    shown(serde_json.from_str<Role>("\"Root\""))
    shown(serde_json.from_str<Exact>("{\"a\": 1, \"b\": [true, \"x\"]}"))
    shown(serde_json.from_str<Exact>("{\"a\": 1, \"c\": 2}"))
    let n = serde_json.from_str<Node>("{\"name\":\"a\",\"next\":[{\"name\":\"b\",\"next\":[]}]}").orFail("node")
    print(n.next[0].name)
    match toml.from_str<Address>("street = 5") {
        Ok(_) -> print("?")
        Err(e) -> print(e.message)
    }
    let store = docs.Store.new()
    print(store.put(Address("x", "y")).orFail("put"))
    print(store.put(Address("z", null)).orFail("put"))
    print(store.all<Address>().orFail("all"))
    print(docs.convert<Address, Map<String, String?>>(Address("x", "y")))
    print(docs.convert<Address, Id>(Address("x", "y")))
    print(docs.width([1, 2, 3]))
    print(docs.later(Address("later", null)).orFail("later"))
}
"##;

const SERDE_OUT: &str = r#"{"id":4,"full_name":"Ada \"L\"\n","age":36,"score":1.5,"role":{"Guest":{"until":7}},"homes":[{"street":"Rue 1","zip":null}],"tags":{"a":1}}
id = 4
full_name = """
Ada "L"
"""
age = 36
score = 1.5

[role.Guest]
until = 7

[[homes]]
street = "Rue 1"

[tags]
a = 1

read Person(id=Id(n=4), fullName=Ada "L"
, age=36, score=1.5, role=Guest(until=7), homes=[Address(street=Rue 1, zip=null)], tags=[a: 1], secret=none)
invalid value: integer `300`, expected u8 at line 2 column 11
$.street: missing
read Admin
unknown variant `Root`, expected `Admin` or `Guest`
read Exact(a=1, b=(true, x))
unknown field `c`, expected `a` or `b` at line 1 column 12
b
TOML parse error at line 1, column 10
  |
1 | street = 5
  |          ^
invalid type: integer `5`, expected a string

1
2
[Address(street=x, zip=y), Address(street=z, zip=null)]
[street: x, zip: y]
null
7
Address(street=later, zip=null)
"#;

#[test]
fn both_compilers_give_dovy_types_to_serde() {
    if !have_cargo() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let exe = dovyc(tmp.path());
    let runtime = runtime_dir(tmp.path());
    let mut said = Vec::new();
    for side in ["rust", "dovy"] {
        let dir = tmp.path().join(side);
        write_tree(
            &dir,
            &[
                (
                    "docs/Cargo.toml",
                    "[package]\nname = \"docs\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = \"1\"\nserde_json = \"1\"\n",
                ),
                ("docs/src/lib.rs", SERDE_RS),
                (
                    "app/dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust-dependencies]\nserde_json = \"=1.0.157\"\ntoml = \"=1.2.3\"\ndocs = { path = \"../docs\" }\n",
                ),
                ("app/src/main.dovy", SERDE_APP),
            ],
        );
        let app = dir.join("app");
        let built = compiler(side, &exe, &runtime, &app, &["build", ".", "-o", "app.exe"]);
        assert!(built.status.success(), "{side}: {}", stderr(&built));
        let ran = Command::new(app.join("app.exe")).output().unwrap();
        said.push(stdout(&ran) + &stderr(&ran));
    }
    assert_eq!(said[0], said[1]);
    assert_eq!(said[0], SERDE_OUT);
}

/// Generic functions and methods, whose types nothing in the crate tells.
const GENERIC_RS: &str = r#"use std::collections::HashMap;
use std::fmt::{Debug, Display};
use std::hash::Hash;

/// The largest of `xs`.
pub fn largest<T: PartialOrd + Clone>(xs: &[T]) -> Option<T> {
    let mut it = xs.iter();
    let mut best = it.next()?;
    for x in it { if x > best { best = x; } }
    Some(best.clone())
}
pub fn swap<A, B>(a: A, b: B) -> (B, A) { (b, a) }
pub fn parsed<T: std::str::FromStr>(s: &str) -> Option<T> { s.parse().ok() }
pub fn debug<T: Debug + ?Sized>(x: &T) -> String { format!("{x:?}") }
pub fn name_of<T>() -> String { std::any::type_name::<T>().to_string() }
pub fn tally<K: Hash + Eq + Ord + Clone>(xs: Vec<K>) -> Vec<(K, usize)> {
    let mut m = HashMap::new();
    for x in xs { *m.entry(x).or_insert(0usize) += 1; }
    let mut v: Vec<_> = m.into_iter().collect(); v.sort(); v
}
pub fn apply<T, U>(x: T, f: impl Fn(T) -> U) -> U { f(x) }
#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub struct Point { pub x: i32, pub y: i32 }
#[derive(Debug, Clone)]
pub struct Bag { items: Vec<String> }
impl Bag {
    pub fn new() -> Bag { Bag { items: vec![] } }
    pub fn put<T: Display>(&mut self, x: T) -> usize { self.items.push(x.to_string()); self.items.len() }
    pub fn get<T: std::str::FromStr>(&self, i: usize) -> Option<T> { self.items.get(i)?.parse().ok() }
    pub fn of<T: Debug>(x: T) -> Bag { Bag { items: vec![format!("{x:?}")] } }
}
"#;

const GENERIC_DOVY: &str = r#"import rust "kit"

fun best<T>(xs: List<T>): T? = kit.largest(xs)

fun main() {
    print(best([3, 9, 4]))
    print(best(["b", "z", "a"]))
    print(kit.largest([kit.Point(i32(1), i32(2)), kit.Point(i32(3), i32(0))]))
    print(kit.swap(1, "x"))
    print(kit.swap([1.5], (true, 'c')))
    print(kit.parsed<Int>("41"))
    print(kit.parsed<f64>("x"))
    print(kit.debug(["a": 1]))
    print(kit.name_of<List<String?>>().contains("Option"))
    print(kit.tally(["b", "a", "b"]))
    print(kit.apply(20, { n -> "n is $n" }))
    print(kit.apply("abc", { s -> s.byteCount }))
    let bag = kit.Bag.of([1, 2])
    print(bag.put("7"))
    print(bag.get<Int>(1))
    print(bag.get<String>(0))
}

test "a type only a test uses" {
    assert kit.largest([u8(3), u8(8)]) == u8(8)
}
"#;

const GENERIC_EXPECTED: &str = r#"9
z
Point(x=3, y=0)
(x, 1)
((true, c), [1.5])
41
null
{"a": 1}
true
[(a, 1), (b, 2)]
n is 20
3
2
7
[1, 2]
"#;

/// A generic Rust function is a generic Dovy function: the build makes the
/// instances the program uses, and says which Rust cannot give.
#[test]
fn both_compilers_make_generic_functions_at_their_uses() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\nkit = { path = \"kit\" }\n",
                ),
                ("kit/Cargo.toml", &TEXTKIT_TOML.replace("textkit", "kit")),
                ("kit/src/lib.rs", GENERIC_RS),
                ("src/main.dovy", GENERIC_DOVY),
            ],
        );
        for mode in ["dev", "release"] {
            let exe = base.join(format!("app-{side}-{mode}{EXE}"));
            let mut args = vec!["build", ".", "-o", exe.to_str().unwrap()];
            if mode == "release" {
                args.push("--release");
            }
            let o = compiler(side, &dovyc, &runtime, &app, &args);
            assert!(o.status.success(), "{side} {mode}: {}", stderr(&o));
            let ran = Command::new(&exe).output().unwrap();
            assert_eq!(stdout(&ran), GENERIC_EXPECTED, "{side} {mode}: {}", stderr(&ran));
        }
        let read = |p: &str| std::fs::read_to_string(app.join(p)).unwrap_or_else(|_| panic!("{side}: no {p}"));
        let binding = read("target/dev/rust/__rust_kit.dovy");
        assert!(binding.contains("/// The largest of `xs`.\npub fun largest<T>(xs: List<T>): T? {"), "{binding}");
        let uses = read("target/dev/rust/uses.txt");
        assert!(uses.lines().any(|l| l == "__rust_kit=largest<Int>"), "{uses}");

        // The same function at a type of the tests alone.
        let mut c = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(&dovyc) };
        c.arg("test").current_dir(&app).env("NO_COLOR", "1");
        if side == "dovy" {
            c.env("DOVY_STD", root().join("src/std"))
                .env("DOVY_PRELUDE", root().join("src/compiler-rs/dovy_hir/src"))
                .env("DOVY_RUNTIME_DIR", &runtime);
        }
        let t = c.output().unwrap();
        assert!(
            t.status.success() && (stdout(&t) + &stderr(&t)).contains("1 passed"),
            "{side}: {}{}",
            stdout(&t),
            stderr(&t)
        );

        // What Rust cannot give, by the bound and by the type.
        std::fs::write(
            app.join("src/main.dovy"),
            "import rust \"kit\"\n\nvalue Order(id: Int)\n\nfun main() {\n    print(kit.name_of<Order>())\n    print(kit.largest([[\"a\": 1]]))\n}\n",
        )
        .unwrap();
        let o = compiler(side, &dovyc, &runtime, &app, &["build", "."]);
        let err = stderr(&o);
        assert!(!o.status.success(), "{side}");
        assert!(err.contains("the Rust function `kit::largest<Map<String, Int>>` cannot be used: the Rust compiler refuses the call: can't compare"), "{side}: {err}");
        assert!(
            err.contains(
                "the Rust function `kit::name_of<Order>` cannot be used: Rust does not know the Dovy type `Order`"
            ),
            "{side}: {err}"
        );
        seen.push((binding, uses, err));
    }
    assert_eq!(seen[0], seen[1], "the bindings, uses and errors of dovy, then dovyc");
}

/// A generic Rust type is a generic Dovy class (`kit.Stack<Int>`), an alias
/// of one of its instances the same type under another name.
#[test]
fn both_compilers_make_generic_types_at_their_uses() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\nkit = { path = \"kit\" }\n\n[rust-instances]\nkit = [\"Floats = Stack<f64>\"]\n",
                ),
                ("kit/Cargo.toml", &TEXTKIT_TOML.replace("textkit", "kit")),
                ("kit/src/lib.rs", include_str!("rustkit/types.rs")),
                ("src/main.dovy", include_str!("rustkit/types.dovy")),
            ],
        );
        let exe = base.join(format!("app-{side}{EXE}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let ran = Command::new(&exe).output().unwrap();
        assert_eq!(stdout(&ran), include_str!("rustkit/types.txt"), "{side}: {}", stderr(&ran));
        let binding = std::fs::read_to_string(app.join("target/dev/rust/__rust_kit.dovy")).unwrap();
        for line in [
            "pub shared class Stack<T>(handle: Int) : rustbridge.RustValue(handle), Sized2 {",
            "pub type Names = Stack<String>",
            "pub type Floats = Stack<f64>",
            "pub shared class Table<K, V>(handle: Int) : rustbridge.RustValue(handle) {",
        ] {
            assert!(binding.contains(line), "{side}: {line}\n{binding}");
        }

        // A type of the program, a bound, and what is for `f64` alone.
        std::fs::write(
            app.join("src/main.dovy"),
            "import rust \"kit\"\n\nvalue Order(id: Int)\n\nfun main() {\n    print(kit.Stack<Order>.new().size())\n    print(kit.Stack<Map<String, Int>>.new().largest() == null)\n    print(kit.numbers(3).sum())\n}\n",
        )
        .unwrap();
        let o = compiler(side, &dovyc, &runtime, &app, &["build", "."]);
        let err = stderr(&o);
        assert!(!o.status.success(), "{side}");
        for line in [
            "`kit::Stack.new<Order>` cannot be used: Rust does not know the Dovy type `Order`",
            "`kit::Stack.largest<Map<String, Int>>` cannot be used: the Rust compiler refuses the call: ",
            "`kit::Stack.sum<Int>` cannot be used: the crate gives it to `Stack<f64>` only",
        ] {
            assert!(err.contains(line), "{side}: {line}\n{err}");
        }
        seen.push((binding, err));
    }
    assert_eq!(seen[0], seen[1], "the bindings and errors of dovy, then dovyc");
}

/// A server of Rust releases under `at`, whose release 1.98.7 is made of the
/// installed tools: its index, and an archive for each part.
fn rust_server(at: &Path) {
    let host = stdout(&Command::new("rustc").arg("-vV").output().unwrap());
    let host = host.lines().find_map(|l| l.strip_prefix("host: ")).unwrap().to_string();
    let found = |tool: &str| {
        let o = Command::new("sh").arg("-c").arg(format!("command -v {tool}")).output().unwrap();
        stdout(&o).trim().to_string()
    };
    let dist = at.join("dist");
    let mut index =
        String::from("manifest-version = \"2\"\n\n[pkg.rust]\nversion = \"1.98.7 (0123456789 2026-08-20)\"\n");
    let std_part = format!("rust-std-{host}");
    let script = |tool: &str| format!("#!/bin/sh\nexec '{}' \"$@\"\n", found(tool));
    for (package, inner, files) in [
        ("rustc", "rustc", vec![("bin/rustc".to_string(), script("rustc")), ("bin/rustdoc".into(), script("rustdoc"))]),
        ("cargo", "cargo", vec![("bin/cargo".into(), script("cargo"))]),
        ("rust-std", &std_part, vec![(format!("lib/rustlib/{host}/lib/libstd.rlib"), String::new())]),
    ] {
        let top = format!("{package}-1.98.7-{host}");
        for (file, text) in files {
            let path = dist.join(&top).join(inner).join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).unwrap();
            assert!(Command::new("chmod").arg("755").arg(&path).status().unwrap().success());
        }
        let archive = format!("{top}.tar.gz");
        let made = Command::new("tar").args(["-czf", &archive, &top]).current_dir(&dist).status().unwrap();
        assert!(made.success());
        let hash = dovy_pkg::hex_digest(&std::fs::read(dist.join(&archive)).unwrap());
        index.push_str(&format!(
            "\n[pkg.{package}.target.{host}]\navailable = true\nurl = \"https://static.rust-lang.org/dist/{archive}\"\nhash = \"{hash}\"\n"
        ));
    }
    for name in ["1.98", "1.98.7"] {
        std::fs::write(dist.join(format!("channel-rust-{name}.toml")), &index).unwrap();
    }
}

/// The release `[rust] version` pins comes into `dovy`'s cache, checked, and
/// into the lock file, whether Rust is installed or not.
#[test]
fn both_compilers_fetch_the_pinned_rust() {
    // The release of the test is made of shell scripts.
    if !have_cargo() || cfg!(windows) {
        eprintln!("skipped: Cargo is not installed, or this is Windows");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let server = base.join("server");
    rust_server(&server);
    let url = format!("file://{}", server.display());
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        let home = base.join(format!("home-{side}"));
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"1.98\"\n\n[rust-dependencies]\ntextkit = { path = \"textkit\" }\n",
                ),
                ("textkit/Cargo.toml", TEXTKIT_TOML),
                ("textkit/src/lib.rs", TEXTKIT_RS),
                ("src/main.dovy", "import rust \"textkit\"\n\nfun main() {\n    print(textkit.shout(\"hi\"))\n}\n"),
            ],
        );
        let exe = base.join(format!("app-{side}{EXE}"));
        let build = |home: &Path, more: &[&str], server: &str| {
            let _ = std::fs::remove_dir_all(app.join("target"));
            let mut args = vec!["build", ".", "-o", exe.to_str().unwrap()];
            args.extend(more);
            let mut c = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(&dovyc) };
            c.args(&args)
                .current_dir(&app)
                .env("NO_COLOR", "1")
                .env("DOVY_HOME", home)
                .env("RUSTUP_DIST_SERVER", server);
            if side == "dovy" {
                c.arg("--std").arg(root().join("src/std"));
                c.arg("--prelude").arg(root().join("src/compiler-rs/dovy_hir/src")).arg("--runtime").arg(&runtime);
            }
            c.output().unwrap()
        };
        let o = build(&home, &[], &url);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        assert_eq!(stderr(&o).matches("Downloading file://").count(), 3, "{side}: {}", stderr(&o));
        assert_eq!(stdout(&Command::new(&exe).output().unwrap()), "HI\n", "{side}");
        let lock = std::fs::read_to_string(app.join("dovy.lock")).unwrap();
        assert!(lock.contains("\"toolchain\"") && lock.contains("\"1.98.7\""), "{side}: {lock}");
        // One release, and neither its archives nor what it was made from.
        let kept: Vec<_> = std::fs::read_dir(home.join("cache/rust")).unwrap().flatten().collect();
        assert_eq!(kept.len(), 1, "{side}: {kept:?}");
        assert_eq!(std::fs::read_dir(home.join("cache/archives")).unwrap().count(), 0, "{side}");

        // From the cache, with no server.
        let o = build(&home, &["--offline"], "file:///nowhere");
        assert!(o.status.success(), "{side}: {}", stderr(&o));

        // Another machine: nothing is fetched offline, and the release has
        // to be the one the lock file names.
        let other = base.join(format!("other-{side}"));
        let offline = stderr(&build(&other, &["--offline"], &url));
        assert!(offline.contains("Rust 1.98.7 for ") && offline.contains("--offline"), "{side}: {offline}");
        let index = server.join("dist/channel-rust-1.98.7.toml");
        let good = std::fs::read_to_string(&index).unwrap();
        std::fs::write(&index, format!("{good}\n# changed\n")).unwrap();
        let changed = stderr(&build(&other, &[], &url));
        assert!(changed.contains("the index of Rust 1.98.7 has the SHA-256 "), "{side}: {changed}");
        std::fs::write(&index, &good).unwrap();

        // An archive that is not the one the index names is not installed.
        let cargo = std::fs::read_dir(server.join("dist"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| {
                p.to_string_lossy().ends_with(".tar.gz")
                    && p.file_name().unwrap().to_string_lossy().starts_with("cargo-")
            })
            .unwrap();
        let whole = std::fs::read(&cargo).unwrap();
        std::fs::write(&cargo, &whole[..whole.len() - 1]).unwrap();
        let cut = stderr(&build(&other, &[], &url));
        std::fs::write(&cargo, &whole).unwrap();
        assert!(cut.contains("but Rust's index says sha256:"), "{side}: {cut}");
        assert_eq!(std::fs::read_dir(other.join("cache/rust")).map_or(0, |d| d.count()), 0, "{side}");
        seen.push((lock, offline, changed, cut));
    }
    assert_eq!(seen[0], seen[1], "dovy, then dovyc");
}

/// The bill of materials (18.12) lists the crates whose code is in the
/// program, with their licences, and not those that only ran to build it.
#[test]
fn both_compilers_list_the_crates_a_program_holds() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    let toml = |name: &str, more: &str| {
        format!(
            "[package]\nname = \"{name}\"\nversion = \"0.2.0\"\nedition = \"2021\"\nlicense = \"MIT/Apache-2.0\"\n{more}"
        )
    };
    let mut seen = Vec::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\nkit = { path = \"kit\" }\n",
                ),
                (
                    "kit/Cargo.toml",
                    &toml(
                        "kit",
                        "\n[dependencies]\nwords = { path = \"../words\" }\nmarks = { path = \"../marks\" }\n\n[build-dependencies]\nmaker = { path = \"../maker\" }\n\n[target.'cfg(target_os = \"nto\")'.dependencies]\npanes = { path = \"../panes\" }\n",
                    ),
                ),
                ("kit/build.rs", "fn main() {\n    maker::make();\n}\n"),
                ("kit/src/lib.rs", "pub fn hello() -> String {\n    words::hello()\n}\n"),
                ("words/Cargo.toml", &toml("words", "")),
                ("words/src/lib.rs", "pub fn hello() -> String {\n    \"hello\".into()\n}\n"),
                ("marks/Cargo.toml", &toml("marks", "\n[lib]\nproc-macro = true\n")),
                ("marks/src/lib.rs", ""),
                ("maker/Cargo.toml", &toml("maker", "")),
                ("maker/src/lib.rs", "pub fn make() {}\n"),
                ("panes/Cargo.toml", &toml("panes", "")),
                ("panes/src/lib.rs", ""),
                ("src/main.dovy", "import rust \"kit\"\n\nfun main() {\n    print(kit.hello())\n}\n"),
            ],
        );
        let exe = base.join(format!("app-{side}{EXE}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "--sbom", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let bill = std::fs::read_to_string(format!("{}.sbom.json", exe.display())).unwrap();
        let bill: serde_json::Value = serde_json::from_str(&bill).unwrap();
        let crates: Vec<_> = bill["components"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|c| c["properties"].as_array().is_some_and(|p| p.iter().any(|p| p["value"] == "rust")))
            .cloned()
            .collect();
        let names: Vec<_> = crates.iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["kit", "words"], "{side}: {bill:#}");
        assert!(crates[0].to_string().contains("MIT OR Apache-2.0"), "{side}: {crates:?}");
        seen.push(crates);
    }
    assert_eq!(seen[0], seen[1], "dovy, then dovyc");
}

/// A program with Rust crates built for another machine, one of them with C
/// code. Run where `DOVY_TEST_CROSS` names a target this `dovy` carries the
/// runtime of (`linux-arm64-musl`, `windows-x64-gnu`), with its sysroot and
/// LLVM's tools. On Windows, a program for Windows is run too.
#[test]
fn both_compilers_build_rust_for_another_machine() {
    let Ok(target) = std::env::var("DOVY_TEST_CROSS") else {
        eprintln!("skipped: DOVY_TEST_CROSS names no target");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let windows = target.starts_with("windows");
    let mut runtime = PathBuf::new();
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\ntextkit = { path = \"textkit\" }\n",
                ),
                ("textkit/Cargo.toml", TEXTKIT_TOML),
                (
                    "textkit/build.rs",
                    r#"use std::{env, process::Command};

fn main() {
    let (out, target) = (env::var("OUT_DIR").unwrap(), env::var("TARGET").unwrap().replace('-', "_"));
    let run = |tool: String, flags: String, args: &[&str]| {
        let flags = env::var(flags).unwrap_or_default();
        let ok = Command::new(env::var(tool).unwrap()).args(flags.split_whitespace()).args(args).status().unwrap().success();
        assert!(ok);
    };
    run(format!("CC_{target}"), format!("CFLAGS_{target}"), &["-c", "twice.c", "-o", &format!("{out}/twice.o")]);
    run(format!("AR_{target}"), String::from("NONE"), &["crs", &format!("{out}/libtwice.a"), &format!("{out}/twice.o")]);
    println!("cargo:rustc-link-search=native={out}\ncargo:rustc-link-lib=static=twice");
}
"#,
                ),
                ("textkit/twice.c", "#include <string.h>\nint twice(int n) { return (int)strlen(\"ab\") * n; }\n"),
                (
                    "textkit/src/lib.rs",
                    "extern \"C\" {\n    fn twice(n: i32) -> i32;\n}\n\npub fn double(n: i32) -> i32 {\n    unsafe { twice(n) }\n}\n\npub fn small(n: i32) -> i32 {\n    if n > 9 { panic!(\"{n} is not small\") }\n    n\n}\n",
                ),
                (
                    "src/main.dovy",
                    "import rust \"textkit\"\n\nfun main() {\n    print(textkit.double(21))\n    print(textkit.small(9))\n    print(textkit.small(10))\n}\n",
                ),
            ],
        );
        for mode in ["dev", "release"] {
            let exe = base.join(format!("app-{side}-{mode}{}", if windows { ".exe" } else { "" }));
            let mut args = vec!["build", ".", "--target", &target, "-o", exe.to_str().unwrap()];
            args.extend((mode == "release").then_some("--release"));
            let o = compiler(side, &dovyc, &runtime, &app, &args);
            assert!(o.status.success(), "{side} {mode}: {}", stderr(&o));
            let magic = if windows { &b"MZ"[..] } else { b"\x7fELF" };
            assert!(std::fs::read(&exe).unwrap().starts_with(magic), "{side} {mode}");
            if windows && cfg!(windows) {
                let ran = Command::new(&exe).output().unwrap();
                assert_eq!(stdout(&ran), "42\n9\n", "{side} {mode}: {}", stderr(&ran));
                assert!(stderr(&ran).contains("Rust panic: 10 is not small"), "{side} {mode}: {}", stderr(&ran));
            }
        }
        runtime = app.join("target").join(&target).join("dev");
    }
}

/// A Rust function that cannot panic, loop or call is called with no bridge
/// around it, in both modes of a build; the others keep it.
#[test]
fn both_compilers_call_simple_rust_functions_directly() {
    if !have_cargo() {
        eprintln!("skipped: Cargo is not installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let base = paths::real(dir.path());
    let dovyc = dovyc(&base);
    let runtime = runtime_dir(&base);
    for side in ["rust", "dovy"] {
        let app = base.join(side);
        write_tree(
            &app,
            &[
                (
                    "dovy.toml",
                    "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[rust]\nversion = \"system\"\n\n[rust-dependencies]\nkit = { path = \"kit\" }\n",
                ),
                ("kit/Cargo.toml", "[package]\nname = \"kit\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"),
                ("kit/src/lib.rs", LEAF_KIT),
                ("src/main.dovy", LEAF_APP),
            ],
        );
        for (mode, more) in [("dev", &[][..]), ("release", &["--release"][..])] {
            let exe = base.join(format!("app-{side}-{mode}{EXE}"));
            let args = [&["build", ".", "-o", exe.to_str().unwrap()][..], more].concat();
            let o = compiler(side, &dovyc, &runtime, &app, &args);
            assert!(o.status.success(), "{side} {mode}: {}", stderr(&o));
            let ran = Command::new(&exe).env("NO_COLOR", "1").output().unwrap();
            assert_eq!(stdout(&ran), LEAF_SHOWN, "{side} {mode}: {}", stderr(&ran));
            let failed = stderr(&ran);
            assert!(failed.contains("-1 does not fit the Rust type usize"), "{side} {mode}: {failed}");
            let bound = std::fs::read_to_string(app.join("target/dev/rust/__rust_kit.dovy")).unwrap();
            // Each function, up to the next: whether it calls its leaf.
            for (name, leaf) in [
                ("mix", true),
                ("half", true),
                ("narrow", true),
                ("next", true),
                ("even", true),
                ("size", true),
                ("twice", true),
                ("ready", true),
                ("checked", false),
                ("total", false),
                ("shout", false),
            ] {
                let at = bound.find(&format!("pub fun {name}(")).unwrap_or_else(|| panic!("no `{name}`: {bound}"));
                let body = bound[at..].split("\n}\n").next().unwrap();
                assert_eq!(body.contains("dovyrs_leaf_"), leaf, "{side} {mode} {name}: {body}");
            }
        }
    }
}

const LEAF_KIT: &str = r#"
pub fn mix(a: i64, b: i64) -> i64 { (a ^ b).rotate_left(5).wrapping_mul(31) }
pub fn half(x: f64) -> f64 { x * 0.5 + 1.0 }
pub fn narrow(a: i8, b: u16, c: f32) -> i8 { a.wrapping_sub(b as i8).wrapping_add(c as i8) }
pub fn next(c: char) -> char { if c == 'z' { 'a' } else { 'é' } }
pub fn even(n: i64, not: bool) -> bool { (n % 2 == 0) != not }
pub fn size(s: &str) -> usize { s.len() }
pub fn twice(n: usize) -> usize { n.wrapping_mul(2) }
pub fn ready() {}
pub fn checked(n: i64) -> i64 { if n < 0 { panic!("negative") } n + 1 }
pub fn total(n: u64) -> u64 { let mut h = 1u64; for i in 0..n { h = (h ^ i).wrapping_mul(0x100000001b3); } h }
pub fn shout(s: &str) -> String { s.to_uppercase() }
"#;

const LEAF_APP: &str = r#"import rust "kit"

fun main() {
    print(kit.mix(6, -3))
    print(kit.half(5.0))
    print(kit.narrow(-100, 60000, 7.9))
    print(kit.next('z'))
    print(kit.next('b'))
    print(kit.even(4, false))
    print(kit.even(4, true))
    print(kit.size("héllo"))
    print(kit.size(""))
    print(kit.twice(21))
    kit.ready()
    print(kit.checked(1))
    print(kit.total(0))
    print(kit.shout("ok"))
    print(kit.twice(-1))
}
"#;

const LEAF_SHOWN: &str = "-3999\n3.5\n67\na\né\ntrue\nfalse\n6\n0\n42\n2\n1\nOK\n";
