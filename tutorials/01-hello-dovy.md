# Hello, Dovy

**Level 1 · Beginner.** You install the `dovy` tool, create a project, run your first program, and learn how a Dovy program starts.

## Install the tool

Install `dovy` the way that fits your system:

| System | Command |
|---|---|
| macOS (Homebrew) | `brew install nassimus26/dovy/dovy` |
| macOS, Linux (script) | `curl -fsSL https://dovy.cc/install.sh \| sh` |
| Debian, Ubuntu (apt) | `curl -fsSL https://dovy.cc/apt.sh \| sudo sh` then `sudo apt install dovy` |
| Fedora, RHEL (dnf) | `sudo curl -fsSLo /etc/yum.repos.d/dovy.repo https://nassimus26.github.io/dovy-packages/rpm/dovy.repo` then `sudo dnf install dovy` |
| Windows (PowerShell) | `irm https://dovy.cc/install.ps1 \| iex` |
| Windows (Scoop) | `scoop bucket add dovy https://github.com/nassimus26/dovy-packages` then `scoop install dovy` |
| Windows (winget) | `winget install NassimMoualek.Dovy` (once Microsoft has accepted the package) |
| macOS, Linux (Nix) | `nix profile install github:nassimus26/dovy-packages` |
| Docker | `docker run --rm -v "$PWD":/work ghcr.io/nassimus26/dovy run` |

Then check that it runs:

```bash
dovy --version
```

The [download page](../docs/24-tools-and-plugins.md#install-the-dovy-command) explains each way, and building from source. `dovy` links programs with your platform's linker: the Xcode command line tools on macOS (`xcode-select --install`), a C toolchain (`build-essential`) on Linux, or the Visual Studio Build Tools on Windows.

## Create a project

```bash
dovy new hello
cd hello
```

`dovy new` writes a manifest, `dovy.toml`, and one source file, `src/main.dovy`. A program starts at the function `main` of that file. Replace its content with:

```kotlin dovy
// file: hello/src/main.dovy
fun main() {
    let name = "Ada"
    var visits = 1
    visits += 1
    print("Hello, $name")
    print("$name came back: ${visits} visits, ${visits * 10} points")
}
```

And run it:

```text
hello$ dovy run
Hello, Ada
Ada came back: 2 visits, 20 points
```

## What you just wrote

- `fun main()` declares a function. There is no class around it, and no semicolons anywhere.
- `let` binds a name once; `var` declares a variable you can change. Use `let` unless you need to change it.
- `print` writes a line. Inside a string, `$name` inserts a value and `${...}` inserts any expression.
- Types are inferred: `name` is a `String` and `visits` an `Int`, without saying so.

## The commands you will use every day

| Command | What it does |
|---|---|
| `dovy run` | Builds the project and runs it |
| `dovy build` | Builds an executable in `target/dev/` |
| `dovy check` | Finds errors without building: the fastest feedback |
| `dovy test` | Runs the project's tests (level 9) |
| `dovy fmt` | Formats the code in the one standard style |

A single file works without a project too: `dovy run shapes.dovy`.

The executable `dovy build` writes is a native program. It needs no virtual machine and nothing installed next to it. `dovy build --release` optimizes it fully.

## When something is wrong

The compiler points at the exact place, and often says how to fix it:

```text
error: cannot find `nmae`
 --> src/main.dovy:5:20
  |
5 |     print("Hello, $nmae")
  |                    ^^^^
  |
help: did you mean `name`?
```

A bug found while the program runs, such as an index out of range or an integer overflow, stops the program with a message and the line where it happened.

Next: [Values and types](02-values-and-types.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
