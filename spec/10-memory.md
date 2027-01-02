# 10. Memory model

[Back to the index](../SPEC.md)

A guide that compares this model with ownership and borrowing, pattern by pattern, is in [Memory without a garbage collector](../docs/02-memory-model.md).

The principle is **Locked**: flat, inline value types, and memory managed by optimized reference counting with no tracing garbage collector and no borrow checker. This is decision F8 in [design foundations](design-foundations.md), where the alternatives are compared. The details below are **Locked** as well.

## 10.1 Summary

| Kind | Storage | Reclaimed by |
|---|---|---|
| Value, enum, tuple, `Array<T, N>` | Inline, no header | Scope exit, or the owner being freed |
| Class instance | Heap, 16-byte header (count and type) | Reference counting |
| A `String` of at most 7 bytes | Inline, in the string's own two words (2.3) | Nothing to reclaim |
| Buffers of `String`, `List`, `Map`, `Set` | Heap, shared copy-on-write | Reference counting |
| `Box<T>` | Heap | Reference counting |

## 10.2 Layout

- A value occupies exactly the space of its fields plus alignment padding. The compiler may reorder fields to reduce padding, unless the type is marked `@Layout(C)`.
- `T?` for a value adds a tag, placed in unused bits when there are any. `T?` for a class is a nullable pointer and adds nothing.
- An enum is as large as its largest variant plus a tag. The tag also uses unused bits when possible, so `Result<Bool, Unit>` is one byte.
- `List<Point>` stores points contiguously. `List<Account>` stores pointers.
- A class instance that the compiler can prove never leaves its function is placed on the stack.

## 10.3 Copies

Copying a value is a semantic copy. The compiler avoids the physical copy wherever it can:

- A value argument is passed as a pointer to the caller's storage when that storage cannot change during the call; otherwise it is copied. Either way the function sees its own unchanging copy ([3.4](03-bindings-and-functions.md#how-arguments-are-passed-locked)).
- A value returned from a function is constructed directly in the caller's storage.
- The last use of a value is a move, not a copy, and a local may be released there rather than at the end of its scope; only `use` bindings are guaranteed to close at scope end ([25.5](25-semantics.md#255-order-of-evaluation-and-initialization)).
- Collections and strings share their buffer until one copy is mutated. Mutating a collection whose buffer is not shared updates it in place.

A lint reports value types larger than 64 bytes that are copied in a loop.

## 10.4 Optimized reference counting

The compiler inserts count updates in its mid-level IR and then removes most of them, following the Perceus approach used by Koka and Lean 4:

- **Borrow inference.** A parameter that is only read is passed without touching the count.
- **Reuse.** When a count is one, an update writes in place instead of allocating.
- **Drop specialization.** Freeing code is generated per type, with no generic walk.
- **Moves.** A store that is a variable's last use moves the reference instead of retaining it and releasing it later, so passing a freshly built object along costs no count update at all. A swap is moves too: `let t = a`, `a = b`, `b = t` updates no count, also for lists and strings changed in place around it (`run/swap_moves`).
- **Non-atomic counts.** An object confined to one fiber uses plain increments. Only instances of a `shared class` and buffers of shareable types pay for atomic counts; the choice is recorded in the object's header when it is allocated, so the same code handles both.
- **Adding to a list.** `xs.add(v)` on a list variable moves a value just made into the list; only a value that stays somewhere else is counted.
- **One thread.** A program made only of Dovy code (no foreign function, nothing exported to C) starts on one thread, and the runtime knows when it starts a second one: a worker for the first task, or a thread for blocking input and output. Until then even the atomic counts, such as those of strings, are changed as plain words. From the first other thread on they are atomic for the rest of the run.
- **Parameters lent on.** A parameter that nothing reassigns is kept alive by the caller until the function returns, so passing it to another call takes no reference, even when that call changes the receiver in place. The variable of a `for` loop over a list is lent the same way: the loop holds the block it reads.
- **Sorting strings.** `sorted()` on a list of strings moves the strings within the list's own block: a sort only changes their places, so no string is counted up or down, and equal strings cannot be told apart, so the order among them needs no care. Sorting half a million short strings went from 3 times the time of C's `qsort` with `strcmp` to under it (`run/sort_strings.dovy`). `sortedBy` with a string key orders the keys the same way, by their places, with equal keys kept in the order they had: 300 000 records sorted by name went from twice C's time to under it.
- **Short texts.** The runtime copies a text of up to sixteen bytes as two words that may overlap, searches for one byte a word at a time down to the last word of the text, frees a string whose only reference goes without changing its count first, and releases a list of strings on the spot rather than through the work list that keeps the destruction of deep structures off the stack (a list of strings holds nothing that holds anything in turn). Building, splitting and parsing a short record went from 1.36 to 1.21 times the instructions of C's `snprintf`, `strchr` and `strtoll` (`run/short_texts.dovy`).
- **A result nobody reads.** A method that ends every path with `return self`, as the methods of a builder do, is usually called for what it does: `text.append(word)`. Where such a call is a statement of its own and the compiler knows which method runs, it calls a version of the method that hands nothing back, so the reference is neither counted for the caller nor given up by it. A call whose result is chained, stored or passed on, and a call through a class that may replace the method, run the method as written (`run/self_returning.dovy`).
- **Elements lent to a call.** `f(xs[i])`, where `xs` is a variable of the function that no lambda captures, `i` only computes, no other argument names `xs`, and the call hands over values only (no `inout` argument, no receiver changed in place), reads the element where it is and gives it to the call with no reference of its own. Nothing the callee runs can reach `xs`, so the list keeps the element until the call returns, and a callee that keeps or returns what it was given counts it then, as with any parameter. `s.chars()` is a value, not an object: the cursor of `for c in s.chars()` lives in the function's own variables, and a one-byte character takes the short way. Appending two million list elements to a `StringBuilder` and walking the ten million characters built went from 3.9 to 2.7 times the instructions of C's `memcpy` and byte loop (`run/element_kept.dovy`, `run/chars_cursor.dovy`).
- **Lambdas lent to a call.** `totals.update(key) { n -> (n ?? 0) + item.price }` makes a function value at each turn of a loop. When the function called only calls that parameter, or gives it to functions that only call it, nothing refers to the value once the call returns: what the lambda captured then lies in the frame of the function that wrote it, up to 256 bytes, with no block allocated. A captured variable that nothing reassigns is not counted for it either, since the frame, the caller or the list of the loop holds it until then. A function that stores the parameter, returns it, runs it in a task or passes it to a method that a subclass or a trait may replace gets a block, as before; so does a lambda followed by an argument that is not a lambda (`run/lambda_in_frame.dovy`).
- **Rows lent.** In `grid[i][j]` and `grid[i].count` the row `grid[i]` is read only to read from it at once: when the index `j` only computes (variables, literals, arithmetic), nothing can run between the two readings, so the row is not counted. A grid kept as a list of lists is read at the cost of its two index checks.

Objects are freed at a known point: when the last reference goes. There is no collector that stops the program; the cost of freeing is paid where the last reference goes, so releasing a large structure takes time in proportion to its size.

## 10.5 Cycles

Reference counting alone leaks cycles.

- **`weak var`** breaks a known back-pointer, such as a child's link to its parent. It does not count, and reads as null once the object is gone. That can be before the end of the block: a variable that is not read again may let go of its object there. `use` keeps the object to the end of its block (`run/weak_last_use.dovy`).
- **Acyclic by type.** From the field types, the compiler computes which classes can never be part of a cycle. Most can't, and they need nothing more. An object cannot be passed anywhere until its construction ends (4.2), so a reference stored by a constructor always points to an older object, and a cycle needs at least one reference stored later: in a `var` field, a list element, or something the compiler cannot see into (a trait value, a closure, an instance of an open class's subclass). A class reaches itself in a cycle only along a path through one of those, so a tree node whose children are `let` fields is acyclic even though its type refers to itself. *Status: implemented; open classes count as unknown.*
- **Backup collector.** For the rest, each fiber runs a cycle collector over its own objects (trial deletion). The objects are confined to the fiber, so the collector needs no locks and never stops other fibers. It runs when the fiber is idle or after a threshold of candidate objects.
- **Shared objects.** References among instances of `shared class` must not form a cycle unless one link is `weak`, and the compiler checks it ([Q5](decisions.md#q5)). The check is the one of *Acyclic by type*, made on the shared classes of the program: a `shared class` that can reach itself along fields that count, through a `var` field, an element of a collection, a trait value, a closure or a subclass of an open class, is a compile error that names the path of fields and suggests the link to make `weak`. It is made on types, so it also refuses a program whose objects would never form the cycle its types allow. *Status: not built ([25.10](25-semantics.md#2510-conformance-suite)).* Only the compatibility runtime used by migrated code runs a concurrent cycle collector for them.

A lint points to class fields that make a type potentially cyclic and suggests `weak` where the field looks like a back-pointer.

## 10.6 Lifetime of resources

A class that implements `Closeable` has `close()` called when its last reference goes away, unless it was already closed. `use` closes at the end of a block. A `Finish` is completed only by an explicit `finish()` or by `use` on success; the last reference going away only abandons it. See [chapter 9](09-errors.md#97-deterministic-cleanup).

## 10.7 Safety guarantees

In code without `unsafe`:

| Guarantee | How |
|---|---|
| No use after free | Reference counting |
| No null dereference | `T` is never null; `T?` must be checked |
| No out-of-bounds access | Bounds checks, removed where provable |
| No uninitialized memory | Definite assignment; construction order |
| No data races | Fiber confinement and `shared class`; [chapter 11](11-concurrency.md) |
| No torn values | A consequence of no data races |
| No integer overflow going unnoticed | Checked arithmetic |

Not guaranteed: absence of deadlock and termination.

One mistake for each row is in the conformance suite: those refused at compile time in `errors/memory_safety.dovy`, those checked as the program runs in `run/memory_safety.dovy`. The guide [Memory safety](../docs/29-memory-safety.md) gives every row with its tests and what is outside the guarantees.

## 10.8 `unsafe`

```kotlin dovy
unsafe {
    let p: Ptr<u8> = buffer.pointer()
    p.offset(4).write(0xFF)
}
```

- `unsafe` blocks may use raw pointers (`Ptr<T>`), call C functions directly, and reinterpret memory.
- A function that requires the caller to uphold a condition is declared `unsafe fun` and can be called only inside an `unsafe` block. A type's `show()` cannot be one, since `print` and string templates call it from safe code (`errors/unsafe_show.dovy`).
- `unsafe` is meant for bindings and for the lowest layer of the standard library. A lint reports it in application packages.
- Reads with no checks: `list.getUnchecked(i)` and `Simd.loadUnchecked(list, start)` are `unsafe fun`s that read as `list[i]` and `Simd.load` do, with no bounds check, for inner loops whose indices the code proves in range once before the loop, as `src/std/tensor`'s matrix-product kernels do with a `require`. Their offsets step with `wrappingAdd`, which is never checked either. Outside the range they read whatever memory is there.
- Vectors through a raw pointer: `Simd.loadPtr(p)` reads the `N` elements from the address `p: Ptr<T>` on, and `v.storePtr(p)` writes the lanes there, both `unsafe` and unchecked, with no alignment required. With `__bufferHold(list)` they let tasks read and write their own parts of one list's elements in place, as `src/std/tensor`'s matrix products do with the result. `p.prefetch()` asks for the cache line at `p` ahead of its reads: optimized code emits the processor's prefetch instruction, other builds do nothing; it never faults, whatever the address. Generic code steps a `Ptr<u8>` by bytes and casts it (`base.offset(i * size).cast<T>()`), since `Ptr<T>.offset` needs `T: CLayout`.

## 10.9 Controlling layout

| Annotation | Effect |
|---|---|
| `@Layout(C)` | Field order and padding as a C compiler would lay them out |
| `@Layout(Packed)` | No padding |
| `@Align(n)` | Minimum alignment |

These apply to value types and are needed for C interop and for some numeric code.

- A `@Layout(C)` value crosses to C by value (15.2): every field must have a C layout itself (numbers, `Bool`, `Char`, pointers, other `@Layout(C)` values), and it has no type parameters. A `@Layout(Packed)` value does not cross by value, since C compilers disagree on how packed structs are passed.
- `@Layout(C)` on an enum requires an integer backing type and variants without fields (2.6). The enum is stored as that integer, its variants' backing values, and crosses to C as a C enum or integer of that type. A value from C that is no variant's is undefined behaviour (25.7); a binding that may receive other values takes the integer and calls `fromRaw`.
- `@Align(n)` takes a power of two up to 4096; it raises the alignment, and the size rounds up to it. Like C's `aligned` attribute, it does not change how C passes the value.
- Status: all three are implemented.

## 10.10 Allocation

- The runtime uses per-thread free lists with size classes; freeing on the allocating thread takes no lock.
  *Status: implemented for small blocks. Each worker carves blocks of up to 2 KiB from 4 MiB chunks of its own, split into 64 KiB pages of one size class each, 16 bytes apart up to 256 bytes and four classes for each power of two from there: a block costs exactly its class, with no allocator header, and its class is found from its address. Freed blocks go on the worker's list for their class and are reused first; a block freed on another worker joins that worker's lists, and one freed on a thread with no worker joins lists that such threads share, under a lock; a worker's free takes none. A worker that frees more than it allocates (fibers on other workers build what its fibers drop, as a server's readers and writers do) hands its free blocks on: when it has nothing to run, and every 4,096 frees or fiber switches, a list of a class that holds more than 256 KiB leaves it as one batch, and a worker short of blocks takes one batch before it takes a new page. A busy worker keeps its last batch aside, up to 1 MiB, for itself. A batch is handed on without going through its blocks: the counts of blocks handed out and freed say how many it holds, so a look costs the same whatever the lists hold. Without that, such a worker's lists grew without end while the others took new pages (a Dovy-DB cluster under restarts took 296 MB of pages for about 40 MB of live blocks in 60 rounds; 64 MB with it; `run/memory_freed_elsewhere`, `run/memory_freed_in_bursts`). Chunk memory is kept for reuse for the life of the program. Binary trees went from 1.45x to about 1.2x its C reference's time with per-worker lists, and to about 1x with pages.*
- `List.withCapacity(n)` and `StringBuilder(capacity = n)` reserve storage in advance.
- `Arena` in the standard library allocates many objects that are freed together, for parsers and request handlers that build large temporary graphs. Objects in an arena are not counted, so building and dropping the graph costs no count updates. Safety comes from scope: an arena is bound with `use`, and the compiler checks that a reference to an object in the arena is never stored outside the arena's objects and the locals of its block, returned from that block, captured by a closure that outlives it, or sent to another fiber, as it checks a `Task` (11.3). A result that must outlive the arena is copied out with `arena.export(x)`, which copies the graph reachable from `x` into ordinary counted objects.
- `memory.Budget` bounds the memory of one part of a program, such as a cache or a query: buffers and arenas created with `budget = b` are charged to it, and an allocation past its limit returns an error instead of growing the process. Budgets nest and report their use as metrics ([17.10](17-standard-library.md#1710-files-bytes-and-memory-for-systems-software)).

## 10.11 Why safe code is memory safe without a borrow checker

Ownership and borrowing are what other languages use to prove that no reference outlives its object. Dovy proves the same thing differently: every reference that can outlive a call is counted, and the compiler only skips a count where a fact it can check makes the skip safe. The cases, one by one:

| Way to reach freed memory | Why it cannot happen in safe code |
|---|---|
| A reference outlives its object | Every stored reference holds a count. An object is freed only when its count reaches zero, so nothing that can still be read points to it |
| A borrowed (uncounted) reference outlives its owner | The compiler borrows only from a binding that holds a count and does not change while the borrow is used: a parameter, or a local not reassigned in that span. A reference read from a `var` field, a collection or a shared object is retained instead, because a call in between could replace it ([10.4](#104-optimized-reference-counting)) |
| A pointer into a collection or a value outlives a resize | There are no interior pointers in safe code. Indexing gives a copy of a value or a counted reference to an object, and an `inout` element is exclusive for the call, so nothing can resize the collection meanwhile ([3.4](03-bindings-and-functions.md#inout-parameters)) |
| Two fibers race on a count or a field | Plain objects belong to one fiber; only shared objects and buffers of shareable types cross fibers, and they use atomic counts and the object's lock ([11.5](11-concurrency.md#115-what-may-cross-fibers), [11.6](11-concurrency.md#116-shared-class)) |
| A task reads its parent's locals after the parent returned | A task cannot outlive the block that started it ([11.3](11-concurrency.md#113-structured-concurrency)), and it captures only shareable values, copied or retained. `spawn` work belongs to a `TaskScope` that outlives it by construction |
| A weak reference reads a freed object | Reading a `weak var` checks the target's count and gives null when it is gone |
| An object is used during or after its own destruction | `close()` runs when the count is already zero; inside it `self` is borrowed and cannot be stored, so destruction cannot bring the object back. Its fields are released after `close()` returns |
| An arena object outlives its arena | Arena references are confined to the arena's block and checked like a `Task` ([10.10](#1010-allocation)) |

What this costs, and how the cost is kept down:

- **Counting.** Passing a reference down the call stack is free (borrow inference); count updates happen only where a reference is stored, returned after being borrowed, or crosses a fiber. The compiler's `--explain` report lists the updates left in hot loops, and release builds must have none there ([27.4](27-performance.md)).
- **Atomic counts.** Only shared objects and shareable buffers pay for them. A shared object passed around millions of times a second by many fibers contends on one cache line, as an `Arc` does; borrowing keeps most of those passes free, and a value snapshot or a `sync` type is the remedy when the profiler shows otherwise.
- **Cycles.** Plain objects are collected per fiber with no pause for other fibers; shared objects must be acyclic or use `weak`, checked by the compiler ([10.5](#105-cycles)).
- **Destruction.** Freeing happens where the last reference goes, in time proportional to what is freed. Only `use` bindings close at a guaranteed point, the end of their block; anything else may be released at its last use ([25.5](25-semantics.md#255-order-of-evaluation-and-initialization)).

The conformance suite holds a test for each row of the table, written to fail under an implementation that skips the rule, and the runtime's debug builds check every count for underflow.

## 10.12 Owners, the cycle collector and destruction

This section states the invariants the compiler and the runtime maintain together. Each one has conformance tests, and debug builds of the runtime check the ones that can be checked at run time.

### Who owns an object

Every object has an owner, recorded in its header when it is allocated:

- **A fiber**, for an instance of a plain class and for the buffer of a collection of non-shareable elements. Its count is a plain integer.
- **Nobody in particular**, for an instance of a `shared class` and for a buffer of shareable elements. Its count is atomic.

**Invariant O1 (confinement).** An object owned by a fiber is reachable only from that fiber: from its stack and from other objects that fiber owns. The shareability rules ([11.5](11-concurrency.md#115-what-may-cross-fibers)) are what enforce it: what an `async` block, `spawn`, a channel, a shared object's field and a global can hold is shareable, so none of them can hold a reference to a fiber's object.

**Invariant O2 (no edge from shared to owned).** A shared object never refers to an object owned by a fiber, because its fields are shareable. References go the other way freely: a fiber's object may hold a shared object.

**Transfer.** An owned object changes owner in exactly one way: as part of a task's result. When a task's fiber ends, every object it still owns is reachable only through its result (O1), so at `await` the awaiting fiber becomes the owner of all of them, together with the ended fiber's cycle candidates. The end of a fiber and the return of `await` synchronize, so the plain counts written on one OS thread are seen correctly on the other. A `Unique<T>` handle that moves a structure between running fibers ([Q14](decisions.md#q14)) would be a second way, with the same rule: the sender can no longer reach anything it hands over.

Work stealing moves a fiber between OS threads, not objects between fibers: its objects go with it and stay confined to it, so their counts stay plain.

### The cycle collector

**Invariant C1 (cycles stay in one fiber).** By O1 and O2, a cycle of references is either made only of objects owned by one fiber, or made only of shared objects. A cycle of shared objects is rejected at compile time unless one link is `weak` ([10.5](#105-cycles)). Every cycle the native runtime can meet is therefore inside one fiber, and that fiber's own collector can find it.

**Invariant C2 (no hidden references).** The collector of a fiber runs only on that fiber, when a release leaves more candidates than its threshold, when the fiber takes the result of a task, or when the program ends. At that moment every reference the fiber holds is in a stack slot or in an object, and every reference in a stack slot either holds a count or is borrowed from one that does ([10.11](#1011-why-safe-code-is-memory-safe-without-a-borrow-checker)). Trial deletion treats the counts that come from stack slots and from shared objects as external, so an object still reachable from the stack, or from anything outside the candidate graph, is never collected.

**Invariant C3 (one collector per object).** Only the owning fiber's collector looks at an object, and no other fiber can reach the object to change its references meanwhile (O1). The collector takes no lock and stops no other fiber.

The compatibility runtime of migrated code, where O2 does not hold, uses a concurrent collector instead ([Q5](decisions.md#q5)).

### Destruction

When an object's count reaches zero, or the collector finds it in a garbage cycle:

1. **It is marked as dying.** Retaining a dying object fails, so nothing can bring it back.
2. **`close()` runs** if it is `Closeable` and has not been closed yet. `close()` runs at most once per object, whether `use`, an explicit call or the last release reaches it first. Inside it, `self` is borrowed: it can be read and passed along, but storing it fails (step 1).
3. **Its fields are released** in reverse order of declaration, which may make other counts reach zero.

- **Cascades are iterative.** Releasing a long chain or a deep tree uses a work list, not recursion, so it never overflows the stack. Objects are destroyed depth first, each `close()` running before that object's fields are released. Release builds take a shortcut that changes none of this: when a field's type is one class exactly (not `open`, with no superclass) and that class has no `close()`, the object's drop code destroys the field's instance in place if it holds its only reference, calling that class's drop code directly, up to 48 levels deep; deeper instances, shared ones, and those with weak references or a place in the cycle collector's buffer go to the work list as before. Every `close()` still runs through the work list in the same order. A block that holds nothing to close or release, such as a string, is freed at its last release without entering the work list.
- **The body of a `close()` is code like any other.** An object whose last reference goes there, a local of a function it calls or an element it takes off a list, is destroyed at that point, before the next step, and not when the outer `close()` returns. The siblings of the object being closed, which the same cascade destroys, still wait for their turn. Only in a `close()` that runs inside 64 others, as when each lets go of the next object of a long chain, does what ends there wait until it returned. *Status: implemented (`run/close_inside_close.dovy`).*
- **Garbage cycles close first, then free.** For a cycle the collector found, every member's `close()` runs before any member's fields are released, so a `close()` may still read the other members. The order of the `close()` calls within one cycle is unspecified.
- **A cycle to close waits for a safe point.** A release may start the collector in the middle of any function, and a `close()` run there could replace what the function is reading. So a collection started by a release frees only the garbage that reaches no object to close. The rest is closed and freed where the program makes its next object to close, takes the result of a task, or ends. *Status: implemented (`run/cycle_closed_while_used.dovy`).*
- **Where it runs.** On the fiber that released the last reference: the owner for an owned object, any fiber for a shared one. A shared object's `close()` therefore must not depend on which fiber runs it.
- **A `close()` that fails** (it cannot return an error, but a bug can fail) is reported with its stack trace and the destruction goes on: the remaining fields are still released and the remaining objects of the cascade still destroyed. If the release was itself part of unwinding another failure, the first failure keeps unwinding and the second is attached to it as suppressed ([9.7](09-errors.md#97-deterministic-cleanup)).
- **A `close()` that parks** parks its fiber like any other code. Cancellation does not interrupt it ([11.4](11-concurrency.md#114-cancellation-and-timeouts)).
- **Small blocks have a size class.** A heap block of up to 2 KiB, header included, comes from pages the runtime carves into blocks of one size, in steps of 16 bytes up to 256 bytes and of a quarter to an eighth of the size above, each worker thread with its own free lists. A release build passes the class of a block whose size it knows, so allocating and freeing an instance of a class are a pop and a push on a list. *Status: implemented (`dovy_rt_alloc_class`, `dovy_rt_free_class`), and inline in the generated code on x86-64 Linux, which reads the thread's pool from a thread-local slot, for blocks of up to 256 bytes; blocks past 2 KiB come from the system's allocator.*
- **The end of `main` frees no memory by hand.** When `main` reaches the end of its body, its variables are released as at the end of any block: every `close()` runs, in the order above, and every task is waited for. But while no live object has a `close()` to run and no task is left, an object that dies there is not destroyed: destroying it would only give memory back to an allocator that the operating system is about to discard whole. So a program that ends holding a large structure does not walk it to free it. Nothing a program can observe changes; a run with the leak check (`DOVY_CHECK_LEAKS`) frees everything, so that it can count. *Status: implemented in the runtime (`dovy_rt_main_end`), which counts the live `Closeable` instances and tasks; `main` returning early with `return`, failing, or called by the program itself frees as before.*

## 10.13 Objects and other machines

A program can run as a cluster of nodes ([chapter 29](29-distributed-execution.md)). The invariants above hold on each node unchanged, and one more connects them:

**Invariant O3 (no counted reference crosses a machine).** What crosses machines is transferable data ([29.3](29-distributed-execution.md#293-what-may-cross-machines)), copied into the receiving node's memory, where it gets an owner like any new object. A `Remote<T>` is an address, not a counted reference: it does not keep its object alive, and a call after the object is gone returns `RemoteError.Gone`.

Consequences:

- **No distributed reference counting and no distributed cycle collection.** Every count and every cycle is inside one node, and by C1 inside one fiber or among the shared objects of one node.
- **No shared memory between machines.** Two nodes never see the same object, so the concurrent memory model of [25](25-semantics.md) needs no extension and there are no data races across machines.
- **Destruction stays local.** An object is destroyed on its own node by the rules above; the nodes that held addresses of it learn of it only when they next call it.

## 10.14 Types that must be consumed

Some objects are wrong to forget: a transaction never committed or rolled back, a builder never finished, a reply never sent. Destruction would free them, silently. A type marked `@MustConsume` makes forgetting one a compile error: each instance must reach one of the type's methods marked `@Consumes` on every path that leaves the local holding it normally.

```kotlin dovy
@MustConsume
class Tx(pub name: String) {
    pub fun put(x: Int) { ... }

    @Consumes
    pub fun commit() { ... }

    @Consumes
    pub fun rollback() { ... }
}

fun transfer(flag: Bool) {
    let tx = begin()
    tx.put(1)
    if flag {
        tx.commit()
    }
}   // error: `tx` holds a `Tx`, which is `@MustConsume`, and reaches the end of its block without being consumed
```

The rules, which the compiler checks over each function body, and over the body of each lambda in it as if it were one:

- A call of a `@Consumes` method on the local consumes the instance. Calling its other methods and reading its fields keep it to consume.
- Any other use of the local as a value hands the obligation on, and the local is done: passing it as an argument, storing it in a field, a list or another local, returning it, making it the value of a block, or capturing it in a lambda. The receiver of the obligation is checked where it is a local; a parameter or a field is not checked, so a function that takes one is trusted to consume or hand it on.
- A name that a pattern gives, `Ok(tx) ->`, or that a `for` gives, holds the instance when nothing else does: what it is taken from is made there, or is a local that is not read after. Taken from a parameter, from a field, from what a method gives in a `for`, or from a local that is read again, it is lent, and is not checked.
- Where branches join, an instance not consumed on one of them is still to consume. A `for` or `while` loop may run no time, so consuming inside one does not count after it, except in `while true`, which is left only by `break`. What a turn leaves to consume, the next turn finds.
- A local still holding an instance to consume where its block ends, at a `return`, at a `break` or `continue` that leaves its loop, or when it is assigned another instance, is an error. So is an instance made and dropped in one statement, `begin()`, `let _ = begin()` or `Tx().put(1)`.
- Paths that leave by a failure or by `?` with an error are exempt. Cleanup on those paths is what `use` and `close` are for ([9.7](09-errors.md#97-deterministic-cleanup)): a type can be both `@MustConsume` and `Closeable`, the second covering the failure paths. A local bound by `use` is held as one bound by `let` is: its implicit `close` at the end of the block does not consume it, unless the type's `close` is itself `@Consumes`.

The other mistake, using an object after it was consumed, is refused for the methods marked `@Live` ([33.2](33-costs-states-compatibility.md#332-a-method-that-needs-a-live-object)).

`@MustConsume` is a compile-time rule only: it changes neither the layout nor the destruction of the type (`errors/must_consume.dovy`, `errors/must_consume_inside.dovy`, `errors/must_consume_use.dovy`).

## 10.15 `@NoCount`: no reference counting, proved

Marked `@NoCount`, a function must not raise a reference count, through any call it may make. Where one is needed, the compiler refuses the function and names the reference that needs it. Nothing else is written: no lifetime, no kind of reference, no kind of parameter.

```kotlin dovy
class Tree(pub let value: Int, pub let left: Tree?, pub let right: Tree?)

@NoCount
fun sum(t: Tree?): Int {
    if t == null { return 0 }
    return t.value + sum(t.left) + sum(t.right)     // lent, all the way down
}

@NoCount
fun build(depth: Int): Tree? =
    if depth == 0 then null else Tree(depth, build(depth - 1), build(depth - 1))    // made here, and moved
```

A function that gives away what something else holds is refused:

```kotlin dovy
class Tree(pub let value: Int)

@NoCount
fun first(trees: List<Tree>): Tree = trees[0]
```

```text
error: `first` is `@NoCount`, but must count a reference: it gives `trees[0]`, which something else still holds (forest.dovy:4)
```

**Which references need a count.** Every reference is either *owned* here or *lent* to the function, and only one thing raises a count: keeping what is lent.

| A reference | Is |
|---|---|
| The result of a constructor, of a call or of an operation that makes a string or a collection | Owned: nothing else holds it |
| A local that was given an owned reference | Owned, by the local |
| A parameter, `self`, the variable of a `for`, what is read from a field or an element | Lent |

- **To keep** is to store in a field, an element or a top-level binding, to give to a constructor that stores it, to return, or to capture in a lambda or a task.
- **Keeping what is owned moves it**, when the local that has it is not read again on any path from there. Read again, it needs a count, and the error says where it is read. A local whose value holds several references, such as a `Map`, or one that depends on the value, such as a `Result` or a `T?`, moves them together. What a `match`, a `?` or a `??` takes out of such a local, or of the result of a call, moves out of it alone, when the rest is not read again. So does a field of an object made in the function, as in `return Box(t).t`, when only locals ever held the object, the functions it was given to only look at it, nothing of it is read again and its class has no `close()`: the object then ends without that field.
- **A constructor owns what it is given, and so do a list that stores an element (`xs[i] = v`) and a `Map` or a `Set` that stores an entry.** At a last use the caller's reference moves into the call, and from there into the field, the element or the entry. Read again after the call, it needs a count, in the caller. When the call fails, what it was given ends there.
- **Exchanging two elements** (`xs.swap(i, j)`) counts neither.
- **Keeping what is lent needs a count.** A function that must keep an argument cannot be `@NoCount`; the caller makes the object where it is kept, or calls a function that is not marked.
- **Reading needs none.** An argument is lent to a call, and so is what is read from a `let` field of a local that is not reassigned, `job` in `job.step.run()`. A local that is only given what is lent borrows it, a `var` that walks a list or a tree included, as long as what it was read from cannot be replaced meanwhile: the way there starts at a parameter that is not reassigned, and goes through `let` fields, and through `var` fields that neither the function nor anything it calls assigns. A call through `any Trait` or an `open` class is taken for a call of every implementation in the program; one through a function value may assign any field. The function's own assignment of such a field does no harm before the local has a value, or once nothing reads the local again: a walk that ends by linking a new node counts none of those it passed. A `var` field of a `shared class` is always counted, since another fiber may assign it.
- **An element of a list** compared with null or as a text needs none, `slots[i] == null` and `names[i] == name`, when the list is a local, a field or an element itself and the index only computes: `run/elements_compared_in_place.dovy`.
- **A `weak` field** is read as a counted reference, which keeps the object while it is used. Two reads need none, when the object is of a class that is not `shared`, so that no other fiber can let go of it: a comparison with null (`n.up == null`), and one field read through it (`n.up?.v`) whose value holds no reference. So does a method called on it, by the rule below.
- **An entry of a map** is read as a counted reference too. The same two reads need none, `m[k] == null` and `m[k]?.v`, when the values are objects, the map is a local or a field, and the key is a number or text. So does a method called on it, by the rule below.
- **A method called on either**, `n.up?.hit()` or `m[k]?.hit()`, or an extension function, needs no count when nothing it runs lets go of an object: it assigns no field that holds a reference, changes no collection, gives up no object of its own, and calls only functions that are known and do the same, itself included. The same holds for what computes the arguments. Whatever held the object before the call then holds it after. The object is of a class no other fiber can reach. The order in which functions are declared changes nothing. Any other method could let go of the very object it is called on, so the object is counted for the length of the call.
- **A copy of a buffer counts its elements**, when they are references. `@NoCopy` ([33.1](33-costs-states-compatibility.md#331-costs-made-visible)) refuses that copy where it is not written, and `xs.copy()` counts them.
- **Changing a list may copy its buffer**, when something else holds it, and that copy counts its elements. A list the function made itself is changed freely. For an `inout` list of references, and for a map or a set, made here or not, write `@NoCopy` as well: nothing else may then hold the buffer.
- **Letting go is not refused.** An owned reference that ends is given up where it ends, which frees the object when nothing else holds it. That is how memory is reclaimed, and the point is the same with or without the annotation.

**How it is proved.** As `@NoAlloc` is ([11.6](11-concurrency.md#116-shared-class)): on the lowered program, over every function it may call, with generic functions taken at the types they are called with, so that a `List<Int>` counts nothing where a `List<Tree>` would. A call through a function value or a method table that is not known is refused. The rules above are what every compiler must accept; the moves and the loans they describe are made in every function, marked or not, in every build mode. The annotation changes no code. It only asks for the proof.

**What is counted today although nothing requires it.** These are refused in a `@NoCount` function, and the error names them: reading more than one field of what a `weak` field refers to; other reads through an entry of a `Map`, such as `m[k]?.name` when `name` is text. A later version may accept them, and never refuses what this one accepts.

**Why not on a class.** A class whose instances have a single reference would need a move to end the variable it moves from, containers that cannot be read without emptying them, and a second set of rules for generic code. That is ownership as other languages have it, which this chapter does without. The annotation on functions gives the guarantee where time is spent, and leaves every type usable everywhere.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
