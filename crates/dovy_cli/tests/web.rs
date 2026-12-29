// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for the page (`wasm32-web`, chapter 23.5): programs of the
//! conformance suite run in Node and compared with their recorded output,
//! exported functions called from JavaScript, and a Dovy-UI application
//! (30.7) used in a headless Chrome, in the page and from a server, and
//! on a Mac in a window of WebKit, the engine of Safari. `tests/web/` holds the scripts.
//!
//! The target is tested when this `dovy` carries its runtime
//! (`DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown`) and `wasm-ld`, Node 22
//! or later, and for the application Chrome are installed; otherwise the
//! test says what it skipped, or fails when `DOVY_WEB_REQUIRED` is set, as
//! in CI. Chrome is looked for in its usual places, or named by
//! `DOVY_CHROME`.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

#[allow(dead_code)]
mod component;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn dovy(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dovy")).args(args).env("NO_COLOR", "1").output().expect("dovy runs")
}

/// Says what is not tested here, which is a failure where everything is
/// installed (`DOVY_WEB_REQUIRED`).
fn skipped(why: &str) {
    assert!(std::env::var_os("DOVY_WEB_REQUIRED").is_none(), "DOVY_WEB_REQUIRED is set, but: {why}");
    eprintln!("skipped: {why}");
}

/// Whether the target can be built and run here; says why not.
fn ready(dir: &Path) -> bool {
    std::fs::create_dir_all(dir).unwrap();
    let hello = dir.join("hello.dovy");
    std::fs::write(&hello, "fun main() {\n    print(\"hello\")\n}\n").unwrap();
    let out = dir.join("hello.wasm");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), hello.to_str().unwrap()]);
    if !o.status.success() {
        let why = text(&o.stderr);
        assert!(why.contains("carries the runtime for") || why.contains("needs LLVM's"), "{why}");
        skipped(&why);
        return false;
    }
    let node = Command::new("node").args(["-p", "process.versions.node.split('.')[0]"]).output();
    let version: u32 = node.ok().and_then(|o| text(&o.stdout).trim().parse().ok()).unwrap_or(0);
    if version < 22 {
        skipped("Node 22 or later is not installed");
        return false;
    }
    true
}

fn node(script: &str, args: &[&str], parks: bool) -> Output {
    let mut c = Command::new("node");
    c.arg(root().join("tests/web").join(script)).args(args);
    if !parks {
        c.env("NOPARK", "1");
    }
    c.output().expect("node runs")
}

/// Whether Node's engine can stop WebAssembly in the middle of a call.
fn parks() -> bool {
    let o = Command::new("node").args(["-p", "'Suspending' in WebAssembly"]).output().unwrap();
    text(&o.stdout).trim() == "true"
}

/// Programs of `tests/conformance/run`, one for each part of the runtime.
const WAIT: [&str; 27] = [
    "workers",
    "lazy_let",
    "test_clock",
    "fibers",
    "channels",
    "cancellation",
    "wait_cancel",
    "locked",
    "timeout_cancelled_from_outside",
    "task_failure",
    "task_turns",
    "task_drop_moves",
    "tasks_kept_done",
    "unawaited_failure",
    "deadlock",
    "par_map_race",
    "sync_concurrent_map_growth",
    "context_plain_values",
    "fiber_stacks",
    "root_scope_ends",
    "root_scope_ends_close",
    "root_scope_ends_events",
    "root_scope_ends_again",
    "root_scope_held",
    "shared_lock_turns",
    "lazy_scope_ends",
    // A task that computes without a pause lets the page end the program.
    "lazy_scope_ends_first",
];
const PLAIN: [&str; 26] = [
    "float_text",
    "append_parts",
    "string_append",
    "strings",
    "string_api",
    "string_builder",
    "sort_strings",
    "maps",
    "floats",
    "traits",
    "enums",
    "generics",
    "classes",
    "cycles",
    "cycles_made_by_close",
    "collections_weak_cache",
    "close_failure",
    "cast_failure",
    "stack_trace",
    "optimize",
    "json",
    "regex",
    "tensor_half",
    "c_enums",
    "sort_radix",
    "inject_fiber_main",
];

/// Cryptography (chapter 17.8), by AWS-LC compiled for WebAssembly.
const CRYPTO: [&str; 4] = ["crypto", "crypto_algorithms", "security_jwt", "security_passwords"];

/// C code: its functions and what it calls back, structs by value and in
/// memory, inline functions and C's library, which wasi-libc gives.
const C: [&str; 8] =
    ["c_inline", "c_narrow", "c_enums", "c_structs", "c_pointers", "c_variadic", "c_callbacks", "c_callback_lock"];

#[test]
fn conformance_programs_run_in_node() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-node");
    if !ready(&dir) {
        return;
    }
    let parks = parks();
    if !parks {
        skipped("programs that wait, as this Node has no JavaScript Promise Integration");
    }
    let mut wrong = Vec::new();
    for name in PLAIN {
        check(&dir, name, false, &mut wrong);
    }
    // Where `dovy` has no cryptography for a page, the program says so.
    let out = dir.join("crypto_algorithms.wasm");
    let source = root().join("tests/conformance/run/crypto_algorithms.dovy");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    if component::carries_crypto(&out, "wasm32-web") {
        CRYPTO.iter().for_each(|name| check(&dir, name, false, &mut wrong));
    }
    if parks {
        WAIT.iter().for_each(|name| check(&dir, name, true, &mut wrong));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

#[test]
fn c_code_runs_in_node() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-c");
    if !ready(&dir) || !parks() {
        return;
    }
    let source = root().join("tests/conformance/run/c_inline.dovy");
    let out = dir.join("c_inline.wasm");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
    let e = text(&o.stderr);
    if !o.status.success() && e.contains("needs wasi-libc") {
        skipped(&e);
        return;
    }
    let mut wrong = Vec::new();
    C.iter().for_each(|name| check(&dir, name, true, &mut wrong));
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
}

/// Build the program `name` of the conformance suite into `dir`, run it, and
/// add to `wrong` what is not as it is recorded.
fn check(dir: &Path, name: &str, parks: bool, wrong: &mut Vec<String>) {
    let run = root().join("tests/conformance/run");
    {
        let out = dir.join(format!("{name}.wasm"));
        let source = run.join(format!("{name}.dovy"));
        let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
        if !o.status.success() {
            wrong.push(format!("{name}: {}", text(&o.stderr)));
            return;
        }
        let status = std::fs::read_to_string(run.join(format!("{name}.status"))).ok();
        let status: i32 = status.map_or(0, |s| s.trim().parse().unwrap());
        let want = std::fs::read_to_string(run.join(format!("{name}.out"))).unwrap();
        let o = node("run.mjs", &[out.with_extension("js").to_str().unwrap()], parks);
        let (got, err) = (text(&o.stdout), text(&o.stderr));
        let failed = run.join(format!("{name}.fail")).exists();
        // A page can always wake a program, so none is in a deadlock.
        if failed && o.status.code() == Some(70) {
            // The message and the trace.
            let want = std::fs::read_to_string(run.join(format!("{name}.fail"))).unwrap();
            let err = err.replace(&format!("{}/", run.display()), "");
            if !err.starts_with(&want) {
                wrong.push(format!("{name} (parks: {parks}): not the trace\n{want}but\n{err}"));
            }
        }
        if got != want || (!failed && o.status.code() != Some(status)) {
            wrong.push(format!("{name} (parks: {parks}): {:?}\n{got}{err}", o.status.code()));
        } else if o.status.success() && !err.ends_with("leaked 0\n") {
            wrong.push(format!("{name} (parks: {parks}) leaks: {err}"));
        }
    }
}

/// The package `browser`: the page's values, promises, callbacks, events
/// and `fetch`.
#[test]
fn a_program_uses_the_page() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-browser");
    if !ready(&dir) || !parks() {
        return;
    }
    let out = dir.join("browser.wasm");
    let source = root().join("tests/web/browser.dovy");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = node("browser.mjs", &[out.with_extension("js").to_str().unwrap()], true);
    let want = std::fs::read_to_string(root().join("tests/web/browser.out")).unwrap();
    assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
}

/// `import js` of files, with TypeScript declarations and without.
#[test]
fn a_program_imports_modules() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-import-js");
    if !ready(&dir) || !parks() {
        return;
    }
    let out = dir.join("import_js.wasm");
    let source = root().join("tests/web/import_js.dovy");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = node("run.mjs", &[out.with_extension("js").to_str().unwrap()], true);
    let want = std::fs::read_to_string(root().join("tests/web/import_js.out")).unwrap();
    assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
}

/// The package `workers`: a page's tasks go on beside it, and a
/// cancellation stops a computation. In Node, then in Chrome.
#[test]
fn a_program_works_on_other_threads() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-workers");
    if !ready(&dir) || !parks() {
        return;
    }
    let out = dir.join("workers.wasm");
    let source = root().join("tests/web/workers.dovy");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let program = out.with_extension("js");
    let want = std::fs::read_to_string(root().join("tests/web/workers.out")).unwrap();
    let o = node("run.mjs", &[program.to_str().unwrap()], true);
    assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
    let Some(chrome) = chrome() else {
        skipped("Chrome is not installed (DOVY_CHROME names it)");
        return;
    };
    let o = node("chrome.mjs", &[chrome.to_str().unwrap(), program.to_str().unwrap()], true);
    assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
}

/// The package `dom` in Chrome: elements, events, a canvas, storage.
#[test]
fn a_program_uses_the_typed_page() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-dom");
    if !ready(&dir) {
        return;
    }
    let out = dir.join("dom.wasm");
    let source = root().join("tests/web/dom.dovy");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let Some(chrome) = chrome() else {
        skipped("Chrome is not installed (DOVY_CHROME names it)");
        return;
    };
    let o = node("chrome.mjs", &[chrome.to_str().unwrap(), out.with_extension("js").to_str().unwrap()], true);
    let want = std::fs::read_to_string(root().join("tests/web/dom.out")).unwrap();
    assert_eq!(text(&o.stdout), want, "{}", text(&o.stderr));
}

/// A package of npm's, here a folder of the project's, so that nothing is
/// fetched: added, locked, bound, loaded and removed.
#[test]
fn a_project_uses_a_package_of_npm() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-npm");
    if !ready(&dir) || !parks() {
        return;
    }
    if !Command::new(if cfg!(windows) { "npm.cmd" } else { "npm" })
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        skipped("npm does not run");
        return;
    }
    let project = dir.join("project");
    let _ = std::fs::remove_dir_all(&project);
    for (path, of) in [
        ("dovy.toml", "[package]\nname = \"boxes\"\nversion = \"0.1.0\"\nedition = \"2026\"\n"),
        (
            "src/main.dovy",
            "import js \"@acme/box\" as box\n\nfun main() {\n    let b = box.Box.new(2.0, box.Style(\"red\"))\n    print(\"${b.area} ${b.style.color} ${box.mode}\")\n}\n",
        ),
        (
            "npm/box/package.json",
            r#"{ "name": "@acme/box", "version": "1.2.3", "license": "MIT", "type": "module", "exports": { ".": { "types": "./types/index.d.ts", "import": "./index.js" } } }"#,
        ),
        (
            "npm/box/index.js",
            "import { square } from \"./square.js\";\nexport const mode = process.env.NODE_ENV;\nexport class Box {\n  constructor(side, style) { this.side = side; this.style = style; }\n  get area() { return square(this.side); }\n}\n",
        ),
        ("npm/box/square.js", "export const square = (n) => n * n;\n"),
        (
            "npm/box/types/index.d.ts",
            "export declare const mode: string;\nexport interface Style { color: string; width?: number }\nexport declare class Box {\n  constructor(side: number, style: Style);\n  side: number;\n  readonly style: Style;\n  get area(): number;\n}\n",
        ),
    ] {
        let at = project.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, of).unwrap();
    }
    let here = |args: &[&str]| {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dovy"));
        let o = c.args(args).current_dir(&project).env("NO_COLOR", "1").output().expect("dovy runs");
        assert!(o.status.success(), "{args:?}: {}", text(&o.stderr));
        text(&o.stderr)
    };
    let said = here(&["add", "--js", "--path", "npm/box"]);
    assert_eq!(said, "Added js @acme/box npm/box\n  use  import js \"@acme/box\"\n");
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    assert!(lock.contains("kind     = \"npm\"\nname     = \"@acme/box\""), "{lock}");
    here(&["build", "--target", "wasm32-web", "--release", "-o", "out/boxes.wasm"]);
    let o = node("run.mjs", &[project.join("out/boxes.js").to_str().unwrap()], true);
    assert_eq!(text(&o.stdout), "4 red production\n", "{}", text(&o.stderr));
    assert_eq!(here(&["remove", "--js", "@acme/box"]), "Removed js @acme/box\n");
    let lock = std::fs::read_to_string(project.join("dovy.lock")).unwrap();
    assert!(!lock.contains("npm"), "{lock}");
}

#[test]
fn a_page_calls_exports() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-exports");
    if !ready(&dir) {
        return;
    }
    if !parks() {
        skipped("this Node has no JavaScript Promise Integration");
        return;
    }
    let out = dir.join("exports.wasm");
    let source = root().join("tests/web/exports.dovy");
    let o = dovy(&["build", "--target", "wasm32-web", "-o", out.to_str().unwrap(), source.to_str().unwrap()]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let o = node("exports.mjs", &[out.with_extension("js").to_str().unwrap()], true);
    let got = text(&o.stdout);
    assert_eq!(
        got.lines().take(4).collect::<Vec<_>>(),
        ["ready", "[ 68, 13, 42n ] [ 5, 60 ]", "hello, Zoé", "leaked 0"],
        "{got}{}",
        text(&o.stderr)
    );
    assert!(got.contains("failure: integer overflow\n"), "{got}");
    assert!(got.ends_with("DovyExit 70\nDovyExit 70\n"), "{got}");
    let types = std::fs::read_to_string(out.with_extension("d.ts")).unwrap();
    assert!(types.contains("  add(a_: bigint, b_: bigint): bigint;\n"), "{types}");
    assert!(types.contains("  nap(ms_: number): number;\n"), "{types}");
}

fn chrome() -> Option<PathBuf> {
    if let Some(c) = std::env::var_os("DOVY_CHROME") {
        return Some(c.into());
    }
    let mac = Path::new("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
    if mac.is_file() {
        return Some(mac.into());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|d| ["google-chrome", "chromium", "chromium-browser"].map(|n| d.join(n)))
        .find(|p| p.is_file())
}

/// The window of WebKit that `page.mjs` drives, built in `dir`: the engine
/// of Safari, on a Mac with Xcode or its command line tools.
fn webkit(dir: &Path) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let out = dir.join("webkit");
    let source = root().join("tests/web/webkit.swift");
    let o = Command::new("swiftc").arg("-o").arg(&out).arg(source).output().ok()?;
    assert!(o.status.success(), "{}", text(&o.stderr));
    Some(out)
}

/// The application is built as a release, which fails when it is over its
/// budget of 1.5 MB compressed, and used in the page.
#[test]
fn an_application_runs_in_the_page() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-app");
    if !ready(&dir) {
        return;
    }
    let app = root().join("tests/web/app");
    let app = app.to_str().unwrap();
    let out = dir.join("webapp.wasm");
    let args = ["build", "--release", "--size-report", "--prerender=800x600", "--target", "wasm32-web", "-o"];
    let o = dovy(&[&args[..], &[out.to_str().unwrap(), app]].concat());
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    // Before any script runs the page has its title, picture and texts.
    let html = std::fs::read_to_string(out.with_extension("html")).unwrap();
    for want in
        ["<title>Hello</title>", "<img class=\"dovy-prerendered\"", ">Dovy-UI in the page</h2>", ">Click</button>"]
    {
        assert!(html.contains(want), "no {want:?} in the page:\n{}", &html[html.len() - 2000..]);
    }
    eprint!("{}", text(&o.stdout));
    let Some(chrome) = chrome() else {
        skipped("Chrome is not installed (DOVY_CHROME names it)");
        return;
    };
    let native = dir.join("native");
    let o = dovy(&["build", "-o", native.to_str().unwrap(), app]);
    assert!(o.status.success(), "{}", text(&o.stderr));
    let mut native = Command::new(native);
    let o = native.output().unwrap();
    assert!(o.status.success(), "{}", text(&o.stderr));
    let pixels = format!("pixels {}", text(&o.stdout).trim());
    // The same page over a WebSocket, from the program on a server.
    let mut server = native.env("SERVE", "1").stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    std::io::BufReader::new(server.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let address = line.trim().rsplit(' ').next().unwrap().to_string();
    let runs = [(dir.to_str().unwrap(), "?renderer=cpu"), (dir.to_str().unwrap(), ""), (&address, "?renderer=cpu")];
    let seen: Vec<Output> = runs
        .iter()
        .chain(&[(dir.to_str().unwrap(), "?renderer=cpu&nopark"), (dir.to_str().unwrap(), "?renderer=webgl")])
        .map(|(at, query)| node("page.mjs", &[chrome.to_str().unwrap(), at, query], true))
        .collect();
    let _ = server.kill();
    let _ = server.wait();
    for (query, o) in
        ["?renderer=cpu", "", "?renderer=cpu (server)", "?renderer=cpu&nopark", "?renderer=webgl"].iter().zip(seen)
    {
        let got = text(&o.stdout);
        eprintln!("{query}\n{got}");
        assert!(o.status.success(), "{query}: {got}{}", text(&o.stderr));
        for want in [
            "title Hello",
            "dom h2::Dovy-UI in the page,",
            "input::Name,div:switch:Dark,button::Click,button::Wait,",
            "used yes",
            "errors 0",
        ] {
            assert!(got.contains(want), "{query}: no {want:?} in\n{got}");
        }
        if query.contains("cpu") {
            assert!(got.contains(&pixels), "the canvas is not the native frame ({pixels}):\n{got}");
        }
        // A Mac's Chrome draws with WebGL 2 whether or not it has a window.
        if query.contains("webgl") && cfg!(target_os = "macos") {
            assert!(got.contains("renderer webgl"), "{got}");
        }
        assert_eq!(got.contains("waited yes"), !query.contains("nopark"), "{got}");
    }
    let Some(webkit) = webkit(&dir) else {
        eprintln!("skipped: WebKit is tested on a Mac with Xcode");
        return;
    };
    for (query, renderer) in [("?renderer=cpu", "cpu"), ("?renderer=webgl", "webgl"), ("", "webgpu")] {
        let o = node("page.mjs", &[webkit.to_str().unwrap(), dir.to_str().unwrap(), query], true);
        let got = text(&o.stdout);
        eprintln!("WebKit {query}\n{got}");
        assert!(o.status.success(), "WebKit {query}: {got}{}", text(&o.stderr));
        for want in [&*format!("renderer {renderer}\n"), "title Hello", "used yes", "errors 0"] {
            assert!(got.contains(want), "WebKit {query}: no {want:?} in\n{got}");
        }
    }
}
