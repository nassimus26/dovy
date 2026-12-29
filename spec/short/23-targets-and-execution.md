# 23. Short versions

## Intro

Dovy compiles to one executable for each system, with nothing else to install. It also compiles to WebAssembly and to microcontrollers.

## 23.1

{table}

## What a virtual machine would give, and how Dovy answers

| With a virtual machine | With Dovy |
|---|---|
| Optimizes while running | Uses a profile you recorded: `--pgo` |
| One file for all systems | Builds for each system from any machine |
| Loads code later | Plugins and dynamic libraries |
| Reloads changed code | `dovy run --watch` |
| Shows threads and memory live | The tools of [chapter 20](20-debugging.md) |

## Where compilation at run time does appear

An ordinary Dovy program never compiles code while it runs. It happens only in `dovy repl` and `dovy run --watch`, in scripts you choose to load ([chapter 31](31-scripting.md)), and for GPU code.

## 23.2

| Level | Systems |
|---|---|
| Tested on every change | macOS, Linux and Windows, on x64 and arm64; WebAssembly |
| Tested before each release | Linux with musl, Windows with MinGW |
| Kept by the community | RISC-V Linux, FreeBSD, iOS, Android |

## 23.3

| You want | Write |
|---|---|
| An executable | `dovy build` |
| A library for C | `[lib] type = "c"` |
| A Python module | `[lib] type = "python"` |
| A Java library | `[lib] type = "java"` |
| A plugin | `[lib] type = "plugin"` |
| WebAssembly | `--target wasm32-web` or `wasm32-wasi` |

## 23.4

Build for another system from your own machine:

{example}

- The linker comes with `dovy`.
- Code for one system only is marked with `@When(os = "linux")`.
- The same sources always give the same file.

## How Dovy maps to WebAssembly

- `Int` keeps its 64 bits, and values stay in place in memory.
- Fibers take turns on one thread.
- Waiting for `fetch` or a timer looks like ordinary code, with no promise.

## In the browser

{example}

The build gives the `.wasm` file and the JavaScript that loads it. The `dom` package is the page, with its elements, events and storage. `import js` uses a JavaScript module, or a package of npm that you add with `dovy add --js`. The `workers` package runs a long computation on another thread, with `pool.run { ... }`. You can use the same rules on the server and in the browser.

## On the server and at the edge

`wasm32-wasi` runs outside a browser, on servers and edge platforms. Files, time and logs work as usual where the host allows them. So do sockets and HTTP. `import wit "wasi:http/types"` uses an interface of another component, and `@Export("wasi:http/incoming-handler#handle")` gives one.

## What is not available on WebAssembly

Threads that share memory, Python and Java libraries, and raw sockets in a browser. The compiler tells you when your code uses one of them.

## 23.6

A development build compiles fast; a release build runs fast. For the smallest file, use `--opt size` and `--strip`.

## A program ships only what it uses

Your executable holds only the code that can run: no unused function, time zone table or part of the runtime.

## 23.8

Dovy also runs on microcontrollers. Choose what the program runs on with `[profile] runtime`:

| Profile | For |
|---|---|
| `hosted` | An operating system, the default |
| `embedded` | A microcontroller, with fibers and memory allocation |
| `freestanding` | A bootloader or a kernel, with neither |

## 23.9

A program is a single file by default. When you need to load code later, choose one of three kinds of library.

## Three kinds of library

| Kind | Use it to |
|---|---|
| `dynamic` | Split your own program in parts, built together |
| `plugin` | Let others extend your program, even with another version of Dovy |
| `c` | Be called from any language |

## Loading on demand

{example}

{example}

With `load = "lazy"`, a library is loaded the first time it is used. Your code does not change.

## Plugins

A plugin follows a trait marked `@PluginInterface`:

{example}

- Only plain data crosses: numbers, text, lists and values.
- Adding a method with a default body keeps old plugins working.
- A plugin has the same rights as your program, so load only those you trust.

## The boundary contract

A plugin and its host can be built years apart: the form of the data between them never changes for a given version.

## On WebAssembly

A library loaded on demand becomes a separate file, fetched the first time it is needed.

## What this costs

Calls into a dynamic library are a little slower, and its unused code is not removed. The build report shows the difference.

## 23.10

A cluster needs nothing more: each machine runs the same executable. See [chapter 29](29-distributed-execution.md).
