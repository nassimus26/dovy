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
| Garbage collection | Tracing collector with pauses | Reference counting, no collector pauses |
| Needs installed on the machine | A virtual machine of the right version | Nothing |

- **There is no bytecode and no interpreter in a shipped program**, except the optional foreign runtimes listed below. The compiler's internal representations (HIR, MIR) never leave the build.
- **There is a runtime library, not a virtual machine.** It is linked into the executable and provides the allocator, reference counting, the cycle collector, the fiber scheduler and I/O. It does not load, verify or compile code. Go and Swift work the same way.
- **There is no just-in-time compiler in a shipped program.** Optimization happens at build time.

### What a virtual machine would give, and how Dovy answers

| Virtual-machine capability | Dovy's answer |
|---|---|
| The JIT optimizes using what the program actually does | Profile-guided optimization: `dovy build --release --pgo profile.data` feeds a recorded run back into the compiler, including recordings taken in production by the always-on flight recorder ([20.9](20-debugging.md#209-profiling)). Whole-program optimization replaces speculative inlining |
| One artefact runs on every platform | Cross-compilation to every target from any machine (23.4), and WebAssembly as the portable format (23.5) |
| Loading classes at run time, plugins | Lazily loaded dynamic libraries, versioned plugin interfaces, or WebAssembly components run in a sandbox (23.9) |
| Running one program over many machines (Erlang distribution, Java RMI) | Every node runs a native binary of the same program; nodes send each other data and identifiers of compiled entry points, never code ([chapter 29](29-distributed-execution.md)) |
| Runtime reflection | Compile-time reflection, and opt-in `@Derive(Reflect)` tables generated at build time ([13.5](13-annotations-and-comptime.md#135-reflection)) |
| Hot code replacement | In dev builds, through `dovy run --watch` |
| Heap dumps, thread dumps, live management, always-on profiling | The diagnostics endpoint, fiber dumps, the flight recorder and the profilers of [chapter 20](20-debugging.md#209-profiling), attachable to a live process |

What is given up: a long-running program cannot re-optimize itself when its workload changes, and code cannot be compiled to machine code and run inside a deployed program (Dovy source loaded at run time is interpreted instead, [chapter 31](31-scripting.md)). For services, command-line tools and numeric code, the trade is strongly in favour of ahead-of-time compilation, and it is the source of the startup and memory figures the migration demo depends on.

### Where compilation at run time does appear

Six places, none of them in a normal shipped program:

1. **Developer tools.** `dovy repl` and hot reload use Cranelift as a JIT. They are part of the `dovy` tool, not of your binary.
2. **The compiler itself** interprets compile-time code ([chapter 13](13-annotations-and-comptime.md)).
3. **The optional Java and Python bridges.** A project that imports a Java library runs it in a JVM inside its process while it is developed, and compiled to native code in a release unless it asks for the JVM ([chapter 15](15-interop.md#155-java)), and one that imports a Python package embeds CPython ([chapter 15](15-interop.md)). The migration report lists every use, and a project without `import java` or `import py` contains neither.
4. **Hosted WebAssembly.** A program that uses the `wasm` module to run components ([23.5](#hosting-webassembly-from-dovy)) loads and runs code supplied at run time, sandboxed.
5. **Scripts.** A program that imports `script` loads Dovy source at run time and runs it in an interpreter, sandboxed ([chapter 31](31-scripting.md)). It generates no machine code.
6. **GPU kernels.** Kernels are compiled for the device by its vendor's driver, which is how every GPU program runs, including fused kernels for tensor graphs built at run time ([27.6](27-performance.md#276-tensors)). CPU code never is.

## 23.2 Native targets

Native builds for every major operating system, and the WebAssembly build, are required. *(Locked)* No release ships unless all of tier 1 builds and passes the full test suite.

| Tier | Meaning | Targets |
|---|---|---|
| 1 | Required. Built and tested on every change | `macos-arm64`, `macos-x64`, `linux-x64`, `linux-arm64`, `windows-x64`, `windows-arm64`, `wasm32-wasi`, `wasm32-web` |
| 2 | Built on every change, tested before each release | `linux-x64-musl`, `linux-arm64-musl`, `windows-x64-gnu` (MinGW: Windows programs built from any host without Microsoft's SDK) |
| 3 | Builds; maintained by the community | `linux-riscv64`, `freebsd-x64`, `ios-arm64`, `android-arm64` |

- **Linux** binaries are fully static with musl, or link glibc dynamically for compatibility with native libraries. A static binary runs in an empty container image.
- **macOS and Windows** binaries link only the system libraries.
- **iOS and Android** are library targets: Dovy code is built as a native library with a generated Swift or Kotlin interface, so application logic can be shared with a mobile app.
- **Embedded** targets build programs for microcontrollers with no operating system ([23.8](#238-embedded-and-freestanding-programs)): `thumbv6m-none` (Cortex-M0/M0+), `thumbv7m-none` (Cortex-M3), `thumbv7em-none` (Cortex-M4/M7, with or without an FPU), `thumbv8m-none` (Cortex-M33), `riscv32imc-none` and `riscv32imac-none` (ESP32-C3/C6, GD32V and other RISC-V parts). They enter tier 3 in Phase 7, and `thumbv7em-none` and `riscv32imac-none` move to tier 2 once their test boards run in continuous integration. Embedded Linux boards use the ordinary `linux-arm64-musl`, `linux-armv7-musl` and `linux-riscv64` targets.
- **Object formats**: Mach-O, ELF and PE/COFF, with DWARF or PDB debug information; ELF, raw binary and Intel HEX images for embedded targets.

## 23.3 Kinds of output

| Output | Command | Use |
|---|---|---|
| Executable | `dovy build` | Applications, services, tools |
| Static or dynamic library with a C header | `[lib] type = "c"` | Calling Dovy from C, C++, Rust, Swift, Go |
| Dovy dynamic library | `[lib] type = "dynamic"` | Sharing code between Dovy programs built together; loading parts of a program on demand (23.9) |
| Plugin | `[lib] type = "plugin"` | Extensions loaded at run time, built separately, possibly by others (23.9) |
| Python extension module | `[lib] type = "python"` | Speeding up part of a Python program |
| Java library: a jar, a Kotlin interface, and an Android AAR when `[lib.java] targets` lists Android | `[lib] type = "java"` | Calling Dovy from Java, Kotlin and Android apps (15.5) |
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
- A target that links C or C++ libraries needs them built for it. `dovy` builds vcpkg, Conan and source dependencies for each target, and reports before compiling any foreign dependency that cannot exist on a target ([12.11](12-modules-and-packages.md#1211-foreign-dependencies)).
- Target-specific code uses `@When(os = ..., arch = ...)` ([chapter 12](12-modules-and-packages.md#127-features-and-conditional-compilation)).
- `--cpu` selects the instruction-set baseline. `--cpu native` uses everything the build machine has. Functions marked `@MultiVersion` are compiled for several instruction sets and chosen at startup, so one binary uses AVX-512 or SVE where present.
- Compile-time code reads the baseline with `Target.cpuHas(name)`: whether optimized code may use the feature `name` (`"fma"`, `"avx2"`, `"avx512f"`, `"neon"`, `"sve"`, and the others clang names with a macro), from `--cpu` or the target's baseline without it. Dev builds, whose code is not optimized, have none. A kernel picks its vector width and its use of fused multiply-adds with it, in a `const`, and the path not taken is not compiled: the matrix products of `tensor` use 16-lane vectors with AVX-512 and fused multiply-adds with FMA.

Builds are reproducible: the same sources (including embedded files and declared environment inputs), lock file, compiler version, target, CPU baseline and build options produce the same bytes.

**Status (cross-compilation).** `--target` builds programs, C libraries written in Dovy and the C libraries a project depends on (12.11) for the native targets.

- The tool carries the runtime of every target it was built with. A release carries every native target.
- A cross build links with LLVM's `lld` through `clang`. `import c` reads the target's headers.
- Toolchains live in `~/.dovy/toolchains/`. The system's cross packages are used where a target has none, and musl programs are linked statically.
- `dovy targets` lists each target and what it still needs. Output goes to `target/<target>/`.
- `dovy test --target` runs tests through qemu or wine ([19.12](19-testing.md#1912-running-tests)).
- `--cpu` sets the baseline of release code: `native`, a level such as `x86-64-v3`, or a processor's name.
- Tested from Linux: `linux-arm64` under qemu, static `linux-x64-musl` and `windows-x64-gnu`, with C libraries from CMake, configure, Make, Meson, vcpkg and Conan.
- Android (`android-arm64`, `android-x64`): linked by the NDK's clang against its sysroot at API level 26, with 16 KiB pages; the NDK is found through `DOVY_ANDROID_NDK`, `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT` or the SDK's `ndk` folder, and `os == "android"` selects code in `@When`. The Dovy-UI shell for Android (`ui/shell-android`) and the Gradle plugin of 18.5 build on them. Releases of `dovy` carry both Android runtimes, so only the NDK is needed. Tested in the cloud up to the NDK (the runtime builds for both, the shell runs in a JVM on the host); a link with a real NDK and a run on a device are not yet tested.

Not yet: fetching pinned LLVM tools and sysroots, `windows-x64` (MSVC) from other hosts, `macos-*` from other hosts (Apple's licence), `@MultiVersion`, `--target all` and `@When`.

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
| Integers | `Int` remains 64-bit. An address is 32-bit for the engine and for C, but a stored reference, a string and a list keep the layout of the 64-bit targets, 8 bytes a reference, so that a program is lowered once and shares its hashes, tables and inline strings with them |
| Fibers | Fiber progress must follow chapter 11 on every conforming engine. In a page, the runtime uses the engine's stack switching. Under WASI, `dovy` rewrites the linked program of one that has tasks: a function that may wait can leave the stack, its locals kept in the fiber's memory, and go on from there later ([Q22](decisions.md#q22)). **Current deviation (25.10).** In an engine for pages without stack switching, and for a wait inside a function that C or Rust called, a fiber runs the tasks that have not started on its own stack until what it waits for is there: tasks that take turns waiting for each other fail there with a message that says so |
| Parallelism | One thread by default: fibers interleave but do not run in parallel. The package `workers` runs blocks on threads of their own ([23.5](#workers)) |
| Blocking calls | `fetch`, timers and other asynchronous host APIs park the fiber, so Dovy code stays in direct style with no callbacks and no `await` on promises |
| Failures | Unwind with the exception-handling extension where available, otherwise by explicit return paths |
| Size | The runtime is linked selectively: a program that starts no fibers carries no scheduler. Unused code and unused standard-library modules are removed |
| Debugging | DWARF inside the module, plus source maps, so browser developer tools and server-side runtimes show Dovy source |

### In the browser

```kotlin dovy
import browser.{fetch}
import dom.{document}

@Export
fun showUser(id: Int) {
    let name = fetch("/api/users/$id/name").orFail("no name").text().orFail("no name")
    let place = document.querySelector("#name") ?? fail("no place")
    place.textContent = name
}
```

- `dovy build --target wasm32-web` produces the `.wasm` file, a JavaScript loader and TypeScript declarations for every `@Export`.
- The `browser` package reaches everything the page has: `Js` holds a value of JavaScript, with `get`, `set`, `call`, `construct` and `on` for events; `settled()` waits for a promise while other tasks run; `jsFunction` makes a function JavaScript calls, on a fiber of its own, so it gets a promise back; `jsModule` loads a module; `fetch` is the browser's. What JavaScript throws is a `JsError`. (`web` is the package of controllers, 24.5.)
- The `dom` package is the same page typed, over `browser` ("The page, typed" below).
- `import js "./chart.js" as chart` imports a JavaScript module, and `import js "chart.js"` a package of npm; its values are `Js` unless TypeScript declarations are present ("JavaScript modules" below).
- Strings, lists and values cross the boundary by copy; large numeric buffers are shared as typed-array views.

This lets a team write validation, models and business rules once and run them on the server natively and in the browser.

**Status (`wasm32-web`).** Both compilers build for it.

- `dovy build --target wasm32-web app.dovy` writes `app.wasm`, `app.js` (an ES module), `app.d.ts` and `app.html`, a page that shows it. Serve the folder over HTTP; `--release` optimizes for size.
- `import { start } from "./app.js"` loads the program and runs `main`, which leaves it in the page: `await program.call("add", 1n, 2n)` calls an `@Export` function, on a fiber of its own, so a call may wait while others run. An `Int` is a `bigint`. A failure prints its message, ends the program with status 70 and rejects the call.
- `@Foreign` functions are given by the page: `start({ imports: { name: (x) => … } })`. One that is missing says so when it is called.
- Tasks, channels, locks, `sleep`, timeouts and cancellation work where the engine has JavaScript Promise Integration (`WebAssembly.Suspending`: Chrome 137, Safari 27, Node 26, and later). A long computation gives way every 2 ms while something else waits, or every 16 ms where it holds a lock. Without it, see the table above; a Dovy-UI application whose handlers do not wait runs there too.
- `fs`, `os.env`, sockets and processes answer that they are not supported.
- `crypto` works as in a native program (17.8): the same library, AWS-LC, compiled for WebAssembly from its portable C and linked only into programs that use it, with random bytes from the page's `crypto.getRandomValues`. It adds about 330 KB compressed, whichever part is used. An engine does not promise that a computation takes the same time for every key, which AWS-LC's code is written for: keep long-lived private keys on a server.
- `import c`, `[c-dependencies]` built from source, C callbacks and function pointers work as in a native program ([15.2](15-interop.md#152-c)), and so do C structs, whose pointers take 4 bytes there. The C code and C's library, wasi-libc, are linked into the program. C's output goes where Dovy's does; a page gives C no files.
- It needs LLVM's `clang` and `wasm-ld`, found on `PATH`, in Homebrew's `lld`, or in a Rust toolchain; `DOVY_WASM_LD` names another. Releases of `dovy` after 0.5.0 carry the runtime (`crates/dovy_runtime_web`); one built from source does when `DOVY_RUNTIME_TARGETS` lists `wasm32-unknown-unknown`.
- `--prerender[=WIDTHxHEIGHT]` puts the first frame of a Dovy-UI program in its page (30.7).
- `size-budget` and `--size-report` count the module compressed with gzip, which is what a visitor downloads.
- `import js` works in both compilers, as below.

### The page, typed

```kotlin dovy
import dom
import dom.{document, HTMLInputElement}

fun main() {
    let input = HTMLInputElement.of(document.getElementById("name") ?? fail("no field")) ?? fail("not a field")
    input.value = "Ada"
    input.addEventListener("input") { event -> print("${input.value} ${event.type}") }
    dom.localStorage.setItem("name", input.value)
}
```

- `dom` has the elements of a page, its events, the canvas, storage, addresses, files, observers, sockets and the rest of what a program uses there: 150 types, written from the declarations TypeScript has of them by `compiler/tools/dom.mjs`, with the rules of "JavaScript modules" below. `document`, `window`, `localStorage`, `location`, `history` and `navigator` are its values.
- A property is read and assigned as one of a class: `input.value = "Ada"`. One that takes several types is given with its setter: `pen.setFillStyle("red")`. A handler property is set with one too: `button.setOnclick { event -> ... }`.
- The classes are below one another as in the page, so an `HTMLInputElement` goes where an `Element` is asked for. `HTMLInputElement.of(element)` gives the element as one, or null.
- A list of nodes is a `List`, copied when it is read.
- `js()` gives the object itself, for what `dom` does not have. A declaration of a module that names one of these types gives it (`HTMLElement` is `dom.HTMLElement`).
- Only what a program uses is in it: one with a form, a canvas and storage is about 60 KB compressed.

### Workers

A page's fibers share its one thread. The package `workers` runs a block on another, a Web Worker, which has the program and a memory of its own:

```kotlin dovy
import workers

fun joined(words: List<String>): String = words.join("-")

fun main() {
    use pool = workers.Workers(2)
    let words = ["a", "worker", "has", "its", "own", "thread"]
    print(pool.run { joined(words) })
    print(pool.parMap([[1, 2], [3, 4, 5]]) { list -> list.fold(0) { a, b -> a + b } })
}
```

```text
Ok(a-worker-has-its-own-thread)
Ok([3, 12])
```

- `run` gives a `Result<T, WorkerError>`, and `parMap` the values in the items' order or the first error. The caller waits, and the page's other tasks go on. A failure of the block is a `WorkerError` with its message and its stack trace.
- What a block captures, takes and gives is copied, so it is of the types that cross machines ([29.3](29-distributed-execution.md#293-what-may-cross-machines)). A `var`, a lambda or an object with an identity is an error at the call. A shared object or a value of the top level is each worker's own.
- A cancellation, by `timeout` or by a scope that ends, stops the block in the middle of its computation, and the worker starts anew.
- `Workers()` has a worker for each core but one, started at its first block and kept until `close()`. What a block prints goes where the page's does.
- A block has no page: `document` is not there.
- On the other targets, whose fibers use every core already, the block runs on the caller's fiber, on copies, so the same program gives the same values. A cancellation is there seen at the block's next wait.

### JavaScript modules

```kotlin
import js "./shapes.js"
import js "date-fns" as dates

fun main() {
    print(shapes.area(2.5, 4.0))
    let shape = shapes.Shape.new("round")
    shape.setOnresize { count, what -> print("$what: $count") }
}
```

`import js "TARGET" [as NAME]` binds an ES module: a file of the project, named from the file that imports it, or a package of npm that `[js-dependencies]` lists. The name is the last part of the target up to its first dot. Two files in different directories may not import one relative target.

**The types** come from TypeScript's declarations: `shapes.d.ts` beside the file, those a package has, or those of its `@types` package.

| TypeScript | Dovy |
|---|---|
| `number`, `bigint`, `string`, `boolean` | `f64`, `Int`, `String`, `Bool` |
| `T[]`, `Record<string, T>`, `Uint8Array` | `List<T>`, `Map<String, T>`, `Bytes` |
| `T \| null`, `T \| undefined`, an optional parameter | `T?`, with `null` as its default |
| `Promise<T>` a function gives | `Result<T, JsError>`: the call waits for it, while other tasks run |
| `...rest: T[]` | `rest: T...` |
| `(a: A) => B` as a parameter | a `shared` lambda, called on a fiber of its own |
| a class, or an interface with methods | a class that holds the JavaScript object: `C.new(...)`, methods, properties, `setX(...)` for one that can be written, `js()` for the object itself, `C.of(value)` for a value that may be one |
| `class B extends A` | `B` below `A`: a `B` goes where an `A` is asked for |
| an interface with properties only | a `value`, copied each way |
| anything else, such as a type with parameters | `Js`; a parameter takes any `ToJs` |

Overloads are one function: a parameter or a result they do not agree on is `Js`. A name that is a word of Dovy's ends in `_`. Without declarations every function takes and gives `Js`. `module_` is the module itself, for what is not bound.

**What JavaScript throws** in a call is a failure of the program with the function's name and the message, and so is a value of another type than declared. A promise that is rejected is the `Err` of its call.

**Packages.** `dovy add --js chart.js[@4]`, or `--js --path js/shapes` for a folder with a `package.json`, writes `[js-dependencies]`, with the `@types` package when the package has no types of its own; `dovy remove --js` takes it out. A version is a range as npm reads it. npm resolves them; `dovy.lock` pins every one with its address and hash, a build installs exactly those into `target/js`, and `dovy update` moves them. No script of a package runs. A package that has only a CommonJS build is refused, with the reason. Node 22 or later and npm must be installed; `DOVY_NODE` names another `node`.

**What the build writes.** `app.modules/` beside `app.js` holds every module the program reaches, copied, with the names of packages resolved to files, so a page needs no bundler and no import map. The loader loads them before `main`. A release's bill of materials lists the packages they are of (18.12).

A program that uses them on another target than `wasm32-web` fails at the first use, as the `browser` package does.

### On the server and at the edge

A `wasm32-wasi` program that uses an interface of the component model is a WebAssembly component of WASI 0.2; any other is a module of WASI preview 1, which more hosts run. `dovy` chooses by what the program has: `import wit`, a function it gives, or sockets. Nothing else changes.

**Using an interface.**

```kotlin
import wit "wasi:clocks/monotonic-clock"
import wit "example:calc/shapes" as shapes

fun main() {
    let start = monotonicClock.now()
    print(shapes.area(shapes.Shape.Circle(2.0)))
    print("${monotonicClock.now() - start} ns")
}
```

- `import wit "namespace:package/interface"` binds a package named after the interface, in lowerCamelCase, or as `as` says. A version may follow, `@0.2.0`; without one, it is the newest known.
- The interfaces of WASI 0.2 are part of `dovy`. Those of others are `.wit` files in the project's `wit` folder, and in `wit/deps` for the packages they use, a file or a folder for each, as other languages' tools lay them out.
- A name written `status-code` is `statusCode`, and a type `incoming-request` is `IncomingRequest`.

| WIT | Dovy |
|---|---|
| `u8` … `u64`, `s8` … `s64`, `f32`, `f64`, `bool`, `char`, `string` | `u8` … `u64`, `i8` … `i64`, `f32`, `f64`, `Bool`, `Char`, `String` |
| `list<u8>`, `list<T>` | `Bytes`, `List<T>` |
| `option<T>` | `T?` |
| `result<T, E>` | `Result<T, E>` |
| `tuple<A, B>` | `(A, B)` |
| `record` | a `value` |
| `variant`, `enum` | an `enum` |
| `flags` | a `value` with a `Bool` for each, `false` when not given |
| `resource` | a class with its functions as methods, `new` and its static functions on the type, and `close()` |

A resource goes back to the host when its last reference does, or with `close()` or `use`. Giving one to a function that takes it, and not a `borrow`, moves it: using it afterwards fails with a message.

A function of an interface runs like any other call. `pollable.block()` waits as `sleep` does: the other tasks go on, and a cancellation ends the wait.

**Giving an interface.** `@Export` with the interface and the function's name in it gives it to the host, and to other components. The function is `pub` or `internal`.

```kotlin
import wit "wasi:http/types"

@Export("wasi:http/incoming-handler#handle")
pub fun handle(request: types.IncomingRequest, out: types.ResponseOutparam) {
    let response = types.OutgoingResponse.new(types.Fields.new())
    let body = response.body().orFail("a new response has a body")
    types.ResponseOutparam.set(out, Ok(response))
    let stream = body.write().orFail("a new body has a stream")
    _ = stream.blockingWriteAndFlush("hello from ${request.pathWithQuery() ?? "/"}\n".bytes())
    stream.close()
    _ = types.OutgoingBody.finish(body, null)
}

fun main() {}
```

`wasmtime serve -S cli app.wasm` runs it, and so does any host of `wasi:http/proxy` that gives the command line's interfaces too. `@Export("#add")` gives a function of the component itself, outside of any interface. An interface is given whole: `dovy` lists the functions that are missing. The host may call a given function without having run `main`.

**Status (`wasm32-wasi`).** Both compilers build for it, and write the same bindings.

- `dovy build --target wasm32-wasi app.dovy` writes `app.wasm`: `wasmtime run --dir=. app.wasm`. A module starts at `_start` and runs on any host of preview 1; a component gives `wasi:cli/run`. The status with which a component ends is 0 or 1, all that WASI 0.2 has.
- A program has its arguments, the environment, the standard streams, the clocks, random numbers and `fs`, on the directories its host opens. A failure prints its message and ends with status 70.
- Tasks, channels, locks, `sleep`, timeouts and cancellation work on any host, with nothing asked of the engine: each fiber leaves the stack to the next where it waits ("Fibers" in the table above). A program with tasks is larger for it, by about the size of its functions that may wait; one without is as it was. A task has a stack of 256 KB, and `main` one of 8 MB; a call that goes too deep ends the program with a message. When every fiber sleeps, the program waits in the host.
- `net` works in a component, TCP and UDP, and so do `http` and what is built on it, client and server: `wasmtime run -S inherit-network,allow-ip-name-lookup app.wasm`. The host decides what a program reaches. There are no Unix sockets, and `setNoDelay` changes nothing.
- C code works as for `wasm32-web`, and a function of C's library can be declared with `@Foreign` alone. C opens the files its host allows.
- C code for WebAssembly needs wasi-libc: `apt install wasi-libc` on Debian and Ubuntu, or the `sysroot` of wasi-sdk, in `~/.dovy/toolchains/wasm32-wasi/sysroot` or where `DOVY_SYSROOT_WASM32_WASI` says. A program with no C needs none.
- `dovy test --target wasm32-wasi` runs the tests with `wasmtime` or `wasmer` when one is installed.
- Built from source, `dovy` carries the runtime when `DOVY_RUNTIME_TARGETS` lists `wasm32-wasip2`.
- `crypto` works as in a page, with random bytes from the host, and so does TLS, client and server, over the component's sockets.
- Built from source, `dovy` carries the cryptography of both targets when a `clang` that writes WebAssembly is there at its build, with its `llvm-ar` (Apple's `clang` does not; `DOVY_CLANG` names another).
- Not yet: giving an interface that defines a resource; the asynchronous functions of WASI 0.3. File permissions are not in WASI.

### Hosting WebAssembly from Dovy

The package `wasm` runs WebAssembly components inside a native Dovy program, sandboxed, with explicit grants of memory, time and functions. It is the supported way to load compiled code at run time: plugins, user-supplied rules and extensions, written in Dovy or any other language. Rules and extensions kept as Dovy source, changed while the program runs without any build, are scripts ([chapter 31](31-scripting.md)), which run under the same kind of grants.

```kotlin
import wasm.{Component, Host, Limits, Value}

let host = Host()
host.define("demo:plugin/log", "write", "func(text: string)") { args ->
    print("plugin: ${args[0].asString() ?? ""}")
    null
}
let plugin = Component.open("plugin.wasm")?
use p = plugin.start(host, limits = Limits(time = 50ms, memory = 16_000_000))?
let answer = p.call("greet", [Value.String("Ada")])?
print(answer?.asString() ?? "")
```

- **Loading.** `Component.open(path)`, `Component.load(bytes)` and, for one that is written as text, `Component.parse(text)` check a component and compile it to machine code, in about the time that its size takes: a file of 1.5 MB in 0.1 s. A small file that stands for a lot of code is an `Err` before the compiler sees it: `most` is how many steps it may take, about one for each byte and each instruction. With `optimized = true` its loops run about twice as fast, but compiling takes ten times longer, and a file made for it takes minutes and gigabytes, so it is only for a component whose maker you trust. `imports` and `exports` list its functions, each with its interface, its name and the types of its parameters and result.
- **Values.** `Value` has a case for each type of WIT: numbers, `String`, `List`, `Record`, `Variant`, `Option`, `Result` and the others. A value that does not have the type a function takes is an `Err` before anything runs. Resources of the host's own can't be given to a component yet.
- **The host's functions.** `host.define(interface, name, type)` lends a function, which gets the arguments and gives the result. The type is written as in WIT, `func(text: string) -> bool`, and a component that imports the function with another one is a `Mismatch` when it starts. It may wait, as any Dovy function does. What a component imports and no one lends makes `start` an `Err` that names it, or, with `trapMissing = true`, stops the component when it calls it.
- **Limits.** `Limits` holds the time of one call, a second by default, and the memory of the instance, 64 MB by default. The depth of the calls, `stack`, is given when the component is loaded, since it is part of the machine code. A component that does not come back is stopped, whatever it does, and gives way to other fibers every millisecond meanwhile. `output` is how many bytes one call may write, to its outputs and folders together, 64 MB by default. A component has 256 files and folders open at most, and 10,000 handles.
- **Failures.** Whatever a component does is an `Err(WasmError)`, whose `problem` says what happened: `Time`, `Memory`, `Stack`, `Output`, `Trap`, `Exit`, `Missing`, `Mismatch` or `Invalid`. The host goes on. After one of the first six, the instance takes no more calls; another is made with `start`, in less than a millisecond. A failure of the host's own function goes through to the caller.
- **The system.** A component reaches nothing of the computer unless `start` is given `wasi = Wasi(...)`: arguments, environment, what it reads and where its output goes, and `Folder`s, each to read only or to write. Links in a folder are not followed, and `..` does not leave it, also when another program changes the folder at that moment. Clocks and random numbers come with `Wasi`; sockets do not.
- **Instances** have their own memory. One runs one call at a time, and any number run in parallel.
- **Compiled code.** `component.compiled()` gives the machine code, to keep in a file, and `Component.restore(code)` loads it in milliseconds. `restore` is `unsafe`: it runs what it is given, so the file must be one that only you can write.
- **Scripts.** `scripts()` runs the scripts that `dovy build --script FILE --target wasm32-wasi` built ([31.8](31-scripting.md#318-faster-scripts-built-ahead-of-time)): `ScriptHost(wasm = scripts())`.

Wasmtime runs the components: its static library, about 30 MB in the program, is downloaded at the first build, with its checksum in the package. Only programs that use the package carry it. It is there for the native systems of tiers 1 and 2, and tested on Linux x64 and on Windows; macOS, musl and Linux on Arm are not tested yet.

### What is not available on WebAssembly

| Feature | Status |
|---|---|
| `Thread`, core affinity, priorities | Not available |
| C libraries | Built from source and linked in (`[c-dependencies]` from Git or an archive); an installed one is for the machine itself |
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
| Embedded and `freestanding` | LLVM without optimization | LLVM |
| Tensor graphs and `@Kernel` code, every target | MLIR, fewer passes | MLIR, then LLVM for CPU code; PTX, AMDGPU code, SPIR-V, MSL or WGSL for GPUs |

One binary mixes their output: the program from Cranelift or LLVM, and its fused loops and kernels from MLIR. A dev build can also compile its dependencies and its hot functions with LLVM ([21.8](21-implementation.md#mixed-builds)). Why each backend is used where it is, and the interface they share, are in [21.8](21-implementation.md#218-three-backends-one-behaviour).

Release options: whole-program optimization (on by default), `--pgo` and `--pgo auto` ([27.3](27-performance.md#273-the-release-backend)), `--layout-opt`, `--opt size` for the smallest output, `--strip` to remove symbols, and `debug = true` to keep debug information in a separate file.

## 23.7 Startup and footprint targets

Targets, not measurements:

| Program | Size | Start | Memory at rest |
|---|---|---|---|
| Hello world, native | Under 500 KB | Under 1 ms | Under 1 MB |
| HTTP service, native | A few MB | Under 10 ms | Under 20 MB |
| Hello world, WebAssembly | Under 100 KB | | |

### A program ships only what it uses

A binary contains the code its program can reach, and nothing else. This holds for the runtime as much as for the program and its packages:

- **The runtime is a set of components, linked only when used.** The scheduler and its worker threads, the I/O event loop, timers, the cycle collector, the lock machinery of `shared class`, the failure and unwinding support, the C stack for foreign calls, and the debugger hooks are separate parts. The compiler records which ones the program reaches, and the linker takes only those: a program that never starts a fiber has no scheduler and starts no thread; one that holds no class that can form a cycle has no cycle collector; one that never touches the network has no event loop.
- **Data tables are code too.** The Unicode tables, the time-zone database and the certificate store are linked per table, only when a function that reads them is reachable; `--tz host` and `--certs host` read them from the system instead.
- **Generic code is specialized only for the types used**, and whole-program optimization removes every function nothing calls, across packages, before code generation ([27.3](27-performance.md#273-the-release-backend)).
- **What rarely runs is kept small.** A function marked `@Cold` ([13.2](13-annotations-and-comptime.md#132-built-in-annotations)), and every function that only such functions call or name, is compiled for size: reference counting and memory are calls there, not code written at each place. One mark at the entrance of a parser or of a report covers all that is behind it, and the rest of the program is as fast as before.
- **Reflection costs nothing unless a type asks for it.** Compile-time reflection is expanded by the compiler ([13.5](13-annotations-and-comptime.md#135-reflection)), so it keeps no type tables. Runtime reflection keeps a `TypeInfo` only for the types marked `@Derive(Reflect)`, and only the annotations declared `@Runtime`; a program with no such type carries no reflection table at all, and `--size-report` lists the tables of one that has them.
- `dovy build --size-report` lists what the binary contains, by package, by runtime component and by function, with what made each one reachable, so a team can see why a byte is there and remove it. A release gate can fail a build that grows past a budget: `size-budget = "600 KB"` in `[profile.release]`.

The footprint targets above are checked by the benchmark suite on every merge from Phase 3 on.

**Status (size).** `--size-report` and `size-budget` are in.

- The report reads the linked binary, so it counts what ships. It names each part: the program, each package, the standard library, each runtime component, the C library and start-up code.
- For each runtime component it says which Dovy function first calls into it.
- A release build over `size-budget` fails and names the report.
- The compiler leaves out the runtime components the program cannot reach: preemption polls when no fiber starts, and the cycle collector when no reached type can form a cycle.
- Hello world is 471 KB on disk on Linux x86-64 in a release build, under the 500 KB target. About 155 KB of it answer `dovy monitor` and `dovy profile`, which every program can.

## 23.8 Embedded and freestanding programs

Dovy builds firmware for microcontrollers as well as programs for operating systems. The core language (values, enums, traits, generics, `match`, `Result`, compile-time evaluation) depends on nothing in the runtime, so it runs where there is no operating system; the parts that need one are replaced by small embedded versions, or left out.

**Profiles.** `[profile] runtime` chooses what a program runs on:

| Profile | For | What it has |
|---|---|---|
| `hosted` (default) | Programs on an operating system | Everything in this specification |
| `embedded` | Microcontrollers, with a heap | Fibers on a single-core cooperative executor, interrupts as wakers, timers from a hardware timer, reference counting without atomics on single-core parts, the cycle collector if the program needs it, failures that end in a handler the program gives |
| `freestanding` | Bootloaders, kernels, the smallest parts | No fibers, no heap, no cycle collector; a failure ends the program through its `@PanicHandler` |

A package states what it needs, `runtime = ["hosted"]` or `["embedded", "hosted"]`, and the compiler refuses to link it into a program whose profile it does not support, naming the function that needs the missing part. Most of the standard library (collections, text, numbers, `Result`, formatting, date arithmetic, the data formats) works in every profile.

**Memory.** An embedded program chooses its allocator: a heap of a fixed size (`heap = "32 KB"` in `dovy.toml`), a pool of fixed-size blocks, or one the program writes. `@NoAlloc` on a function is checked at compile time: the function and everything it calls allocate nothing, which interrupt handlers and hard real-time loops need. Values are stored inline as everywhere else, so most embedded code allocates only at startup.

**Hardware.**
- `@Interrupt(28)` marks the handler of a line, placed in the vector table by the linker. A handler is `@NoAlloc` and `@NoSuspend` and takes no lock; it wakes a task with `Interrupt(28).wake()`.
- `Volatile<T>` reads and writes memory-mapped registers. A register block is a `value` that holds its address, with a member for each register, and for each field of a register: bit fields are typed values, not masks.
- `dovy bind svd chip.svd` generates a typed register package from the vendor's SVD file, as `import c` does for C headers ([15.2](15-interop.md)); vendor C HALs and RTOS libraries are called through the C interop of chapter 15 unchanged.
- `critical { }` runs a block with interrupts masked, the embedded form of a lock.

**Build, flash, debug.** `dovy build --target thumbv7em-none --chip stm32f411` links with the chip's memory map, `dovy run` flashes the board through a probe (CMSIS-DAP, ST-Link, J-Link, ESP USB-JTAG) and streams its log, and `dovy test --target ...` runs tests on the board or in an emulator (QEMU, Renode). The debugger of [chapter 18](18-tooling.md) steps through firmware over the same probe, with fibers shown as threads.

**Size.** Everything in [23.7](#a-program-ships-only-what-it-uses) applies, with `--opt size` the default for embedded release builds. Target: a blinking-LED program under 4 KB of flash and 1 KB of RAM on Cortex-M0+; an embedded program with the executor, a timer and a serial log under 16 KB.

**Status.** The Rust compiler builds programs for the four Cortex-M targets, `thumbv6m-none`, `thumbv7m-none`, `thumbv7em-none` and `thumbv8m-none`, and for `riscv32imac-none` and `riscv32imc-none`:

- `dovy build --target thumbv7em-none --chip NAME` writes an ELF image laid out in the chip's memory. `chip` under `[target.thumbv7em-none]` in `dovy.toml` names it for a project. A chip goes with the target of its processor, and a build for another one names the right one. The chips are, for a Cortex-M0, `stm32f072`, `stm32g071` and `stm32g0b1`; for a Cortex-M3, `stm32f103`; for a Cortex-M4, `stm32f401`, `stm32f405`, `stm32f407` and `stm32f411`; for a Cortex-M33, `stm32l552`, `stm32u575` and `stm32h563`, with TrustZone off; for a RISC-V, `fe310`. `microbit`, `mps2-an385`, `mps2-an386`, `mps2-an505` and `qemu-virt` are the boards QEMU emulates for each. A `riscv32imac-none` chip has its timer and its interrupt controller (PLIC) where SiFive's chips have them. `riscv32imc-none`, a RISC-V with no atomic instructions, is for the `esp32c3`. Code is generated by LLVM in both build modes, for a processor with or without a floating-point unit, and `ld.lld` links it.
- The language, the collections, strings, 64-bit integers and floats work as on other targets. `Target.os()` is `none` and `Target.arch()` is `thumbv6m`, `thumbv7m`, `thumbv7em`, `thumbv8m` or `riscv32`.
- `dovy run` and `dovy test` with `--target` (and `--chip`) start the program on its chip, and show what it prints. A board QEMU emulates runs in QEMU; another chip goes through `probe-rs run --chip NAME`, which writes the flash through a debug probe. `DOVY_TEST_RUNNER`, then `runner` under `[target.NAME]`, name another program, which gets the path of the ELF image as its last argument. Tests run one at a time unless `--jobs` says otherwise, and those of a `freestanding` project have a heap and tasks there too. The program takes no arguments.
- On an `esp32c3`, the program is the whole flash and starts from the chip's ROM with no other program to load it (direct boot, which chips of revision 3 and later have). The line of an `Interrupt` is the number of the source in the chip's interrupt matrix, from 0 to 61: 21 for the first serial port, 50 for the first interrupt the processor asks of itself. The source 37, the system timer, is the runtime's. The watchdogs are stopped at the start. Tests run on Espressif's own version of QEMU.
- `print` writes through the debug probe or the emulator (semihosting); with neither attached the text is dropped and the program goes on. The program's end gives the emulator its exit status.
- `[profile] runtime` takes `embedded` and `hosted`. A project that says `hosted` is not built for a chip; one that says `embedded` also builds for the computer, where its tests run. `[package] runtime` lists what a package can run on, and a build stops at a package that does not run on its target, or that an `embedded` program could not have on its chip. A package that says nothing is taken.
- Files, the network and other programs need an operating system. The build refuses a program whose `main`, or a function the chip calls, can reach them: the error is on the function of the project that needs them and shows the way there (`load → readText → …`). `@When(os != "none")` keeps such a function out of the chip's program. A foreign function that nothing defines is named the same way. A program that only holds such code, and never reaches it, builds.
- `log` writes to the errors' output, as `printError` does.
- The stack is below the data, so one that overflows stops the program with a message instead of writing over the data. A full memory stops it too.
- Tasks, channels, locks, timeouts and `sleep` work as on other targets, on one thread: a task runs until it waits, and a long loop gives way to the others. With nothing to run the processor sleeps until the next timer interrupt. A deadlock is reported.
- `stack` under `[target.NAME]` is the stack of `main`, an eighth of the chip's memory otherwise; `task-stack` is that of each task, a multiple of 2 KB, taken from the heap: 8 KB otherwise, 4 KB on a chip with less than 64 KB of memory and 2 KB on one with less than 32 KB. Its lowest bytes are read-only (the memory protection unit), or its end is the processor's own limit (Cortex-M33), so one that overflows stops the program too. A chip with no memory protection unit, as many a Cortex-M0, says it only when the task next waits, or when the overflow leaves the memory; a RISC-V says it within a millisecond or so. The heap may have been written over by then.
- `heap` under `[target.NAME]` is the memory the program allocates from, the stacks of its tasks included: a multiple of 1 KB, all that the stack of `main` and the data leave otherwise. A heap that does not fit stops the build; one that is full stops the program, as `out of memory`. The runtime writes nothing after it, so that memory is free for a device's own buffers. A `freestanding` program has no heap, and only its tests use this one.
- `pools = { 32 = 64, 256 = 8 }` beside `heap` sets memory aside for blocks of fixed sizes: here 64 blocks of 32 bytes and 8 of 256, up to eight sizes, multiples of 16. An object takes a block of the smallest size it fits in, or of the next one when none is left, and the heap when no pool has one. Taking and giving back a block of a pool costs the same each time, and the pools never break up into pieces too small to use. The size of an object counts the 16 bytes in front of it. The stacks of the tasks come from the heap.
- `@Allocate` and `@Deallocate` mark the two functions a program gives its own memory with, in place of the pools and the heap. The first takes a number of bytes and gives the address of a block, a multiple of 16, or 0 when there is none left, which stops the program as `out of memory`. The second takes the address and the same number of bytes. Both are written with `@NoAlloc` and `@NoSuspend`, proved by the compiler, and one is refused without the other. The stacks of the tasks stay in the heap, so `heap` must be written; `board.spare()` is the memory after it, which these functions can give out.
- The `board` package reaches the hardware. `Volatile<u32>(address)` is a register, whose `read`, `write` and `modify` are `unsafe` and are made once each, in order. `Interrupt(line).wait()` parks a task until the device asks: the runtime's handler turns the line off and wakes the task, so no code of the program runs inside an interrupt, and the task may allocate and wait. On other targets `board` compiles and fails when used.
- `@Interrupt(line)` is written with `@NoAlloc` and `@NoSuspend` on a top-level function with no parameter and no result. The compiler refuses a second function for a line, a line over 239 (31 on a Cortex-M0, 127 on a RISC-V), and a call that may take the lock of a `shared class`, naming the path. The line is on from the start of the program, and wakes a task only through `wake()`, which the next `wait()` remembers.
- `dovy bind svd chip.svd` writes `bindings/chip/chip.dovy` (`--as` and `-o` choose the name and the directory), the package of the registers the file describes. Each peripheral is a constant (`TIM2`), of a type that peripherals derived from one another share; its registers are members (`TIM2.cr1`), an array of them a function of an index; a register has `word`, the whole of it, and its fields (`TIM2.cr1.cen`); a named value of a field is a constant (`TIM2_CR1_CEN_ENABLED`), and an interrupt is `TIM2_LINE`.
- What the chip only reads or only writes has no other method: `ReadOnly` and `WriteOnly` for a register, `ReadField` and `WriteField` for a field. A field's `write` reads the register and writes it with the other bits unchanged; that of a register that is only written gives 0 to the other bits. A name that is a word of the language or is taken gets a number (`value2`). A register of a size other than 8, 16 or 32 bits is left out, and the command says how many are.
- `critical { }` masks the interrupts until the block ends, by a failure too. A wait inside it, or inside a handler, stops the program with a message.
- `SharedInt(place)` is a number a handler and the tasks share, in one of 64 fixed places: `load`, `store`, `swap` and `add`, each one step. An object made at its first use would be allocated, which `@NoAlloc` refuses in a handler.
- `[profile] runtime = "freestanding"` builds a program with no heap and no tasks. The compiler proves that `main` neither allocates nor waits, and names the path to what does. Such a program starts without the scheduler, the heap and the counting of references, which stay out of it. A failure writes its message and ends the program: nothing after it runs, no `close` either. The message may show numbers, as `fail("$n is odd")` and the check of a condition ([32.8](32-facts.md#328-when-a-condition-is-not-proved)) do; a program that makes one keeps 512 bytes for it. `board.rest()` stops the processor until the next interrupt, which is how `main` waits for an `@Interrupt` function.
- `@PanicHandler` marks the function that runs when a program stops by a failure, after the message, in the `embedded` profile too: interrupts are masked, and the processor stops when it returns. It is written with `@NoAlloc` and `@NoSuspend`, and a program has one at most.
- `Target.runtime()` is the profile at compile time, `hosted`, `embedded` or `freestanding`, whichever target the project is built for. The tests of a `freestanding` project may allocate and wait, on the computer and on the chip.
- In a release, an empty program takes 4 KB of flash on an `stm32f405`, a blinking light 8.6 KB, one that is `freestanding` 1.3 KB, a program with tasks, the clock and a serial log 15.8 KB, and one with lists, maps and floats 37 KB. A release is built for size: references are counted by calls rather than in place, and large copies between addresses aligned differently go byte by byte. The table of interrupts has as many lines as the chip, in sixteens. `sleep` and the clocks read the real clock alone: the test clocks (19.7) and the simulated ones are left out of a microcontroller's program.
- There is no source of random numbers: a request for one is an error, and hashes are the same at each start.
- The rest of this section is a Phase 7 item of the [roadmap](roadmap.md): tests on real boards.

## 23.9 Libraries, dynamic linking and plugins

A program is one static executable by default (F4). This costs less memory than it may seem: the operating system maps an executable into memory and loads each page only when it is first used, so code a run never reaches never occupies memory. Whole-program optimization also removes code nothing calls. Dynamic libraries are for the cases where that is not enough: sharing one copy of a library between many processes, shipping parts of an application separately, loading rarely used features on demand, and extensions written by others.

### Three kinds of library

| Kind | Interface | Compatible with | Use |
|---|---|---|---|
| Dovy dynamic library, `type = "dynamic"` | The full Dovy API of the package: generics, traits, classes, everything `pub` | Programs built by the same compiler version from the same lock file | Splitting one application, sharing a library between programs deployed together, faster dev builds |
| Plugin, `type = "plugin"` | One or more plugin interfaces (below), restricted to boundary types | Any host that declares the same interface version, whatever compiler built either side | Extensions, third-party add-ons, features shipped and updated separately |
| C library, `type = "c"` | Functions marked `@Export`, with C types | Any language through the C ABI ([chapter 25](25-semantics.md#258-layout-at-the-c-boundary)) | Calling Dovy from other languages |

A Dovy dynamic library has no stable ABI across compiler versions (F7): the loader checks a fingerprint of the compiler version and the lock file and refuses a mismatch with a clear error, rather than crashing. Generic functions used across the boundary are specialized in the library for the types the library itself uses, and in the caller for the rest.

### Loading on demand

```toml
[dependencies]
pdf = { git = "github.com/acme/pdf", version = "1.0", link = "dynamic", load = "lazy" }
```

```kotlin dovy
import pdf

fun exportReport(r: Report): Result<Bytes> = pdf.render(r)     // the library is loaded here, on the first call
```

- With `load = "lazy"`, the compiler routes calls into the library through stubs that load it on first use. The source code does not change; switching between static, dynamic and lazy linking is a line in `dovy.toml`.
- Loading happens once, safely from any fiber. If the library is missing or its fingerprint does not match, that is not an error of the function called, whose type does not change: the call is a **bug failure** (`fail`) with a `LoadError` that names the file and the reason, like a missing symbol, and it unwinds as any failure does ([9.6](09-errors.md#96-bugs-fail-require-assert)). A program that expects a library to be absent asks first: `pdf.preload()` returns `Result<Unit, LoadError>`, and `pdf.isLoaded()` says whether it is in. A lazily loaded dependency whose absence is a normal case is better made a plugin.
- A lazily loaded library is never unloaded: its code may still be referenced by closures and method tables.
- `dovy build` places dynamic libraries next to the executable in `lib/`, and the executable finds them there by default, on every operating system.

### Plugins

A plugin interface is a trait marked `@PluginInterface` with a version. The compiler generates a stable boundary for it, independent of the compiler version on either side.

```kotlin dovy
// In the host application's package `exporters`
@PluginInterface(version = 1)
pub trait Exporter {
    get name: String
    get extensions: List<String>
    fun export(document: Document): Result<Bytes, ExportError>
}

// The host calls it through `Plugged<Exporter>`, whose members return `Result<_, PluginFailure>`

// In a separate project with [lib] type = "plugin"
@Plugin
pub class MarkdownExporter : Exporter {
    get name = "Markdown"
    get extensions = ["md"]
    fun export(document: Document): Result<Bytes, ExportError> = ...
}

// In the host
let plugins = Plugin.loadAll<Exporter>("plugins/")?           // every plugin in the directory implementing Exporter v1
let md = Plugin.load<Exporter>("plugins/markdown.so")?        // a Plugged<Exporter>
let label = md.name?                                          // Result<String, PluginFailure>
let bytes = (md.export(doc)?)?                               // Result<Result<Bytes, ExportError>, PluginFailure>
```

- **Boundary types.** The parameters and results of a plugin interface may use only types with a defined boundary layout: primitives, `String`, `Bytes`, `List`, `Map`, `Set`, `T?`, `Result`, tuples, values and fieldless or data-carrying enums made of these, `Duration` and `Instant`, and other plugin interfaces. The compiler rejects anything else, such as a plain class or a generic trait, at the declaration. The layout of these types at the boundary is fixed by the interface version, not by the compiler.
- **Versioning.** Adding a method with a default implementation keeps the version. Any other change requires a new version number. A host may accept several versions only through adapters: each older version is kept as its own trait (`Exporter.V1`, generated from the published interface file), and the host declares `@Adapts(Exporter.V1) fun upgrade(old: Plugged<Exporter.V1>): Plugged<Exporter>`. `Plugin.load<Exporter>(path)` then accepts version 1 plugins through the adapter and version 2 plugins directly; without an adapter, an older version is refused at load with an error naming the version.
- **Safety.** A plugin runs in the host's process with the host's permissions. Loading checks the interface name, version and boundary layout before any plugin code runs. A failure inside a plugin call is isolated like `catchFailure`.
- **Every call is fallible on the host side.** The host never holds a plugin as the interface itself but as `Plugged<I>`, which has every member of `I` with its result wrapped: a member returning `T` returns `Result<T, PluginFailure>` (getters included), and one returning `Result<T, E>` returns `Result<Result<T, E>, PluginFailure>`, so a plugin's own errors and its crashes stay apart. The plugin implements the plain interface. Inside the host's own code an implementation of `I` (a built-in exporter, a test double) is wrapped with `Plugged.local(x)`, which never fails.
- **Unloading.** `plugin.unload()` releases a plugin once nothing refers to objects it created. Reference counting makes this checkable: unloading while references remain is refused.
- **Untrusted plugins** should be WebAssembly components instead, which run sandboxed ([23.5](#hosting-webassembly-from-dovy)), or scripts, which need no build ([chapter 31](31-scripting.md)). A script may implement a `@PluginInterface` trait, so one host accepts all three.

### The boundary contract

A plugin and its host may be built by different compiler versions, years apart. What crosses between them is fixed by two versions only: the interface's own version, and the **runtime boundary version**, which every compiler from 1.0 on supports for every earlier revision.

- **One runtime.** A plugin links no runtime of its own. At load, the host hands it a table of the runtime's entry points (allocation, counts, failures, fibers, the scheduler), checked against the runtime boundary version. Objects, counts and fibers are therefore one system on both sides: an object made by the plugin is freed by the same allocator, wherever its last reference goes.
- **Ownership at a call.** Arguments are borrowed for the call, as in any Dovy call ([3.4](03-bindings-and-functions.md#how-arguments-are-passed-locked)); a result belongs to the caller. A side that keeps an argument beyond the call takes its own count. Boundary types are values or plugin interfaces, so a plugin can never hold a host's plain class, and a host can never reach a plugin's internals except through an interface.
- **Layout.** Each boundary type has a layout fixed by the runtime boundary version, independent of the compiler: field order, sizes, the representation of `String`, `List`, `Map`, `Set`, enums and `Result`, and the method table of an interface. Methods are laid out in declaration order with a count, so a host that knows more methods than an older plugin uses its own defaults for the missing slots, which is why adding a method with a default keeps the interface version.
- **Errors and failures.** A `Result` crosses as a value. A failure inside a plugin call is caught at the boundary, its stack trace kept, and returned as `Err(PluginFailure)`; it never unwinds through the host's frames.
- **Fibers and callbacks.** A plugin call runs on the caller's fiber and may park. A plugin that starts tasks does so in a `TaskScope` the host gives it, so the host decides how long they may live. A callback from the plugin into a host interface is an ordinary call on the same fiber.
- **Unloading.** `unload()` succeeds only when no object, closure, method table or task that came from the plugin remains, no fiber has a frame of the plugin's code on its stack, and no reflected handle (a `Method` or `Type` from [13.5](13-annotations-and-comptime.md#135-reflection)) points into it: the runtime counts all of them per plugin. Otherwise it returns an error naming what is still alive. Calling `unload()` from inside a call into the plugin is therefore always refused.
- **The ABI document.** The runtime boundary version is published as a machine-readable file, `boundary-vN.toml`, in the repository: the entry-point table (names, order, C signatures), the calling convention per target (the platform C convention, the failure pointer returned first as in [21.8](21-implementation.md)), the byte layout of every boundary type, and the ownership of each argument and result. Golden fixtures for each version (byte dumps of every boundary type, and a plugin built by the first compiler of that version) are kept in the conformance suite, and a new compiler must load and call them.
- **Tests.** The conformance suite builds plugins with every supported earlier runtime boundary version and loads them into the current host, and the other way round.

A Dovy dynamic library (`type = "dynamic"`) makes none of these promises: it shares the full API, generics and plain classes included, and is accepted only from the same compiler and lock file.

### On WebAssembly

- `link = "dynamic"` with `load = "lazy"` produces a separate `.wasm` module for the dependency. In the browser it is fetched on first use, which is how a web application splits its code. With WASI, the host loads it from the module's directory.
- Plugins on WebAssembly are WebAssembly components. A `@PluginInterface` trait is also exported as a component interface, so the same interface serves native plugins and sandboxed components.

### What this costs

Calls across a dynamic boundary cannot be inlined or specialized, and code in a dynamic library is not removed by whole-program optimization. Release builds therefore report, per dynamic dependency, the size it adds and the number of call sites that lost inlining, so the choice is made with numbers.

## 23.10 Clusters

A program can run as several cooperating nodes ([chapter 29](29-distributed-execution.md)). Deployment stays one binary per node:

- **The same build everywhere, or a compatible one.** Each binary carries a manifest of its remote entry points and transferable types. Nodes of different architectures and operating systems mix freely, since the wire format is canonical, and `dovy cluster check old new` checks before a rolling upgrade that the two builds' schemas can be exchanged in each direction; whether a method still means the same thing is left to its author ([29.8](29-distributed-execution.md#298-code-identity-and-rolling-upgrades)).
- **No extra process.** Membership, transport, placement and consensus are in the runtime library. A program that never calls `cluster.join()` links none of it.
- **Targets.** Every native tier-1 target can be a full node, `wasm32-wasi` where the host gives it sockets, and `wasm32-web` as a client node through a gateway ([29.12](29-distributed-execution.md#2912-webassembly-and-other-targets)).
- `dovy build --cluster-manifest` writes the manifest next to the binary for deployment tools, and `dovy cluster status` inspects a running cluster.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
