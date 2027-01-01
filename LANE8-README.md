# Lane 8: two tasks that shared one object, and the Linux tests before 0.5.7

31 December 2026. Branch `lane8-shared-tasks`, from `main` at `3ac64c8be`.

## 1. The fault

A plain `class` object belongs to one task. The compiler must refuse a program in which two tasks reach the same one. It missed some.

The smallest program, which the unrepaired compiler accepts without a word:

```kotlin
class Tally() {
    pub var n: Int = 0
}

open shared class Base() {
    pub open fun poke() {}
}

shared class Held<T>(x: T, f: shared (T) -> Unit) : Base() {
    pub override fun poke() {
        f(x)
    }
}

fun main() {
    let t = Tally()
    let b: Base = Held(t, { it.n += 1 })
    let k = async { b.poke() }  // another task changes `t`
    t.n += 1                    // and so does this one
    await k
}
```

A `Held<Tally>` may not go to another task, and the compiler knew that. Seen as a `Base`, it could: that type does not say what the object holds.

**What goes wrong when it runs.** The two tasks change one object with no lock. A change is lost, or both change the count of references of the same object, which is then freed twice. With an object in the field instead of a number, four programs of the forms below ended with a segmentation fault or "an object being destroyed was stored" in 14 of 16 runs with the released 0.5.6 for Linux x86-64.

**Which fault the note meant.** The note names no program. `HANDOFF.md` had one line, "Not detected yet", with two: a task that keeps another reference to an object it returns, and plain objects captured by the closures of a `Seq` handed to `buffer` or `merge`. The first is refused by the other checks (now tested, one case for each way). The second is form 3 below and is most likely the one meant. Reading the check in both compilers and writing about 60 small programs showed the other forms, of the same kind and just as old.

| | Accepted before, refused now |
|---|---|
| 1 | An object of a `shared class` that holds a plain object, used as its superclass; also through the superclass's own methods |
| 2 | A class that extends a generic `shared class`: `Tallies : Store<Tally>` was taken as safe to share |
| 3 | The functions of a `Seq` before `buffer`, `merge`, `mapConcurrent` and the other stages that run in a task: they could use a plain object or a `var`, and the sequence itself could be used again |
| 4 | Plain objects as the elements of `batch`, `windowed`, `throttle`, `debounce`, `sample`, `timeout`, `combineLatest`, `tryMapConcurrent` and `tryMapUnordered`: the check knew four stages by name and not these |
| 5 | The collections of `std.sync` with plain objects in them (`ConcurrentMap<Int, Tally>`, the queues, the sorted and copy-on-write ones), given to a task. They keep their elements in words that no field's type shows |
| 6 | A method that hands its `T` to a task, called through a superclass it overrides, or through a trait that its superclass implements |
| 7 | A generic `shared class` with a field whose type is not written, taken by a task that is checked before the class's constructor |

**Since when.** The files of the check are the same in `v0.5.6` and in `main` before this lane, so all seven are in 0.5.6. Forms 1, 2, 3 and 5 were run with the released 0.5.6. The check of what generic code hands over dates from 0.5.0.

## 2. The repair

The same in both compilers, with the same messages.

- **What a `shared class` holds** (`shared_parts` in `crates/dovy_hir/src/lib.rs`, `compiler/src/hir/shareable.dovy`): its own fields, its superclass with the types that is given, and each type parameter that nothing in the class names. The compiler in Dovy had this rule in four copies; it now has one.
- **An object is asked about where it is made** (`made` in `sharing.rs` and `sharing.dovy`): it must be as safe to share as each class it extends, and what its overriding methods hand over must be safe too.
- **What the prelude hands over** is found from the five functions that start the tasks, through the calls between them. A new stage needs no entry in a list.
- **Sequences** (`pulled.rs`, `pulled.dovy`, new): from each stage that runs in a task, the compiler goes back to the lambdas the sequence was made of, through variables, results of functions, parameters, traits and overriding methods. A plain object made in a function for the sequence it returns stays legal: nothing else reaches it.
- **A sequence or a function read out of a list or a map** (found in review of this branch, after the first report): `all[0].buffer(1)` was still accepted, because the pass asked a function's body what its result is made of, and `List.get` has none. The result of a function the compiler provides now counts as holding what the function was given. The program ran with the branch before this repair and lost counts in 3 of 6 runs on macOS arm64.
- **Types known late** are asked once more when every body is checked.

No check was weakened, there is no new `unsafe`, and no exception for a test. One exception that existed is kept: a `@Cached` function that returns a `Result` keeps only its `Ok`s, so the error's type is not asked.

**Not covered.** A `Seq` that an object keeps in a field and also gives to a stage, and a second variable that holds the same `Seq`: two tasks can still pull such a sequence. This is older than 0.5.7, and is written in chapter 11.5 and in `HANDOFF.md`.

**Tests added.** Refused: `shared_superclass`, `shared_replaced`, `shared_words`, `shared_words_late`, `shared_late`, `shared_stages`, `shared_pulled`, `shared_pulled_again`, `shared_pulled_element`, `task_result_kept`. Legal, run: `shared_superclass_fine`, `seq_pulled_fine`.

**Documents.** Chapters 11.5, 11.6 and 28.7, `docs/ai/dovy-essentials.md`, the pages made from them, `HANDOFF.md`, and `release/v0.5.7-notes.md` (there is no `release/notes.md`).

## 3. What the repair refuses in this repository

All 1,107 programs of `tests/conformance/run` and all 108 projects (compiler, db, cache, stream, ui, 3d, hosting, packages, examples, tutorials) were checked with the repaired compiler.

- **One program is refused, and rightly:** `run/seq_handed_over.dovy` used a sequence and its plain `Step` again after a stage had taken them. It now makes the `Step` in the function that returns the sequence and only holds the sequence. It still finds what it was written for: with the prelude's `__handOver` taken out, it crashes.
- **Two mistakes of my first version, repaired:** it refused `grpc_unary` and `proto_messages`, where a server's method was taken for the client's of the same trait, and `cache_store`, the `@Cached` case above. For the first, the compiler now follows which types a type parameter is really given.
- **Projects:** none is newly refused. Four do not check as they stand, before the repair too. `hotel` and `shop` (tutorials 14 and 18) want a checkout of Dovy beside them: with one, both check. `greetings` (tutorial 10) is a library without `main`. `db/examples/microservices/accounts_contracts` names databases its configuration does not list.

The check takes little time: `db/server`, the largest project timed, 55.7 s of processor time with the compiler in Dovy, 54.5 s before.

## 4. The Linux tests

**The owner ended the lane at 17:39 UTC, before the set was finished.** What follows is what had run.

Commit tested: `5bb049d65`, which is `main` at `3ac64c8be` with the repair. Later commits of this branch change only this report and merge videos and pages of the site. Newer commits on `main` (up to `9c25cef8c`) change only the site and its videos; they are not merged here.

Machine: this container, Linux x86-64, 4 cores. The tests are CI's `cargo test --workspace` in the dev profile, with CI's settings and the GPU drivers it installs. I ran them two to three binaries at a time, where CI runs one.

| Step | Result |
|---|---|
| `cargo fmt --all --check` | passed |
| `cargo clippy --workspace --all-targets`, warnings as errors | passed |
| Test binaries | 97 of 106 runs finished: 95 passed, 2 failed. 719 tests passed, 2 failed |

Suites asked for by name, all finished ones without a failure:

| Suite | Passed | Failed |
|---|---|---|
| `selfhost` (bodies, signatures, incremental, warnings, its own tests) | 11 | 0 |
| `selfhost_lower`, `selfhost_mir`, `selfhost_llvm` | 4, 5, 3 | 0 |
| `selfhost_unit`, `selfhost_lsp`, `selfhost_rust`, `selfhost_go`, `selfhost_test` | 29, 25, 13, 10, 3 | 0 |
| `selfhost_cbuild`, `_cluster`, `_cross`, `_fmt`, `_gpu`, `_java`, `_recorded` | 6, 1, 3, 1, 3, 1, 1 | 0 |
| `selfhost_python` | 10 | 1 |
| `lints`, `headers`, `costs`, `snapshots`, `facts`, `explain` | 3, 1, 4, 1, 13, 9 | 0 |
| `tutorials` | 6 | 0 |
| `build` (with std's and the packages' tests), `python`, `gpu`, `lsp` | 46, 34, 26, 22 | 0 |
| `interp`: the interpreter on every conformance program | 1 | 0 |
| `incremental` of `dovy_hir` | 23 | 0 |
| `monitor` | 2 | 1 |
| Conformance, shard 5 of 0 to 5: errors, dev, release and mixed builds | 5 | 0 |
| Conformance, shard 4: errors, dev and release passed; mixed was stopped | 4 | 0 |

The error programs are not split in shards, so all of them passed. The compiler in Dovy gives the same output as the one in Rust on all 343.

**The two failures.** Both are links that found a file cut short, and I read both as two test binaries writing the same folder at once, since I ran several together. Neither was run again alone, nor on `main` without the repair, so this is not proven:

- `monitor`, `a_running_program_is_watched_and_profiled`: `tools/monitor/target/dev/dovy_monitor.o`: file truncated.
- `selfhost_python`, `python_dependencies_make_the_same_environment`: linking `compiler/target/dev/dovyc.o`: file truncated. The other ten tests of this binary built the same compiler and passed.

**Not run, or not finished:**

- Conformance shards 0, 1, 2 and 3 in dev, release and mixed builds, and the mixed builds of shard 4. The two shards that ran cover a third of the programs; every program was also checked by the repaired compiler and run by the interpreter.
- CI's "Verify MIR" step (`programs_run_as_specified` with the verifier on), for all six shards.
- `dovy_mir`'s `robustness`, `dovy_syntax`'s unit tests, `dovy_worker`'s tests, the doc tests, and CI's "Hello world" step.
- CI's `cross` job: `cross`, `web`, `wasi` and `selfhost_wasm`. The tools it needs were installed here, but no test was run.
- `cargo test --workspace` in release.
- The same set on plain `main`, to compare.
- One GPU part was skipped inside its test: writing PTX needs `ptxas`.

## 5. What is left

1. Run `monitor` and `selfhost_python` again, each alone: `cargo test -p dovy_cli --test monitor`, then `--test selfhost_python`.
2. Run the parts listed above as not run. A shard takes one to two hours on 4 cores: `DOVY_CONFORMANCE=required DOVY_VERIFY_MIR=0 DOVY_CONFORMANCE_SHARD=0/6 cargo test -p dovy_cli --test conformance`, for 0 to 4.
3. Merge this branch into `main`.

**Not yet ready for the 0.5.7 release by these results.** The repair is complete in both compilers and nothing that finished points to a fault in it, but two failures are not cleared, and four of the six conformance shards, the MIR check and the cross builds have not run on this code.
