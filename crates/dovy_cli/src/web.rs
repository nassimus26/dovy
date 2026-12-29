// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a build for `wasm32-web` writes (chapter 23.5): the program as
//! `<name>.wasm`, `<name>.js` that loads and runs it, `<name>.d.ts` with
//! the types of what it exports, and `<name>.html`, a page that shows it.
//! For `wasm32-wasi` it is the program alone, a module that a host of WASI
//! preview 1 runs.

use std::path::Path;

use dovy_mir::Program;

/// Bytes of the linker's own stack, which `main` runs on in an engine
/// where fibers cannot park; elsewhere each fiber has its own.
const STACK: u32 = 1 << 20;

/// What the loader calls in the runtime.
const RUNTIME: [&str; 12] = [
    "main",
    "dovy_web_init",
    "dovy_web_fiber",
    "dovy_web_enter",
    "dovy_web_current",
    "dovy_web_leave",
    "dovy_web_begin",
    "dovy_web_run",
    "dovy_web_tick",
    "dovy_web_alloc",
    "dovy_web_free",
    "dovy_web_end",
];

/// The module from which Rust code compiled for `wasm-bindgen` imports.
const BINDGEN: &str = "__wbindgen_placeholder__";
const BINDGEN_USED: &str = "a Rust crate of this program calls JavaScript through `wasm-bindgen` (`js-sys`, `web-sys`), which Dovy's page does not have: call the page from Dovy (`import js`, the packages `browser` and `dom`) and give the crate what it needs, or turn off the feature of the crate that does this";

pub fn link(
    object: &Path,
    runtime: &Path,
    output: &Path,
    unit: &crate::project::Unit,
    program: &Program,
    release: bool,
    libs: &[String],
) -> Result<(), String> {
    let name = unit.name.as_str();
    let mut cmd = crate::toolchain::wasm_ld()?;
    // Nothing starts the module by itself; what the page does not define
    // is an import, and a call whose types differ from the function's is
    // an error here, where the engine would only stop at the call.
    cmd.args(["--no-entry", "--gc-sections", "--allow-undefined", "--fatal-warnings", "--stack-first"]);
    cmd.arg("-z").arg(format!("stack-size={STACK}"));
    cmd.arg("--export=__stack_pointer");
    cmd.args(RUNTIME.map(|f| format!("--export={f}")));
    cmd.args(exports(program).map(|f| format!("--export={f}")));
    if release {
        // The names of functions are for whoever reads a trace.
        cmd.args(["-O2", "--strip-all"]);
    }
    cmd.arg(object);
    if !libs.is_empty() {
        c_code(&mut cmd, runtime, libs)?;
    }
    cmd.arg(runtime).arg("-o").arg(output);
    run(cmd)?;
    let made = std::fs::read(output).map_err(|e| format!("cannot read {}: {e}", output.display()))?;
    if !libs.is_empty() && made.windows(BINDGEN.len()).any(|w| w == BINDGEN.as_bytes()) {
        let _ = std::fs::remove_file(output);
        return Err(BINDGEN_USED.into());
    }
    let file = output.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    if !unit.js.files.is_empty() {
        let to = output.with_file_name(format!("{file}.modules"));
        std::fs::create_dir_all(&to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
        for f in &unit.js.files {
            std::fs::copy(unit.js.dir.join(f), to.join(f)).map_err(|e| format!("cannot copy the module {f}: {e}"))?;
        }
    }
    write(&output.with_extension("js"), &loader(file, &unit.js.first))?;
    write(&output.with_extension("d.ts"), &declarations(program))?;
    write(&output.with_extension("html"), &page(name, file))
}

/// Bytes of the one stack of a program for WASI, on which its tasks run
/// too; the engine keeps the calls themselves elsewhere.
const WASI_STACK: u32 = 8 << 20;

/// The program for `wasm32-wasi`: `_start` runs it, and the functions it
/// exports can be called after that. What it declares with `@Foreign` and
/// the runtime does not have is an error here.
pub fn link_wasi(
    object: &Path,
    runtime: &Path,
    output: &Path,
    program: &Program,
    release: bool,
    libs: &[String],
    wit: &crate::witimport::Component,
) -> Result<(), String> {
    // Sockets are of WASI 0.2, whose programs are components.
    let net = program.functions.iter().any(|f| f.symbol.ends_with(NET));
    if !net && !wit.is_one() {
        return link_module(object, runtime, output, program, release, libs, None);
    }
    let mut exports: Vec<String> = COMPONENT.map(String::from).to_vec();
    if net {
        exports.push("dovy_component_net".into());
    }
    // The functions of preview 1 that it calls are only known once it is
    // linked: the runtime then gives those itself.
    let core = object.with_extension("core.wasm");
    let mut started = exports.clone();
    link_module(object, runtime, &core, program, release, libs, Some(&started))?;
    let made = std::fs::read(&core).map_err(|e| format!("cannot read {}: {e}", core.display()))?;
    let calls = preview1(&made).ok_or("the linker made a module that cannot be read")?;
    if !calls.is_empty() {
        started.extend(calls.iter().map(|f| format!("dovy_p1_{f}")));
        link_module(object, runtime, &core, program, release, libs, Some(&started))?;
    }
    crate::witimport::make(wit, &core, output)
}

/// How the symbol ends of the function of `net` that every use of a socket
/// calls.
const NET: &str = "3std3net6answer";

/// What the maker of components needs of a program.
const COMPONENT: [&str; 3] = ["wasi:cli/run@0.2.0#run", "cabi_realloc", "dovy_component_start"];

/// The functions that a linked program imports from WASI preview 1.
fn preview1(module: &[u8]) -> Option<Vec<String>> {
    fn number(b: &[u8], at: &mut usize) -> Option<usize> {
        let (mut v, mut shift) = (0, 0);
        loop {
            let c = *b.get(*at)?;
            *at += 1;
            v |= ((c & 127) as usize) << shift;
            shift += 7;
            if c < 128 {
                return Some(v);
            }
        }
    }
    let mut out = Vec::new();
    let mut at = 8;
    while at < module.len() {
        let id = module[at];
        at += 1;
        let end = number(module, &mut at)? + at;
        if id == 2 {
            for _ in 0..number(module, &mut at)? {
                let mut text = || {
                    let n = number(module, &mut at)?;
                    at += n;
                    module.get(at - n..at)
                };
                let (from, name) = (text()?, text()?);
                // A function; nothing else is imported.
                at += 1;
                number(module, &mut at)?;
                if from == b"wasi_snapshot_preview1" {
                    out.push(String::from_utf8_lossy(name).into_owned());
                }
            }
        }
        at = end;
    }
    Some(out)
}

/// Link the program as one module; `component` is what it exports to be
/// made a component, whose imports are looked at after.
fn link_module(
    object: &Path,
    runtime: &Path,
    output: &Path,
    program: &Program,
    release: bool,
    libs: &[String],
    component: Option<&[String]>,
) -> Result<(), String> {
    let mut cmd = crate::toolchain::wasm_ld()?;
    cmd.args(["--gc-sections", "--fatal-warnings", "--stack-first"]);
    match component {
        None => {
            cmd.arg("--export=_start");
        }
        Some(all) => {
            cmd.args(["--no-entry", "--allow-undefined"]).args(all.iter().map(|f| format!("--export={f}")));
        }
    }
    cmd.arg("-z").arg(format!("stack-size={WASI_STACK}"));
    cmd.args(exports(program).map(|f| format!("--export={f}")));
    if release {
        cmd.args(["-O2", "--strip-all"]);
    }
    // A program with tasks is rewritten, so that they can wait for each
    // other.
    let tasks = {
        let made = std::fs::read(object).map_err(|e| format!("cannot read {}: {e}", object.display()))?;
        made.windows(START.len()).any(|w| w == START.as_bytes())
    };
    if tasks {
        cmd.args(crate::turns::EXPORTS.map(|f| format!("--export={f}")));
    }
    cmd.arg(object);
    // C's library is there for what a program declares with `@Foreign`
    // too.
    let c = program.foreigns.iter().any(|f| !own(&f.symbol));
    if !libs.is_empty() || c && crate::toolchain::current()?.wasi_link().is_ok() {
        cmd.arg(at_end(object)?);
        c_code(&mut cmd, runtime, libs)?;
    }
    cmd.arg(runtime).arg("-o").arg(output);
    run(cmd)?;
    if tasks {
        let made = std::fs::read(output).map_err(|e| format!("cannot read {}: {e}", output.display()))?;
        std::fs::write(output, crate::turns::rewrite(&made)?)
            .map_err(|e| format!("cannot write {}: {e}", output.display()))?;
    }
    Ok(())
}

/// Whether the runtime has the function `symbol`, or an interface of
/// another component.
fn own(symbol: &str) -> bool {
    symbol.contains('#')
        || symbol.starts_with("dovy_")
        || ["malloc", "calloc", "realloc", "free", "memcpy", "memmove", "memset", "memcmp", "strlen"].contains(&symbol)
}

/// What starts a task, by its name in the program's object.
const START: &str = "dovy_rt_fiber_start";

/// `wasi_c.c`, compiled beside the program's `object`.
fn at_end(object: &Path) -> Result<std::path::PathBuf, String> {
    let (source, out) = (object.with_file_name("wasi_c.c"), object.with_file_name("wasi_c.o"));
    write(&source, include_str!("../../dovy_runtime_web/src/wasi_c.c"))?;
    let mut cc = std::process::Command::new(crate::cimport::clang());
    cc.args(crate::toolchain::current()?.target_flags()).args(["-c", "-O2"]).arg(&source).arg("-o").arg(&out);
    run(cc)?;
    Ok(out)
}

/// The C code the program uses, and C's library. The runtime comes first
/// for what both have, such as `malloc`, so that there is one of each.
fn c_code(cmd: &mut std::process::Command, runtime: &Path, libs: &[String]) -> Result<(), String> {
    let c = crate::toolchain::current()?.wasi_link()?;
    if crate::targets::web(crate::targets::current()) {
        // C's own start and what it still holds of its output, for the
        // loader. Naming the start keeps the linker from running it at
        // each call of an export.
        cmd.args(["--export=__wasm_call_ctors", "--export-if-defined=fflush"]);
    }
    cmd.args(libs.iter().filter(|l| !matches!(l.as_str(), "-lm" | "-lc" | "-lpthread" | "-ldl")));
    cmd.arg(runtime).args(c);
    Ok(())
}

/// Run the linker, or the C compiler for it.
fn run(mut cmd: std::process::Command) -> Result<(), String> {
    let shown = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("cannot run {}: {e}", cmd.get_program().display()))?;
    if !out.status.success() {
        return Err(format!("linking failed\n  command: {shown}\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

fn exports(program: &Program) -> impl Iterator<Item = &str> {
    program.exports.iter().map(|e| program.functions[e.func.0 as usize].symbol.as_str())
}

/// The loader's module, for the program in `<file>.wasm` beside it.
fn loader(file: &str, modules: &[String]) -> String {
    let modules: Vec<String> = modules.iter().map(|m| format!("\"{}\"", js_text(m))).collect();
    include_str!("../../dovy_runtime_web/src/loader.js")
        .replace("__DOVY_NAME__", &js_text(file))
        .replace("/* __DOVY_MODULES__ */", &modules.join(", "))
}

fn js_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The page: the program's place in it is `dovy-ui`, which a program with
/// no interface leaves empty.
fn page(title: &str, file: &str) -> String {
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    include_str!("../../dovy_runtime_web/src/page.html")
        .replace("__DOVY_TITLE__", &title)
        .replace("__DOVY_NAME__", &js_text(file))
}

/// `--prerender` (chapter 30.7): build the program at `path` for this
/// machine, let `uiweb.run` write its first frame in a window of `size`
/// (`DOVY_PRERENDER`), and put that in the page of `output`.
pub fn prerender(path: Option<&Path>, size: &str, scratch: &Path, output: &Path) -> Result<(), String> {
    let sides = size.split_once('x').and_then(|(w, h)| Some((w.parse::<u16>().ok()?, h.parse::<u16>().ok()?)));
    if sides.is_none_or(|(w, h)| w == 0 || h == 0) {
        return Err(format!("`--prerender={size}`: write the window's size as 1280x800"));
    }
    let dir = std::path::absolute(scratch.join("prerender")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let (exe, frame) = (dir.join(if cfg!(windows) { "program.exe" } else { "program" }), dir.join("frame.html"));
    let _ = std::fs::remove_file(&frame);
    let dovy = std::env::current_exe().map_err(|e| format!("cannot find dovy itself: {e}"))?;
    let mut build = std::process::Command::new(dovy);
    build.arg("build").arg("-o").arg(&exe).args(path);
    let built = build.status().map_err(|e| format!("cannot build the program for this machine: {e}"))?;
    if !built.success() {
        return Err("`--prerender` runs the program on this machine, where it does not build".into());
    }
    let mut program = std::process::Command::new(&exe)
        .env("DOVY_PRERENDER", &frame)
        .env("DOVY_PRERENDER_SIZE", size)
        .stdin(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    // It ends by itself, unless `main` has more to do after the page.
    let mut start = std::time::Instant::now();
    let mut seen = false;
    let ended = loop {
        if let Some(status) = program.try_wait().map_err(|e| e.to_string())? {
            break Some(status);
        }
        if !seen && frame.is_file() {
            (seen, start) = (true, std::time::Instant::now());
        }
        if start.elapsed().as_secs() >= if seen { 5 } else { 60 } {
            let _ = program.kill();
            let _ = program.wait();
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let written = std::fs::read_to_string(&frame).ok();
    let Some((title, inner)) =
        written.as_deref().filter(|_| ended.is_none_or(|s| s.success())).and_then(|t| t.split_once('\n'))
    else {
        return Err(match ended {
            Some(s) if !s.success() => format!("`--prerender`: the program failed on this machine ({s})"),
            _ => "`--prerender`: the program did not call `uiweb.run` on this machine, which writes the first frame"
                .into(),
        });
    };
    let html = output.with_extension("html");
    let page = std::fs::read_to_string(&html).map_err(|e| format!("cannot read {}: {e}", html.display()))?;
    write(&html, &with_first_frame(&page, title, inner))
}

/// `page` with the title and the first frame of the program in its place.
fn with_first_frame(page: &str, title: &str, inner: &str) -> String {
    let (before, rest) = page.split_once("<title>").unwrap_or((page, ""));
    let rest = rest.split_once("</title>").map_or(rest, |(_, r)| r);
    format!("{before}<title>{title}</title>{rest}").replacen(
        "<div id=\"dovy-ui\"></div>",
        &format!("<div id=\"dovy-ui\">{inner}</div>"),
        1,
    )
}

/// TypeScript declarations of the loader and of the program's `@Export`
/// functions, whose parameters are those of their C declarations: a
/// 64-bit integer is a `bigint`, a pointer an address in the memory.
fn declarations(program: &Program) -> String {
    let mut functions = String::new();
    for (name, p) in exports(program).zip(&program.prototypes) {
        // What the loader itself calls.
        if name.starts_with("dovy_") {
            continue;
        }
        let params: Vec<String> = p.params.iter().map(|(ty, n)| format!("{n}_: {}", ts_type(ty))).collect();
        functions.push_str(&format!("  {name}({}): {};\n", params.join(", "), ts_type(&p.ret)));
    }
    include_str!("../../dovy_runtime_web/src/loader.d.ts").replace("  // __DOVY_EXPORTS__\n", &functions)
}

/// The type JavaScript sees for the C type `ty`.
fn ts_type(ty: &str) -> &'static str {
    match ty {
        "void" => "void",
        "int64_t" | "uint64_t" | "long long" | "unsigned long long" => "bigint",
        _ => "number",
    }
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loader_names_the_program() {
        let l = loader("my-app", &[]);
        assert!(l.contains("const NAME = \"my-app\";"), "{}", &l[..200]);
        assert!(!l.contains("__DOVY_NAME__"));
        assert!(page("A < B & C", "my-app").contains("<title>A &lt; B &amp; C</title>"));
    }

    #[test]
    fn a_prerendered_page_holds_the_first_frame() {
        let p = with_first_frame(&page("app", "app"), "A &amp; B", "<img>");
        assert!(p.contains("<title>A &amp; B</title>"), "{p}");
        assert!(p.contains("<div id=\"dovy-ui\"><img></div>\n<script"), "{p}");
    }

    #[test]
    fn c_types_as_javascript_sees_them() {
        assert_eq!(ts_type("int64_t"), "bigint");
        assert_eq!(ts_type("const char *"), "number");
        assert_eq!(ts_type("double"), "number");
        assert_eq!(ts_type("void"), "void");
    }
}
