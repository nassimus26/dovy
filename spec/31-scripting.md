# 31. Scripts in a running program

[Back to the index](../SPEC.md)

A Dovy program can load Dovy source while it runs and run it without being rebuilt or restarted. That is how its users add what its developers did not foresee: business rules, report formulas, workflow automations in a CRM, pricing and approval rules, game logic, data clean-up jobs, extensions written by an administrator. Lua does this for games, Groovy for Jenkins, VBA for Office; in Dovy the scripts are written in Dovy itself. This chapter is **Locked**. Its first stage, an interpreter in the standard library and the `dovy serve` hosting of [31.11](#3111-shared-hosting-dovy-serve), is built; the second is Phase 7 of the [roadmap](roadmap.md) ([31.10](#3110-how-it-is-built)), and its first part, the whole language through the compiler's front end and MIR interpreter in a worker process, is built.

## 31.1 Principles

- **The same language.** A script is Dovy source, with the grammar, types, standard library and tools of every other Dovy file. There is no second syntax to learn, document or tool, and a function can move between a script and the application unchanged.
- **Checked before it runs (full language).** A script is parsed and type-checked against the host's API when it is loaded. A mistake is reported with its file, line and the same message `dovy check` gives, and nothing of the script runs. A script never fails halfway because a name was misspelt.

  **Stage 1 limitation.** The compact interpreter checks names, arities, imports and host API access at load time. Some type errors appear only during execution, after earlier host calls may have taken effect. See [31.10](#3110-how-it-is-built) for the two engines.
- **Nothing by default.** A script reaches only what the host gives it: the functions and types of the host's API, the standard library packages the host allows, and the files, hosts and clock it is granted. Everything else is refused when the script is loaded, not when the line is reached.
- **Bounded.** Every call into a script has limits on time, memory, tasks and call depth. Reaching one stops the script, not the program.
- **The host never fails because of a script.** Every call returns a `Result` whose error is a `ScriptFailure`, which keeps the script's stack trace. A script's bug, failure or limit never unwinds through the host's frames.
- **Interpreted, never compiled to machine code at run time.** Scripts run in an interpreter of the compiler's MIR, so a shipped binary still generates no machine code ([23.1](23-targets-and-execution.md#231-execution-model-no-virtual-machine)), and scripting works where writable and executable memory is forbidden (iOS, hardened kernels, some app stores). A script that has to be fast is built ahead of time into a WebAssembly component, with the same API and the same grants ([31.8](#318-faster-scripts-built-ahead-of-time)).
- **Paid for only when used.** A program that does not import `script` links none of it.

## 31.2 Scripts, plugins and WebAssembly components

Dovy has three ways to add code to a program that is already built. They share one interface style, so a host can accept all three.

| | Plugins ([23.9](23-targets-and-execution.md#plugins)) | WebAssembly components ([23.5](23-targets-and-execution.md#hosting-webassembly-from-dovy)) | Scripts (this chapter) |
|---|---|---|---|
| Shipped as | A native library, built by `dovy build` | A `.wasm` component, built ahead of time | Dovy source files |
| Written in | Dovy | Dovy or any language that targets components | Dovy |
| Change takes effect | When the plugin is rebuilt and loaded again | When the component is rebuilt and loaded again | When the file is saved |
| Sandboxed | No: the host's process and permissions | Yes | Yes |
| Speed | Native | Near native | Interpreted (targets in [31.9](#319-performance-and-size-targets)), or built as a component ([31.8](#318-faster-scripts-built-ahead-of-time)) |
| Fits | Trusted extensions, features shipped separately | Untrusted code that must be fast | Rules, formulas, automations, user customization |

## 31.3 The host API

The host declares what scripts may call as a trait marked `@ScriptApi`, with a name and a version. Its members use the boundary types of plugins (primitives, `String`, `Bytes`, `List`, `Map`, `Set`, `T?`, `Result`, tuples, values and enums made of these, `Duration`, `Instant`) and other `@ScriptApi` traits, which the script holds as handles. A value type the API names (`Deal` below) is visible to scripts with its public fields and members, and nothing else of the host is.

```kotlin dovy
// In the host application
import script

pub value Deal(id: String, name: String, owner: String, amount: Int, stage: Stage)   // amount in euros

@ScriptApi(name = "crm", version = 2)
pub trait Crm {
    fun deal(id: String): Deal?
    fun deals(stage: Stage): List<Deal>
    fun tag(id: String, label: String)
    fun notify(user: String, text: String): Result<Unit, NotifyError>   // may park: Dovy functions have no colour
}

class CrmForScripts(repo: DealRepository, mail: Mailer) : Crm { ... }
```

A script imports the API by its name and calls it as a package. The host's implementation runs behind each call, on the script's fiber, so a host function that parks (a database query, a network call) parks the script too.

```kotlin dovy
// rules/big-deals.dovy, written by a user of the CRM
import crm

pub fun onDealChanged(deal: Deal) {
    if deal.amount > 50_000 and deal.stage == Stage.Negotiation {
        crm.tag(deal.id, "big")
        crm.notify(deal.owner, "Deal ${deal.name} needs a review").ok()
    }
}
```

- **Built so far.** The compiler writes, for each `@ScriptApi` trait, a function `<name>ScriptApi<T: Trait>(impl: T): script.ScriptApi` at the end of the trait's file (both compilers write the same text, as for `@HttpClient`): the records and enums of the value and enum types the methods name, followed through their fields, and one host function per method that decodes its arguments (`script.argument<T>`) and encodes its result (`ScriptApi.encode`), an `Err` as its text. Enums whose cases carry fields are declared with them (`enumType("Shape", ["Dot", "Circle(r: f64)"])`). `@Adapts` has no use here (see *Serving an earlier version*). The `.dovyi` file is 31.7's. Test: `tests/conformance/run/script_api.dovy`.
- **Handles.** A method may take or give another `@ScriptApi` trait of the same file: `any Folder`, `any Folder?`, `List<any Folder>`, and a `Result` of one of them. The script sees the type `Folder`, holds a value of it and calls its functions (`folder.files()`); it cannot make one or see into it. The object stays in the host, a plain class included: the run (`RunState`) keeps it under a number that is used once, so a handle ends with the run that gave it, and calling one kept after that fails with "the `Folder` was held by a run that is over". A run holds at most 100,000. A host gives a script's function a handle with the function the compiler writes for the trait, `folderHandle(run, folder)`, and calls the script with the same `run`. Without the annotation, `ScriptApi.handle("Folder")` declares the type, `method("Folder", "files", params, result) { call -> ... }` its functions, and `call.run.hold` and `call.run.held` give and find the object. The `.dovyi` file writes a handle as a trait of its own; in `stubs.dovy`, a class implements it and is given as `Folder(MyFolder())`. Both engines have them. Test: `tests/conformance/run/script_handles.dovy`.
- **Versions.** The rules of plugin interfaces hold: adding a member with a default keeps the version, any other change takes a new one, and a host may keep serving older versions. A script names the version it was written for in its first lines (`// script: crm 2`) or in its folder's `script.toml`; a script without one is checked against the host's current version.
- **Serving an earlier version.** `current.serving(earlier)` gives the current `ScriptApi` an earlier version of the same name (it fails for another name, or a version that is not earlier). The earlier API is the adapter: an API like any other, whose functions the host writes over what it has today, by hand or as a class that implements the earlier `@ScriptApi` trait over the current one (`crmV1ScriptApi(CrmV1Over(crm))`). A script that names that version is checked against the earlier API, with its records and enums and not the current ones, and its calls go to the earlier functions, in both engines; `host.check` and `host.complete` follow the version the source names; `script.version` is the one it was loaded for and `api.versions` lists what a host serves. A version the host does not serve is refused at load with the versions it does. A script API takes no `@Adapts` function: that annotation upgrades a loaded plugin's handle ([23.9](23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins)), and a script has none to upgrade, since the host answers each call itself.
- **What a script defines.** A script is either a list of statements run from top to bottom (the scripts of [18.7](18-tooling.md#187-repl-and-scripts)), or declarations the host calls by name, or both. Its top-level statements run when the host calls `script.run(inputs)`, with the inputs it was compiled with; loading only checks it, and its functions can be called without running them (`run/script_host.dovy`).

## 31.4 Loading and calling

```kotlin dovy
import script.{Allow, Limits, ScriptHost, ScriptFailure, ScriptValue}

let host = ScriptHost(
    api = crmScriptApi(CrmForScripts(repo, mail)),
    allow = Allow(packages = ["json", "regex", "math", "time", "text"]),
    limits = Limits(time = 200ms, memory = 16_000_000, tasks = 8, depth = 500),
)

let rules = host.load("rules/big-deals.dovy")?        // load-time diagnostics depend on the engine
let onChange = rules.function<(Deal) -> Unit>("onDealChanged")?   // the signature is checked against the script's
let done: Result<Unit, ScriptFailure> = onChange.call1(deal)

// One script implementing an interface of the host
let exporter = host.loadAs<any Exporter>("exporters/markdown.dovy")?

// Formulas: one expression, with named inputs
let price = host.eval("base * (1.0 + margin) - discount", [
    "base": ScriptValue.float(100.0),
    "margin": ScriptValue.float(0.2),
    "discount": ScriptValue.float(5.0),
])?
```

- **Errors and failures.** Loading returns `Err(ScriptError)` with every diagnostic of the check, as `dovy check` would print them. A call returns `Err(ScriptFailure)` when the script fails (a `fail`, a bug such as an index out of range, a failure of the host function it called) or reaches a limit, with the kind (`Failure`, `Limit(LimitKind)`, `Cancelled`) and the script's stack trace by file and line. A script's own `Result` errors are values like any other.
- **Plugin interfaces.** `host.loadAs<any Exporter>(path)` checks the script against the host’s `@PluginInterface` trait. A distinct name keeps `load` unambiguous.
- **Built so far.** `script.function<F>(name)` checks the function's parameter and result types against `F` when it is taken and gives a `TypedFunction`, whose `call0` to `call4` take the host's own values and give the type the call is expected to give (`let done: Result<Unit, ScriptFailure> = onChange.call1(deal)`), in both engines; a function type cannot yet be the type of the handle, so the call names its arity. A script implements a `@PluginInterface` trait through `host.loadAs<any Exporter>(path)` (and `compileAs`), named apart from `load` since a name is not overloaded by type: the compiler writes `<Trait>FromScript(source)` for every `@PluginInterface` trait (both compilers, the same text), whose methods without a body call the script's functions of their names, and loading checks each against the trait's signature. Until `Plugged<I>` exists (23.9 is not built), a failure of the script inside a method fails the method. Tests: `tests/conformance/run/script_typed.dovy`, `script_plugin.dovy`.
- **Sources other than files.** `host.compile(name, source)` loads a script from a string (a database row, an editor in the application's own UI); the name appears in diagnostics and traces.
- **Fibers.** A call runs on the caller's fiber. A script may start tasks with `async` and use channels; they live in a `TaskScope` that belongs to the call, so none outlives it, and the `tasks` limit bounds how many run at once.
- **Calls from many fibers.** A loaded script may be called from many fibers at once. Each call has its own locals. As in [18.7](18-tooling.md#187-repl-and-scripts), a script's functions cannot see its top-level `let` and `var`, only `const` and `lazy let`, which are immutable, so a script keeps no hidden state between calls. State that must last goes through the host's API.

## 31.5 The sandbox

A script is checked against a set of capabilities when it is loaded. What it lacks is a load error naming the line, so a script never discovers a refusal in production.

| Capability | Default | Granted with |
|---|---|---|
| The host's API | Yes | `api =` |
| Pure standard library packages (`math`, `text`, `regex`, `json`, `time`, collections, `Seq`) | Only the ones listed | `Allow(packages = [...])` |
| Clock and random numbers | Yes, through `time` and `random` | `Allow(clock = false)` makes runs deterministic, with a fixed seed |
| Files | No | `Allow(files = [read(Path("data/")), write(Path("out/"))])`, paths checked after links are resolved |
| Network | No | `Allow(connect = ["api.example.com:443"])`; listening is never granted |
| Processes, environment, `os` | No | Never |
| `import c`, `import py`, `import java`, `import rust`, `unsafe`, `@Kernel` | No | Never: these are compiled code and the sandbox cannot bound them |
| Other Dovy packages | No | Bundled by the host (`Allow(packages = [...])` naming a dependency of the host that is pure Dovy and uses only granted capabilities) |

Network grants are built: with `Allow(connect = ["api.example.com", "data.example.com:8443"])` (a name alone allows ports 80 and 443) and `ScriptHost(fetcher = Fetcher(f))`, a script may `import http` and call `http.get(url)`, `http.post(url, body, contentType)` and `http.send(method, url, headers, body)`, each `Result<Response, String>` (`Response(status, headers, body)`). The host's `f: shared (FetchRequest) -> Result<FetchResponse, String>` makes every request, so the host chooses the client, a proxy or recorded answers; an `Err` of `f` reaches the script as an `Err`. A URL that is not `http` or `https`, carries a user name or an address, or names a host and port no grant allows stops the script, and a response larger than the memory limit too. Both engines take the same `http`. Test: `tests/conformance/run/script_net.dovy`.

Limits, each per call:

| Limit | What happens when it is reached |
|---|---|
| `time` | Counted by the interpreter in steps and checked against the deadline at every loop edge and call, so a loop without calls is stopped too; the call returns `Limit(Time)` |
| `memory` | Every allocation of the call is charged to a memory budget ([17.10](17-standard-library.md)); one that would pass it returns `Limit(Memory)` |
| `tasks` | Starting one more task returns `Limit(Tasks)` |
| `depth` | The interpreter keeps its own call stack, so a runaway recursion returns `Limit(Depth)` instead of overflowing the fiber's stack, which would end the program ([9.6](09-errors.md#96-bugs-fail-require-assert)) |
| `output` | The bytes a script may print or log; past it, `Limit(Output)` |

When a limit is reached, the call's tasks are cancelled and their cleanups run, its memory is released, and the host gets the failure. The script stays loaded and the next call starts afresh.

**Isolation.** (Not built as an API: `std.script` has no `Isolation` type and `ScriptHost` no `isolation` parameter. Today the engine decides: stage 1 runs in the host's process, the full engine in a confined worker process; see the status under stage 2.) By default a script runs in the host's process (`Isolation.InProcess`). The interpreter never gives a script an address, so it cannot read memory it was not given. For scripts from people the host does not trust at all (customers of a hosted service, code downloaded from the internet), `Isolation.Process` runs the interpreter in a child process confined by the operating system (seccomp on Linux, the sandbox profile on macOS, an AppContainer on Windows) and passes calls through a pipe, at the cost of a copy of each argument and result.

## 31.6 Hot reload

```kotlin dovy
let rules = host.watch(Path("rules/"))?              // every .dovy file in the folder, loaded and checked
rules.onReload { change -> log.info("rules: ${change.loaded} loaded, ${change.rejected.count} rejected") }

for script in rules.all() {
    if script.function<(Deal) -> Unit>("onDealChanged") is Ok(onChange) {
        let done: Result<Unit, ScriptFailure> = onChange.call1(deal)
        done.ok()
    }
}
```

- **Saved, checked, swapped.** A file that changes is loaded and checked again. If the check passes, the new version replaces the old one for every call that starts after the swap; calls already running finish on the old version, which is freed when the last of them ends. If the check fails, the old version stays in use and the diagnostics are reported (`change.rejected`), so a typo in a rule never takes the rule away.
- **No state to migrate.** Scripts hold no state of their own between calls (31.4), so a reload never has to carry values from one version to the next, the case where hot reload is hardest elsewhere.
- **Versions are known.** Each loaded script has a version number and the hash of its source, shown in its failures' traces and in `host.stats()`, so a log line says which version of a rule ran.
- **Cache.** A host may keep checked scripts between runs (`ScriptHost(cache = Path(".script-cache"))`), keyed by the source's hash, the API's version and the interpreter's version, so a restart does not check every script again.
- This is for scripts. Hot reload of the application's own compiled code in development is `dovy run --watch` ([20.5](20-debugging.md#205-repl-and-hot-reload)).

## 31.7 Tools for script writers

Scripts are written outside the application, so the host publishes what they need:

- **The API file.** `dovy build` writes, for each `@ScriptApi` trait of the program, a declarations file (`crm-v2.dovyi`: the trait, the types it names, their `///` documentation, the packages allowed). A folder of scripts points at it in its `script.toml`:

  ```toml
  [script]
  api = "crm-v2.dovyi"
  allow = ["json", "regex", "math", "time", "text"]
  ```

- **Built so far.** `ScriptApi.declarations()` gives the API file's text (the records and enums, and the API as a trait of the name scripts import, `pub trait crm { fun deal(id: String): Deal? }`), and `api.writeDovyi(dir, allow)` writes it as `<name>-v<version>.dovyi` with a `script.toml` when the folder has none; the host calls it (with `crmScriptApi(impl)` for an `@ScriptApi` trait) rather than `dovy build`. The `///` lines of the trait, its functions and its types are written with them (`run/script_api.dovy`). `dovy check DIR`, for a folder with a `script.toml`, checks every script and `stubs.dovy` against the API file and the allowed packages, with the messages of `dovy check` by each script's lines. `dovy run rule.dovy` runs a script of such a folder, and `dovy run --api crm-v2.dovyi rule.dovy` one without a `script.toml`; `dovy test` in the folder runs the `test` blocks of its scripts. Both answer the host's calls with the class of `stubs.dovy` that implements the API's trait (a `shared class` is one object for the whole run), compile the script as a program, and refuse what the sandbox refuses. `dovy lsp` reads `script.toml`: errors, completion and hover come from the API file, and going to a definition opens it. All this is in the Rust `dovy` only, as the worker is. Tests: `crates/dovy_cli/tests/script_check.rs`, `lsp.rs` (`scripts_are_edited_against_the_hosts_api`).
- **The editor.** `dovy lsp` reads `script.toml`, so the VS Code extension and the IntelliJ plugin give completion, hover, go to definition into the API file, and the sandbox's refusals as you type.
- **Command line.** `dovy check` checks a folder of scripts against its API file. `dovy run script.dovy --api crm-v2.dovyi` runs one with the host's API answered by a stub the script folder supplies (`stubs.dovy`, implementing the trait), and `dovy test` runs a script folder's tests the same way ([chapter 19](19-testing.md)).
- **In the application.** `host.check(source)` returns the diagnostics without loading, for an editor inside the application, and `host.complete(source, offset)` the completions, so a web CRM can offer its users the same help as an IDE. Built: `host.complete(source, offset)` gives a list of `Completion(label, kind, detail)`, sorted by name and narrowed by what is typed before the byte `offset`. After `name.` they are the functions of the host's API with their signatures (`tag(id: String, label: String): Unit`), the members of a package the script imports and the host allows, the cases of an enum of the host or of the script, or, for a value, the fields of its record or the members of its type (`split(separator: String): List<String>`, `first: Deal?`). The type is worked out from the text for any expression: a parameter or a variable, `deals.filter { it.amount > 10 }.first?.`, an element, an `if` or a `match`, a call of the host's functions or of the script's, and the names a `for` or a lambda brings (`it`, `d ->`). A name with no type found gives nothing. Elsewhere they are the names in reach: the script's functions, types, constants, the variables declared before the place and the parameters of the function it is in, the host's types, what the script imports, the built-in functions and the keywords. It reads the text as it is written, so a script that does not parse yet is completed too (`run/script_complete.dovy`).

## 31.8 Faster scripts built ahead of time

A script that turns out to be hot can be built, unchanged, into a WebAssembly component with `dovy build --script rules/big-deals.dovy --target wasm32-wasi`. The host loads the `.wasm` file with `host.load` as it loads source, with the same API, grants and limits; the component is compiled to machine code when it is loaded, and the source stays the reference. Hosts that accept only built scripts set `ScriptHost(sources = false)`.

**Built so far: scripts without a compiler beside them.** `dovy build --script rules/big-deals.dovy` checks the script against the API file of its folder's `script.toml` (or the one `--api FILE` names; with neither, against no host's API) and writes `rules/big-deals.built`, or the file `-o` names, the same file each time for the same script: the code the host's process runs ([31.10](#3110-how-it-is-built)), with what it was checked against. `host.load` and `host.compile` read it as they read source, and `host.build(name, source)` gives the same text from a program. Loading it takes under a millisecond and no `dovy` on the machine; it runs at the speed of the in-process interpreter. The host's grants and limits hold. A file built for another version of the API, for functions or types this host has otherwise, for a package it does not allow, or by another version of Dovy is refused with the reason; other APIs of the host do not matter. The file holds no source, so a call that only the script worker runs (one that starts tasks) fails and says so. `ScriptHost(sources = false)` takes built scripts only. Tests: `tests/conformance/run/script_built.dovy`, `crates/dovy_cli/tests/script_check.rs`.

**Scripts as components.** The same command with `--target wasm32-wasi` writes `rules/big-deals.wasm`:

```kotlin
import script.{ScriptHost, ScriptValue}
import wasm

let host = ScriptHost(api = crmScriptApi(app), sources = false, wasm = wasm.scripts())
let rules = host.load("rules/big-deals.wasm")?
rules.call("onDeal", [ScriptValue.text("a")])?
```

- `wasm.scripts()`, of the package `wasm` ([23.5](23-targets-and-execution.md#hosting-webassembly-from-dovy)), runs the component. The engine adds about 30 MB to the program, so it is there only for the hosts that ask for it. `host.compiled(name, bytes)` loads a component that is not in a file.
- It is checked as the other built scripts are: another version of the API, other functions or types, or a package the host does not allow is refused with the reason, before anything runs.
- Each call has an instance and a memory of its own, so nothing is kept between calls. It has the whole language, tasks included, which run one at a time. A call into the host crosses as JSON.
- The limits hold as for the source, with two differences: `depth` is counted as stack, 2 KB for each level, so small functions go deeper than the number; and `tasks` is not counted, their memory is. A call that waits for the host past its time ends there, and not when the host answers.
- A component gets nothing but the host's API: no file, no network, no environment. What it asks of the host is checked against the API's types, since a component may come from anyone.
- Loading compiles it: 0.3 s for a script of a few functions, 0.5 MB. `wasm.scripts(cache = "folder")` keeps the machine code, and the next start loads it in 5 ms. That code runs outside the sandbox, so only the program may be able to write to the folder.
- Starting a call takes about 0.25 ms, where one of the in-process interpreter takes a microsecond. The code itself runs 2 to 4 times as fast as there: recursive calls 2 times, a list built and sorted 3.4 times, maps 2.2 times. So a component is for scripts whose calls compute for a millisecond or more, or that start tasks.

Test: `crates/dovy_cli/tests/wasm_script.rs`, which runs `tests/wasm_script` with both compilers, from source and as a component, and a component that pretends to be the script.

## 31.9 Performance and size targets

`bench/script/targets.py` measures each target below, against CPython 3.13 and Lua 5.5, and fails when one is missed that it does not list as known:

| Measure | Target |
|---|---|
| Load and check of a 200-line script | Under 20 ms, in the full engine from 0.7; under 1 ms from the cache |
| A host's call into a script that returns at once | Under 1 µs |
| A script's call into the host's API | Under 200 ns more than a direct call |
| Throughput of interpreted scripts | At least the latest Lua release's interpreter and CPython's, on the same programs |
| Size added to a binary that imports `script` | Under 4 MB (the compiler's front end and the interpreter) |

Measured on 29 December 2026 on a 4-core Linux x86-64 machine. Met: loading in the compact engine (1 ms), a call each way (0.7 µs, and 0.17 µs more than a direct call), and the speed of CPython on every program (0.1 to 0.6 of its time on loops, calls and lists, about the same on maps). Against Lua 5.5, loops take 0.5 to 0.9 of its time, recursive calls 1.1 to 1.4x and lists about the same (0.9 to 1.3x); a map with the keys 0, 1, 2 and on takes 6 times as long, since Lua keeps those in an array. Missed:

- A script of the full engine loads in about 50 ms the first time when it is small and its functions take and give plain values (35 ms for the next one), and in 150 ms when it has 200 lines and types that read JSON. What is left is mostly reading the declarations of the prelude, for every script again. The 20 ms are a goal of version 0.7: they need a prelude that is checked when Dovy is built and loaded as it is. A script checked before loads from the disk cache or built ahead of time (31.8) in 0.3 ms when it is small, and in 1.5 ms when it has 200 lines and types that read JSON.
- The size added is 6.5 MB, for the two interpreters and their packages, without the compiler's front end.

The front end written in Dovy does not reach these two targets from inside the host's process: it is about 16 MB of code, and checks the same script in 190 ms.

## 31.10 How it is built

Scripting is built in two stages. The first is usable today; the second reaches every promise of this chapter.

**Stage 1: `std/script`, an interpreter written in Dovy (built).** The package `script` of the standard library holds a lexer, parser, checker and tree-walking interpreter for scripts, written in Dovy like `cache` and the other packages, so any Dovy program that imports `script` can run scripts, and one that does not links none of it.

- **The language of stage 1** is the part of Dovy that rules, formulas and pages use: `let`, `var`, `const`, `lazy let`, functions with default and named arguments, lambdas and closures (with `it`), `value` records and `enum`s with fields, `if`, `match` with patterns (`|`, `is`, ranges, bindings, nested cases), `for`, `while`, `break`, `continue`, `Int`, `f64`, `Bool`, `String` with interpolation and raw and multi-line strings, `List`, `Map` and ranges with their usual methods, `T?` with `?.` and `??`, `Result` with `Ok`, `Err` and postfix `?`, `fail`, `require`, `print`, duration literals (`50ms`, `2s`, `1min`, compared, added and scaled) and `sleep`. `async { ... }`, `await` and `parMap` are accepted and run one task after the other where it is started, so a script gives the results it would give with tasks running at once, only not their speed. Lists and maps are values, copied on write as in compiled Dovy. Classes, traits, `spawn`, `shared`, `defer` and `unsafe` are refused with a message naming the stage. Types written in a script are checked where values cross into a function, out of it and at the host's boundary; the rest is checked when it runs.
- **Load-time checks.** Before anything runs, the checker reports every unknown name (with the nearest known name as a hint), every wrong number of arguments, every import the sandbox does not grant (`os`, `net`, other languages' imports, packages not listed in `Allow`), every call to a member the host's API does not have, and an API version that does not match `// script: NAME N`.
- **The host's API** is a `ScriptApi` value: functions with their parameter and result types written as Dovy types, records and enums. Each host function is a `shared` function value, so a loaded script can be called from many fibers at once.

  ```kotlin dovy
  let api = ScriptApi("crm", version = 2)
      .record("Deal", ["id", "owner", "amount", "stage"])
      .enumType("Stage", ["Lead", "Negotiation", "Won"])
      .function("tag", ["id: String", "label: String"], call = tagged)
  let host = ScriptHost(api = api, allow = Allow(packages = ["math", "json"]), limits = Limits(time = 200ms))
  let rule = host.compile("big-deals.dovy", source)?
  rule.call("onDealChanged", [deal])?
  ```

- **Packages for scripts.** `math`, `text`, `json` (`parse`, `encode`), `time` (refused a clock by `Allow(clock = false)`, which also fixes the random seed) and `fs` (`readText`, `writeText`, `appendText`, `exists`, `list`, `remove`, only under `Allow(files = [...])`: paths relative to the host's root, never absolute, never through `..` out of a grant, never through a symbolic link, writes only where granted).
- **`text` and `time` for scripts.** `text`: `escapeHtml`, `urlEncode`, `urlDecode`, `isBlank`; `format(pattern, values...)` in `printf` style (`%s` any value, `%d`, `%f` and `%.2f`, `%e`, `%x`, `%X`, `%o`, `%b`, `%c`, `%%`; a width pads on the left, `-` on the right, `0` with zeros, `+` shows the sign); `formatNumber(x, decimals = 0, point = ".", thousands = ",")`; patterns, in the syntax of the prelude's `Regex`: `isMatch(text, pattern)` (the whole text), `search` (the first match and its groups, as a list, or null), `searchAll`, `replacePattern(text, pattern, replacement)` (`$1`, `${name}`), `splitPattern`; an invalid pattern stops the script with its reason; `stripTags`, `newlinesToBr`, `slug`; `base64Encode`, `base64Decode` (null when not base64 of UTF-8 text), `md5`, `sha1`, `sha256`, `hmacSha256(text, key)` as lowercase hex, and `randomToken(bytes)` from the system's secure generator (the digests are written in Dovy in `std/script/digests.dovy`, so a program that runs scripts links no cryptography library). `time`: `nowMillis()`, `nowIso()`, `today()`, `format(millis, pattern, zone = "UTC")` and `parse(text, pattern, zone = "UTC")` (milliseconds, or null) in the pattern letters of 17.6; a text with its own zone or offset is read as it says, a date alone is its midnight, and a zone that does not exist stops the script.
- **Limits** of 31.5 except `tasks` (stage 1 runs tasks one after the other; `sleep` past the deadline stops the call): steps counted and the deadline checked every 256 steps, memory charged for each string, list and map a script makes, an interpreter call stack bounded by `depth`, and output counted in bytes.
- **Compact code.** When a script is loaded, its functions and top level become compact code (`std/script/vm.dovy`): locals, arithmetic, comparisons, `and`, `or`, `if`, `while`, `for` over ranges, lists, maps and strings, calls of the script's functions and `return` run as a list of integers, with no tree to walk; the rest runs on the tree from inside that code, so the two always agree. The commonest sequences are fused into one operation (a local and an Int, two locals, `x op= y`, a comparison and its jump, a method, an element or a field of a local, `x[i] = v`, `??`), calls of the script's functions and lambdas fill their slots straight from the stack, and a `for` loop whose body makes no closure reuses its variable. Measured on one machine against CPython 3.13: a `for` loop over a range as fast, a `while` loop about 1.5 times slower, recursive calls about 12 times, building lists 3 times and maps about 4 times; a page that builds a 2,000-row HTML table takes a few milliseconds.
- **Caching and reload.** Checked scripts are kept in a `ScriptStore` keyed by their source, the API's version and the interpreter's version; `host.watch(dir)` gives a `ScriptFolder` whose `refresh()` loads changed files, keeps the old version of a file whose new version fails its check, and drops removed files (31.6).

**Stage 2: the compiler's front end (Phase 7).** The lexer, parser, checker and MIR lowering of the compiler written in Dovy ([21.1](21-implementation.md), Phase 4) replace stage 1's front end, so scripts get the whole language and exactly the messages of `dovy check`, with the host's API made from an `@ScriptApi` trait as in 31.3 and `function<F>` checking signatures. The checked MIR is turned into a compact register code run by an interpreter that shares the runtime's values with the host, so arguments cross without a copy. Stage 2 adds the `tasks` limit, network grants, `Isolation.Process`, the on-disk cache, the editor support of 31.7, and the performance targets of 31.9, which stage 1 does not reach. Scripts written for stage 1 run unchanged in stage 2.

- **Built so far: the full engine.** `ScriptHost(engine = Engine.Full)` runs a script through the front end of the compiler written in Rust and its reference MIR interpreter ([21.8](21-implementation.md)), in a worker process the host starts once and keeps (`dovy script-worker`, found through `ScriptHost(dovy = ...)`, `DOVY_SCRIPT_WORKER` or the `PATH`). The process runs until the program ends or `host.close()` ends it; after that the host's full engine scripts fail when called and it loads no other. `Engine.Auto`, the default, runs a script in stage 1 when stage 1 accepts it, and in the full engine when stage 1 refuses what the script uses and every record field and parameter of the host's `ScriptApi` has a type; `Engine.Compact` is stage 1 alone. The worker checks the script with the whole language and gives the messages of `dovy check` by the script's own lines; the host's API reaches it as Dovy declarations (its records and enums, and per API a class whose static functions send each call back to the host, which runs `HostFunction.call` on the caller's fiber); values cross as JSON (numbers, `String`, `Bool`, `List`, `Set`, `Map` with `String` keys, `T?`, records, enum cases with or without fields, tuples, which the host sees as lists, and `Result`, an `Err` as its text), and a function whose parameters or result do not cross is not callable by the host. A host function that stage 1 types with `Any` reaches the full engine typed: an `Any` or `Any?` parameter becomes a type parameter, so it takes any value that crosses, a parameter that is a list of `Any` takes a list of numbers, strings, `Bool`, JSON values, lists of them and `null` (`db.query(sql, [id, name])`), and `Any` elsewhere becomes `json.JsonValue` (so `page.session(name)` gives a `json.JsonValue?` to a page that declares a class; test: `hosting/serve`, `a page that declares a class runs in the full engine`). A file of the host's root is imported by path as in stage 1 (`import "lib/shop.dovy"`, 31.11): the host joins the text of every imported file to the script's before the worker checks it, refuses statements outside a declaration in it, and gives each message and frame its own file and line; `Script.files` lists them, and such a script is not kept by source alone. `text`, `math`, `time` and `fs` are those stage 1 has, with the same grants, when the script names only what they hold there (`std/script/packages.dovy`): `math` and simple tests run in the worker, the rest is a call the host answers. Tests: `tests/conformance/run/script_files.dovy`. Its sandbox refuses foreign imports, `unsafe`, the packages that reach the machine (`os`, `fs`, `net`, `http`, `sql`, `log` and the like) whatever `Allow` lists, and every other package `Allow` does not list. Its limits are `time` (checked every 1,024 MIR statements and at every block, so an empty loop stops), `memory` (the heap the run holds, counted at each allocation, with 4 MB more for the wrapper's JSON), `tasks` (running at once), `depth` and `output`, failing with the compact engine's messages; a failure gives its message and the script's frames. It is what `Isolation.Process` describes, though no `Isolation` type or `ScriptHost(isolation = ...)` parameter exists yet to choose it (the engine chooses), with the operating system's confinement: once it has its folder the worker installs, on Linux, a seccomp filter that refuses starting programs, sockets, tracing, mounts, namespaces and kernel modules, and a Landlock ruleset (where the kernel has one) that lets it write only inside its folder; on macOS, a sandbox profile that denies the network, starting programs and writing outside the folder; elsewhere nothing more. The front end's diagnostics are read back from a file of that folder, so checking a script starts no program. Of the standard library, only the functions that a script may run are checked with it: those its own functions call, what these call, every implementation of a trait's member called, and what runs on the values of the types met. A script with an error is checked again with the whole library, so it is told what `dovy check` tells, and so is one for which the compiler asks for a function left out (test: `script_suite.rs` compares the two checks on the programs of the conformance suite, those with errors included). `DOVY_SCRIPT_UNCONFINED` turns the confinement off for debugging. `ScriptHost(diskCache = dir)` is the on-disk cache: the host keeps each checked program in `dir` as the code its own process runs, under an FNV-1a hash of the script's name and source, the API's declarations, the APIs and packages it may import, and the build of `dovy`, and with all of that beside it, compared when it is read. A script loaded again takes about 0.3 ms and starts no worker (checking it takes 50 to 150 ms). A call that needs the worker loads the script there, and the worker then keeps its MIR (serialized with postcard) in the same folder; its confinement lets it write there too. A script with errors is not kept. `diskCacheLimit` is what the folder may take, 64 MB by default: past it the scripts kept longest ago are removed. Test: `tests/conformance/run/script_cache.dovy`. The worker alone does not reach the targets of 31.9 (scripts 4 to 23 times slower than CPython 3.13 on loops and calls; `bench/script`), so it runs only what needs it.

  **The in-process interpreter.** With the checked script, the worker sends its whole MIR as a flat register code (`crates/dovy_cli/src/script_machine.rs`, after `script_inline.rs` has written the small functions of the prelude out where they are called and put the parts of small values in registers), and `std/script/machine.dovy` runs it in the host's process: strings, lists, maps, records, enums, classes, traits, closures, `Result`, printing, failures with their frames, and calls into the host. A call has a memory of its own, a run of bytes the code reaches by offsets that are checked, so a fault of the code can only stop the call; the host's memory is out of its reach. References are counted there as in a compiled program, cycles included, and the limits of 31.5 hold with the worker's messages. A function whose parameters and result are `Int`, `Bool`, `f64` or `String` takes and gives them as they are (an `f64` result that is an infinity or a NaN is null), and so does a call into a host function of such types. Lists, maps with `String` keys, records, enum cases, `Result` and `T?` made of these, and `Any` in a result, cross between the script and a host function in their parts, by code written for each type the API names (`std/script/crossing.dovy`): a query that gives 1,000 rows of five columns takes about 6 ms, 23 ms as JSON. JSON is left for sets and tuples of the host's, a parameter typed `Any`, and the arguments and result of a script's function of other types. The worker sends only what a script can reach: a page with a query is 85 KB. What only the worker has (tasks, and the packages whose functions are the runtime's own, such as sockets) moves the call there: the script starts again in the worker, which is given the host's earlier answers, so the host is asked nothing twice, and the next calls of that function go straight to the worker. `ScriptHost(inProcess = false)` keeps every call in the worker, `script.runsInProcess(name)` tells which way a call goes. Measured on 29 December 2026 against CPython 3.13 (`bench/script`): `loop` and `while` 0.1x its time, `calls` 0.5x, `lists` 0.6x, `maps` 1.0x (31.9 has the other targets). Tests: `tests/conformance/run/script_fast.dovy` `script_machine.dovy` and `script_crossing.dovy`, which run each call both ways.

  Left of stage 2: the `Isolation` type and `ScriptHost(isolation = ...)`, so a host picks in-process or confined-process runs itself; and loading in under 20 ms the first time, a goal of version 0.7 (31.9). `@ScriptApi` traits (31.3) and network grants (31.5) work in both engines. Test: `tests/conformance/run/script_full.dovy`.

- **Targets.** Scripting works on every native tier-1 target and on `wasm32-wasi` and `wasm32-web`. It is not available in the `embedded` and `freestanding` profiles ([23.8](23-targets-and-execution.md#238-embedded-and-freestanding-programs)).
- **Tests.** `tests/conformance/run/script_language.dovy` runs the language of stage 1, `script_host.dovy` the host API, the checks, the sandbox, each limit, formulas and reload. The conformance suite's programs (`tests/conformance/run`) run as scripts too, through the full engine, and print what the compiled program prints: `crates/dovy_cli/tests/script_suite.rs`, one in ten by default and all of them with `DOVY_SCRIPT_SUITE=all`. A program that imports what the sandbox keeps from scripts is refused for that and nothing else; those the interpreter does not run yet (cryptography, C functions, sockets, thousands of tasks at once) or runs for more than 20 seconds are listed.

## 31.11 Shared hosting: `dovy serve`

Most of the web still runs on shared hosting: a folder on a server where `.php` files sit next to HTML, CSS and images, and each request runs a file. `dovy serve` gives Dovy the same model, with the sandbox of this chapter around every page.

```text
site/
  index.dovy          the page for /
  guestbook.dovy      the page for /guestbook (and /guestbook.dovy)
  blog/index.dovy     the page for /blog/
  style.css, logo.png served as files
  data/               files pages may write; never served
  private/            files pages may read; never served
  site.toml           the site's settings; never served
```

```kotlin dovy
// guestbook.dovy
import page
import fs
import json

const BOOK: String = "data/guestbook.json"

fun entries(): List<Map<String, String>> {
    let text = fs.readText(BOOK).ok() ?? return []
    let parsed = json.parse(text).ok() ?? return []
    var out: List<Map<String, String>> = []
    for e in parsed {
        out.add(e)
    }
    return out
}

if page.method() == "POST" {
    let who = page.form("name") ?? ""
    let what = page.form("message") ?? ""
    if not who.isBlank and not what.isBlank {
        var all = entries()
        all.add(["name": who.take(40), "message": what.take(500)])
        _ = fs.writeText(BOOK, json.encode(all))
    }
    page.redirect("/guestbook")
    return
}

print("<h1>Guestbook</h1><ul>")
for e in entries() {
    print("<li><b>${page.escape(e["name"] ?? "")}</b>: ${page.escape(e["message"] ?? "")}</li>")
}
print("</ul>")
print("""<form method="post"><input name="name"><input name="message"><button>Sign</button></form>""")
```

A page's `print` (and `page.write`) goes into the response.

- **Pages are scripts.** A request for `/x` runs `x.dovy` (or `x/index.dovy`; `/x` without its slash is redirected to `/x/`). The page is parsed and checked on its first request, kept, and checked again when its file changes (by modification time and size), so saving a file publishes it. A page that does not check answers `500`, with its diagnostics in the server's log (and on the page with `debug = true`); the other pages keep working.
- **Slow pages.** A page starts in the simple interpreter of 31.10, which reads it in under a millisecond. When a run takes 20 ms or more, the next runs try the full engine, which checks the page once (50 to 150 ms); the page stays there when its shortest run is at least a tenth shorter, and goes back when it is not after three runs, when a run fails, or when the full engine refuses the page or the server has none. The choice and the checked page are kept in the site's `.cache/scripts/` (at most 4 MB, never served), so a server run as CGI, which starts for each request, finds both; a changed page starts again. A page that sums 300,000 terms goes from 36 ms to 4 ms. Tests: `hosting/serve` (`a page that computes for long moves to the full interpreter, and a short one stays`).
- **Template pages.** A request for `/x` also finds `x.dhtml` (`x.dovy` first when both exist; `/x.php` runs either, and `/x.html` runs `x.dhtml` when no `x.html` file exists). A template is HTML that the server turns into a page script before checking it: `{{ e }}` writes `e` as text escaped for HTML (`null` writes nothing), `{{{ e }}}` writes it as it is, `{% if c %}`, `{% else if c %}`, `{% else %}`, `{% for p in e %}`, `{% while c %}` and `{% end %}` (also `endif`, `endfor`, `endwhile`) wrap text, `{% include "p.dhtml" %}` puts another template in place (a path from the template's folder, or from the site's root with a leading `/`; never out of the site, at most 16 deep, never itself), `{% import x %}` imports and any other `{% code %}` is Dovy code over one line or several; `{# ... #}` is left out. `import page` is implied. A line that holds only `{% %}` and `{# #}` marks and blanks leaves nothing in the output. A template whose file name starts with `_` is a part, never answered as a page and not checked on its own. Each line of the page script remembers the template file and line it came from, so check errors and failure traces name the template's line. The script is kept in memory and in the site's `.cache/templates/` (written aside then renamed), with the modification time and size of the template and of every part it includes, and made again when one changes. `.dhtml` files are never served as files.
- **The `page` API.** The request: `method()`, `path()`, `url()` (path and query), `host()`, `isHttps()`, `remoteAddress()`, `query(name)`, `form(name)`, `param(name)` (form, then query), `queryAll(name)` and `formAll(name)` (every value of a repeated name, `tags[]` included), `params()`, `body()`, `header(name)`, `cookie(name)`. The response: `write(text)`, `status(code)`, `setHeader(name, value)` (refusing line breaks and the headers that frame the response), `setCookie(name, value, maxAge)` (always `HttpOnly` and `SameSite=Lax`, `Secure` over HTTPS), `setScriptCookie(name, value, maxAge)` (the same without `HttpOnly`, for the page's JavaScript: the one opt-out, named so that it shows in review), `deleteCookie(name)`, `redirect(url)`, `escape(text)`, `log(text)`.
- **Sessions.** `session(name)` gives the value a page stored with `setSession(name, value)`, of any type a script has (numbers stay numbers, lists and maps stay lists and maps); `removeSession(name)`, `endSession()`, and `renewSession()`, which gives the session a new id with the same values, to call when a visitor signs in so an id planted before is worth nothing after. `flash(name, message)` keeps a message for the next request only, `takeFlash(name)` reads and removes it. Names starting with `_` are the server's. Sessions are JSON files under `.sessions/` named by a random id in the `DOVYSESSID` cookie (`HttpOnly`, `SameSite=Lax`, `Secure` over HTTPS), and expire after `sessionTtl`.
- **Forms and passwords.** `csrfToken()` is a random token kept in the session, `csrfField()` the hidden input holding it, and `checkCsrf()` is true when the request sends it back (form field `_csrf` or header `X-CSRF-Token`). `hashPassword(password)` gives `pbkdf2-sha256$ROUNDS$SALT$KEY` (600,000 rounds for new hashes, a random 16-byte salt) and `verifyPassword(password, hash)` checks one in constant time, or a bcrypt hash from PHP's `password_hash` (`$2y$...`, through `crypto.bcrypt`), so the users of a site moved from PHP keep signing in; `passwordNeedsRehash(hash)` is true for a hash to make again with `hashPassword` at the next sign-in (bcrypt, or fewer rounds than today's, including earlier 120,000-round hashes).
- **Uploads.** A `multipart/form-data` request's files are kept for the request only: `uploads()` lists them (`field`, `name`, `type`, `size`), `upload(field)` gives one or null, `saveUpload(field, path)` copies it into a folder the site may write (31.5), and `safeFileName(name)` makes a visitor's file name safe to keep. A malformed body answers `400`.
- **Mail.** `mail(to, subject, text)` sends through the SMTP server of `[mail]` in site.toml (`host`, `port`, `security` = `starttls`, `tls` or `none`, `username`, `password`, `from`, and `per_request`, the most a request may send, 5 by default, at most 50); one address per call, refusing line breaks.
- **Files of the site.** A page may `import "lib/helpers.dovy"`: the path is relative to the page's folder (`/` for the site's root, never out of it), and the file holds declarations only (functions, constants, types, imports), which join the page's. A page is checked again when one of its files changes.
- **The site's database.** With `[database]` in site.toml (`url = "mysql://user@host:3306/name"`, the password in `password` or in the environment variable named by `password_env`), a page may `import db`: `db.query(sql, params)` gives the rows as maps from column to value, `db.queryOne` the first row or null, `db.queryValue` the first column of the first row or null, `db.execute(sql, params)` the number of rows changed, `db.tryExecute` the same as a `Result` whose `Err` is the database's reason (a duplicate key), `db.lastInsertId()`, and `db.begin()`, `db.commit()`, `db.rollback()`. Values are passed only as parameters (`?` in the SQL, a list for `in (?)`), never inside the SQL text. MySQL and MariaDB are reached through the driver written in Dovy (24.6), with TLS when the server offers it; a request opens one connection on its first query and closes it at its end, rolling back a transaction left open. A query gives at most 100,000 rows. Without `[database]`, `db` stops the page with how to add it.
- **The sandbox of a page.** A page may import `page`, `math`, `text`, `json`, `time` and `fs`; `fs` reaches only the site's folder, writes only under `data/`, and never leaves it. Each request has a time limit (2 s by default, `504` when reached), a memory limit (64 MB), an output limit (16 MB) and a call depth limit; a site has a number of requests it may run at once (16; past it, `503`) and a largest request body (8 MB; past it, `413`). A failing page answers `500` and never stops the server or another site.
- **`site.toml`.**

  ```toml
  [site]
  name = "My shop"
  debug = false            # true shows script errors on the page

  [limits]
  time = "2s"
  memory = "64mb"
  output = "16mb"
  concurrency = 16
  body = "8mb"

  [allow]
  packages = ["math", "text", "json", "time", "fs"]
  write = ["data"]
  read = []                # more folders readable besides the site's own files
  ```

  A site may lower the server's limits, never raise them.
- **Logs.** Every request goes to the site's access logs, in Apache's `combined` or `common` format or as JSON lines (time, site, host, remote address, method, path, query, status, bytes, milliseconds, referer, user agent), so the log tools and hosting dashboards that read Apache's logs read these. Failures and the lines pages write with `page.log(text)` (PHP's `error_log`) go to its error logs, as text (`[time] [level] site path: message`) or JSON. A host names files for every site (`--access-log [FORMAT:]PATH`, `--error-log [FORMAT:]PATH`, repeatable, with `{site}` for the site's folder name, such as `/var/log/dovy/{site}/access.log`), and a site names more in its `[log]` table, inside its own folder only (`logs/` is never served). Without an error log, errors go to standard error, which is the web server's error log under CGI and FastCGI. A file past `max_size` is rotated to `NAME.1`, keeping `keep` old files.

  ```toml
  [log]
  access = "logs/access.log"            # or a list of files
  error = ["logs/error.log"]
  format = "combined"                   # combined, common or json
  error_format = "text"                 # text or json
  level = "info"                        # info keeps page.log lines; error only failures
  max_size = "10mb"
  keep = 5
  ```
- **Playground.** A site may give visitors an address that runs the Dovy script they send: `[playground]` with `path = "play/run"`. A `POST` of the source runs it as a script with nothing granted (no host API, no files, network or environment, no tasks; only packages that compute and reach nothing: `math`, `text`, `json`, `time`, `collections`, `sync`, `validation`, `encoding`, `csv`, `toml`, `yaml`, `xml` and `uuid`), within the playground's own limits (`time` 200 ms, `memory` 8 MB, `output` 64 KB, `depth` 64 and `source` 16 KB by default, at most 1 s, 32 MB, 1 MB, 200 and 64 KB), and answers JSON: `{"ok", "output", "error", "ms", "limited"}`. A program with `fun main()` runs it. A script the compact interpreter does not read (classes, traits, generics, members of values, `import pkg.{Name}`, a package it does not hold, a name it does not know) goes to the full engine of 31.10 under the same limits and with nothing more granted: dovy-serve starts the worker from beside it: `dovy-script-worker`, the front end and the interpreter alone (the crate `dovy_worker`; about 16 MB where `dovy` is 68 MB), or `dovy` itself. On shared hosting it is uploaded as `cgi-bin/dovy-script-worker` and denied to the web by `cgi-bin/.htaccess`; without it such a script is answered with the reason. `dovy-serve --play FILE` runs one file as the playground would and prints its answer. Runs are counted by visitor address and for the whole site (`runs_per_minute`, default 20; `site_runs_per_minute`, default 300) in `.playground/` under a file lock, so the counts hold across CGI processes; past them the answer is `429`. `dovy-serve --runnable SITE_DIR` runs every `<pre><code class="dovy">` block of a web site's pages the same way and prints the FNV-1a hashes of those that run and print something, for pages to offer a Run button.
- **Files.** Other files are served as they are, with their type, `ETag`, `Last-Modified`, `304 Not Modified` and `X-Content-Type-Options: nosniff`. `.dovy` sources, `site.toml`, `data/`, `private/`, `logs/`, `cgi-bin/` and every name starting with `.` are never served (`404`), nor are files another server would run or read (`.php` and its variants, `.inc`, `.ini`, `.env`, `.htpasswd`, `.sql`, `.bak`, `.swp`, names ending in `~`), and a path that would leave the site's folder is `404`.
- **Moving from PHP.** A request for `x.php` runs `x.dovy` or `x.dhtml` when one exists, so the addresses of a site moved from PHP keep working. `dovy-serve --from-php PATH` (a file or a folder; `--force` replaces existing files) writes, next to each `x.php`, the template `x.dhtml` for a page, the template part `_x.dhtml` for an included file that writes HTML and declares no function, class or `return` (included in place with `{% include %}`, it sees the page's variables), and `x.dovy` for any other included file. In a template the HTML stays as it was, `<?= e ?>` and an `echo` of a value become `{{ e }}` (escaped, `htmlspecialchars` dropped), `if`, `for` and `while` around HTML become tags, and the rest of the code goes in `{% %}`, where `echo` becomes `page.write`; `$_GET`, `$_POST`, `$_REQUEST`, `$_COOKIE`, `$_SESSION`, `$_SERVER` and `$_FILES` become the `page` API; `include` and `require` of a `.php` file of functions become `import` of its `.dovy` and a call of the function the included file becomes (`include_inc_header()`), which takes the variables it reads from the including page as named parameters; functions, `if`/`elseif`/`else`, `while`, `do`, `for` (a range when it counts), `foreach`, `switch` (a `match`), PHP's alternative syntax (`endif`, `endforeach`...), string concatenation and interpolation, and the common functions of strings, arrays, numbers, dates (`date` patterns are translated), `preg_*`, hashes, passwords, mail, JSON and files. PDO and mysqli become `db`: a prepared statement runs at its `execute`, `while ($row = ...fetch...)` becomes a loop over the rows, and SQL built from values (`"... id = $id"`, `"... name = '" . $name . "'"`, `"... LIKE '%$q%'"`) gets `?` in their place and the values as parameters. PHP's truthiness becomes `truthy(v)`, a loop over an array of unknown kind `valuesOf` or `entriesOf`, and a whole number a computed amount is added to starts as an `f64`; these helpers are written into the page that uses them, or into `php-helpers.dovy` at the site's root when files share them. **Classes** become Dovy classes, traits and enums: a class another extends is `open`, an interface is a `trait`, a PHP `trait` is written into each class that uses it, a backed `enum` keeps its values, constructor parameters that set a property are the class's header and other first assignments the property's start value, `__toString` is `show()`, constants are `static const`, and static properties that hold no object live in a `shared class` behind `static lazy let statics`. Types come from PHP's own, then `@var`, `@param` and `@return`, then the default value, then what the class assigns or appends; `String` and a note where nothing tells. A file that declares a class and does nothing else becomes a file to import, and a page imports the file of each class it names, as an autoloader finds it. A site with classes has typed helpers, as its pages run in the full engine. What it cannot translate (magic methods, exceptions that are caught, static properties that hold objects, references, `eval`, variable variables, `global`, a computed `include`, SQL whose structure comes from values) is listed with its file and line and marked `TODO(php)` in the page.
- **Modes.**

  | Command | Use |
  |---|---|
  | `dovy serve DIR --listen 127.0.0.1:8080` | HTTP, behind a reverse proxy (nginx, Apache, Caddy) or alone for development |
  | `dovy serve DIR --fastcgi 127.0.0.1:9000` | A FastCGI responder for Apache (`mod_proxy_fcgi`) or nginx (`fastcgi_pass`), as PHP-FPM is |
  | `dovy-serve --cgi` | A CGI program: the web server starts it for each request, with the site from `DOCUMENT_ROOT`; for hosting that runs CGI but no long-lived process |
  | `dovy serve --sites DIR --listen ...` | Many sites, one folder each under DIR, chosen by the request's host name (`www.` and the port ignored) |
  | `dovy serve DIR --check` | Checks every page of the site and exits with 1 if one fails; warns when a site with a `cgi-bin/` has no `.htaccess`, or one that is not the deny-list `--init-cgi` writes |
  | `dovy serve --init-cgi DIR [--keep-php] [--force]` | Writes the `.htaccess` files of shared hosting (CGI): a deny-list of hidden files, `data/`, `private/`, `logs/`, settings, databases, logs and backups, which Apache would otherwise serve itself, and the routes to `cgi-bin/dovy-serve`; with `--keep-php`, only addresses whose `.dhtml` or `.dovy` page exists go to Dovy |

  The server's own limits (`--time`, `--memory`, `--output`, `--max-body`, `--concurrency`, `--connections`) cap every site's.
- **The program.** `dovy serve` runs `dovy-serve`, a separate static program (`hosting/serve`, about 15 MB) found beside `dovy`, through `DOVY_SERVE` or on `PATH`, so the compiler is not needed on the server: a host installs the one file, and a site is only its folder of sources.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
