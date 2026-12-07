# 10. Memory model

[Back to the index](../SPEC.md)

A guide that compares this model with ownership and borrowing, pattern by pattern, is in [Memory without a garbage collector](../docs/02-memory-model.md).

The principle is **Locked**: flat, inline value types, and memory managed by optimized reference counting with no tracing garbage collector and no borrow checker. This is decision F8 in [design foundations](design-foundations.md), where the alternatives are compared. The details below are **Locked** as well.

## 10.1 Summary

| Kind | Storage | Reclaimed by |
|---|---|---|
| Value, enum, tuple, `Array<T, N>` | Inline, no header | Scope exit, or the owner being freed |
| Class instance | Heap, 16-byte header (count and type) | Reference counting |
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
- **Moves.** A store that is a variable's last use moves the reference instead of retaining it and releasing it later, so passing a freshly built object along costs no count update at all.
- **Non-atomic counts.** An object confined to one fiber uses plain increments. Only instances of a `shared class` and buffers of shareable types pay for atomic counts; the choice is recorded in the object's header when it is allocated, so the same code handles both.

Objects are freed at a known point: when the last reference goes. There is no collector that stops the program; the cost of freeing is paid where the last reference goes, so releasing a large structure takes time in proportion to its size.

## 10.5 Cycles

Reference counting alone leaks cycles.

- **`weak var`** breaks a known back-pointer, such as a child's link to its parent. It does not count, and reads as null once the object is gone.
- **Acyclic by type.** From the field types, the compiler computes which classes can never be part of a cycle. Most can't, and they need nothing more.
- **Backup collector.** For the rest, each fiber runs a cycle collector over its own objects (trial deletion). The objects are confined to the fiber, so the collector needs no locks and never stops other fibers. It runs when the fiber is idle or after a threshold of candidate objects.
- **Shared objects.** References among instances of `shared class` must not form a cycle unless one link is `weak`, and the compiler checks it ([Q5](decisions.md#q5)). Only the compatibility runtime used by migrated code runs a concurrent cycle collector for them.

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

## 10.8 `unsafe`

```kotlin dovy
unsafe {
    let p: Ptr<u8> = buffer.pointer()
    p.offset(4).write(0xFF)
}
```

- `unsafe` blocks may use raw pointers (`Ptr<T>`), call C functions directly, and reinterpret memory.
- A function that requires the caller to uphold a condition is declared `unsafe fun` and can be called only inside an `unsafe` block.
- `unsafe` is meant for bindings and for the lowest layer of the standard library. A lint reports it in application packages.

## 10.9 Controlling layout

| Annotation | Effect |
|---|---|
| `@Layout(C)` | Field order and padding as a C compiler would lay them out |
| `@Layout(Packed)` | No padding |
| `@Align(n)` | Minimum alignment |

These apply to value types and are needed for C interop and for some numeric code.

## 10.10 Allocation

- The runtime uses per-thread free lists with size classes; freeing on the allocating thread takes no lock.
- `List.withCapacity(n)` and `StringBuilder(capacity = n)` reserve storage in advance.
- `Arena` in the standard library allocates many objects that are freed together, for parsers and request handlers that build large temporary graphs. Objects in an arena are not counted, so building and dropping the graph costs no count updates. Safety comes from scope: an arena is bound with `use`, and the compiler checks that a reference to an object in the arena is never stored outside the arena's objects and the locals of its block, returned from that block, captured by a closure that outlives it, or sent to another fiber, as it checks a `Task` (11.3). A result that must outlive the arena is copied out with `arena.export(x)`, which copies the graph reachable from `x` into ordinary counted objects.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
