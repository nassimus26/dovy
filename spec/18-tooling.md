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
| `dovy run` | Build and run. `dovy run script.dovy` runs a single file |
| `dovy build` | Build. `--release` for an optimized binary, `--target` to cross-compile |
| `dovy targets` | List the targets and what each still needs on this machine ([23.4](23-targets-and-execution.md#234-cross-compilation)) |
| `dovy check` | Type-check without generating code; the fastest feedback. `--watch` checks again on every change, incrementally; `--effects NAME` prints what the functions called `NAME` may do and through which call: park, hold a lock, take other classes' locks ([11.6](11-concurrency.md#116-shared-class)) |
| `dovy test` | Run tests; [chapter 19](19-testing.md) |
| `dovy bench` | Run benchmarks |
| `dovy fmt` | Format the project |
| `dovy lint` | Run the lints; `--fix` applies the automatic fixes |
| `dovy fix` | Apply compiler suggestions; `--edition` migrates to the next edition |
| `dovy doc` | Generate HTML documentation; `--open` to view it |
| `dovy repl` | Interactive session |
| `dovy add` / `remove` / `update` / `outdated` | Manage dependencies from GitHub and other Git hosts; [chapter 12](12-modules-and-packages.md#124-dependencies-versions-and-resolution) |
| `dovy tree` / `why` | Show the dependency graph; `dovy tree --json` lists the packages with their versions, their source directories and whether the build with the features asked uses them ([12.7](12-modules-and-packages.md#127-features-and-conditional-compilation)), for editors |
| `dovy fetch` / `vendor` | Download locked dependencies; copy them into `vendor/` for offline builds |
| `dovy cache clean` | Empty the machine's package cache |
| `dovy audit` | Check dependencies against known vulnerabilities |
| `dovy licences` | Print the licence notices a distributed build must include (Dovy's and every linked dependency's); `--check` against the project's allowed licences ([26.7](26-evolution.md#267-licence)) |
| `dovy release` | Check the public API and create the version tag |
| `dovy publish`, `dovy search` | Propose a released version to the registry, and search it ([12.4](12-modules-and-packages.md#the-registry)) |
| `dovy migrate` | Translate a Java, Python, PHP or Rust project; [chapter 16](16-migration.md) |
| `dovy bind` | Generate bindings for a C, C++ or Rust library; [chapter 15](15-interop.md) |
| `dovy sbom` / `sign` / `verify` | Print the bill of materials of a binary; sign an output with its bill of materials and provenance, and check them (18.12) |
| `dovy blame` | Show the original source line of a migrated declaration; [16.8](16-migration.md#168-source-maps) |
| `dovy profile` | Run under the CPU, memory, lock or task profiler, or attach to a running program; [20.9](20-debugging.md#209-profiling) |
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

The tool is one static binary with no dependencies. It contains the compiler, the Cranelift and LLVM backends, the formatter, the test runner, the language server and the package manager. The MLIR backend for tensors and GPU kernels is a toolchain component, fetched and checked against its signature the first time a project imports `tensor` or `gpu`, and pinned to the compiler's version ([21.8](21-implementation.md#what-is-given-up)).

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
- Output is available as JSON for other tools: `dovy check --json` prints every problem, the checker's and the lints, with its place, message, help and fixes (title, class, edits), and `cause`, the index of the first problem with the same message and help, which the same change fixes (a name missing at each of its uses). Agents repair a program in one round from it: apply the `proven` fixes, choose among the others, once per cause.
- Status: implemented for the fixes the editor offers, in both compilers (`crates/dovy_cli/src/fix.rs`, `compiler/src/fix.dovy`; tests `fix.rs` and `selfhost_lsp.rs`, which checks that both give the same JSON, fixes and files).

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
| Warning | Reported by every build | Unused binding or import, `dyn` in a non-migrated package, deprecated API |
| Suggestion | Reported by `dovy lint` | `class` that could be a `value`, `open class` that could be a trait, large value copied in a loop, possible reference cycle, tuple with more than three elements |

A lint is silenced with `@Suppress("name")` on a declaration, or configured for the project in `dovy.toml`. `dovy lint --deny warnings` is the usual setting for continuous integration.

## 18.5 Editor support

`dovy lsp` implements the Language Server Protocol, so one implementation serves VS Code, IntelliJ, Neovim, Zed and the rest.

| Feature | |
|---|---|
| Completion | Members, imports, named arguments, `match` arms, annotation arguments |
| Navigation | Definition, implementations of a trait, references, call hierarchy, type hierarchy |
| Information | Types on hover, inferred types and parameter names inline, documentation |
| Editing | Rename, extract function or variable, inline, change signature, convert `class` to `value` |
| Diagnostics | Errors and lints as you type, with quick fixes |
| Generated code | Show what `@Derive` and other annotations produced |
| Migration | Show the original Java, Python, PHP or Rust for a migrated declaration |

The language server uses the same incremental queries as the compiler, so it never disagrees with a build.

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

- Status: the IntelliJ platform plugin is in `editors/intellij` (Gradle IntelliJ Platform plugin 2.x, Kotlin) and builds against Android Studio 2026.1 (build 261), where the plugin verifier finds it compatible. Done: the `.dovy` file type with its icon; a lexer whose reserved words and operators are generated from chapter 22 and chapter 1.4 (`DovyGrammar.kt`, checked by `crates/dovy_cli/tests/editors.rs`, which also holds the spec and the parser to the same reserved words); highlighting, brace matching and auto-closing from the TextMate grammar shared with the VS Code extension (`editors/grammar`), so the editor colours code before the server starts; commenting; `dovy lsp` through the platform's LSP client, restarted when its settings change; run configurations for `dovy run`, `dovy build`, `dovy test` and `dovy check` (release builds, arguments, test filters, environment), created from context and from gutter icons on `main` and on each `test`, with `file.dovy:line:column` in the output linked to the source; test results as a tree from `dovy test --format teamcity`, one node per file and per test, each linked to its line; Dovy in File > New > Project, which runs `dovy new` in the directory the wizard made; debugging of `run` configurations through `dovy dap` (line breakpoints with conditions, stepping, run to cursor, threads, frames, variables and evaluation); Settings > Languages & Frameworks > Dovy for the paths to `dovy` and `lldb-dap`. Tests: the lexer, the test locations, the plugin in a headless Android Studio (file type, TextMate colours, commenting, gutter) and its DAP client against `dovy dap` (a breakpoint, the stack and a local). Code generated by `@Data` and `@Derive` shows on hover over the annotation. The dependencies of `dovy.lock` show under External Libraries, from `dovy tree --json`, read again when the lock file changes. Parked fibers show as threads in the debugger, through `dovy dap` (20.3). The toolchain: when no `dovy` runs, or the project's `[package] dovy` (12.3) is not satisfied by the one in use, a notification offers to download the newest release that satisfies it, checked against its `SHA256SUMS`, into `~/.dovy/toolchains/VERSION`, and uses it from then on (also Tools > Download Dovy Toolchain). Code > Show Original Source and a gutter icon on each source map of migrated code open the original's lines (16.8). The plugin declares that it needs a restart, so the IDE asks for one after installing it instead of loading it half-working. Publishing: `editors/release-intellij.sh` publishes the signed plugin to the JetBrains Marketplace when the Marketplace token is set. The token is kept in the Keychain item `dovy-jetbrains`. The Gradle plugin and Android builds come with the mobile library targets of Phase 7.
- Configuration files (24.3): the server checks the files of a project's `config/` directory (TOML, YAML, JSON, properties) against the program's `@Derive(Config)` types as they are typed, completes their keys and values with each setting's documentation, type and default, shows a key's setting on hover and goes from a key to its field; both plugins send these files to it.
- Status of the VS Code extension: in `editors/vscode` (TypeScript, `vscode-languageclient`), packaged as a `.vsix` with `@vscode/vsce`. Done: the TextMate grammar and language configuration (comments, brackets, auto-closing, indentation), with `dovy` code blocks in Markdown coloured too; `dovy lsp`; a `dovy` debug type over `dovy dap`, with F5 on a file working without `launch.json`; tasks to build, run, test and check every project with a `dovy.toml`, and a problem matcher for the compiler's errors; settings for the binary and the server's environment; Dovy: Show Generated Code, which opens beside the editor what `@Data` and `@Derive` wrote for the type at the cursor (the server's `dovy/generatedCode` request). The Test Explorer lists every `test "name"` block in the workspace (read from the sources, updated as they change) and runs them with `dovy test --format teamcity`, one run per project, with the exact name as the filter for a single test; each test passes or fails as its service message arrives, failures show the assertion's text and values at the test's line, and the rest of the output goes to the test output. `editors/test/lsp-roundtrip.mjs` drives `dovy lsp` as the editors do (diagnostics for an error, cleared by a fix, hover, semantic tokens, shutdown), and the grammar is checked through VS Code's own TextMate engine. `npm run test:vscode` runs `editors/vscode/test/in-vscode.cjs` inside a real VS Code (downloaded by `@vscode/test-electron`, under `xvfb-run` on Linux) on a fresh project: activation, diagnostics, hover, Show Generated Code, the tasks and a Test Explorer run; `scripts/test-teamcity.mjs` checks the reader of the service messages against the real binary; the Editors workflow runs it when the editors or what they drive change (the IntelliJ plugin's tests run against an installed Android Studio, which CI cannot download by version). Dovy: Show Original Source opens beside the editor the original of the migrated part at the cursor (16.8). The release workflow publishes the `.vsix` as `nmoualek.dovy` to the Visual Studio Marketplace by trusted publishing (GitHub's OIDC token, no secret kept), and to Open VSX when its token is a secret of the repository.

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

Status: implemented in `dovy test` (`crates/dovy_cli/src/docexamples.rs`) and in the test command of the compiler written in Dovy (`compiler/src/driver/docexamples.dovy`), with the same reports (`selfhost_test`). Not yet: examples in the comments of dependencies and `dovy doc` showing an example's result. A public declaration without documentation is a lint in library packages.

## 18.7 REPL and scripts

- `dovy repl` evaluates expressions and declarations interactively, with completion and type display, using the Cranelift JIT. It can load the current project.
- A single file runs with `dovy run file.dovy`. A first line `#!/usr/bin/env dovy run` makes it executable. A running program can load such files too, without a rebuild, sandboxed: see [chapter 31](31-scripting.md).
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
- **Notebooks.** `dovy jupyter install` registers a Jupyter kernel. Each cell is compiled with Cranelift together with the cells before it: imports gathered once, declarations kept by name (a later one replaces an earlier one), each cell's statements inside the scope of the one before so a name may be bound again, and the value of a cell's last expression shown through `jupyter.show` (a type implementing `jupyter.Rich` shows itself as HTML, SVG or an image). A cell that fails is not kept. Status: implemented, with the cells before the new one run again with their output hidden; not yet: one process kept between cells through the REPL's JIT, so each cell runs once.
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

Status: `import openapi` is implemented (`run/openapi_import.dovy`). Not read yet: `allOf` of several schemas, `oneOf` of several, constraints (`minLength`, `pattern`, ...) as 24.1 annotations, cookie parameters, bodies other than JSON, and YAML anchors. `import proto` is described in [24.5](24-conveniences.md#grpc); `import sql` is not implemented.

## 18.9 Profiling

`dovy profile cpu`, `memory`, `locks` and `tasks` run a program under a profiler, or attach to a running one by process id. Every program carries an always-on flight recorder, recordings export to pprof and OTLP, and production recordings feed profile-guided optimization. The full requirements are in [20.9](20-debugging.md#209-profiling).

## 18.10 Build cache

Compilation results are cached by content hash, per function where possible. The cache is shared between projects on one machine and can be shared across a team through a remote store. A clean checkout of an already-built commit builds from cache.

Several `dovy` may run at once, in two terminals or as the members of a workspace built together ([12.6](12-modules-and-packages.md#126-workspaces)). What they share, the downloaded packages, the C libraries built from source, the interpreters and the toolchains under `~/.dovy`, is changed by one at a time: each takes the lock of `~/.dovy/.lock` for the steps that may write there and gives it back before compiling. One that waits more than a second says so (`Waiting for another dovy that is using ...`). A project without dependencies shares nothing and never waits. Where the directory cannot be written or the file system has no locks, the build goes on without one.

Reports are coloured when standard error is a terminal, never when `NO_COLOR` is set, and also when `CLICOLOR_FORCE` is set to anything but `0`, for output that goes through a pipe to something that shows colours.

## 18.11 Supply-chain safety

- `dovy.lock` records the commit and a content checksum for every dependency; a mismatch, or a version tag moved to another commit, fails the build.
- Compile-time code cannot reach the network or the file system outside the project ([chapter 13](13-annotations-and-comptime.md)), so building a dependency cannot run arbitrary actions.
- `dovy audit` reports dependencies with known vulnerabilities, and uses of `unsafe` and foreign code in the dependency tree.

## 18.12 Bill of materials and provenance

The compiler knows every input of a build, so it writes them down.

- **A bill of materials with every release build.** `dovy build --release` writes `<output>.sbom.json` next to the output, in CycloneDX; `--sbom spdx` writes SPDX instead, `--sbom none` writes nothing, and `--sbom` on a dev build writes one. It lists the compiler and its version, the runtime and the parts of it that were linked, every package with its source, commit and the checksum of `dovy.lock`, every C library with its version and the hash of what was linked, the target and the build options, and the licence of each. Only what is in the output is listed, as in `THIRD-PARTY-NOTICES.txt` ([26](26-evolution.md)).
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

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
