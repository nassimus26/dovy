# Memory without a garbage collector

This document explains how Dovy manages memory without a tracing garbage collector, and compares each technique with the ownership patterns that Rust made popular. It is a guide, not the specification: the normative rules are in [chapter 10](../spec/10-memory.md), [3.4](../spec/03-bindings-and-functions.md#34-parameters-and-arguments), [9.7](../spec/09-errors.md#97-deterministic-cleanup) and [chapter 11](../spec/11-concurrency.md).

## The model in one paragraph

Dovy values (`value`, enums, tuples, numbers, and the buffers of strings and collections) are copied on assignment, stored inline, and never shared, so they need no garbage collection at all. Class instances live on the heap and are freed by **reference counting**, at the moment the last reference goes. The compiler removes most count updates (moves, borrowed parameters, reuse), and a **per-fiber cycle collector** frees the rare cycles that counting cannot. There are no pauses, no heap scans, and memory is returned as soon as it is no longer used.

## Why not a borrow checker

Rust proves memory safety at compile time with ownership, borrowing and lifetimes. It is the right choice for a systems language, and the price is paid by every programmer: lifetime annotations, fights with the borrow checker over graphs, callbacks and shared mutable state, and code that must be restructured to satisfy it. Dovy's first goal is readability ([SPEC.md](../SPEC.md#goals)), and it must also take in code migrated from languages where every object is a shared reference.

So Dovy keeps the ownership ideas where the **compiler** can apply them on its own, and never asks the programmer to annotate a lifetime. Where Rust rejects a program, Dovy accepts it and pays a small run-time cost instead: a count update, or a copy. The optimizations below exist to make that cost disappear in the code where it matters, and [chapter 27](../spec/27-performance.md) makes it a release gate that hot loops contain none.

## Pattern by pattern

| Ownership pattern | Dovy | Status in the compiler today |
|---|---|---|
| Move semantics | **Adapted.** Automatic, not declared | Last-use moves of references ✅ |
| Copy types and value semantics | **Adopted, extended** to every `value` | ✅ |
| `&mut` exclusive borrow | **Adapted** as `inout`, with the same exclusivity | Not yet compiled |
| `&` shared borrow | **Adapted.** Inferred, never written | Borrowed parameters ✅ |
| Lifetimes | **Not adopted** | |
| RAII and `Drop` | **Adopted** as `Closeable`, `Finish` and `use` | Freeing ✅; `use` not yet compiled |
| `Rc` and `Arc` | **Adapted.** Every class instance is counted; atomic only when shared | ✅ |
| `Weak` | **Adopted** as `weak var` | ✅ |
| `Send` and `Sync` | **Adapted** as derived shareability and `shared class` | ✅ for fibers, channels and shared classes |
| `Box` and stack allocation | **Adapted.** Values inline; escape analysis for classes | Values inline ✅; stack allocation of classes not yet |
| Copy-on-write (`Cow`, `Rc::make_mut`) | **Adopted** for every string and collection | ✅ for lists |
| Arenas | **Adopted**, with a scope check | Not yet |
| Interior mutability (`Cell`, `RefCell`, `Mutex`) | **Adapted.** Class `var` fields, `Mutex`, `Atomic` | `var` fields ✅ |
| `unsafe` | **Adopted** | Not yet |

### Moves

In Rust, assigning a non-`Copy` value moves it, and the old name can no longer be used. In Dovy, nothing becomes unusable: a value assigned twice is copied, and a class reference assigned twice is shared. The compiler finds every **last use** instead and turns it into a move. A store that is a variable's last use hands its reference over with no count update, and a value's last use is moved rather than copied. The programmer writes ordinary code and gets the move where Rust would require it.

*Today:* the compiler removes the retain and release pair around a last use when both are in the same basic block (`dovy_mir/src/opt.rs`); moves across branches and loops come later.

### Value types and copy-on-write

Rust's `Copy` types and plain structs have value semantics. Dovy extends this to every `value` type, enum, tuple, string and collection: assignment copies, as far as the program can tell, and no two variables ever share mutable data. The physical copy is avoided: a value is passed by pointer when the caller's storage cannot change during the call, returned directly into the caller's storage, and moved on its last use. Strings and collections share one buffer until one of them changes, which then copies it only if someone else still holds it ([10.3](../spec/10-memory.md#103-copies)).

This removes the main reason Rust needs borrowing: aliasing bugs on plain data cannot happen, because plain data is never aliased.

*Today:* values are stored inline and copied; `List` is copy-on-write and updated in place when unique, and `Map` and `Set`, written in Dovy over lists, inherit it. Strings are immutable blocks, so they are shared and never need copying.

### `inout`: the exclusive borrow

`fun normalize(p: inout Point)` called as `normalize(&v)` is Dovy's `&mut`. As in Rust, the access is **exclusive** for the duration of the call: the same storage cannot be passed twice, nothing else can read or write it while the call runs, and no other fiber can reach it ([3.4](../spec/03-bindings-and-functions.md#inout-parameters)). The compiler proves this for locals, their fields and elements. For a `var` field of a class, which other references could reach, it checks the access at run time and removes the check where it can prove it unnecessary. Unlike Rust, an `inout` cannot be stored or returned, so it needs no lifetime.

*Today:* not compiled yet (Phase 1, step 9).

### Shared borrows, inferred

Rust's `&T` lets a function read without taking ownership. In Dovy every parameter is borrowed by default: the caller keeps its reference, and the function does not touch the count unless it stores the value somewhere. The programmer never writes `&` for reading.

*Today:* parameters are borrowed, and a function retains only what it stores.

### Lifetimes: not adopted

Lifetimes are what let Rust prove that a borrow never outlives its owner. Dovy has no lifetime syntax. The cases that need one in Rust are handled differently:

- A reference that outlives its scope is simply counted, so it stays valid.
- The few things that must not escape are checked by the compiler with fixed rules rather than annotations: a `Task` cannot leave the block that started it (11.3), an `inout` cannot be stored, and an arena object cannot leave its arena.

### RAII and `Drop`

Rust frees and closes things when their owner goes out of scope. Dovy does the same at the moment the last reference goes: memory is freed, and a `Closeable` is closed. `use` fixes that moment to the end of a block, on every path. Dovy adds one thing Rust's `Drop` cannot express: **completing can fail**. A `Finish` (a file being written, a transaction) is finished by `use` when the block succeeds, with its error returned, and only abandoned (closed, rolled back) when the block fails ([9.7](../spec/09-errors.md#97-deterministic-cleanup)).

*Today:* objects are freed by type-specific drop functions at the last release; `use` is not compiled yet.

### `Rc`, `Arc` and counts that cost almost nothing

In Rust, shared ownership is opt-in with `Rc` or `Arc`. In Dovy, every class instance is shared ownership, so the compiler works to make the counts cheap ([10.4](../spec/10-memory.md#104-optimized-reference-counting)):

- **Atomic only when needed.** An object that only one fiber can reach uses plain increments, like `Rc`. Instances of a `shared class` and buffers of shareable types use atomic ones, like `Arc`. The choice is made when the object is allocated and recorded in its header.
- **Borrowed parameters and moves** remove most updates.
- **Reuse.** When a count is one, an update writes in place instead of allocating.
- **Immortal constants.** String literals, and later other constants, live in read-only data and are never counted.

*Today:* atomic and plain counts, moves within a block, borrowed parameters, immortal string literals and per-type drop functions are implemented (`dovy_runtime/src/lib.rs`, `dovy_mir/src/lower/rc.rs`). Strings and failures are always counted atomically, because any of them can cross fibers; lists are atomic when their element type is shareable.

### `Weak` and cycles

Counting alone leaks cycles, as with `Rc` in Rust. Dovy gives three answers ([10.5](../spec/10-memory.md#105-cycles)):

- `weak var` for a known back-pointer, like Rust's `Weak`: it does not count and reads as null once the object is gone. A variable may let go of its object at its last use, before the end of the block; `use` keeps it to the end.
- The compiler proves most classes **acyclic by type** and gives them no cycle handling at all.
- For the rest, a **cycle collector** runs per fiber, over that fiber's own objects only, with no locks and no pause for other fibers. Rust has no equivalent: there, a cycle without `Weak` is a leak.

*Today:* `weak var` and the cycle collector (trial deletion over candidate roots) are implemented. Types are marked acyclic from their fields, and the collector never considers their objects. The collector's state is per worker thread rather than per fiber for now; it runs when a fiber ends and when 10,000 candidate roots build up, and it skips atomically counted objects, so cycles through `shared class` instances are not collected yet.

### `Send`, `Sync` and data races

Rust prevents data races with the `Send` and `Sync` traits. Dovy derives the same property, **shareability**, from the types, with nothing to write ([11.5](../spec/11-concurrency.md#115-what-may-cross-fibers)): values are copied between fibers, a plain class instance stays in the fiber that made it, and a `shared class` synchronizes itself. `async`, `spawn`, channels and top-level bindings accept only shareable data, so a data race is a compile error, as in Rust.

*Today:* fibers, channels, `select`, cancellation and `shared class` are implemented, with the sharing checks.

The lock-free collections of `sync` ([28.4](../spec/28-collections-and-streams.md#284-thread-safe-collections)) need one more piece: a reader may load a reference that a writer unlinks at the same moment. They keep their links in atomic words; a word holds a counted reference, a reader loads and retains it inside an *epoch*, and a writer that unlinks a word *retires* it rather than releasing it. The runtime releases a retired word two epochs later, once every thread that was inside an operation has left it, so a reader never retains freed memory, and the counts stay the only ownership there is.

### `Box`, the stack and escape analysis

Rust puts everything on the stack unless it is boxed. Dovy stores values inline, in locals, fields and arrays, guaranteed, so a `List<Point>` is one flat buffer. Class instances go on the heap by default, and the compiler moves one to the stack when it proves the object never leaves its function ([10.2](../spec/10-memory.md#102-layout)). `Box<T>` exists for the rare case where a value must be shared by reference.

*Today:* values are inline; stack allocation of classes comes with the optimizations of Phase 3.

### Arenas

Allocating many objects and freeing them at once is a common Rust pattern (`bumpalo`, `typed-arena`). Dovy's `Arena` does the same with no count updates inside it, and replaces lifetimes with a scope rule: nothing allocated in the arena may escape its `use` block, which the compiler checks; `arena.export(x)` copies out what must survive ([10.10](../spec/10-memory.md#1010-allocation)).

*Today:* not implemented yet.

### Interior mutability

Rust needs `Cell`, `RefCell` or a `Mutex` to change data behind a shared reference. In Dovy, a class's `var` fields can be changed through any reference, because a plain class never leaves its fiber, so no other thread can see the change happen. Across fibers, a `shared class` locks itself, and `Mutex<T>`, `RwLock<T>` and `Atomic<T>` are available ([11.8](../spec/11-concurrency.md#118-classic-shared-memory-concurrency)). There is no `RefCell` and no run-time borrow failure, except the exclusivity check of `inout` on class fields described above.

### Values that must not be forgotten

Rust's `#[must_use]` warns when a value is dropped as a statement, and a linear type in Austral or a `~Copyable` type in Swift goes further: the value must be used up. Dovy has `@MustUse` for the first and `@MustConsume` for the second. Mark a class `@MustConsume` and the methods that finish it `@Consumes`, and the compiler checks that every instance reaches one of them on every normal path out of the local that holds it, or is handed on:

```text
error: `tx` holds a `Tx`, which is `@MustConsume`, and reaches the end of its block without being consumed
```

Failure paths are exempt; cleanup on them is `use` and `close`. The rules are in [10.14](../spec/10-memory.md#1014-types-that-must-be-consumed).

### Objects used after they were closed

In Rust, a method that takes `self` by value ends the variable, so a file cannot be read after it was given away. In Dovy an object can have several names, and reading its fields or closing it again after `close()` is fine. What cannot work is refused: the author of a type marks with `@Live` the methods that need an open object, and calling one after this function closed the object does not compile. The standard library's files, sockets and HTTP streams are marked.

```text
error: `readLine` needs a live `File`, and `input` was closed on line 13
help: call `readLine` before that, or give `input` a new object
```

When the object is closed on some paths only, it is the warning `maybe-finished`. An object closed elsewhere, by a function it was passed to or under another name, is not seen by the compiler, and the call fails when it runs. The rules are in [33.2](../spec/33-costs-states-compatibility.md#332-a-method-that-needs-a-live-object).

### `unsafe`

As in Rust, `unsafe` blocks allow raw pointers, foreign calls and reinterpreting memory, for bindings and the lowest layer of the standard library, and [25.7](../spec/25-semantics.md#257-what-unsafe-code-must-not-do) lists exactly what they must not do.

## What the trade buys

| | Rust | Dovy |
|---|---|---|
| Memory safety | Proven at compile time | Proven at compile time, with counts at run time |
| Data races | Impossible in safe code | Impossible in safe code |
| Pauses | None | None |
| Annotations | Lifetimes, borrows, `Rc`, `RefCell`, `Arc`, `Mutex` | None for memory; `shared class` or `Mutex` for sharing |
| Graphs, callbacks, shared mutable state | Need restructuring or `Rc<RefCell<_>>` | Written directly |
| Cost | Zero by construction | Near zero after optimization, and checked: hot loops must contain no count updates (27.4) |

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
