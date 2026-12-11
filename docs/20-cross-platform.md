# Native cross-platform: write it once, run everywhere

Dovy is a native cross-platform language: one codebase compiles to a native executable for each operating system and processor. There is no virtual machine, no interpreter and no runtime to install. Each build is real machine code in one file, and the same program behaves the same way on every platform.

## Targets

`dovy targets` lists the targets and what each still needs on your machine.

| Target | Platform | Status |
|---|---|---|
| `macos-arm64`, `macos-x64` | macOS on Apple silicon and Intel | ✅ Built and tested on every change |
| `linux-x64`, `linux-arm64` | Linux, linked against glibc | ✅ Built and tested on every change |
| `linux-x64-musl`, `linux-arm64-musl` | Linux, fully static | ✅ |
| `windows-x64`, `windows-arm64` | Windows, with MSVC | ✅ Built and tested on every change |
| `wasm32-wasi`, `wasm32-web` | WebAssembly for WASI runtimes and the browser | 🎯 Next |
| iOS, Android | Mobile, with Dovy-UI | 🎯 Planned |
| Embedded | Boards and small devices (`embedded` and `freestanding` profiles) | 🎯 Planned |

## Building for another platform

```text
dovy build --release                          # for this machine
dovy build --release --target linux-arm64     # for an arm64 Linux server
dovy build --release --target windows-x64     # for Windows
```

Cross-compiling needs the runtime of the target in your `dovy` and, for C libraries, the target's system files. `dovy targets` says what is missing and how to get it. A `dovy` built from source carries the runtime of the machine it was built on; build it with `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu` (and other targets) to carry theirs too.

## The same program everywhere

- **Numbers**: integers have fixed sizes and fail on overflow on every target, and floats follow IEEE 754 exactly, so results do not change with the processor.
- **Text and time**: strings are UTF-8 everywhere, and the time-zone database is built into the program instead of read from the system.
- **Files, sockets and threads**: the standard library hides each system's differences (paths, line endings, sockets on Windows) behind one API.
- **Dependencies**: C libraries, Python wheels and the Python interpreter itself are resolved and locked per target, so a cross-compiled program carries the right ones.
- **One interface**: Dovy-UI draws the same interface on desktop, web and mobile, natively on each, when it lands ([User interfaces](19-user-interfaces.md)).

## One file to ship

A build is one executable that starts in milliseconds. Release builds can also carry their bill of materials, and Python interop ships its interpreter and packages next to the program, so the machine that runs it needs nothing installed.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
