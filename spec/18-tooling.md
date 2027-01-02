# 18. Tooling

[Back to the index](../SPEC.md)

One tool for everything is **Locked**. The details are **Locked** as well.

## 18.1 The `dovy` command

| Command | Does |
|---|---|
| `dovy new <name>` | Create a project. `--template` picks a starting point: `app` (the default), `lib`, `web`, `cli`, `wasm-web`, `python`, `c` |
| `dovy init` | Turn the current directory into a project |
| `dovy task <name>` | Run a task declared under `[tasks]` in `dovy.toml`, such as `dev = "run --watch"` or `seed = "run tools/seed.dovy"`; `dovy task` lists them (below) |
| `dovy db new` / `migrate` / `status` | Manage database migrations; [chapter 24](24-conveniences.md#246-databases) |
| `dovy upgrade` | Update the `dovy` tool itself |
| `dovy run` | Build and run. `dovy run script.dovy` runs a single file. The exit status is the program's; when a signal stopped it, `dovy run` says which (`the program was stopped by SIGSEGV (segmentation fault)`) and exits with 128 plus its number, as a shell does |
| `dovy build` | Build. `--release` for an optimized binary, `--target` to cross-compile |
| `dovy targets` | List the targets and what each still needs on this machine ([23.4](23-targets-and-execution.md#234-cross-compilation)) |
| `dovy check` | Type-check without generating code; the fastest feedback. `--watch` checks again on every change, incrementally; `--effects NAME` prints what the functions called `NAME` may do and through which call: park, allocate, fail, hold a lock, take other classes' locks ([11.6](11-concurrency.md#116-shared-class)); without a name, one line for each function of the project that has a mark or takes a function ([34.6](34-effects.md#346-the-listing)); `--costs NAME` prints what each of their lines costs, the copies of buffers, allocations, boxes, dynamic calls, locks and parks, and `--deep` adds the functions they call ([33.1](33-costs-states-compatibility.md#331-costs-made-visible)); `--compatibility TAG` compares the public API with an earlier version of the package and says what breaks its users ([33.5](33-costs-states-compatibility.md#335-compatibility-checked-by-the-compiler)); `--python-types` lists the names of Python modules used through `dyn`, and where their types would come from ([15.3](15-interop.md#153-python)) |
| `dovy test` | Run tests; [chapter 19](19-testing.md) |
| `dovy bench` | Run benchmarks |
| `dovy fmt` | Format the project |
| `dovy lint` | Run the lints; `--fix` applies the automatic fixes |
| `dovy fix` | Apply compiler suggestions; `--edition` migrates to the next edition |
| `dovy doc` | Generate HTML documentation; `--open` to view it |
| `dovy repl` | Interactive session |
| `dovy add` / `remove` / `update` / `outdated` | Manage dependencies from GitHub and other Git hosts; [chapter 12](12-modules-and-packages.md#124-dependencies-versions-and-resolution) |
| `dovy tree` / `why` | Show the dependency graph; `dovy tree --json` lists the packages with their versions, their source directories and whether the build with the features asked uses them ([12.7](12-modules-and-packages.md#127-features-and-conditional-compilation)), for editors; `dovy tree --native` lists each Python package, the library of Dovy's own that replaces it, and the names the program takes from each ([15.10](15-interop.md#1510-native-dovy-libraries-first)) |
| `dovy fetch` / `vendor` | Download locked dependencies; copy them into `vendor/` for offline builds |
| `dovy cache clean` | Empty the machine's package cache |
| `dovy audit` | List what the program trusts, and check dependencies against known vulnerabilities |
| `dovy licences` | Print the licence notices a distributed build must include (Dovy's and every linked dependency's); `--check` against the project's allowed licences ([26.7](26-evolution.md#267-licence)) |
| `dovy release` | Check the public API and create the version tag |
| `dovy publish`, `dovy search` | Propose a released version to the registry, and search it ([12.4](12-modules-and-packages.md#the-registry)) |
| `dovy migrate` | Translate a Java, Python, PHP or Rust project; [chapter 16](16-migration.md) |
| `dovy bind` | Generate bindings for a C, C++ or Rust library, [chapter 15](15-interop.md), or the registers of a chip from its SVD file, [chapter 23](23-targets-and-execution.md) |
| `dovy sbom` / `sign` / `verify` | Print the bill of materials of a binary; sign an output with its bill of materials and provenance, and check them (18.12) |
| `dovy blame` | Show the original source line of a migrated declaration; [16.8](16-migration.md#168-source-maps) |
| `dovy profile` | Run under the CPU, memory, lock or task profiler, or attach to a running program; [20.9](20-debugging.md#209-profiling) |
| `dovy monitor` | Watch a running program live: memory, CPU, fibers, scheduler, heap snapshots and the profilers, in the terminal or a web page; [20.10](20-debugging.md#2010-runtime-metrics-and-monitoring) |
| `dovy debug core <file>` | Open a core file with fibers and readable values; [20.7](20-debugging.md#207-post-mortem) |
| `dovy cluster check` / `status` | Prove two builds can run side by side in a rolling upgrade; inspect a running cluster ([23.10](23-targets-and-execution.md#2310-clusters)) |
| `dovy lsp` / `dovy dap` | Language server and debug adapter, started by editors |
| `dovy clean` | Remove build output |
| `dovy explain E0412` | Explain an error code with an example |

**Tasks.** A project names the commands it runs often under `[tasks]` in `dovy.toml` ([12.3](12-modules-and-packages.md#123-the-manifest)), and everyone who works on it runs them the same way.

```toml
[tasks]
dev = "run --watch"
seed = ["run", "tools/seed.dovy", "--", "the first shop"]
ci = "task checks"
checks = "test --release"
```

- A task is a `dovy` command, written without `dovy`: a string split at its blanks, or the list of its words when one holds a blank. `dovy task dev` runs `dovy run --watch`. It is not a shell line: there are no pipes, variables or `&&`, so a task does the same on every system. A step that needs another program is a Dovy script the task runs (`dovy run tools/release.dovy`, [18.7](#187-repl-and-scripts)), which starts it with `os.run`.
- `dovy task` without a name lists the tasks with their commands. An unknown name is an error that lists them.
- `dovy task NAME -- WORDS` adds `WORDS` after the task's own: `dovy task dev -- --release` runs `dovy run --watch --release`.
- A task runs in the directory of the manifest that declares it, wherever in the project `dovy task` was typed, with the exit status of its command.
- In a workspace ([12.6](12-modules-and-packages.md#126-workspaces)) a member has its own tasks and the workspace's: the manifests from the working directory up are read, and the nearest that declares the name wins.
- A task may run another (`ci` above). One that comes back to itself is refused: ``the task `a` runs itself: a → b → a``.
- A name is made of letters, digits, `-`, `_`, `.` and `:`. A task that is not a string or a list of strings stops every command that reads the manifest.
- Status: implemented in both compilers, tested by the `selfhost_unit` test `dovyc_runs_tasks_and_watches_runs_as_dovy_does`.

The tool is one static binary with no dependencies. It contains the compiler, the Cranelift and LLVM backends, the formatter, the test runner, the language server and the package manager. The MLIR backend for tensors and GPU kernels is a toolchain component, which `dovy toolchain mlir` fetches and checks against its SHA-256, pinned to the compiler's version ([21.8](21-implementation.md#what-is-given-up)).

## 18.2 Diagnostics

```
error[E0412]: this value may be null
  --> src/orders/pricing.dovy:42:17
   |
41 |     let user = repo.find(id)
   |                ------------- `find` returns `User?`
42 |     let name = user.name
   |                 ^^^^ `user` is `User?` here
   |
help: handle the missing case
   |
42 |     let name = user?.name ?? "unknown"
   |
```

- Every error has a code, a primary location, the related locations that explain it, and a suggested fix when one exists.
- The compiler reports as many independent errors as it can in one run.
- A misspelled name gets a "did you mean" suggestion, from the names in scope and from importable packages, with the import to add.
- Suggestions are machine-applicable: `dovy fix` and the editor apply them.
- Every fix has a class. A `proven` fix keeps what the program does: removing an unused import, renaming an unused binding to `_name`, dropping a `@MustUse` result with `let _ =`. `dovy fix` applies those alone, again until none is left. A `compiles` fix makes the problem go away but changes what the program does or exposes (another name for a misspelled one, arms added to a `match`, `pub`, `weak`, a class made a `value`), so someone has to choose it: `dovy fix` lists them, and `dovy fix --compiles` applies one when it is the only fix of its problem. `--dry-run` changes no file.
- Output is available as JSON for other tools: `dovy check --json` prints every problem, the checker's and the lints, with its place, message, help and fixes (title, class, edits), and `cause`, the index of the first problem with the same message and help, which the same change fixes (a name missing at each of its uses). Agents repair a program in one round from it: apply the `proven` fixes, choose among the others, once per cause. `dovy check --facts --json` prints the conditions of the program instead, each with its place, its kind, whether it is proved or checked, and the facts that decide it ([32.12](32-facts.md#3212-the-listing)).
- Status: implemented for the fixes the editor offers, in both compilers (`src/compiler-rs/dovy_cli/src/fix.rs`, `src/compiler/src/fix.dovy`; tests `fix.rs` and `selfhost_lsp.rs`, which checks that both give the same JSON, fixes and files).

## 18.3 Formatter

`dovy fmt` has one style and no options. It sorts imports, uses four-space indentation, a 100-column limit and trailing commas in multi-line lists. Formatting never changes meaning, and formatted code formats to itself. Projects do not debate style.

- **Line breaks are the author's.** The formatter keeps every line break, with at most one blank line in a row and none just inside braces. It adds breaks only to bring code under 100 columns: after the `=` of a declaration when the rest then fits, otherwise by putting each element of the longest `()` or `[]` list on its own line. A comment at the end of a line does not count toward the limit.
- **A list is on one line or one element per line.** Once one element of an argument, parameter, list or map literal starts a line, every element does, the closing bracket gets its own line, and the last element a trailing comma. A list on one line has none.
- **Indentation** is four spaces per open bracket; a continued line (after `=`, a binary operator, or starting with `.`) gets one more level, and the links of a method chain line up under it.
- **Spaces** follow one rule per token pair: around binary and assignment operators and `->`, after `,` and `:`, none inside `()` and `[]` or around `.`, `?.`, `..` and type arguments, ` : ` before a parent list (`class Car(...) : Drivable`). Strings are never touched.
- **Alignment**: the `->` of consecutive one-line `match` arms line up; a comment at the end of a line keeps the author's spacing, so aligned comments stay aligned.
- **Imports** are sorted by path within each group; a blank line separates groups.
- **Safety**: the formatter refuses a file with syntax errors, and checks every result: it must parse to the same tokens, apart from trailing commas and the order of imports. `dovy fmt --check` lists the files that are not formatted and fails, for CI.

## 18.4 Lints

| Level | Meaning | Examples |
|---|---|---|
| Error | Rejected by the compiler | Unused `Result`, a `match` arm that can never match ([8.2](08-control-flow.md#82-match)) |
| Warning | Reported by every build | Unused binding or import, `dyn` in a non-migrated package, deprecated API, a test and an action on a shared object in two steps (`check-then-act`, [33.3](33-costs-states-compatibility.md#333-a-test-and-an-action-in-two-steps)), a loop that nothing can cancel (`unresponsive-cancellation`, [11.4](11-concurrency.md#114-cancellation-and-timeouts)), a call that needs a live object on one that may be closed (`maybe-finished`, [33.2](33-costs-states-compatibility.md#332-a-method-that-needs-a-live-object)), a test whose answer is already known (`known-condition`, [32.13](32-facts.md#3213-messages)) |
| Suggestion | Reported by `dovy lint` | `class` that could be a `value`, `open class` that could be a trait, large value copied in a loop, possible reference cycle, tuple with more than three elements |

A lint is silenced with `@Suppress("name")` on a declaration, or configured for the project under `[lints]` in `dovy.toml`: `unproved-condition = "warn"` or `"deny"` reports each condition that is checked at run time instead of proved ([32.8](32-facts.md#328-when-a-condition-is-not-proved)). `dovy lint --deny warnings` is the usual setting for continuous integration.

## 18.5 Editor support

`dovy lsp` implements the Language Server Protocol, so one implementation serves VS Code, IntelliJ, Neovim, Zed and the rest.

| Feature | |
|---|---|
| Completion | Members, imports, named arguments, `match` arms, annotation arguments, the types of the language and each keyword where it can stand; with the documentation of each name and the arguments of a function to fill in. A name that the file does not import yet, of the project, a dependency or the standard library, comes with its import |
| Navigation | Definition, implementations of a trait, references, call hierarchy, type hierarchy |
| Proofs | On hover of a call, an index, a division, an operator or a value, whether its condition ([32](32-facts.md)) is proved or checked when the program runs, with the facts and their lines; on a clause or a `where`, where it is proved and where it is checked. Inline, only the conditions someone wrote (`requires`, `ensures`, the type of a value) that stay checked: `checked: n > 0`. "Test it first with `require`" on a call, an index or a division that is not proved. The clauses of a function in its hover and its signature help, and their words in completion |
| Information | Types on hover, inferred types and parameter names inline, documentation; for an annotation, the declaration its name means in that file |
| Editing | Rename, extract function or variable, inline, change signature, convert `class` to `value`; put the imports in order, without those nothing uses; fold blocks, imports and comments, and grow a selection |
| Diagnostics | Errors and lints as you type, with quick fixes, which also import an unknown name, add the missing arms of a `match`, implement the missing members of a trait and create the function that a call names; the tests of a file whose answer is known, removed together ([32.13](32-facts.md#3213-messages)) |
| Generated code | Show what `@Derive` and other annotations produced: on an annotation, what that one wrote, the types and declarations beside the type included; on the type, all of it |
| Migration | Show the original Java, Python, PHP or Rust for a migrated declaration |

The language server uses the same incremental queries as the compiler, so it never disagrees with a build. While a program that takes long to check is being changed, completion answers from the last check, moved to where the text is now.

Migrated code: `dovy migrate` writes before each part its source map, `// FILE:FIRST-LAST`, the original's path from the project's directory and its lines (16.8). Hover on that comment shows the original's lines, go to definition opens them, and the `dovy/originalSource` request gives, for any position, the original of the part around it (`uri`, `range`, `language`, `code`).

### The IntelliJ platform plugin

Dovy ships a plugin for the IntelliJ platform, so Android Studio and IntelliJ IDEA support Dovy as a first-class language. The plugin holds no compiler: every answer comes from the `dovy` binary, so the IDE and a build never disagree.

| Feature | How |
|---|---|
| Highlighting, folding, brace matching, commenting | A lexer generated from the grammar of chapter 22, so the editor colours code before the language server starts |
| Everything in the table above | `dovy lsp`, through the platform's Language Server Protocol client |
| Build, run and test | Run configurations for `dovy build`, `dovy run` and `dovy test`, with gutter icons on `main` and on each `test`; failures link to their source lines |
| Debugging | `dovy dap`, through the platform's Debug Adapter Protocol support: breakpoints, stepping, fibers as threads |
| Projects | A new-project wizard; `dovy.toml` recognised as a project; dependencies shown as libraries |
| Toolchain | Finds `dovy` on the path, or downloads and pins the version the project's manifest asks for |
| Android | In an Android Studio project, a Dovy module builds through the Gradle plugin below |

The Gradle plugin, `dev.dovy.android`, makes a Dovy package one module of an Android app. It runs `dovy build --target android-arm64` (and the other Android ABIs the app lists), puts the native libraries into the APK or AAB, and adds the generated Kotlin interface of [23.1](23-targets-and-execution.md) to the module's sources, so Kotlin code calls Dovy functions directly. `./gradlew assembleDebug` and the Run button of Android Studio build the Dovy code with the rest of the app, and the debugger steps from Kotlin into Dovy.

- Status of the IntelliJ plugin (`editors/intellij`, builds against Android Studio 2026.1):
  - The `.dovy` file type, highlighting, brace matching and commenting, from the grammar shared with VS Code.
  - `dovy lsp` through the platform's LSP client.
  - Run configurations for `run`, `build`, `test` and `check`, from gutter icons on `main` and each `test`.
  - Test results as a tree, and debugging through `dovy dap` (breakpoints, stepping, variables, parked fibers as threads).
  - File > New > Project, generated code shown on hover, `dovy.lock` dependencies under External Libraries.
  - It downloads a matching toolchain when none is found, checked against `SHA256SUMS`.
  - Code > Show Original Source for migrated code (16.8).
  - `editors/release-intellij.sh` publishes it to the JetBrains Marketplace.
  - The Gradle plugin `dev.dovy.android` (`editors/gradle-android`): `dovy build --target android-arm64` and `android-x64` for the ABIs the module lists, the Dovy-UI shell's JNI glue built with the NDK's clang, and the libraries and the shell's Java classes added to the module's main source set, so `assembleDebug` packages them; tested with Gradle TestKit. The Kotlin interface of 23.2: from the C header `dovy build` writes, an `object` named after the library (`calc-lib` gives `dovy.calc_lib.CalcLib`, `kotlinPackage` changes the package) with an `external fun` for each `@Export` function, numbers, `Bool`, `c.Str` parameters (as `String`) and pointers (as `Long`) crossing, and its JNI glue (`lib<name>_kt.so`, built by the NDK's clang for each ABI) converting strings on the calling thread; a function with another type is left out with a comment. Tested by compiling the generated Kotlin with the Kotlin compiler and calling a Dovy library built for the host through it. Each build type gets its own libraries (`debug` a dev build, `release` and the others `--release`) in its own source set, built by its `pre<Type>Build`, so `bundleRelease` packages optimized Dovy code in the App Bundle, signed by the app's signing config (Play App Signing's upload key). Without Gradle, `products/ui/shell-android/apk.sh -b -k upload.jks` makes the signed bundle with bundletool and jarsigner, and `aab-check.py` checks a bundle or APK offline: its layout, each library's machine, 16 KiB pages and the signature. Not yet: `@Layout(C)` values, returned strings, and stepping from Kotlin into Dovy.
- Configuration files (24.3): the server checks the files of a project's `config/` directory (TOML, YAML, JSON, properties) against the program's `@Derive(Config)` types as they are typed, completes their keys and values with each setting's documentation, type and default, shows a key's setting on hover and goes from a key to its field; both plugins send these files to it.
- Status of the VS Code extension (`editors/vscode`, a `.vsix`):
  - The grammar and language configuration, with `dovy` blocks in Markdown coloured too.
  - `dovy lsp`, and a `dovy` debug type over `dovy dap` (F5 works without `launch.json`).
  - Tasks to build, run, test and check, and a problem matcher.
  - The Test Explorer lists every `test` block and runs them, one or all.
  - Dovy: Show Generated Code and Dovy: Show Original Source (16.8).
  - Tested inside a real VS Code by `npm run test:vscode`.
  - The release workflow publishes it as `nmoualek.dovy` to the Visual Studio Marketplace, and to Open VSX when its token is set.

## 18.6 Documentation

```kotlin dovy
/// Returns the price of `order` including tax.
///
/// Fails if the order has no lines.
///
/// ```dovy
/// let order = Order(lines = [Line("tea", quantity = 2, unit = Money(450))])
/// let total = price(order, taxRate = 0.2)?
/// assert total > order.subtotal
/// ```
pub fun price(order: Order, taxRate: f64): Money
```

`dovy doc` generates searchable HTML from `///` comments for every public declaration, with cross-links, source links and the trait implementations of each type. Code blocks in documentation are compiled and run by `dovy test`, so examples cannot go stale:

- **Which blocks.** A block fenced with ` ```dovy ` in a `///` comment of one of the project's own files. Blocks in another language and blocks without a language are text. ` ```dovy no-run ` is compiled and reported as ignored, for an example that must not run where the tests run.
- **What a block is.** The body of a test in the file's package, named `doc: NAME`, where `NAME` is what the comment documents (`doc: price`, `doc: List<T>.second`); a second example of the same declaration is `doc: NAME #2`. It sees what the file sees, the package's declarations and the file's imports (an import that only the file's examples use is not reported as unused), and what any test sees ([19.2](19-testing.md)). `assert`, `?` and the annotations' defaults (the time limit) are those of a test.
- **Where it is reported.** Each line of an example keeps its line and column, so a compile error, a failed assertion and an editor's test tree point into the comment.
- **Selecting.** `dovy test` runs the examples with the other tests; `dovy test --doc` runs only them, and a filter selects them by name as any test. `dovy build`, `dovy run` and `dovy check` do not compile them.

Status: implemented in `dovy test` (`src/compiler-rs/dovy_cli/src/docexamples.rs`) and in the test command of the compiler written in Dovy (`src/compiler/src/driver/docexamples.dovy`), with the same reports (`selfhost_test`). Not yet: examples in the comments of dependencies and `dovy doc` showing an example's result. A public declaration without documentation is a lint in library packages.

## 18.7 REPL and scripts

- `dovy repl` evaluates expressions and declarations interactively, with completion and type display, using the Cranelift JIT. It can load the current project.
- A single file runs with `dovy run file.dovy`. A first line `#!/usr/bin/env dovy` makes it executable: `dovy` given a `.dovy` file first runs it, and the words after a file that starts with `#!` are its arguments, so `./hi.dovy Dana` passes `Dana` (unless the first starts with `-`, which stays `dovy`'s: `./hi.dovy -- --verbose`) (`#!/usr/bin/env -S dovy run` works too; `#!/usr/bin/env dovy run` does not on Linux, where `env` takes `dovy run` as one name) (`src/compiler-rs/dovy_cli/tests/shebang.rs`). A running program can load such files too, without a rebuild, sandboxed: see [chapter 31](31-scripting.md).
- **Scripts.** A file run this way that is outside any project and has no `main` is a script, and only a script may hold statements at the top level ([grammar](22-grammar.md)). The rules:
  - The statements, in order, are the body of a generated `fun main(args: List<String>): Result<Unit>`. `args` is in scope, `?` works at the top level, and an `Err` that reaches the end is reported like one returned from `main` ([9.6](09-errors.md)).
  - A top-level `let` or `var` is a local of that body. Functions and types declared in the script cannot see it; they take what they need as parameters, or the script uses `const` and `lazy let` as any file does.
  - Declarations may come before or after the statements that use them.
  - A file with both a `main` and top-level statements is an error. A file of a project is never a script, so a package cannot depend on the order of its files.
  - **Dependencies** are declared in the comments at the top of the file, one per line, each written as an entry of the manifest's `[dependencies]` ([12.3](12-modules-and-packages.md#123-the-manifest)): `//! dep: http = "2.1"`, `//! dep: utils = { path = "../utils" }`.
    - The top of the file is its `#!` line, blank lines and comments, up to the first line of code. A `//! dep:` line further down is an error, since it would declare nothing.
    - They are resolved as a project's are, with paths starting at the file's directory, and locked next to the script in `file.dovy.lock` on first run. Commit the lock file with the script.
    - The script imports their packages under the key of each line. A file with a `main` run by itself may declare dependencies the same way.
    - A line that is not one entry, a key declared twice and a key that is not an import name are errors, reported with the script's name and the line.
    - Dependencies on Python packages are a project's: a script that reaches one through a dependency is told to become a project.
    - `dovy build`, `dovy check`, `dovy run --watch` and the language server read the same lines.
  - **The second run starts at once.** `dovy run file.dovy` keeps the executable it built, with the fingerprint of everything it was built from ([18.10](#1810-build-cache)): the next run of the file, unchanged, with the same options and the same compiler, starts that executable without checking or building. A change to the script, to a dependency or to an option builds again and replaces what was kept. A build that gave warnings is not kept, so they show again. The builds are in `~/.dovy/cache/scripts`, one per script; one not used for thirty days is removed, and `dovy cache clean` removes them all.
  - `dovy fmt file.dovy` formats a script: a file outside every project that is not a file of declarations is formatted with its statements.
  - Status: implemented for `dovy run`, `build`, `check` and `fmt` on a single file, in both compilers, with the `#!` line read as a comment; tested by the `selfhost_unit` test `dovyc_runs_scripts_with_dependencies_as_dovy_does` (a path dependency, its lock file, each mistake, the build kept and replaced, formatting). Each compiler keeps its own builds.
- **Notebooks.** `dovy jupyter install` registers a Jupyter kernel. The kernel owns one process for the notebook, and each cell runs once in it: later cells use the values, open resources and running tasks of the earlier ones.
  - A cell is compiled with Cranelift alone, into a library the process loads, against the declarations kept so far: imports gathered once, functions, types, constants and `lazy let`s by name, a later one replacing an earlier one for the cells after. The value of a cell's last expression is shown through `jupyter.show` (a type implementing `jupyter.Rich` shows itself as HTML, SVG or an image).
  - What a cell binds at its top level is kept. A `let` keeps its value; a `var` is one variable, shared by the cells after and by the closures that captured it; a `use` stays open until its name is bound again. A later cell may bind a name again. A value whose type is declared again, or whose type has no name a cell could write, is not kept, and the kernel says so.
  - A cell that does not compile or that fails while it runs keeps none of its names and declarations. What it had already changed in earlier values stays changed.
  - Tasks started in `TaskScope.root` go on between cells. Interrupting the kernel cancels the cell at its next suspension point; a cell that never reaches one is stopped by ending the process, which the kernel reports. The process also ends by itself when its standard input closes, so a kernel that is killed leaves nothing running. Restarting begins an empty session.
  - `dovy jupyter host --state DIR` builds the process and `dovy jupyter build --state DIR` a cell's library, for other front ends. Where cells do not load into a process (Windows, and Linux with musl), each cell is compiled together with the ones before it, which run again with their output hidden (`dovy jupyter cell`).
  - Completion and inspection come from `dovy lsp`, over the kept cells and the one being written.
  - Status: implemented in both compilers, on macOS and Linux with glibc; tested by `tests/jupyter_session.py`, which drives the kernel over `dovy` and over `dovyc`, and by the cells of the [notebook tutorial](../tutorials/17-notebooks.md). Not yet: loading cells into a process on Windows and on Linux with musl.
- **`dovy run --watch`** builds and starts the program, and builds and starts it again whenever a file of it changes: the loop of working on a service.
  - What is watched: every source file of the program (the project's, its dependencies' and the standard library's), `dovy.toml`, and the files under `config/` and `migrations/`. They are read again four times a second, so no editor or file system has to say that it wrote.
  - A change is built first, and the program keeps running meanwhile. When the build fails, its errors are shown and the last build keeps running (`[shop] not restarted: the build failed; the last build keeps running`): a mistake half typed does not take the service down.
  - When the build succeeds, the running program is asked to end as a deploy would ask it (`SIGTERM`, which `os.awaitShutdown` hears, [17.12](17-standard-library.md#ending-in-order)), ended by force if it has not left after five seconds, and the new build is started (`[shop] restarted`). On Windows, which has no such request, it is ended.
  - A program that ends by itself is reported with its status (`[shop] ended with status 0; waiting for a change`) and started again at the next change.
  - What follows `--` goes to the program at each start. The program reads the terminal and writes to it as under `dovy run`; the lines of `dovy` itself go to the standard error.
  - Ctrl-C ends the program and `dovy`, both hearing it from the terminal. A `SIGTERM` or `SIGINT` sent to `dovy` alone ends the program first, in order, then `dovy`, with the status a program ended by that signal has.
  - Status: implemented in both compilers, tested by the `selfhost_unit` test `dovyc_runs_tasks_and_watches_runs_as_dovy_does` (a change, a build that fails, a program that leaves, a configuration file, the request to end). Not yet: replacing changed functions in the running process without restarting it, which waits for the JIT of [21.8](21-implementation.md#218-three-backends-one-behaviour). `dovy test --watch` is the same loop for the tests ([19.12](19-testing.md#1912-running-tests)).

## 18.8 Code from schemas

Interface descriptions are imported like packages, and the compiler generates typed code from them at build time. Nothing generated is checked in.

```kotlin dovy
import proto "proto/orders.proto"            // messages as values, services as traits, gRPC clients and servers
import openapi "api/payments.yaml" as pay    // a typed HTTP client, or controller traits to implement
import sql "migrations/"                     // the schema used to check queries
```

`import openapi "file" as name` reads an OpenAPI 3.0 or 3.1 document, in JSON or YAML, found next to the importing file or under the project. The package it binds holds:

- each schema of `components.schemas` as a value (a class when it refers to itself), an enum when it is a string enum whose values are variant names, or a one-field value for any other type; objects written inline get names from where they are (`NewTodoOwner`). Properties keep their names on the wire through `@Name` and get Dovy names (`due_at` is `dueAt`); a property that is not required is `T? = null`, and a one-property object is `@AsObject`, so JSON writes it as the document does;
- `Api`, an `@HttpClient` trait with a method per operation, named by its `operationId`, so `ApiClient(base)` calls the service. A 404 response makes the result nullable;
- `ApiService`, the same operations as a server answers them (`web.Created<T>` for a 201, `Unit` for a 204, a `Result` with `web.HttpStatus` when the document lists error responses), and `ApiController<S: ApiService>(service)`, a controller serving the document's routes by calling it.

Status: `import openapi` is implemented (`run/openapi_import.dovy`). Not read yet: `allOf` of several schemas, `oneOf` of several, constraints (`minLength`, `pattern`, ...) as 24.1 annotations, cookie parameters, bodies other than JSON, and YAML anchors. `import dovy.format.proto` is described in [24.5](24-conveniences.md#grpc); `import dovy.sql` is not implemented.

## 18.9 Profiling

`dovy profile cpu`, `memory`, `locks` and `tasks` run a program under a profiler, or attach to a running one by process id. Every program carries an always-on flight recorder, recordings export to pprof and OTLP, and production recordings feed profile-guided optimization. The full requirements are in [20.9](20-debugging.md#209-profiling).

## 18.10 Build cache

Compilation results are cached by content hash, per function where possible. The cache is shared between projects on one machine and can be shared across a team through a remote store. A clean checkout of an already-built commit builds from cache. What LLVM makes of a GPU kernel is kept in `~/.dovy/cache/kernels` the same way, by the kernel and the tools, so a program that trains on a GPU pays for its kernels once; an entry not used for thirty days is removed.

Several `dovy` may run at once, in two terminals or as the members of a workspace built together ([12.6](12-modules-and-packages.md#126-workspaces)). What they share, the downloaded packages, the C libraries built from source, the interpreters and the toolchains under `~/.dovy`, is changed by one at a time: each takes the lock of `~/.dovy/.lock` for the steps that may write there and gives it back before compiling. One that waits more than a second says so (`Waiting for another dovy that is using ...`). A project without dependencies shares nothing and never waits. Where the directory cannot be written or the file system has no locks, the build goes on without one.

Reports are coloured when standard error is a terminal, never when `NO_COLOR` is set, and also when `CLICOLOR_FORCE` is set to anything but `0`, for output that goes through a pipe to something that shows colours.

## 18.11 Supply-chain safety

- `dovy.lock` records the commit and a content checksum for every dependency; a mismatch, or a version tag moved to another commit, fails the build.
- Compile-time code cannot reach the network or the file system outside the project ([chapter 13](13-annotations-and-comptime.md)), so building a dependency cannot run arbitrary actions.
- `dovy audit` reports dependencies with known vulnerabilities, and uses of `unsafe` and foreign code in the dependency tree. It lists the named facts the program trusts too ([13.6](13-annotations-and-comptime.md#136-annotations-that-act)): where each is declared, the package that answers for it, and the functions that give it, with the annotation that says so.
- Status: `dovy audit [PATH]` lists the named facts, in both compilers, and says what it does not look at. Not yet: known vulnerabilities, `unsafe` and foreign code.

## 18.12 Bill of materials and provenance

The compiler knows every input of a build, so it writes them down.

- **A bill of materials with every release build.** `dovy build --release` writes `<output>.sbom.json` next to the output, in CycloneDX; `--sbom spdx` writes SPDX instead, `--sbom none` writes nothing, and `--sbom` on a dev build writes one. It lists the compiler and its version, the runtime and the parts of it that were linked, every package with its source, commit and the checksum of `dovy.lock`, every C library with its version and the hash of what was linked, every Rust crate whose code the program holds (not procedural macros, nor what only build scripts use), every Go module, the target and the build options, and the licence of each. Only what is in the output is listed, as in `THIRD-PARTY-NOTICES.txt` ([26](26-evolution.md)).
- **Cryptography is listed too.** The algorithms and protocols the program reaches through `crypto` and `tls` are listed as CycloneDX cryptographic assets, with their primitive, OID, functions and classical and quantum security levels, so a cryptographic bill of materials is the same file read differently. They are found in the compiled program, not declared: an algorithm the program cannot reach is not listed.
- **Reproducible.** The file holds no clock and no machine name unless `SOURCE_DATE_EPOCH` gives a date, so the same build gives the same file, and its hash can be published with the binary.
- **Provenance.** `dovy build --provenance` writes `<output>.provenance.json`, an in-toto statement in the SLSA format: the hash of the output, the hashes of the sources and the lock file, the compiler, and the command.
- **Signing.** `dovy sign <output> --key <file>` signs the output, its bill of materials and its provenance together, with ML-DSA-65 and Ed25519 side by side, and writes `<output>.sig`. `dovy verify <output> --key <file>` checks all three. A key held by a signing service or a hardware token is used through `--key-command`.
- **In the binary.** `[build] embed-sbom = true` stores the compressed bill of materials in a section of the executable that is never loaded, and `dovy sbom <binary>` prints it.
- Status:
  - Done:
    - `dovy build --release` writes `<output>.sbom.json` in CycloneDX 1.6. `--sbom spdx` writes SPDX 2.3 instead, `--sbom none` writes nothing, and `--sbom` on a dev build writes one.
    - It lists the compiler, the standard library, the runtime with the components linked (read from the binary's symbols), each package with a function the program reaches (with its version, source, commit, checksum, `[package] license` and a package URL for GitHub, GitLab and Bitbucket), the C libraries and, when the program uses Python, the Python packages of the lock file with their hashes, the system libraries linked, the target, the build mode, `--cpu`, `--pgo` and the SHA-256 of `dovy.lock`.
    - The same build writes the same bytes. The serial number is a hash of the content, and the date comes only from `SOURCE_DATE_EPOCH` (SPDX, which requires one, otherwise says 1970-01-01).
    - `--provenance` writes `<output>.provenance.json`, an in-toto statement with an SLSA 1.0 predicate: the output's hash, the hash of `dovy.toml`, `dovy.lock` and each source file, the compiler and the command.
    - `dovy sign <output> --key <file>` signs the output and whichever of its bill of materials and provenance are beside it, with ML-DSA-65 and Ed25519 (AWS-LC), into `<output>.sig`. `dovy sign --new-key <file>` makes a key pair, and `--key-command` hands the text to sign to another program. `dovy verify` fails when a signed file changed, when a bill or provenance beside the output is not signed, or when either signature does not match.
    - `dovy sbom <binary>` prints the bill inside the binary, or else the one beside it.
    - The CycloneDX bill lists the algorithms the program reaches through `crypto` and `tls` as `cryptographic-asset` components (hashes, MACs and key derivations on each reached hash, AEAD ciphers, signatures, key agreement, ML-KEM, ML-DSA, RSA-OAEP, the CBC ciphers of `crypto.legacy`, and TLS 1.3 as a protocol), each a dependency of the program.
    - `[build] embed-sbom = true` links the program a second time with its CycloneDX bill, gzipped, in a section of its own: `.dovy_sbom` on Linux, which no segment loads, and `__DOVY,__sbom` on macOS, which the program never reads. The bill inside lists everything the one beside lists but the program's own hash. Windows and cross builds refuse it for now.
  - Not yet: `embed-sbom` on Windows and in cross builds, cryptographic assets in the SPDX bill, the licences of C libraries and Python packages, the hash of the C libraries as linked rather than as fetched, and a bill for C libraries built with `[lib] type = "c"`.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
