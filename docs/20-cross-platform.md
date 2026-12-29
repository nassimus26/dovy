# Native cross-platform: write it once, run everywhere

Dovy is a native cross-platform language: one codebase compiles to a native executable for each operating system and processor. There is no virtual machine, no interpreter and no runtime to install. Each build is real machine code in one file, and the same program behaves the same way on every platform.

This guide covers the targets, building for another platform, what the language and standard library keep the same everywhere, the few things that do differ and how to handle them, shipping, and testing on several platforms. The program below is part of the compiler's test suite, which runs on six targets on every change, and prints the same thing on each.

## Targets

`dovy targets` lists the targets and what each still needs on your machine.

| Target | Platform | Status |
|---|---|---|
| `macos-arm64`, `macos-x64` | macOS on Apple silicon and Intel | ✅ Built and tested on every change |
| `linux-x64`, `linux-arm64` | Linux, linked against glibc | ✅ Built and tested on every change |
| `linux-x64-musl`, `linux-arm64-musl` | Linux, fully static | ✅ |
| `windows-x64`, `windows-arm64` | Windows, with MSVC | ✅ Built and tested on every change |
| `wasm32-web` | WebAssembly for the browser | 🔄 Runs, from a release after 0.5.0 or a `dovy` built with its runtime |
| `wasm32-wasi` | WebAssembly for WASI runtimes | 🔄 Runs, from a release after 0.5.1 or a `dovy` built with its runtime |
| iOS, Android | Mobile, with Dovy-UI | 🎯 Planned |
| `thumbv6m-none`, `thumbv7m-none`, `thumbv7em-none`, `thumbv8m-none` | Cortex-M0, M3, M4 and M33 microcontrollers, with no operating system | 🔄 Runs in QEMU, from a `dovy` built with its runtime |
| `riscv32imac-none` | RISC-V microcontrollers such as SiFive's FE310 | 🔄 Runs in QEMU, from a `dovy` built with its runtime |
| `riscv32imc-none` | The ESP32-C3, with no operating system | 🔄 Runs in its maker's version of QEMU, from a `dovy` built with its runtime |

`crypto` works on both WebAssembly targets, and TLS under WASI, where a program has sockets. A program that uses either grows by about 330 KB compressed.

## Building for another platform

```text
dovy build --release                          # for this machine
dovy build --release --target linux-arm64     # for an arm64 Linux server
dovy build --release --target windows-x64     # for Windows
dovy targets                                  # what each target still needs here
```

Cross-compiling needs the runtime of the target in your `dovy` and, for C libraries, the target's system files. `dovy targets` says what is missing and how to get it:

```text
target              status
macos-arm64         this dovy does not carry its runtime
linux-x64           ready (this machine)
linux-arm64         this dovy does not carry its runtime
windows-x64         this dovy does not carry its runtime
...
```

A `dovy` built from source carries the runtime of the machine it was built on; build it with `DOVY_RUNTIME_TARGETS=aarch64-unknown-linux-gnu` (and other targets) to carry theirs too.

## A program for a microcontroller

`dovy build --target thumbv7em-none --chip stm32f405` writes a program that runs on the chip with no operating system under it. The program is laid out in the memory of the chip it names. Each processor has its target: `thumbv6m-none` for a Cortex-M0 (`stm32g071`), `thumbv7m-none` for an M3 (`stm32f103`), `thumbv7em-none` for an M4, `thumbv8m-none` for an M33 (`stm32u575`), `riscv32imac-none` for a RISC-V (`fe310`), and `riscv32imc-none` for the ESP32-C3 (`esp32c3`). A wrong pair is an error that names the right target. The language, the collections, tasks, channels and timeouts work as on a computer, on one thread.

The `board` package reaches the hardware. `Volatile<u32>(address)` is a register: each `read` and `write` reaches the device once, in order, and is `unsafe`, since only the chip's manual says what an address does. `Interrupt(line).wait()` parks a task until the device asks, while the others go on:

```kotlin
import board.{Interrupt, Volatile}

const TIMER: Int = 0x4000_0000

fun ticks(count: Int) {
    let line = Interrupt(8)
    for _ in 0..<count {
        line.wait()
        // The device asks until it is told that it was heard.
        unsafe { Volatile<u32>(TIMER + 12).write(1) }
    }
}
```

A chip has hundreds of registers. `dovy bind svd stm32f405.svd` writes them as a package, from the SVD file the chip's vendor publishes, so you copy no address and compute no mask:

```kotlin
import stm32f405.{TIM2, TIM2_LINE}

unsafe {
    TIM2.arr.word.write(999)     // The whole register.
    TIM2.cr1.cen.write(1)        // One field; the other bits stay.
}
TIM2_LINE.wait()
```

A register the chip only reads has no `write`, and one it only writes has no `read`. The file goes to `bindings/`; `-o src/stm32f405` puts it in your project.

When a task would react too late, mark a function `@Interrupt(line)`: it runs inside the interrupt. The compiler proves that it neither allocates, waits nor locks. It shares numbers with the tasks through `SharedInt`, and wakes one when there is more to do:

```kotlin
import board.{Interrupt, SharedInt, Volatile}

const TICKS: SharedInt = SharedInt(0)

@Interrupt(8) @NoAlloc @NoSuspend
fun tick() {
    unsafe { Volatile<u32>(TIMER + 12).write(1) }
    if TICKS.add(1) % 1000 == 0 {
        Interrupt(8).wake()
    }
}
```

`critical { }` runs a few steps with no interrupt in the middle of them.

A project says the same in `dovy.toml`, with the stacks its program needs, and builds with `dovy build --target thumbv7em-none`:

```toml
[profile]
runtime = "embedded"

[target.thumbv7em-none]
chip = "stm32f405"
stack = "8 KB"        # of `main`
task-stack = "4 KB"   # of each task, a multiple of 2 KB
heap = "32 KB"        # what the program may allocate, all the memory left otherwise
pools = { 32 = 64 }   # 64 blocks of 32 bytes for small objects, before the heap
```

A block of a pool is found and given back in the same few steps each time, and small objects no longer break up the heap. A program can also give its own memory, with one function marked `@Allocate` and one marked `@Deallocate`; `board.spare()` is the memory its `heap` leaves to it.

`dovy run --target thumbv7em-none` starts the program, and `dovy test --target thumbv7em-none` runs the project's tests on the chip. A real chip needs a debug probe and `probe-rs`, or the program you name as `runner` in the same table. With the chip `mps2-an386`, a board QEMU emulates, you need no hardware.

The same project builds and runs its tests on your computer. A package says what it can run on with `runtime = ["embedded", "hosted"]` under `[package]`, and a build stops at one that does not run on its target. It also stops at a function that needs files, the network or other programs, and shows how the program gets there; keep such a function for the computer with `@When(os != "none")`.

The smallest programs need no heap and no tasks. With `runtime = "freestanding"`, the compiler proves that `main` neither allocates nor waits, and names what does. The scheduler and the heap then stay out of the program. `main` waits for its interrupt functions with `rest()`:

```kotlin
import board.{Volatile, rest}

@Interrupt(28) @NoAlloc @NoSuspend
fun blink() {
    unsafe {
        Volatile<u32>(0x4000_0010).write(0)
        Volatile<u32>(0x4002_0014).modify { it ^ 32 }
    }
}

@PanicHandler @NoAlloc @NoSuspend
fun stopped() {
    unsafe { Volatile<u32>(0x4002_0014).write(0) }
}

fun main() {
    while true {
        rest()
    }
}
```

`@PanicHandler` marks the function that runs when a program stops by a failure, with tasks or without: to turn a motor off, or to start the chip again.

`print` writes to the debug probe or the emulator. A stack that overflows, a full memory and a deadlock each stop the program with a message.

## The same program everywhere

The program below touches the places where programs usually differ between systems: paths, files and line endings, integer sizes, floating-point results, text encoding and time zones. It prints the same output on macOS, Linux and Windows, on x64 and arm64:

```kotlin dovy
import fs
import time.{Instant, TimeZone}

fun main() {
    // Paths: `fs.join` uses the right separator for the system.
    let dir = "dovy-portable"
    _ = fs.createDir(dir)
    let file = fs.join(dir, "notes.txt")
    _ = fs.writeText(file, "first\nsecond\nthird\n")
    print(fs.readLines(file).ok() ?? [])
    _ = fs.remove(file)
    _ = fs.removeDir(dir)

    // Integers have fixed sizes: the same overflow on every processor.
    let big: i32 = 2_000_000_000
    let sum = catchFailure { big + big }
    print(sum.ok() == null)

    // Floats follow IEEE 754 exactly: the same digits everywhere.
    print(0.1 + 0.2)
    print(1.0 / 3.0)

    // Text is UTF-8 everywhere.
    let word = "Grüße, 世界"
    print("${word.byteCount} bytes, ${word.charCount()} characters")

    // The time-zone database is built into the program.
    let launch = Instant.parse("2026-07-01T12:00:00Z") ?? return
    print(launch.inZone(TimeZone("Asia/Tokyo")))
    print(launch.atZone("America/Sao_Paulo"))
}
```

```text
[first, second, third]
true
0.30000000000000004
0.3333333333333333
15 bytes, 9 characters
2026-07-01T21:00:00+09:00[Asia/Tokyo]
2026-07-01T09:00:00-03:00[America/Sao_Paulo]
```

| Area | What Dovy keeps the same |
|---|---|
| Integers | Fixed sizes (`Int` is 64 bits, `i32` is 32, everywhere); overflow fails on every target, in every build |
| Floats | IEEE 754, with the same rounding; printing gives the shortest text that reads back to the same number |
| Text | UTF-8 everywhere; `byteCount` and `charCount()` mean the same thing on every system |
| Time | The time-zone database is built into the program, so the same instant shows the same local time everywhere, whatever the system's database says |
| Paths | `fs.join` uses the system's separator; `fs.readLines` accepts `\n` and `\r\n`; `os.tempDir()` is the place for temporary files on every system, where `/tmp` is Unix only |
| Sockets | One API over epoll, kqueue and Winsock |
| Threads and fibers | The same scheduler on every system; `DOVY_THREADS` works everywhere |
| Dependencies | C libraries, Python wheels and the Python interpreter are resolved and locked per target |
| Interfaces | Dovy-UI draws the same interface on desktop, web and mobile, when it lands ([User interfaces](19-user-interfaces.md)) |

## What still differs, and how to handle it

- **The file system.** Windows paths are case-insensitive and some names are reserved (`CON`, `NUL`); macOS is case-insensitive by default too. Do not rely on two names that differ only by case.
- **Environment and processes.** `os.env("HOME")` exists on Unix, not on Windows. Read settings through `config.load`, which reads files, environment and arguments the same way everywhere.
- **Line endings in files you write.** `fs.writeText` writes what you give it; write `\n` unless a Windows tool reading the file insists on `\r\n`.
- **Running programs.** `os.run(program, args)` passes each argument as it is, with no shell, so quoting never differs; but the program itself is the system's own (`sh` or `cmd`), and its output on Windows ends lines with `\r\n`. `out` and `err` send each of its two outputs where you want it on every system: collected (the default), to your program's own stream (`os.Redirect.Inherit`), or to a file another fiber can read while the program runs (`os.Redirect.File(path)`). A killed program has `signal` set on Unix; on Windows it simply exits with status 1. Prefer the standard library over shelling out (`fs.walk`, not `find`). See [17.12](../spec/17-standard-library.md#1712-running-programs).
- **Programs that keep running.** `os.start` gives a `Process` whose pipes, `wait`, `kill` and `close` work alike everywhere. `signal(15)` is Unix only (`Unsupported` on Windows, where `kill()` is the one way to end a program), a killed program's status is minus the signal on Unix and 1 on Windows, and ending a shell does not end what the shell started: start the program itself, or pass `group = true`, which ends a program and everything it started on every system.
- **Being asked to end.** `os.awaitShutdown()` answers `Interrupt` for Ctrl-C and `Terminate` for `SIGTERM` on Unix; on Windows `Interrupt` is Ctrl-C or Ctrl-Break and `Terminate` the console closing, logoff or shutdown, after which the system gives the program a few seconds. Write the shutdown once against the two cases, not against signal numbers.
- **Signals as events.** `os.signals(Signal.Hangup)`, `Signal.User1` and `Signal.User2` exist on Unix only. On Windows the call works and no arrival ever comes, so a program that reloads on `SIGHUP` needs another way to be told there, such as a request on a local socket.
- **Links and permissions.** `fs.symlink` needs administrator rights or developer mode on Windows, so handle `PermissionDenied` and fall back to a copy. `fs.setMode(path, 0o755)` marks a file executable on Unix; Windows has no such bit and keeps only read-only (a mode without `0o200`). See [17.10](../spec/17-standard-library.md#1710-files-bytes-and-memory-for-systems-software).
- **File locks.** `file.lock()`, `tryLock()` and `unlock()` behave alike everywhere: advisory, owned by the open file, given back when it closes or the program ends. Make a shared lock exclusive by unlocking first, which is what Windows requires. Do not rely on them over a network file system. See [17.10](../spec/17-standard-library.md#1710-files-bytes-and-memory-for-systems-software).
- **Archives.** Do not run `tar`: it is missing or different on some systems. `archive.unpackTar(compress.gunzip(bytes)?, dest, strip = 1)` unpacks a `.tar.gz` the same way everywhere and writes nothing outside `dest`. See [17.13](../spec/17-standard-library.md#1713-archives).
- **The standard streams.** `fs.stdin()`, `fs.stdout()` and `fs.stderr()` are your program's input and outputs as files on every system, with bytes as they are: Windows does not turn `\n` into `\r\n` in them. Use them instead of opening `/dev/stdin` or `/dev/stdout`, which exist only on Unix. See [17.10](../spec/17-standard-library.md#1710-files-bytes-and-memory-for-systems-software).
- **Code that must differ by platform**, such as a C library that exists on one system only, goes in its own package with a `[c-dependencies]` entry limited to the targets that have it (`targets = ["linux-x64"]`).
- **A function that differs by platform** is declared once per platform under `@When`. Only the declaration whose condition holds is compiled, so the others may call what exists only on their own system:

```kotlin dovy
import os

@When(os = "windows")
fun configDir(): String = os.env("APPDATA") ?? "."

@When(os != "windows")
fun configDir(): String = "${os.env("HOME") ?? "."}/.config"

fun main() {
    print(configDir().byteCount > 0)
}
```

```text
true
```

  `@When` also tests the architecture (`arch = "arm64"`), the profile (`profile = "release"`), a feature (`feature = "tracing"`) and whether tests are compiled (`@When(test)`), combined with `and`, `or` and `not` ([12.7](../spec/12-modules-and-packages.md#127-features-and-conditional-compilation)). A misspelt system, `os = "linx"`, is a compile error.

## One file to ship

A build is one executable that starts in milliseconds and needs nothing installed: no runtime, no virtual machine, and, for programs that use Python, the pinned interpreter and packages shipped next to it. Release builds carry their bill of materials, and can be signed ([Security](17-security.md)). The fully static `linux-*-musl` targets run on any Linux distribution, which makes container images as small as the program.

## Testing on several platforms

Build and test on each platform you ship to: the language keeps behaviour the same, but your program's dependencies and the systems' file systems can still differ. A CI matrix is the usual way:

```yaml
jobs:
  test:
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - run: dovy test
      - run: dovy build --release
```

One machine can also run the tests of another target. `dovy test --target linux-arm64` builds the tests for it and runs them under `qemu-aarch64` when it is installed, and `--target windows-x64` runs them under `wine64`; this is how Dovy's own cross-target tests run. Any other program is named in `dovy.toml`, and gets the path of the tests as its last argument:

```toml
[target.linux-arm64]
runner = ["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu"]
```

`dovy test --target linux-arm64 --no-run` only builds the tests and prints their path (`target/test/linux-arm64/<name>_test`), to copy them to a device and run them there.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
