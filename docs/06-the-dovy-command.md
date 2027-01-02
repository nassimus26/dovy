# The dovy command

One command does everything: it builds, runs, tests, formats and documents programs, and it is also the package manager. There is no separate tool to install. This page lists the commands and the `dovy.toml` manifest; `dovy <command> --help` gives every option of a command.

## Build and run

| Command | What it does |
|---|---|
| `dovy new <name>` | Creates a project in a new directory |
| `dovy run [file] [-- args]` | Builds and runs; arguments after `--` go to the program |
| `dovy run --watch` | Builds and starts the program again at every change; a build that fails leaves the last one running |
| `dovy task [name]` | Runs a command the project named under `[tasks]`; without a name, lists them |
| `dovy build [file]` | Builds an executable: `target/dev/<name>`, or `target/release/<name>` with `--release` |
| `dovy check [file]` | Checks for errors without generating code: the fastest feedback (`--json` for tools; `--group`, `-p` for the members of a workspace, several at once: `--jobs N`) |
| `dovy fix [file]` | Applies the fixes that keep what the program does, and lists the others |
| `dovy check --facts [NAME]` | Lists the [conditions](08-language-guide.md#conditions-the-compiler-checks) that are proved, and those checked when the program runs |
| `dovy check --costs NAME` | Lists the copies, allocations, locks and checks of a function that its text does not show ([Performance](18-performance.md#what-a-function-costs)) |
| `dovy run --record`, `dovy replay FILE` | Records a run, then runs it again the same way ([Testing](14-testing.md#a-failure-that-shows-once-record-it)) |
| `dovy targets` | Lists the targets and whether this `dovy` can build for each |
| `dovy toolchain list` | Lists the releases of Dovy (GitHub and the dovy.cc mirror) and the downloaded ones, and which fit `[package] dovy`; `--all` adds pre-releases and nightly builds |
| `dovy toolchain install [VERSION]` | Downloads a release into `~/.dovy/toolchains/VERSION`, checked against its SHA-256: a version, `latest` or a requirement such as `0.3`; none means the newest that fits `dovy.toml` |
| `dovy toolchain use [VERSION]` | Makes a version the `dovy` in `~/.dovy/bin`, downloading it if needed; `remove` and `which` delete one or print its path ([Toolchains](24-tools-and-plugins.md#toolchains-download-a-version-of-dovy)) |
| `dovy toolchain mlir` | Downloads MLIR's tools for this version of `dovy`, on Linux, with which builds compile `@Fused` functions ([Fused functions](13-ai-and-numbers.md)) |

Useful build options:

| Option | Effect |
|---|---|
| `--release` | Optimized build through LLVM |
| `--target <name>` | Builds for another target, such as `linux-arm64` or `wasm32-wasi` |
| `-o <path>` | Writes the executable somewhere else |
| `--cpu <level>` | Instruction-set baseline of release code: `native`, `x86-64-v3`, `apple-m1`... |
| `--pgo <file.dovyrec>` | Profile-guided optimization with what `dovy profile cpu` recorded of a running program; repeat it, or name a directory, for several recordings |
| `--pgo auto` | The same with the project's `bench` blocks, run and recorded by the build |
| `--pgo record` / `--pgo <dir>` | The same with exact counts: build a program that records a profile, then build with it |
| `--explain` | Writes what the optimizer did, line by line, and why it did not |
| `--size-report` | Lists what the binary contains and why each part is there |
| `--timings` | Says how long each phase of the build took |
| `--features a,b` / `--no-default-features` | Chooses the project's features (those of a dependency are chosen in `dovy.toml`) |
| `--offline` | Uses only the cache and `vendor/`, never the network |

### Working on a service: `run --watch` and tasks

`dovy run --watch` is the loop of working on a program that keeps running. It builds and starts the program, then watches its sources, `dovy.toml`, `config/` and `migrations/`:

```text
$ dovy run --watch
[shop] started
listening on 8080
[shop] change seen, building
[shop] restarted
listening on 8080
[shop] change seen, building
error: cannot find `ordr`
 --> src/orders.dovy:41:12
[shop] not restarted: the build failed; the last build keeps running
```

- The change is built while the program keeps running. Only a build that succeeds replaces it, so a line half typed never takes the service down.
- The old program is asked to end as a deploy would ask it (`SIGTERM`), and has five seconds. A server that uses `serveUntilShutdown` answers the requests it has first ([web services](10-web-services.md#stopping-in-order)).
- What follows `--` goes to the program at each start: `dovy run --watch -- --port 9000`.
- Ctrl-C ends both.

Name the commands a project runs often under `[tasks]`, so that nobody has to remember them:

```toml
[tasks]
dev = "run --watch"
seed = ["run", "tools/seed.dovy", "--", "the first shop"]   # a list when a word holds a blank
ci = "task checks"                                           # a task may run another
checks = "test --release"
```

```text
$ dovy task
checks  dovy test --release
ci      dovy task checks
dev     dovy run --watch
seed    dovy run tools/seed.dovy -- the first shop
$ dovy task dev
[shop] started
```

A task is a `dovy` command, not a shell line, so it does the same on Windows, macOS and Linux; a step that needs another program is a Dovy script the task runs. It runs in the directory of the `dovy.toml` that declares it, from anywhere in the project, and a member of a workspace has the workspace's tasks too.

A build whose inputs did not change is skipped: `dovy build` and `dovy run` keep a fingerprint of every source file, embedded file, C header and library, option and `DOVY_*` variable, and of the `dovy` executable itself, and reuse the executable when they all match.

### Scripts

A `.dovy` file outside any project runs by itself, and without a `main` its statements run from top to bottom, with `args` in scope:

```dovy no-run
#!/usr/bin/env dovy
// Greets whoever is named.
//! dep: greet = { path = "../libs/greet" }

import greet.words.{greeting}

let who = args.first ?? "you"
print(greeting(who))
```

```text
$ dovy run tools/hi.dovy -- Dana
hello, Dana
```

- A `//! dep:` line among the comments at the top declares a dependency, written as in `[dependencies]` of `dovy.toml`: a version (`//! dep: http = "2.1"`), a path, a Git repository. The exact versions are locked in `hi.dovy.lock` beside the script: commit it.
- The first run builds the script; the next ones start the build that was kept, in a few milliseconds, until the script, a dependency or an option changes. `dovy cache clean` removes the kept builds.
- With `#!/usr/bin/env dovy` as its first line and the executable bit, the file runs as `./hi.dovy Dana`: the words after it are the script's, unless the first starts with `-` (`./hi.dovy -- --verbose`). `#!/usr/bin/env -S dovy run` works too, but not `#!/usr/bin/env dovy run`, which Linux's `env` reads as a program named `dovy run`.
- `dovy fmt`, `dovy check` and `dovy build` take a script like any file, and a task runs one: `seed = "run tools/seed.dovy"`.

### What the compiler knows

`dovy check --facts` lists each index, division, conversion and condition of your program, with the reason it is safe:

```kotlin dovy
// file: marks/src/main.dovy
fun average(marks: List<Int>): Int
    requires marks.count > 0
{
    return marks.sum() / marks.count
}

fun report(marks: List<Int>, i: Int) {
    if marks.isEmpty { return }
    print("average ${average(marks)}")
    print("mark ${marks[i]}")
}

fun main() {
    let marks = [12, 15, 18]
    report(marks, 0)
    report(marks, 2)
}
```

```text
marks$ dovy check --facts
src/main.dovy
  average
     5  proved   marks.sum() / marks.count  1 <= marks.count (line 3)
  report
    10  proved   average(marks)             marks.count != 0 (line 9)
    11  proved   marks[i]                   the call (line 16), the call (line 17)
1 file: 3 conditions, 3 proved, 0 checked
```

A line that says `checked` is tested when the program runs, and tells you what is missing to prove it.

The same knowledge finds tests that are of no use:

```kotlin dovy
// file: lamp/src/main.dovy
type Percent = Int where it in 0..100

fun describe(light: Percent): String {
    if light < 0 {
        return "broken"
    }
    return if light == 0 then "off" else "on at $light%"
}

fun main() {
    print(describe(40))
}
```

A `Percent` is never below 0, so the build warns: `this test is always false`. `dovy fix` removes the test for you, and the editors offer the same. To keep one, write `@Suppress("known-condition")` on the function.

## Test, format and document

| Command | What it does |
|---|---|
| `dovy test` | Runs `test` blocks, `*_test.dovy` files and `tests/`, in parallel (in a workspace: `--group`, `-p`; the members' tests are built at once and run one member after the other) |
| `dovy test --release` | The same tests against the optimized build |
| `dovy test --watch` | Runs the tests again at every change, until stopped |
| `dovy test --changed` | Only the tests that uncommitted changes can affect |
| `dovy test --doc` | Only the examples in `///` comments, which every `dovy test` also runs |
| `dovy test --coverage` | Also writes `target/test/lcov.info`; `--coverage-min 80` fails below 80% |
| `dovy bench` | Runs the `bench` blocks in release mode; `--save`, `--compare NAME` (saved results, or a branch), `--check`, `--forks N` ([guide](14-testing.md#performance-tests-and-benchmarks)) |
| `dovy test --cpu-profile` | Records where each test spends its time, in `target/test/profiles/`; `dovy bench` takes it too |
| `dovy test --format teamcity` | Output that editors read to build their test tree |
| `dovy test --target linux-arm64` | The tests built for another target, run through qemu, wine or the target's `runner` in `dovy.toml`; `--no-run` only builds them |
| `dovy fmt` | Formats every file in the one style; `--check` only reports |
| `dovy doc` | Writes the documentation of the project; `--openapi` writes its HTTP API |

## Dependencies

Dependencies are packages of the registry, Git repositories with semver tags, or local paths. `dovy.toml` says what you want and `dovy.lock` pins the exact commit and checksum of every package, so every build of the same lock file uses the same code. Commit both.

| Command | What it does |
|---|---|
| `dovy add postgres` | Adds the newest version of a registry package (`dovy search <words>` finds them) |
| `dovy add github.com/acme/orm@0.9` | Adds a dependency (`--path ../lib` for a local one, `--dev` for tests only, `--optional` for one a feature enables) |
| `dovy remove orm` | Removes a dependency |
| `dovy update [names]` | Moves to the newest versions the requirements allow |
| `dovy outdated` | Shows newer versions, including those the requirements exclude |
| `dovy tree` | Shows the dependency graph (`--json` for tools); an optional dependency is marked, with `left out` when no feature asked enables it |
| `dovy why <name>` | Shows which packages pull a package in |
| `dovy fetch` | Downloads every locked dependency into the cache |
| `dovy vendor` | Copies every dependency's source into `vendor/` |
| `dovy cache` | Manages the dependency cache |

The [dependencies tutorial](../tutorials/10-dependencies.md) walks through them.


### The registry

The default registry's index is [github.com/nassimus26/dovy-index](https://github.com/nassimus26/dovy-index), with a [search page](https://nassimus26.github.io/dovy-index/). It holds no code: each entry points to a package's repository, tag, commit and checksum, so a registry package locks exactly as a Git one does. First published: `ui`, `postgres`, `mysql`, `sqlite`, `mongo`, `migrate`, `kafka`, `xgboost`, `lightgbm`, `onnxruntime`, `keystore_java`; then `dovy3d`, `jobs`, and the windows of Dovy-UI, `uishellmac`, `uishellwindows` and `uishelllinux` ([Getting started](../products/ui/docs/getting-started.md)). Dovy 0.4.0 and later read it by default; with 0.3.0, set `DOVY_REGISTRY=https://github.com/nassimus26/dovy-index`.

Before a release, `dovy check --compatibility 1.4.0` compares the package with that version and says what breaks the programs that use it: a function removed or with another signature, one that newly waits or takes a lock. A breaking change needs a new major version, and `dovy release` refuses it in any other ([spec 33.5](../spec/33-costs-states-compatibility.md#335-compatibility-checked-by-the-compiler)).

To publish a package: `dovy release 1.0.0 --push` tags and pushes the version, then `dovy publish` checks the tag and opens the pull request that adds its entry to the index ([spec 12.4](../spec/12-modules-and-packages.md#the-registry)).

## Release and operations

| Command | What it does |
|---|---|
| `dovy sbom <program>` | Prints the bill of materials of a built program |
| `dovy explain wrappers <file>` | Lists every wrapped function of the file with the annotations around it, those switched off included |
| `dovy explain annotations` | Lists the annotations that stand for a standard one, the switches of the configuration by profile, and the methods left out of an annotation of their type |
| `dovy explain security <file>` | Lists every route of the program and who may call it |
| `dovy audit` | Lists the named facts the program trusts, the package that answers for each and the functions that give it |
| `dovy security key new` | Makes an API key and the record to store |
| `dovy sign` / `dovy verify` | Signs a build with ML-DSA-65 and Ed25519, and checks the signature |
| `dovy db` | Database migrations, and the SQL of repositories |
| `dovy cluster` | What a build lets other nodes call; compares two builds before a rolling upgrade |
| `dovy migrate` | Moves code from another language (Python today) |

## Editors

| Command | What it does |
|---|---|
| `dovy lsp` | The language server: errors, completion, navigation, rename |
| `dovy dap` | The debug adapter, on top of LLVM's `lldb-dap` |

The VS Code and IntelliJ extensions start both for you.

## A running program

| Command | What it does |
|---|---|
| `dovy monitor` | The Dovy programs that run on this machine |
| `dovy monitor PID` | A live console for one of them: processor, memory, fibers, scheduler and waits, the live memory by type, the tree of tasks and the profilers, chosen with a letter and Enter; `--web` for the same as a page |
| `dovy monitor PID --once`, `--stacks`, `--tasks`, `--memory` | One look: the figures, the stack of every fiber, each fiber under the one that started it, the live memory by type |
| `dovy profile cpu PID` | Where its time goes, with a flame graph; `wall` for where every fiber is, waiting ones too, `locks` for what fibers wait for and who held the locks, `memory` for what allocates and stays live (two such recordings compare with `dovy profile diff`); `cpu --wall` for the processor's time and the waits together |
| `dovy profile heap PID` | A snapshot of everything that lives, and what holds it, while the program stops for an instant only; two snapshots compare with `dovy profile diff` |
| `dovy profile KIND -- PROGRAM` | Starts a built program and records it from its start to its end |
| `dovy profile dump PID` | What the flight recorder kept of its last moments: where it ran, waited and allocated, its memory and its fibers (`dovy profile memory` measures exactly how much each place allocates) |
| `dovy profile show`, `diff`, `export` | Read a recording, compare two, write pprof, speedscope, OTLP, folded stacks or, of the flight recorder, Chrome's trace format; `show FILE --source DIR` prints the source with what each line weighs |
| `--remote URL` in place of `PID` | A program on another machine, which must serve its diagnostics ([guide](11-application-services.md)) |

These work on macOS, Linux and Windows.

## The manifest: dovy.toml

```toml
[package]
name = "shop"
version = "0.3.0"
edition = "2027"
description = "Order service"
license = "MIT OR Apache-2.0"

[dependencies]
http = "github.com/dovy-lang/http@1.4"                      # newest tag compatible with 1.4
orm = { git = "github.com/acme/orm", version = "=0.9.3" }   # one exact version
tools = { git = "github.com/acme/tools", branch = "main" }  # follows a branch
utils = { path = "../utils" }                                # a local package

[dev-dependencies]                                           # only for tests
testcontainers = "github.com/dovy-lang/testcontainers@0.5"

[features]
default = ["json"]
json = []

[profile.release]
lto = true

[tasks]                                                      # `dovy task dev`
dev = "run --watch"
```

| Section | What it holds |
|---|---|
| `[package]` | Name, version, edition, description, licence |
| `[dependencies]` | Dovy packages: short form `repo@version`, or a table with `git` and one of `version`, `tag`, `branch`, `rev`; or `path` |
| `[dev-dependencies]` | Packages that only tests use |
| `[features]` | Optional parts of the package and what each enables |
| `[gpu]` | Kernels in CUDA C++, HIP or Metal's language built with the program: `sources`, and `include`, `cuda` and `rocm` for what to compile them for; `dev.built("package.file")` loads them |
| `[patch]` | Replaces a package everywhere in the graph, for example with a local checkout |
| `[profile.release]` | Release build settings |
| `[profile] flight-recorder` | `false` turns the flight recorder off in this program; `{ rate = 50, size = "8 MB" }` sets how many times a second it looks at the stacks (1 to 100, usually 20) and how much it keeps (1 MB to 64 MB, usually 2 MB). A program that never waits and starts no task has no recorder |
| `[profile] monitor` | `false` builds the program without what answers `dovy monitor` and `dovy profile`, and without the flight recorder: it is 55 to 75 KB smaller, and those commands say that it does not answer |
| `[workspace]` | Several projects built together, with one `dovy.lock` at the workspace's root (a package that several members use is locked at one version for all of them) and one build cache; `[workspace.groups]` names sets of members |
| `[c-dependencies]` | C and C++ libraries from vcpkg, Conan, Git or the system |
| `[python-dependencies]`, `[python]` | PyPI packages, and the pinned Python they run on |
| `[java-dependencies]` | Maven packages |

Code reads the features of the build at compile time, with `Feature.enabled(name)`, and the target with `Target.os()` and `Target.arch()`: in a constant, in `@Component(when = ...)`, or in the condition of a `comptime if`, which compiles only the branch the build takes. `dovy build --features search` turns a feature on; `--no-default-features` leaves out the `default` list.

A package's features are its own, and a dependency gets its features from the packages that use it:

```toml
[dependencies]
postgres = { version = "0.9", features = ["tls"] }         # its defaults, and `tls`
json     = { version = "1.4", default-features = false }   # only what is asked for

[features]
fast = ["json/simd"]     # `--features fast` also enables `simd` of `json`
```

A dependency is compiled once, with every feature any of its users asks for, so a feature should only add to a package. Asking for a feature the dependency does not declare is an error that lists the ones it has. `dovy add postgres --features tls` writes the entry for you.

A dependency marked `optional = true` (`dovy add redis --optional`) is left out of the build until a feature asks for it. Its key is a feature of your package: `--features redis`, or a feature that lists `redis` or `redis/cluster`, brings it in, and the code that uses it sits under `@When(feature = "redis")`. The lock file pins it either way.

```dovy
const SEARCH: Bool = Feature.enabled("search")

fun storage(): String {
    comptime if Target.os() == "windows" {
        return "%APPDATA%"
    } else {
        return "~/.local/share"
    }
}

fun main() {
    print(if SEARCH then "with search" else "without search")
    print(storage().byteCount > 0)
}
```

Version requirements follow semver: `1.4` means any `1.x` from `1.4.0`, `=1.4.3` exactly that one, `>=2.0` anything from `2.0.0`.

The full rules are in [chapter 12 of the specification](../spec/12-modules-and-packages.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
