// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

//! What a build for `wasm32-web` writes (chapter 23.5): the program as
//! `<name>.wasm`, `<name>.js` that loads and runs it, `<name>.d.ts` with
//! the types of what it exports, and `<name>.html`, a page that shows it.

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

pub fn link(
    object: &Path,
    runtime: &Path,
    output: &Path,
    name: &str,
    program: &Program,
    release: bool,
) -> Result<(), String> {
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
    cmd.arg(object).arg(runtime).arg("-o").arg(output);
    let shown = format!("{cmd:?}");
    let out = cmd.output().map_err(|e| format!("cannot run the WebAssembly linker: {e}"))?;
    if !out.status.success() {
        return Err(format!("linking failed\n  command: {shown}\n{}", String::from_utf8_lossy(&out.stderr)));
    }
    let file = output.file_stem().and_then(|s| s.to_str()).unwrap_or(name);
    write(&output.with_extension("js"), &loader(file))?;
    write(&output.with_extension("d.ts"), &declarations(program))?;
    write(&output.with_extension("html"), &page(name, file))
}

fn exports(program: &Program) -> impl Iterator<Item = &str> {
    program.exports.iter().map(|e| program.functions[e.func.0 as usize].symbol.as_str())
}

/// The loader's module, for the program in `<file>.wasm` beside it.
fn loader(file: &str) -> String {
    include_str!("../../dovy_runtime_web/src/loader.js").replace("__DOVY_NAME__", &js_text(file))
}

fn js_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The page: the program's place in it is `dovy-ui`, which a program with
/// no interface leaves empty.
fn page(title: &str, file: &str) -> String {
    let title = title.replace('&', "&amp;").replace('<', "&lt;");
    let file = js_text(file);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>{title}</title>\n\
         <style>html,body{{margin:0;height:100%}}#dovy-ui{{width:100vw;height:100vh;font:16px sans-serif}}</style>\n\
         </head>\n<body>\n<div id=\"dovy-ui\"></div>\n<script type=\"module\">\n\
         import {{ start }} from \"./{file}.js\";\nglobalThis.dovyProgram = await start();\n</script>\n</body>\n</html>\n"
    )
}

/// TypeScript declarations of the loader and of the program's `@Export`
/// functions, whose parameters are those of their C declarations: a
/// 64-bit integer is a `bigint`, a pointer an address in the memory.
fn declarations(program: &Program) -> String {
    let mut out = String::from(
        "// Written by `dovy build --target wasm32-web`.\n\n\
         /** The functions the program exports (`@Export`). */\nexport interface Exports {\n",
    );
    for (name, p) in exports(program).zip(&program.prototypes) {
        let params: Vec<String> = p.params.iter().map(|(ty, n)| format!("{n}_: {}", ts_type(ty))).collect();
        out.push_str(&format!("  {name}({}): {};\n", params.join(", "), ts_type(&p.ret)));
    }
    out.push_str(
        "}\n\n\
         export interface Options {\n  \
           source?: string | URL | Response | BufferSource | WebAssembly.Module;\n  \
           imports?: Record<string, Function> | ((program: Program) => Record<string, Function>);\n  \
           write?: (fd: 1 | 2, line: string) => void;\n  parks?: boolean;\n}\n\n\
         export interface Program {\n  \
           status: number | null;\n  readonly parks: boolean;\n  readonly memory: Uint8Array;\n  \
           onexit?: (status: number) => void;\n  \
           /** Call an exported function, which may wait. */\n  \
           call<K extends keyof Exports>(name: K, ...args: Parameters<Exports[K]>): Promise<ReturnType<Exports[K]>>;\n  \
           /** Call one with a text, which it gets as a C string. */\n  \
           callText(name: keyof Exports, text: string): Promise<unknown>;\n  \
           /** The text at an address, which ends in a zero byte. */\n  text(at: number): string;\n}\n\n\
         export class DovyExit extends Error {\n  status: number;\n}\n\n\
         export function load(options?: Options): Promise<Program>;\n\
         export function start(options?: Options): Promise<Program>;\n",
    );
    out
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
        let l = loader("my-app");
        assert!(l.contains("const NAME = \"my-app\";"), "{}", &l[..200]);
        assert!(!l.contains("__DOVY_NAME__"));
        assert!(page("A < B & C", "my-app").contains("<title>A &lt; B &amp; C</title>"));
    }

    #[test]
    fn c_types_as_javascript_sees_them() {
        assert_eq!(ts_type("int64_t"), "bigint");
        assert_eq!(ts_type("const char *"), "number");
        assert_eq!(ts_type("double"), "number");
        assert_eq!(ts_type("void"), "void");
    }
}
