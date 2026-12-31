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
- **Projects:** none is newly refused. Four do not check on their own (`db/examples/microservices/accounts_contracts`, and three under `tutorials/code`: `10-dependencies/greetings`, `14-user-interfaces/hotel`, `18-background-jobs/shop`), with the same errors before the repair.
