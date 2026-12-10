# Getting started

This guide shows how to build the `dovy` tool from source, create a project, and build, run, check and debug a program. It describes what the compiler on `main` does **today**. Dovy is in Phase 1 of the [roadmap](../spec/roadmap.md#implementation-status), so many features of the [specification](../SPEC.md) are not compiled yet; section 7 lists what works and what is coming.

## 1. Build the tool

There are no prebuilt releases yet, so `dovy` is built from this repository.

**You need:**

- Rust 1.97 or newer (`rustup update stable`).
- The platform's linker, which `dovy` calls to produce executables:
  - **macOS**: the Xcode command line tools (`xcode-select --install`).
  - **Linux**: a C toolchain (`cc`), for example `sudo apt install build-essential`.
  - **Windows**: Visual Studio Build Tools with the "Desktop development with C++" workload (`link.exe`).

```bash
git clone https://github.com/nassimus26/dovy.git
cd dovy
cargo build                 # the tool is target/debug/dovy (dovy.exe on Windows)
```

Put it on your `PATH`, or call it by its path:

```bash
export PATH="$PWD/target/debug:$PATH"
dovy --version
```

`cargo build --release` gives a faster compiler in `target/release/dovy`. The programs it builds are the same either way.

This builds the language only. The repository's other modules, such as the database (Dovy-DB) and the user interface toolkit (Dovy-UI), are built only when you ask for them, with `./build.sh db ui`: see [Building by module](03-building-by-module.md).

## 2. Create a project

```bash
dovy new hello
cd hello
```

This creates:

```
hello/
├── dovy.toml          the manifest: name, version, edition
├── .gitignore         ignores target/
└── src/
    └── main.dovy      fun main() { print("Hello, Dovy") }
```

Every `.dovy` file in `src/` belongs to the package, and the program starts at `fun main` in `src/main.dovy`.

## 3. Build and run

| Command | What it does |
|---|---|
| `dovy run` | Builds the project and runs it |
| `dovy build` | Builds the project; the executable is `target/dev/<name>` |
| `dovy build -o out/app` | Writes the executable somewhere else |
| `dovy check` | Type-checks without generating code: the fastest feedback |

```bash
$ dovy run
Hello, Dovy
$ dovy build
Built /home/ada/hello/target/dev/hello
$ ./target/dev/hello
Hello, Dovy
```

A single file works without a project:

```bash
dovy run shapes.dovy        # builds into a temporary directory and runs it
dovy build shapes.dovy      # writes ./shapes (shapes.exe on Windows)
dovy check shapes.dovy
```

The executable is a native program with no virtual machine and nothing to install next to it.

### Errors and failures

A compile error points at the exact place and often says how to fix it:

```
error: cannot find `Circel`
  --> shapes.dovy:21:19
   |
21 |     let s = Circel(1.0)
   |             ^^^^^^
```

A bug found while the program runs, such as an index out of range, an integer overflow or a division by zero, stops the program with a stack trace and exit status 70:

```
failure: index out of range
  at main  shapes.dovy:31
```

## 4. Targets

`dovy build --target <name>` selects a target. The names are `macos-arm64`, `macos-x64`, `linux-x64`, `linux-arm64`, `windows-x64`, `windows-arm64`, `linux-x64-musl`, `linux-arm64-musl`, `wasm32-wasi` and `wasm32-web`.

**Today a build targets the machine it runs on.** All six native targets are built and tested in continuous integration, each on its own machine. Building for another target, cross-compilation and WebAssembly arrive later (Phase 1 to 4 of the roadmap), and asking for one now gives a clear error.

`--release` (the optimized LLVM build) arrives in Phase 2. Today every build is a dev build through Cranelift: fast to compile, unoptimized, and fully debuggable.

## 5. Debug

Dev builds carry full debug information: DWARF on macOS and Linux, a PDB on Windows. Every variable of the source is kept, so a debugger shows them all.

**From a terminal**, with gdb or lldb:

```bash
dovy build shapes.dovy
gdb ./shapes                # or: lldb ./shapes
(gdb) break shapes.dovy:24
(gdb) run
(gdb) info locals
total = 0
s = {variant = Circle, Circle = {radius = 1}}
(gdb) bt
```

On Windows, open the executable in Visual Studio or WinDbg; the PDB sits next to it.

**From an editor**: `dovy dap` speaks the Debug Adapter Protocol on standard input and output. It builds the program named in the `launch` request, then hands the session to LLVM's `lldb-dap`, which must be installed. It ships with LLVM's lldb, and with Xcode on macOS, and `DOVY_LLDB_DAP` points to it if it is not on the `PATH`. There is no Dovy editor extension yet, so configure your editor's generic DAP support to start `dovy dap` as the adapter, with a `launch` request such as:

```json
{
    "request": "launch",
    "program": "/home/ada/hello",
    "cwd": "/home/ada/hello"
}
```

`program` may be a project directory or a single `.dovy` file. Breakpoints, stepping, the call stack and variables work, and strings are shown as text.

## 6. A larger example

```kotlin dovy
enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

fun area(s: Shape): f64 = match s {
    Circle(r) -> 3.14159 * r * r
    Rect(w, h) -> w * h
}

value PortError(text: String) : Error {
    get message = text
}

fun parsePort(text: String): Result<Int> {
    if text == "8080" then return Ok(8080)
    Err(PortError("not a port: $text"))
}

fun main() {
    let shapes = [Shape.Circle(1.0), Shape.Rect(2.0, 3.0)]
    var total = 0.0
    for s in shapes {
        total += area(s)
    }
    print("total area: $total")

    let ages = ["ada": 36, "alan": 41]
    print("ada is ${ages["ada"] ?? 0}")
    print(parsePort("x").ok() ?? 80)
}
```

```
$ dovy run shapes.dovy
total area: 9.14159
ada is 36
80
```

More programs, each with its expected output, are in [`tests/conformance/run`](../tests/conformance/run): they are the most accurate list of what compiles today.

## 7. What works today, and what is coming

**Compiled today:**

- Primitives and their checks: integers of every width (overflow fails), floats (IEEE 754), `Bool`, `Char`, explicit conversions that fail when they would lose the value.
- Strings with interpolation, `byteCount` and `charCount()`.
- Functions with default and named arguments; `const`.
- `value` types, classes, properties, `init` blocks, static functions, `weak var`, visibility (private by default, `internal`, `pub`).
- `if`, `while`, `for` over ranges and lists, `match` with exhaustiveness checks.
- Enums with fields, nullable types and `??`, `?.`, generics, traits (static dispatch and `any Trait`), `Result` with `?`, `ok()`, `orElse` and `orFail`, the `Error` trait.
- `List`, `Map` and `Set`, with literals; reference counting and the cycle collector.
- Failures with stack traces, `catchFailure`; debug information and the debug adapter.
- Lambdas, closures and function types; the `List` operations that take lambdas (`map`, `filter`, `fold`, `reduce`, `find` and the others).
- Fibers on all cores: `async` and `await`, cancellation and `timeout`, channels and `select`, `shared class`, deadlock detection, and `readLine()` on an I/O thread.

**Not yet** (the compiler says "not compiled yet" at the exact place rather than miscompiling): patterns as lambda parameters, extension functions and properties and `extend`, class inheritance and delegation, tuples, `inout`, `lazy` and variadic parameters, `main` with arguments or a result, `lazy let`, `set` blocks and field guards, `use`, operator overloading, annotations and `@Derive`, `dovy test` and `dovy fmt`, imports between packages and dependencies, interop, release builds, cross-compilation and WebAssembly. The [implementation status](../spec/roadmap.md#implementation-status) tracks them step by step.

## Next

- [A tour of Dovy](../spec/00-tour.md): the whole language in fifteen minutes, including what is not compiled yet.
- [Working on Dovy](../CONTRIBUTING.md): the compiler's layout and conventions.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
