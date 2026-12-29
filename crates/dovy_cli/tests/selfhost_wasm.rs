// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! WebAssembly by the compiler written in Dovy (`dovyc build --target
//! wasm32-wasi` and `wasm32-web`, chapter 23.5): programs of the
//! conformance suite run by Node and compared with their recorded output,
//! and the files beside a page's program the same as `dovy` writes.
//!
//! The test runs when this `dovy` carries the two runtimes
//! (`DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown,wasm32-wasip2`) and
//! `wasm-ld` and Node 24 or later are installed; `DOVY_WEB_REQUIRED`, as
//! in CI, makes it fail instead of being skipped.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod component;

const PROGRAMS: [&str; 9] =
    ["strings", "maps", "floats", "traits", "json", "fibers", "task_turns", "channels", "fs_files"];

/// With C code, which needs wasi-libc.
const C: [&str; 4] = ["c_structs", "c_pointers", "c_variadic", "c_callbacks"];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn dovy(args: &[&str], source: &Path, out: &Path) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
    c.arg("build").args(args).arg("-o").arg(out).arg(source).env("NO_COLOR", "1").output().expect("dovy runs")
}

#[test]
fn dovyc_builds_webassembly_as_dovy_does() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("selfhost-wasm");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("dovy")).unwrap();
    std::fs::create_dir_all(dir.join("dovyc")).unwrap();
    let source = dir.join("page.dovy");
    std::fs::write(
        &source,
        "@Export(\"twice\")\nfun twice(n: Int): Int = n * 2\n\nconst OS: String = Target.os()\nfun main() {\n    print(\"hello from $OS\")\n}\n",
    )
    .unwrap();
    // Each target's runtime, where the build of `dovy` leaves it.
    let mut runtimes = Vec::new();
    for target in ["wasm32-web", "wasm32-wasi"] {
        let o = dovy(&["--target", target], &source, &dir.join("dovy/page.wasm"));
        let e = text(&o.stderr);
        if !o.status.success() && (e.contains("carries the runtime for") || e.contains("needs LLVM's")) {
            assert!(std::env::var_os("DOVY_WEB_REQUIRED").is_none(), "{e}");
            eprintln!("skipped: {e}");
            return;
        }
        assert!(o.status.success(), "{e}");
        runtimes.push(dir.join("dovy/.dovy-build").join(target));
    }
    let exe = dir.join("dovyc.exe");
    let o = dovy(&[], &root().join("compiler"), &exe);
    assert!(o.status.success(), "the compiler written in Dovy does not build:\n{}", text(&o.stderr));
    let dovyc = |target: usize, more: &[&str], source: &Path, out: &Path| {
        let o = Command::new(&exe)
            .args(["build", "--target", ["wasm32-web", "wasm32-wasi"][target]])
            .args(more)
            .arg("-o")
            .arg(out)
            .arg(source)
            .env("NO_COLOR", "1")
            .env("DOVY_STD", root().join("std"))
            .env("DOVY_PRELUDE", root().join("crates/dovy_hir/src"))
            .env("DOVY_RUNTIME_DIR", &runtimes[target])
            .output()
            .expect("dovyc runs");
        assert!(o.status.success(), "{}: {}{}", source.display(), text(&o.stdout), text(&o.stderr));
    };
    // The page: the same files beside the program, which runs in Node.
    dovyc(0, &[], &source, &dir.join("dovyc/page.wasm"));
    for ending in ["js", "d.ts", "html"] {
        let read = |by: &str| std::fs::read_to_string(dir.join(by).join(format!("page.{ending}"))).unwrap();
        assert_eq!(read("dovyc"), read("dovy"), "{ending}");
    }
    let script = "const { start } = await import(process.argv[1]); const p = await start(); \
                  console.log(String(await p.call('twice', 21n)));";
    let o = Command::new("node")
        .args(["--input-type=module", "-e", script])
        .arg(dir.join("dovyc/page.js"))
        .output()
        .expect("node runs");
    assert_eq!(text(&o.stdout), "hello from web\n42\n", "{}", text(&o.stderr));

    // `import js`: the same bindings, modules and loader; and workers.
    for name in ["import_js", "workers"] {
        dovyc(0, &[], &root().join(format!("tests/web/{name}.dovy")), &dir.join(format!("dovyc/{name}.wasm")));
    }
    let o = Command::new("node")
        .args(["--input-type=module", "-e", "process.exit(typeof WebAssembly.Suspending === 'function' ? 0 : 1)"])
        .status()
        .expect("node runs");
    if o.success() {
        for name in ["import_js", "workers"] {
            let o = Command::new("node")
                .arg(root().join("tests/web/run.mjs"))
                .arg(dir.join(format!("dovyc/{name}.js")))
                .output()
                .expect("node runs");
            let want = std::fs::read_to_string(root().join(format!("tests/web/{name}.out"))).unwrap();
            assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
        }
    }

    let suite = root().join("tests/conformance/run");
    let mut wrong = Vec::new();
    let o = dovy(&["--target", "wasm32-wasi"], &suite.join("c_inline.dovy"), &dir.join("dovy/c_inline.wasm"));
    let c = o.status.success();
    if !c {
        assert!(std::env::var_os("DOVY_WEB_REQUIRED").is_none(), "{}", text(&o.stderr));
        eprintln!("skipped: programs with C code: {}", text(&o.stderr));
    }
    // With cryptography: each target's other runtime, and TLS.
    let source = suite.join("security_jwt.dovy");
    let mut crypto = true;
    for (i, target) in ["wasm32-web", "wasm32-wasi"].iter().enumerate() {
        let made = dir.join("dovy/security_jwt.wasm");
        let o = dovy(&["--target", target], &source, &made);
        assert!(o.status.success(), "{}", text(&o.stderr));
        crypto &= component::carries_crypto(&made, target);
        dovyc(i, &[], &source, &dir.join(format!("dovyc/security_jwt{i}.wasm")));
    }
    if crypto {
        component::secured(&dir.join("dovyc/security_jwt1.wasm"), &suite.join("security_jwt.out"));
        let o = Command::new("node")
            .arg(root().join("tests/web/run.mjs"))
            .arg(dir.join("dovyc/security_jwt0.js"))
            .output()
            .expect("node runs");
        let want = std::fs::read_to_string(suite.join("security_jwt.out")).unwrap();
        assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
    }
    for (i, name) in PROGRAMS.iter().chain(C.iter().filter(|_| c)).enumerate() {
        let out = dir.join(format!("dovyc/{name}.wasm"));
        dovyc(1, if i % 2 == 0 { &[] } else { &["--release"] }, &suite.join(format!("{name}.dovy")), &out);
        let o = Command::new("node")
            .arg("--no-warnings")
            .arg(root().join("tests/web/wasi.mjs"))
            .arg(&out)
            .current_dir(&dir)
            .env("DOVY_CHECK_LEAKS", "1")
            .env("TMPDIR", "/tmp")
            .output()
            .expect("node runs");
        let want = std::fs::read_to_string(suite.join(format!("{name}.out"))).unwrap();
        if text(&o.stdout) != want || !o.status.success() {
            wrong.push(format!("{name}: {:?}\n{}{}", o.status.code(), text(&o.stdout), text(&o.stderr)));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
    component::check(&dir.join("component"), &|source, out| dovyc(1, &[], source, out));
}
