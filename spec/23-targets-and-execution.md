# 23. Targets and execution model

[Back to the index](../SPEC.md)

Compiling directly to native code with no bytecode, for every supported operating system, and compiling to WebAssembly, are **Locked** requirements. The designs below are **Locked** as well.

## 23.1 Execution model: no virtual machine

Dovy is compiled ahead of time to machine code, like Rust, Go, Swift and C++. *(Locked)*

| | Virtual-machine languages | Dovy |
|---|---|---|
| What ships | Bytecode plus a virtual machine | One executable of machine code |
| Start | Load, verify, interpret, then JIT | Run at once |
| Peak speed reached | After warm-up | From the first instruction |
| Memory overhead | Virtual machine, metadata, JIT code cache, heap headroom | A runtime library of a few hundred kilobytes |
| Garbage collection | Tracing collector with pauses | Reference counting, no pauses |
| Needs installed on the machine | A virtual machine of the right version | Nothing |

- **There is no bytecode and no interpreter in a shipped program.** The compiler's internal representations (HIR, MIR) never leave the build.
- **There is a runtime library, not a virtual machine.** It is linked into the executable and provides the allocator, reference counting, the cycle collector, the fiber scheduler and I/O. It does not load, verify or compile code. Go and Swift work the same way.
- **There is no just-in-time compiler in a shipped program.** Optimization happens at build time.

### What a virtual machine would give, and how Dovy answers

| Virtual-machine capability | Dovy's answer |
|---|---|
| The JIT optimizes using what the program actually does | Profile-guided optimization: `dovy build --release --pgo profile.data` feeds a recorded run back into the compiler. Whole-program optimization replaces speculative inlining |
| One artefact runs on every platform | Cross-compilation to every target from any machine (23.4), and WebAssembly as the portable format (23.5) |
| Loading classes at run time, plugins | Dynamic libraries with a C interface, or WebAssembly plugins run in a sandbox |
| Runtime reflection | Compile-time reflection ([chapter 13](13-annotations-and-comptime.md)) |
| Hot code replacement | In dev builds, through `dovy run --watch` |
| Heap dumps, thread dumps, live management | The diagnostics endpoint, fiber dumps and profilers of [chapter 20](20-debugging.md) |

What is given up: a long-running program cannot re-optimize itself when its workload changes, and code cannot be generated and run inside a deployed program. For services, command-line tools and numeric code, the trade is strongly in favour of ahead-of-time compilation, and it is the source of the startup and memory figures the migration demo depends on.

### Where compilation at run time does appear

Three places, none of them in a normal shipped program:

1. **Developer tools.** `dovy repl` and hot reload use Cranelift as a JIT. They are part of the `dovy` tool, not of your binary.
2. **The compiler itself** interprets compile-time code ([chapter 13](13-annotations-and-comptime.md)).
3. **The optional Java bridge.** A project that imports a Java library starts a JVM inside its process ([chapter 15](15-interop.md#155-java)). This exists only to ease migration, the migration report lists every use, and a project without `import java` contains none of it.

## 23.2 Native targets

Native builds for every major operating system, and the WebAssembly build, are required. *(Locked)* No release ships unless all of tier 1 builds and passes the full test suite.

| Tier | Meaning | Targets |
|---|---|---|
| 1 | Required. Built and tested on every change | `macos-arm64`, `macos-x64`, `linux-x64`, `linux-arm64`, `windows-x64`, `windows-arm64`, `wasm32-wasi`, `wasm32-web` |
| 2 | Built on every change, tested before each release | `linux-x64-musl`, `linux-arm64-musl` |
| 3 | Builds; maintained by the community | `linux-riscv64`, `freebsd-x64`, `ios-arm64`, `android-arm64` |

- **Linux** binaries are fully static with musl, or link glibc dynamically for compatibility with native libraries. A static binary runs in an empty container image.
- **macOS and Windows** binaries link only the system libraries.
- **iOS and Android** are library targets: Dovy code is built as a native library with a generated Swift or Kotlin interface, so application logic can be shared with a mobile app.
- **Object formats**: Mach-O, ELF and PE/COFF, with DWARF or PDB debug information.

## 23.3 Kinds of output

| Output | Command | Use |
|---|---|---|
| Executable | `dovy build` | Applications, services, tools |
| Static or dynamic library with a C header | `[lib] type = "c"` | Calling Dovy from C, C++, Rust, Swift, Go |
| Python extension module | `[lib] type = "python"` | Speeding up part of a Python program |
| WebAssembly module or component | `--target wasm32-wasi`, `--target wasm32-web` | Browsers, edge platforms, plugins |
| Container image | `dovy build --image` | A minimal image holding the static binary |

## 23.4 Cross-compilation

```
dovy build --release --target linux-arm64
dovy build --release --target windows-x64
dovy build --release --target wasm32-web
dovy build --release --target all            # every target listed in dovy.toml
```

- Any host builds for any target. The `dovy` tool bundles a linker and the prebuilt runtime for each target, so no separate toolchain or SDK has to be installed for the common cases.
- A target that links C libraries needs those libraries built for it. `[c-dependencies]` can name a per-target location.
- Target-specific code uses `@When(os = ..., arch = ...)` ([chapter 12](12-modules-and-packages.md#127-features-and-conditional-compilation)).
- `--cpu` selects the instruction-set baseline. `--cpu native` uses everything the build machine has. Functions marked `@MultiVersion` are compiled for several instruction sets and chosen at startup, so one binary uses AVX-512 or SVE where present.

Builds are reproducible: the same sources, lock file and compiler version produce the same bytes.

## 23.5 WebAssembly

WebAssembly is a first-class target, not a port. *(Locked)* No language feature may depend on something WebAssembly cannot express; this is checked from Phase 1, before the target itself is built.

### Two targets

| Target | Runs in | System access |
|---|---|---|
| `wasm32-wasi` | Server-side runtimes, edge platforms, plugin hosts | Files, sockets, clocks and HTTP through WASI |
| `wasm32-web` | Browsers | The DOM, `fetch`, WebSocket, storage and workers through JavaScript |

### How Dovy maps to WebAssembly

| Aspect | Design |
|---|---|
| Code generation | LLVM's WebAssembly backend. Cranelift does not emit WebAssembly, so dev builds for this target also use LLVM, without optimization |
| Memory | Linear memory with Dovy's own allocator and reference counting. Value types stay flat. The WebAssembly garbage-collection extension is not used |
| Integers | `Int` remains 64-bit. Pointers and `c.Size` are 32-bit |
| Fibers | Where the engine provides stack switching, the runtime uses it. Elsewhere the compiler transforms the functions that can park into state machines; it finds them by whole-program analysis, so the other functions pay nothing ([Q22](open-questions.md)) |
| Parallelism | One thread by default: fibers interleave but do not run in parallel. With the threads extension, carrier threads map to workers |
| Blocking calls | `fetch`, timers and other asynchronous host APIs park the fiber, so Dovy code stays in direct style with no callbacks and no `await` on promises |
| Failures | Unwind with the exception-handling extension where available, otherwise by explicit return paths |
| Size | The runtime is linked selectively: a program that starts no fibers carries no scheduler. Unused code and unused standard-library modules are removed |
| Debugging | DWARF inside the module, plus source maps, so browser developer tools and server-side runtimes show Dovy source |

### In the browser

```dovy
import web.{document, fetch}

@Export
pub fun showUser(id: Int) {
    let user = fetch("/api/users/$id")?.json<User>() ?? return
    document.query("#name")?.text = user.name
}
```

- `dovy build --target wasm32-web` produces the `.wasm` file, a JavaScript loader and TypeScript declarations for every `@Export`.
- The `web` package provides typed bindings to browser APIs, generated from their interface definitions.
- `import js "./chart.js" as chart` imports a JavaScript module; its values are `dyn` unless TypeScript declarations are present.
- Strings, lists and values cross the boundary by copy; large numeric buffers are shared as typed-array views.

This lets a team write validation, models and business rules once and run them on the server natively and in the browser.

### On the server and at the edge

- `wasm32-wasi` output is a WebAssembly component. Its `pub` API is described in the standard interface language, so it can be called from any language that runs components.
- `import wit "wasi:http/proxy"` imports an interface, which is how a Dovy component plugs into an edge platform's request handler.
- The standard library's `http`, `fs`, `net`, `time` and `log` modules work unchanged on WASI where the host grants the capability.

### Hosting WebAssembly from Dovy

The `wasm` module runs WebAssembly components inside a native Dovy program, sandboxed, with explicit grants for memory, time and host functions. It is the supported way to load code at run time: plugins, user-supplied rules and extensions, written in Dovy or any other language.

### What is not available on WebAssembly

| Feature | Status |
|---|---|
| `Thread`, core affinity, priorities | Not available |
| C libraries | Only those compiled to WebAssembly and linked statically |
| Python and Java bridges | Not available |
| Raw sockets in the browser | Not available; use `fetch` and WebSocket |
| File system in the browser | Only through the browser's storage APIs |
| `unsafe` pointer arithmetic | Works, inside the module's own memory |

Code that uses these is marked with `@When`, and the compiler reports a use that the selected target cannot support.

## 23.6 Build modes per target

| Target | Dev build | Release build |
|---|---|---|
| Native, tiers 1 and 2 | Cranelift | LLVM |
| Native, tier 3 | LLVM without optimization | LLVM |
| WebAssembly | LLVM without optimization | LLVM, then a size and speed pass over the module |

Release options: whole-program optimization (on by default), `--pgo`, `--opt size` for the smallest output, `--strip` to remove symbols, and `debug = true` to keep debug information in a separate file.

## 23.7 Startup and footprint targets

Targets, not measurements:

| Program | Size | Start | Memory at rest |
|---|---|---|---|
| Hello world, native | Under 500 KB | Under 1 ms | Under 1 MB |
| HTTP service, native | A few MB | Under 10 ms | Under 20 MB |
| Hello world, WebAssembly | Under 100 KB | | |

## 23.8 Running without the runtime

A `freestanding` profile builds without fibers, I/O and the cycle collector, for kernels, firmware and other environments with no operating system. Reference counting and the allocator can be supplied by the program. This is a post-1.0 target; the constraint it places on the design now is that the core language (values, enums, traits, generics, `match`) depends on nothing in the runtime.
