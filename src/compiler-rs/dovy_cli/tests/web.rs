// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Builds for the page (`wasm32-web`, chapter 23.5): programs of the
//! conformance suite run in Node and compared with their recorded output,
//! exported functions called from JavaScript, and a Dovy-UI application
//! (30.7) used in a headless Chrome, in the page and from a server, in
//! Firefox, and on a Mac in a window of WebKit, the engine of Safari.
//! `tests/web/` holds the scripts.
//!
//! The target is tested when this `dovy` carries its runtime
//! (`DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown`) and `wasm-ld`, Node 22
//! or later, and for the application Chrome and Firefox are installed;
//! otherwise the test says what it skipped, or fails when
//! `DOVY_WEB_REQUIRED` is set, as in CI. The browsers are looked for in
//! their usual places, or named by `DOVY_CHROME` and `DOVY_FIREFOX`.
//! Firefox draws with a GPU only in a window: on Linux those runs want a
//! `DISPLAY` (Xvfb will do).

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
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
const WAIT: [&str; 26] = [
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
const PLAIN: [&str; 24] = [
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
    "json",
    "regex",
    "tensor_half",
    "c_enums",
    "sort_radix",
    "inject_fiber_main",
];

#[test]
fn conformance_programs_run_in_node() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("web-node");
    if !ready(&dir) {
        return;
    }
    let run = root().join("tests/conformance/run");
    let parks = parks();
    if !parks {
        skipped("programs that wait, as this Node has no JavaScript Promise Integration");
    }
    let mut wrong = Vec::new();
    let mut check = |name: &str, parks: bool| {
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
        if got != want || (!failed && o.status.code() != Some(status)) {
            wrong.push(format!("{name} (parks: {parks}): {:?}\n{got}{err}", o.status.code()));
        } else if o.status.success() && !err.ends_with("leaked 0\n") {
            wrong.push(format!("{name} (parks: {parks}) leaks: {err}"));
        }
    };
    for name in PLAIN {
        check(name, false);
    }
    if parks {
        WAIT.iter().for_each(|name| check(name, true));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n---\n"));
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

/// The browser that `variable` names, or the one at `mac`, or the first of
/// `names` on the PATH.
fn browser(variable: &str, mac: &str, names: &[&str]) -> Option<PathBuf> {
    if let Some(c) = std::env::var_os(variable) {
        return Some(c.into());
    }
    let mac = Path::new(mac);
    if mac.is_file() {
        return Some(mac.into());
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).flat_map(|d| names.iter().map(move |n| d.join(n))).find(|p| p.is_file())
}

fn chrome() -> Option<PathBuf> {
    let mac = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
    browser("DOVY_CHROME", mac, &["google-chrome", "chromium", "chromium-browser"])
}

fn firefox() -> Option<PathBuf> {
    browser("DOVY_FIREFOX", "/Applications/Firefox.app/Contents/MacOS/firefox", &["firefox"])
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
    let firefox = firefox();
    if firefox.is_none() {
        skipped("Firefox is not installed (DOVY_FIREFOX names it)");
    }
    let window = cfg!(target_os = "macos") || std::env::var_os("DISPLAY").is_some();
    let in_firefox: Vec<(String, &str, Output)> = firefox
        .iter()
        .flat_map(|f| {
            let page = dir.to_str().unwrap();
            let mut runs = vec![(page, "?renderer=cpu", "cpu"), (&*address, "?renderer=cpu", "cpu")];
            if window {
                runs.extend([(page, "", "webgpu"), (page, "?renderer=webgl", "webgl")]);
            } else {
                skipped("Firefox's GPU renderers, as there is no DISPLAY");
            }
            runs.into_iter().map(|(at, query, renderer)| {
                (format!("Firefox {at}{query}"), renderer, node("page.mjs", &[f.to_str().unwrap(), at, query], true))
            })
        })
        .collect();
    let _ = server.kill();
    let _ = server.wait();
    for (at, renderer, o) in in_firefox {
        let got = text(&o.stdout);
        eprintln!("{at}\n{got}");
        assert!(o.status.success(), "{at}: {got}{}", text(&o.stderr));
        for want in [&*format!("renderer {renderer}\n"), "title Hello", "used yes", "waited yes", "errors 0"] {
            assert!(got.contains(want), "{at}: no {want:?} in\n{got}");
        }
        assert!(renderer != "cpu" || got.contains(&pixels), "{at}: not the native frame ({pixels}):\n{got}");
    }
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
