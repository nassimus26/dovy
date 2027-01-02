# Getting started

This guide shows how to install the `dovy` tool, or build it from source, create a project, and build, run, test and debug a program. It describes what the compiler on `main` does **today**; the [implementation status](../spec/roadmap.md#implementation-status) tracks the rest of the [specification](../SPEC.md). To learn the language itself, follow the [tutorials](../tutorials/README.md).

## 1. Install the tool

**From a package manager.** The current release is [0.5.7](https://github.com/nassimus26/dovy/releases/latest); releases are 0.x versions, built from a tag of this repository:

| System | Command |
|---|---|
| macOS (Homebrew) | `brew install nassimus26/dovy/dovy` |
| macOS, Linux (script) | `curl -fsSL https://dovy.cc/install.sh \| sh` |
| Debian, Ubuntu (apt) | `curl -fsSL https://dovy.cc/apt.sh \| sudo sh` then `sudo apt install dovy` |
| Fedora, RHEL (dnf) | `sudo curl -fsSLo /etc/yum.repos.d/dovy.repo https://nassimus26.github.io/dovy-packages/rpm/dovy.repo` then `sudo dnf install dovy` |
| Windows (PowerShell) | `irm https://dovy.cc/install.ps1 \| iex` |
| Windows (Scoop) | `scoop bucket add dovy https://github.com/nassimus26/dovy-packages` then `scoop install dovy` |
| Windows (winget) | `winget install NassimMoualek.Dovy` (can be older than the latest release: Microsoft reviews each version) |
| macOS, Linux (Nix) | `nix profile install github:nassimus26/dovy-packages` |
| Containers | `docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run` (also `dovy:alpine`, `dovy-db`, `dovy-cache`, `dovy-broker`, on ghcr.io, quay.io and docker.io) |

Homebrew also works on Linux. What each way supports, and direct downloads, are on the [download page](24-tools-and-plugins.md#install-the-dovy-command). `dovy` carries the standard library and the runtime; it needs the platform's linker, below, to produce executables. A release lags `main`; to follow `main`, build from source.

**From source:**

**You need:**

- Rust 1.97 or newer (`rustup update stable`), when building from source.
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

Dovy is native cross-platform: write it once, run everywhere. The same project builds a native executable for each target ([cross-platform guide](20-cross-platform.md)). `dovy targets` lists the targets and whether this `dovy` can build for each. A `dovy` built from source carries the runtime of the machine it was built on; to cross-compile, build it with the other targets' runtimes, for example `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu cargo build`. All six native targets are built and tested in continuous integration.

| Build | Command | What you get |
|---|---|---|
| Dev | `dovy build` | Cranelift: fast to compile, unoptimized, fully debuggable |
| Release | `dovy build --release` | LLVM: optimized, with `--cpu`, `--pgo` and `--explain` for performance work |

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

**From an editor**: `dovy dap` speaks the Debug Adapter Protocol on standard input and output. It builds the program named in the `launch` request, then hands the session to LLVM's `lldb-dap`, which must be installed. It ships with LLVM's lldb, and with Xcode on macOS, and `DOVY_LLDB_DAP` points to it if it is not on the `PATH`. The Dovy extensions for VS Code and IntelliJ start it for you. In another editor, configure its generic DAP support to start `dovy dap` as the adapter, with a `launch` request such as:

```json
{
    "request": "launch",
    "program": "/home/ada/hello",
    "cwd": "/home/ada/hello"
}
```

With `"test": "NAME"` beside `program`, the adapter builds the tests of that project and debugs the test of that name, without its time limit; `"test": ""` debugs all of them, one after the other. The adapter offers one exception filter, `failures`, on by default: the program stops in the function that fails (`fail`, `require`, `assert`, an index out of range, an overflow), also where the failure is caught later. An `Err` that `main` returns is an ordinary value, and does not stop it.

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

## 7. Test and format

```bash
dovy test                   # runs test blocks, *_test.dovy files and tests/
dovy test --coverage        # also writes lcov.info
dovy fmt                    # formats every file in the one style
```

## 8. Dependencies

Dependencies come from the package registry, from Git repositories with semver tags, or from a local path, and are pinned in `dovy.lock`:

```bash
dovy search driver          # finds packages in the registry
dovy add postgres           # writes postgres = "0.1" into dovy.toml
dovy add github.com/acme/orm@0.9
dovy tree
```

The registry's packages are listed on [its search page](https://nassimus26.github.io/dovy-index/). The standard library (`json`, `http`, `metrics`, `image` and the rest) comes with Dovy and needs no dependency.

See the [dependencies tutorial](../tutorials/10-dependencies.md) and the [dovy command reference](06-the-dovy-command.md).

## Next

- [Language guide](08-language-guide.md): the whole language on one page.
- [Tutorials](../tutorials/README.md): fifteen short lessons, from the first program to concurrency, AI and calling Go.
- [The dovy command](06-the-dovy-command.md): every command and the `dovy.toml` manifest.
- [A tour of Dovy](../spec/00-tour.md): the whole language in fifteen minutes.
- [Working on Dovy](../CONTRIBUTING.md): the compiler's layout and conventions.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
