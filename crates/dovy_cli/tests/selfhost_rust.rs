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
//! --rust` and `dovy remove --rust`. `dovy` (crates/dovy_cli/src/
//! rustbridge.rs) and `dovyc` (compiler/src/driver/rustbridge.dovy) must
//! print the same and write the same files. Skipped where Cargo is not
//! installed.

#![cfg(any(target_os = "linux", target_os = "macos"))]

mod paths;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn have_cargo() -> bool {
    Command::new("cargo").arg("-V").output().is_ok_and(|o| o.status.success())
        && (cfg!(target_os = "macos")
            || Command::new("objcopy").arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// `compiler/` built with this compiler, once per run.
fn dovyc(dir: &Path) -> PathBuf {
    static BUILDING: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    let mut built = BUILDING.lock().unwrap_or_else(|e| e.into_inner());
    if built.is_none() {
        let keep = std::env::temp_dir().join(format!("dovyc-rust-{}", std::process::id()));
        std::fs::create_dir_all(&keep).unwrap();
        let exe = keep.join("dovyc");
        let out = Command::new(env!("CARGO_BIN_EXE_dovy"))
            .env("DOVY_VERIFY_MIR", "0")
            .current_dir(root())
            .arg("build")
            .arg(root().join("compiler"))
            .arg("-o")
            .arg(&exe)
            .output()
            .expect("runs dovy");
        assert!(out.status.success(), "the compiler written in Dovy does not build:\n{}", stderr(&out));
        *built = Some(exe);
    }
    let exe = dir.join("dovyc");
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
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// `dovy ARGS` or `dovyc ARGS` in `dir`, offline: the crates here are
/// local.
fn compiler(side: &str, dovyc: &Path, runtime: &Path, dir: &Path, args: &[&str]) -> Output {
    let mut c = if side == "rust" { Command::new(env!("CARGO_BIN_EXE_dovy")) } else { Command::new(dovyc) };
    c.args(args).current_dir(dir).env("NO_COLOR", "1");
    if side == "dovy" && args.first() == Some(&"build") {
        c.arg("--std")
            .arg(root().join("std"))
            .arg("--prelude")
            .arg(root().join("crates/dovy_hir/src"))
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
        let exe = base.join(format!("app-{side}"));
        let o = compiler(side, &dovyc, &runtime, &app, &["build", ".", "-o", exe.to_str().unwrap()]);
        assert!(o.status.success(), "{side}: {}", stderr(&o));
        let ran = Command::new(&exe).output().unwrap();
        assert_eq!(stdout(&ran), EXPECTED, "{side}: {}", stderr(&ran));
        // The panic fails the fiber, with where it happened.
        assert!(!ran.status.success(), "{side}");
        let err = stderr(&ran);
        assert!(err.contains("Rust panic: 12 is not a digit"), "{side}: {err}");
        assert!(err.contains("crates/textkit/src/lib.rs:"), "{side}: {err}");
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
        let object = app.join("target/dev/rust/dovyrs.o");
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
            let exe = base.join(format!("app-{side}-{mode}"));
            let mut args = vec!["build", ".", "-o", exe.to_str().unwrap()];
            if mode == "release" {
                args.push("--release");
            }
            let o = compiler(side, &dovyc, &runtime, &app, &args);
            assert!(o.status.success(), "{side} {mode}: {}", stderr(&o));
            let ran = Command::new(&exe).output().unwrap();
            assert!(ran.status.success(), "{side} {mode}: {}", stderr(&ran));
            assert_eq!(stdout(&ran), include_str!("rustkit/expected.txt"), "{side} {mode}: {}", stderr(&ran));
        }
        seen.push(std::fs::read_to_string(app.join("target/dev/rust/__rust_kit.dovy")).unwrap());
    }
    assert_eq!(seen[0], seen[1], "the bindings of dovy, then dovyc");
    let unbound = seen[0].split("// Not bound yet:\n").nth(1).unwrap_or("");
    for line in [
        "// - `Place`: the trait `Place`, which needs `Sealed`\n",
        "// - `By_By_Utc.by_ref`: `By` inside itself, again and again\n",
        "// - `largest`: a generic function: name the types it is used with in [rust-instances] (its `T`)\n",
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
            stdout(&bound),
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
