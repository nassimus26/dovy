// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for Android (chapter 23.2, `android-arm64` and `android-x64`):
//! a program and a C library linked by the NDK's clang against its
//! sysroot, as ELF files for Bionic (`/system/bin/linker64`, 16 KiB
//! pages), `@When(os = "android")` taken; and the Dovy-UI shell's whole
//! JNI path (products/ui/shell-android/host-check.sh) in a real JVM on the host.
//!
//! The Android builds are tested only when this `dovy` carries the Android
//! runtimes (built with `DOVY_RUNTIME_TARGETS=aarch64-linux-android,
//! x86_64-linux-android`) and an NDK is found (`DOVY_ANDROID_NDK`,
//! `ANDROID_NDK_HOME`, the SDK's `ndk` folder); the host check needs a JDK
//! and `cc`. Otherwise each test says what it skipped. The programs run
//! when `adb` sees a device or an emulator of the same architecture.

#![cfg(any(all(target_os = "linux", target_arch = "x86_64"), target_os = "macos"))]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn text(o: &[u8]) -> String {
    String::from_utf8_lossy(o).into_owned()
}

fn dovy(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("dovy runs")
}

fn have(program: &str, arg: &str) -> bool {
    Command::new(program).arg(arg).output().is_ok_and(|o| o.status.success())
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

// Why a build for Android could not be tried here, if it could not.
fn unavailable(o: &Output) -> Option<String> {
    let err = text(&o.stderr);
    (!o.status.success() && (err.contains("carries the runtime") || err.contains("needs the Android NDK")))
        .then(|| err.trim().to_string())
}

// The ELF header's machine (e_machine at 18) and the file's bytes.
fn elf(path: &Path) -> (u16, Vec<u8>) {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    assert_eq!(&bytes[..4], b"\x7fELF", "{} is not an ELF file", path.display());
    (u16::from_le_bytes([bytes[18], bytes[19]]), bytes)
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}

// The ABI `adb` reports, when a device or an emulator is there.
fn device_abi() -> Option<String> {
    let o = Command::new("adb").args(["shell", "getprop", "ro.product.cpu.abi"]).output().ok()?;
    o.status.success().then(|| text(&o.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

// Strings, lists and tasks: what needs the runtime's memory pool, whose
// chunks must not come from Android's `malloc` (tagged addresses on arm64).
const MAIN: &str = "import sync\n\n@When(os = \"android\")\nfun place(): String = \"android\"\n\n@When(os != \"android\")\nfun place(): String = \"elsewhere\"\n\nfun main() {\n    let words = [\"a\", \"b\", \"c\"].map { \"$it from ${place()}\" }\n    let scope = TaskScope()\n    let n = sync.Counter()\n    for i in 0..<100 {\n        scope.spawn {\n            sleep(1ms)\n            n.add(i)\n        }\n    }\n    scope.join()\n    print(\"hello from ${place()}, ${words.count} words, ${n.sum()}\")\n}\n";

#[test]
fn programs_and_c_libraries_build_for_android() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("dovy.toml"), "[package]\nname = \"hi\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.dovy"), MAIN).unwrap();
    let lib = root.join("lib");
    std::fs::create_dir_all(lib.join("src")).unwrap();
    std::fs::write(lib.join("dovy.toml"), "[package]\nname = \"mathlib\"\n\n[lib]\ntype = \"c\"\n").unwrap();
    std::fs::write(lib.join("src/lib.dovy"), "@Export\nfun add(a: Int, b: Int): Int = a + b\n").unwrap();
    for (target, machine, abi) in [("android-x64", 0x3e_u16, "x86_64"), ("android-arm64", 0xb7, "arm64-v8a")] {
        let built = dovy(root, &["build", "--target", target]);
        if let Some(why) = unavailable(&built) {
            eprintln!("skipped {target}: {why}");
            continue;
        }
        assert!(built.status.success(), "{target}: {}", text(&built.stderr));
        let exe = root.join("target").join(target).join("dev/hi");
        let (m, bytes) = elf(&exe);
        assert_eq!(m, machine, "{target}: wrong machine");
        assert!(contains(&bytes, b"/system/bin/linker64"), "{target}: not linked for Bionic");
        let built = dovy(&lib, &["build", "--target", target]);
        assert!(built.status.success(), "{target}: {}", text(&built.stderr));
        let so = lib.join("target").join(target).join("dev/libmathlib.so");
        let (m, bytes) = elf(&so);
        assert_eq!(m, machine, "{target}: wrong machine for the library");
        assert!(contains(&bytes, b"mathlib_add"), "{target}: the library exports no mathlib_add");
        // The release build beside the dev one, where `apk.sh` takes it.
        let built = dovy(&lib, &["build", "--release", "--target", target]);
        assert!(built.status.success(), "{target}: {}", text(&built.stderr));
        let release = lib.join("target").join(target).join("release/libmathlib.so");
        assert!(release.is_file(), "{target}: no {}:\n{}", release.display(), text(&built.stderr));
        if device_abi().as_deref() == Some(abi) {
            let to = "/data/local/tmp/dovy-hi";
            assert!(Command::new("adb").arg("push").arg(&exe).arg(to).output().unwrap().status.success());
            let run = Command::new("adb").args(["shell", &format!("chmod 755 {to} && {to}")]).output().unwrap();
            assert_eq!(
                text(&run.stdout).trim(),
                "hello from android, 3 words, 4950",
                "{target}: {}",
                text(&run.stderr)
            );
        } else {
            eprintln!("not run on {target}: adb sees no {abi} device or emulator");
        }
    }
}

/// The hello-android app for both ABIs: a library exporting the shell's
/// entry points and the app's `dovy_android_main`.
#[test]
fn the_android_example_builds_for_both_abis() {
    let app = repo().join("products/ui/examples/hello-android");
    for (target, machine) in [("android-x64", 0x3e_u16), ("android-arm64", 0xb7)] {
        let built = dovy(&app, &["build", "--target", target]);
        if let Some(why) = unavailable(&built) {
            eprintln!("skipped {target}: {why}");
            continue;
        }
        assert!(built.status.success(), "{target}: {}", text(&built.stderr));
        let (m, bytes) = elf(&app.join("target").join(target).join("dev/libmain.so"));
        assert_eq!(m, machine);
        for sym in
            ["dovy_android_main", "dovy_shell_start", "dovy_shell_surface", "dovy_shell_ime", "dovy_shell_a11yNodes"]
        {
            assert!(contains(&bytes, sym.as_bytes()), "{target}: libmain.so has no {sym}");
        }
    }
}

/// The shell's Java side, its JNI glue and the Dovy shell together, in a
/// JVM on the host against a stand-in libandroid: touches, the input
/// method, TalkBack, keys, the surface lost and given again, the CPU
/// fallback, then the example's own check.
#[cfg(target_os = "linux")]
#[test]
fn the_android_shell_runs_in_a_jvm_on_the_host() {
    if !have("javac", "-version") || !have("java", "-version") || !have("cc", "--version") {
        eprintln!("skipped: the host check needs javac, java and cc");
        return;
    }
    let script = repo().join("products/ui/shell-android/host-check.sh");
    let o = Command::new("sh").arg(&script).arg(env!("CARGO_BIN_EXE_dovy")).output().expect("host-check.sh runs");
    let out = text(&o.stdout);
    assert!(o.status.success(), "host-check.sh failed:\n{out}\n{}", text(&o.stderr));
    assert!(out.contains("done 0"), "{out}");
    assert!(out.contains("dovy-ui-test: passed"), "{out}");
}

/// Every Java class of the shell compiles against Android's framework
/// classes: the SDK's android.jar named by `DOVY_ANDROID_JAR`, or the
/// android-all jar `java-check.sh` keeps in `~/.cache/dovy` once it has
/// fetched it (about 200 MB, so the test never fetches it itself).
#[test]
fn the_android_shell_compiles_against_the_framework() {
    if !have("javac", "-version") {
        eprintln!("skipped: no javac");
        return;
    }
    let named = std::env::var("DOVY_ANDROID_JAR").ok().filter(|j| !j.is_empty());
    let home = std::env::var("HOME").unwrap_or_default();
    let cached = Path::new(&home).join(".cache/dovy/android-all-16-robolectric-13921718-2.jar");
    if named.is_none() && !cached.is_file() {
        eprintln!(
            "skipped: no android.jar (set DOVY_ANDROID_JAR, or run products/ui/shell-android/java-check.sh once)"
        );
        return;
    }
    let script = repo().join("products/ui/shell-android/java-check.sh");
    let mut cmd = Command::new("sh");
    cmd.arg(&script);
    if let Some(j) = &named {
        cmd.arg(j);
    }
    let o = cmd.output().expect("java-check.sh runs");
    let out = text(&o.stdout);
    assert!(o.status.success(), "java-check.sh failed:\n{out}\n{}", text(&o.stderr));
    assert!(out.contains("the shell's classes compile against"), "{out}");
}

/// The shell uses Android's public API only: what it names of the
/// framework is in the public API 16 stubs or in api-since-17.txt, and a
/// class that calls a hidden API, or names one in a string, is refused.
#[test]
fn the_android_shell_uses_public_api_only() {
    if !have("javac", "-version") {
        eprintln!("skipped: no javac");
        return;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let cache = Path::new(&home).join(".cache/dovy");
    if !cache.join("android-all-16-robolectric-13921718-2.jar").is_file()
        || !cache.join("android-4.1.1.4.jar").is_file()
    {
        eprintln!("skipped: no Android jars (run products/ui/shell-android/public-api-check.sh once)");
        return;
    }
    let script = repo().join("products/ui/shell-android/public-api-check.sh");
    let o = Command::new("sh").arg(&script).output().expect("public-api-check.sh runs");
    let out = text(&o.stdout);
    assert!(o.status.success(), "public-api-check.sh failed:\n{out}\n{}", text(&o.stderr));
    assert!(out.contains("classes use Android's public API only"), "{out}");

    let dir = tempfile::tempdir().unwrap();
    let src = dir.path().join("x/Bad.java");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    std::fs::write(
        &src,
        "package x;\npublic class Bad {\n    public static Object go(android.view.View v) throws Exception {\n        v.setAlpha(0.5f);\n        Class.forName(\"android.app.ActivityThread\");\n        return android.app.ActivityThread.currentApplication();\n    }\n}\n",
    )
    .unwrap();
    let classes = dir.path().join("classes");
    let all = cache.join("android-all-16-robolectric-13921718-2.jar");
    let c =
        Command::new("javac").args(["-nowarn", "-cp"]).arg(&all).arg("-d").arg(&classes).arg(&src).output().unwrap();
    assert!(c.status.success(), "{}", text(&c.stderr));
    let o = Command::new("sh").arg(&script).arg(&classes).output().unwrap();
    let out = text(&o.stdout);
    assert!(!o.status.success(), "a hidden API passed:\n{out}");
    assert!(out.contains("x/Bad uses android/app/ActivityThread#currentApplication"), "{out}");
    assert!(out.contains("names the framework class android.app.ActivityThread in a string"), "{out}");
    assert!(!out.contains("setAlpha"), "{out}");
}

/// The shell's Java classes under Robolectric (products/ui/shell-android/robolectric):
/// DovyActivity's lifecycle and DovyInputConnection, with a stand-in for
/// the JNI glue.
#[test]
fn the_android_shell_runs_under_robolectric() {
    if !have("gradle", "--version") {
        eprintln!("skipped: no gradle");
        return;
    }
    let home = std::env::var("HOME").unwrap_or_default();
    if !Path::new(&home).join(".cache/dovy/android-all-16-robolectric-13921718-2.jar").is_file() {
        eprintln!("skipped: no android-all jar (run products/ui/shell-android/java-check.sh once)");
        return;
    }
    let dir = repo().join("products/ui/shell-android/robolectric");
    let o =
        Command::new("gradle").args(["--no-daemon", "-q", "-p"]).arg(&dir).arg("test").output().expect("gradle runs");
    assert!(o.status.success(), "the Robolectric tests failed:\n{}\n{}", text(&o.stdout), text(&o.stderr));
    let report = std::fs::read_to_string(dir.join("build/test-results/test/TEST-cc.dovy.ui.ShellTest.xml")).unwrap();
    assert!(report.contains("failures=\"0\"") && report.contains("errors=\"0\""), "{report}");
    assert!(!report.contains("tests=\"0\""), "{report}");
}
