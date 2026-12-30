# 25. Semantic rules and conformance

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

The other chapters describe the language by example. This chapter states the rules that an implementation must follow where examples leave room for doubt: how names resolve, how types relate, in what order things happen, what concurrent code may observe, what `unsafe` code must not do, and how Dovy types look across the C boundary. Where this chapter and an example elsewhere disagree, this chapter wins and the example is a defect.

## 25.1 Normative sources

The definition of Dovy is, in order of precedence:

1. This chapter.
2. The grammar in [chapter 22](22-grammar.md), which is normative for syntax.
3. The other chapters of this specification.
4. The conformance suite (25.10), which is normative for any behaviour the text does not decide.

An implementation conforms when it accepts every program the specification accepts, rejects every program it rejects with a diagnostic, and gives every accepted program the behaviour specified, in both build modes.

## 25.2 Names and scopes

- **Scopes**, from innermost outwards: block, function (parameters and type parameters), type (members, then type parameters), file (imports), package (all top-level declarations of every file in the directory), prelude.
- A name resolves to the innermost declaration that is visible ([chapter 6](06-visibility.md)). A local may shadow a name from an outer scope; two declarations of one name in one scope are an error.
- **Imports never shadow package declarations.** An import of a name that the package also declares is an error, so a file's meaning does not change when another file of the package changes.
- **Members.** In `x.name`, a member of `x`'s type wins over an extension. Among extensions, the one with the most specific receiver wins first: `Int` over a generic `T`, `String` over `String?` ([3.8](03-bindings-and-functions.md#38-extension-functions)). Among equally specific ones, one declared in the current package wins over an imported one; two imported extensions of one name that both apply are an error at the use, resolved by importing only one.
- **Inside a type**, an unqualified name is looked up as a local, then a member of `self`, then outer scopes. `self.name` and `Type.name` force member lookup.
- **Patterns.** In a pattern, a name that starts with a lowercase letter or `_` is always a new binding. A name that starts with an uppercase letter must resolve to a fieldless variant, a `const` or a type, and is an error otherwise ([8.2](08-control-flow.md#patterns)). Resolution never decides whether a name binds.

## 25.3 Types and subtyping

The subtype relation `A <: B` is the smallest relation closed under these rules:

| Rule | |
|---|---|
| Reflexive and transitive | `A <: A`; `A <: B` and `B <: C` give `A <: C` |
| `Never` | `Never <: T` for every `T` |
| Null | `T <: T?`, and `Null <: T?` for the type of `null` |
| Traits | A type that implements trait `R` is a subtype of `any R`. The bare name `R` is a bound, never a type |
| Classes | A class is a subtype of its superclass |
| `dyn` | `T <: dyn` for every `T`. The reverse needs `as` or `is` |
| Variance | `G<A> <: G<B>` when `A <: B` and the parameter is `out`; when `B <: A` and it is `in`; only when `A = B` otherwise |
| Value collections | `List<A> <: List<B>`, `Set<A> <: Set<B>`, `Map<K, A> <: Map<K, B>` when `A <: B` and `A` and `B` have the same representation (a class and its superclass, a reference type and its nullable form). Any other element conversion, such as to `any R`, is an explicit `map` |
| Functions | `(P1) -> R1 <: (P2) -> R2` when `P2 <: P1` and `R1 <: R2` |
| Tuples | Element-wise |

- There are **no implicit conversions** outside this relation: no numeric widening, no string conversion, no truthiness.
- **Least upper bound.** The type of `if`, `match` and list literals is the least upper bound of the branches or elements: their common supertype, made nullable if any branch is `null`. If the only common supertype is `dyn`, a type annotation is required, so `dyn` is never inferred.
- **Narrowing.** After `x is T`, `x != null` or a pattern match, `x` has the narrower type in the branch where the test holds, and in the code after an `if` whose other branch leaves the scope. Narrowing applies to local `let` bindings and parameters. A `var` and a field are narrowed only when read through a local `let`. A `while` condition, `require` and `assert` do not narrow yet. [Chapter 32](32-facts.md) states narrowing as one kind of fact and lifts these limits; [32.16](32-facts.md#3216-what-is-built) says what is built.
- **Trait coherence.** For any type and trait, with the trait's type arguments (for an operator trait, all but `Out`), there is at most one implementation in a program. Where an implementation may be written, and the whole-build overlap check that rejects two packages supplying the same one, are defined in [chapter 4](04-type-members.md#47-extending-a-type).

## 25.4 Inference

- Inference is local to a function body ([chapter 2](02-types.md#217-type-inference)). Parameter types are always written. Return types and the types of properties and constants are written on every `pub` declaration and every recursive function; elsewhere an expression body may leave them out, and its inferred type becomes the signature.
- Within a body, types flow in two directions: from initializers to bindings, and from an expected type into expressions such as lambdas, empty collection literals, `null`, numeric literals and generic calls.
- A numeric literal with no expected type is `Int` or `f64`. An expected type fixes it, and a literal that does not fit that type is a compile error. An integer literal is accepted where a float type is expected, so `let x: f64 = 1` is valid; this is the type of the literal, not a conversion ([1.5](01-lexical.md#15-literals)).
- Type arguments of a generic call are solved from the arguments and the expected result type together. When a solution is not unique, or a parameter is not constrained at all, the call needs explicit type arguments. An argument written before the one that tells its type is converted and checked once that type is known, so `keep(Same(), 1)` makes the `Same` an `any Keep<Int>` in `fun keep<T>(r: any Keep<T>, x: T)`. Status: implemented (`run/arguments_before_their_type.dovy`, `errors/arguments_before_their_type.dovy`).
- Inference never chooses `dyn` and never inserts a conversion. It reads nothing of another function but its signature: a body is checked against the written or already inferred signatures of what it calls, never against their bodies. The proofs that run after type checking may read an inferred summary of a callee; which ones exist is listed in [21.3](21-implementation.md#inferred-summaries).
- **Inferred signatures.** A non-public function without a written result type gets the type its expression body has. If finding that type needs the inferred signature of a function that needs this one's (directly or through others), the cycle is an error, `inference-cycle`, which names the functions and asks for a result type on one of them; recursion therefore always needs one. A block body (`{ ... }`) without a result type returns `Unit`, public or not, so it needs no annotation.

## 25.5 Order of evaluation and initialization

- **Expressions** evaluate left to right, operands before the operator, arguments in the order written (named arguments in the order written, not the order of the parameters), then the call ([chapter 7](07-expressions.md#715-evaluation-order)).
- **Assignment** evaluates the target's sub-expressions (the receiver, the index) before the right-hand side, and stores last. In `a[i] += f()`, `a` and `i` are evaluated once. In `ns[e()].v = 5` with `ns` a list of objects, `ns` is read before `e()` runs, so the object that changes is one of the list `ns` had then. Status: implemented (`run/element_before_index.dovy`).
- **What is in use is held.** The object that a method is called on, whose text is made, or that is stored into lives until that is done, even when an argument, the right-hand side or the method itself gives the place it was read from another value. `item.count = next()` stores into the object that `item` held before `next` ran, and `kid?.leave()` may empty `kid`. The same holds for a `close()` that runs because the last reference to another object goes meanwhile. The parts of an interpolation are read in order too: `"$name ${rename()}"` has the name from before the call. Status: implemented (`run/held_while_used.dovy`, `run/closed_while_used.dovy`).
- **Default arguments** are evaluated at the call, after the explicit arguments, in parameter order.
- **Construction** follows [chapter 4](04-type-members.md#order-of-construction).
- **Destruction.** When the last reference to an object goes, its `close()` runs if it is `Closeable` (a `Finish` is abandoned, never finished, [9.7](09-errors.md#97-deterministic-cleanup)), then its fields are released in reverse order of declaration. A `use` binding is closed at the end of its scope on every path, in reverse order of declaration. Any other local may be released at its last use instead of at the end of its scope, so a program cannot rely on when a plain local's object is closed or freed; binding it with `use` fixes that point.
- **Temporaries** of a statement, such as a call's result or the reference a call holds on its receiver, are released by the end of the statement, in reverse order of creation. Those of a condition (`if`, `while`, a guard, the left side of `and` and `or`) and of a loop's bounds or list are released before the branch or the body starts, and those of the value of a `match`, `??` or `?.` before an arm or right side that may change them, and those of an argument before a call that changes its receiver or an `inout` argument; the value itself is kept for as long as it is used, and an object whose `close()` runs stays until the end of the statement when it was made in an argument. So in `if has(k) { list.remove(k) }` the test holds nothing by the time `remove` runs, and a collection with one holder is changed in place ([10.3](10-memory.md#103-copies)), as it is in `list[find(k)] = v`. Status: implemented (`run/condition_temporaries.dovy`, `run/argument_temporaries.dovy`).
- **Top-level and static `lazy let`** are initialized on first use, once, safely from any fiber; a plain top-level `let` does not exist ([3.2](03-bindings-and-functions.md#32-constants-and-top-level-bindings)). A failed initialization fails that use and every later one, with the same message. If initializing one requires itself, directly or through others, the program fails with the cycle in the message. The compiler reports a cycle it can see as an error.
- **`main`** runs after the runtime has started and before any `lazy let` has been initialized, except constants, which have no run-time initialization.

## 25.6 Memory model for concurrent code

Safe code has no data races ([chapter 11](11-concurrency.md)), so its behaviour is sequentially consistent as long as its atomics use the default ordering: every execution is equivalent to some interleaving of the fibers' steps. The rules below define what that means precisely and what `Atomic<T>` and `unsafe` code may observe.

- **Happens-before** is the transitive closure of: program order within a fiber; starting a task, which happens before its first step; the end of a task, which happens before `await` on it returns, and before its scope ends; a send on a channel, which happens before the matching receive returns; releasing a lock, which happens before the next acquisition of it; the end of a method of a `shared class` that holds the object's lock, which happens before the next such method starts; and a synchronizing operation on an atomic, as below.
- **Atomics** default to sequentially consistent ordering. `load(order = Acquire)`, `store(order = Release)`, `update(order = AcqRel)` and `Relaxed` are available. Their meaning is that of the C++ and Rust memory models for the same orderings, which are the model Dovy adopts. `Relaxed` is lint-reported outside the `sync` module.
- **Reference counts** of shared objects use atomic operations whose ordering guarantees that an object's destruction happens after every use of it in every fiber.
- **Data races in `unsafe` code** (two accesses to one location, at least one a write, not ordered by happens-before, not both atomic) are undefined behaviour (25.7).

## 25.7 What `unsafe` code must not do

Safe code cannot cause undefined behaviour. Inside `unsafe`, the programmer takes on these obligations, and breaking one makes the behaviour of the whole program undefined:

1. Dereference a pointer that is null, dangling, misaligned or outside the allocation it came from.
2. Read memory that has not been initialized, or read a value whose bits are not valid for its type, such as a `Bool` other than 0 or 1, an enum tag with no variant, or a `String` that is not UTF-8.
3. Create a data race (25.6).
4. Change the reference count of an object other than through the runtime's functions, or free an object that is still referenced.
5. Call a function through a pointer of the wrong type or calling convention.
6. Unwind a failure across a C frame. A Dovy function exported to C catches failures at the boundary and aborts, unless it is declared to return a `Result`.
7. Break an invariant that a safe API relies on, such as the length of a `List` or the immutability of a `let` binding.

Sanitizer builds ([chapter 20](20-debugging.md#208-sanitizers)) detect most of these in testing.

## 25.8 Layout at the C boundary

Dovy's own layout is unspecified and may change between compiler versions (F7). Only these types have a guaranteed layout, and only they may cross the C ABI by value:

| Dovy | C |
|---|---|
| `i8` to `i64`, `u8` to `u64` | `int8_t` to `int64_t`, `uint8_t` to `uint64_t` |
| `f32`, `f64` | `float`, `double` |
| `Bool` | `bool`, one byte |
| `Char` | `uint32_t`, a Unicode scalar value |
| `c.Int`, `c.Long`, `c.Size` and the other `c` aliases | The platform's C type |
| `Ptr<T>`, `Ptr<T>?` | `T*`; null only for the nullable form |
| A `value` with `@Layout(C)` | A `struct` with the same fields in the same order |
| An enum with an integer backing type and no fields, with `@Layout(C)` | An integer of that type |
| `Array<T, N>` of a C-compatible `T`, inside a `@Layout(C)` value | `T[N]` |
| A function type with `@Convention(C)` | A function pointer |

- A `@Layout(C)` enum is its backing value in memory and in a C call, extended to 32 bits where the C ABI extends a narrower integer. C may only pass one of its variants' values (25.7). In a C library's header, an `int32_t`-backed enum is a C `enum`, and another is a `typedef` of its integer with an `enum` of its values named `Type_Variant`.
- `String`, `List`, classes, enums with fields and `T?` for non-pointer `T` do not cross by value. Bindings pass them through `Ptr`, `c.Str` or handles, which the binding generator produces.
- Exported symbols use the name given in `@Export`, or the Dovy name prefixed by its package path with `_` separators. No other symbol of a Dovy program is part of any interface.
- Callbacks from C into Dovy may arrive on any thread. A callback made during a C call from Dovy runs as the calling fiber. A call from a thread Dovy did not start runs on a temporary fiber of Dovy's pool while that thread waits ([15.8](15-interop.md#158-foreign-calls-and-fibers)).

## 25.9 Floating point

- `f32` and `f64` are IEEE 754 binary32 and binary64. Operations round to nearest, ties to even. There is no fast-math by default; `@FastMath` on a function allows reassociation inside it.
- `f16` is IEEE 754 binary16 and `bf16` is bfloat16 (the upper half of a binary32). Both round to nearest, ties to even, and follow every rule of this section. Arithmetic on them gives the result of computing in `f32` and rounding once to the operand type, whether or not the processor computes in half precision natively, so results are identical across targets. Conversions between float types are explicit (`f32(x)`, `bf16(y)`), and narrowing rounds to nearest even.
- Fused multiply-add is used only when written as `fma(a, b, c)`, so results are identical across targets and build modes.
- **One meaning per operator.** `==`, `!=`, `<`, `<=`, `>` and `>=` on floats follow IEEE 754 everywhere: written directly, called through `Eq` or `Ord` in generic code, and in the generated equality of a value with float fields. `NaN != NaN`, and `-0.0 == 0.0`. A generic function never sees a different answer from the same comparison written inline.
- **`Hash`** for floats normalizes `-0.0` to `0.0`, so equal floats hash equally. A `NaN` can never be found again by equality, so inserting one as a key of a `Map` or an element of a `Set` fails, like an index out of range: it is a bug, reported where it happens rather than as a map that grows on every lookup.
- **Sorting** uses `Ord.compare`, which for floats is the IEEE 754 `totalOrder`: `-NaN < -∞ < ... < -0.0 < 0.0 < ... < ∞ < NaN`. `sorted()`, `min()`, `max()`, `SortedMap` and binary search therefore always terminate with a consistent order, and NaNs sort to the ends. The operators and `compare` disagree only on `NaN` and on the sign of zero, which is exactly where IEEE comparison is not an order.
- **Keys of collections.** Each kind of collection has one key identity, written down here because floats make `==` and `compare` differ:
  - *Hashed* collections (`Map`, `Set`, `ConcurrentMap` and the others built on `Hash`) identify keys by `==`. `-0.0` and `0.0` are one key (the one inserted first is kept). A key that is not equal to itself fails on insertion: a NaN, and also any value or tuple that contains one, since generated equality compares field by field (`(1.0, NaN) != (1.0, NaN)`). The check is `key != key`, made on every insertion, so a user-written `==` that is not reflexive fails the same way.
  - *Sorted* collections (`SortedMap`, `SortedSet`, `ConcurrentSortedMap`, binary search) identify keys by `compare(a, b) == 0`, the total order. `-0.0` and `0.0` are two keys, NaNs are allowed and sorted to the ends, and NaNs with different payloads or signs are different keys; a value containing floats is ordered by its generated `compare`, field by field, with the same rule.
  - Copying between the two kinds converts identity: `SortedSet([-0.0, 0.0]).toSet()` has one element; `set.toSortedSet()` never fails.
  - `Eq`, `Hash` and `Ord` written by hand must agree as their traits document (equal values hash equally; `compare == 0` exactly when `==` for types other than floats). The collections rely on it but do not check it beyond reflexivity; a type whose implementations disagree gets the behaviour of whichever one the collection uses, never memory unsafety.
- Converting a float to an integer fails when the value is `NaN`, not whole, or out of range ([2.2](02-types.md#22-primitive-types)). `i64(x.trunc())` drops the fraction first.

**Status:** `f16` and `bf16` are implemented in dev, release and mixed builds and in the reference interpreter. They are held as 16 bits; each operation widens its operands to `f32` exactly, computes there, and rounds once back, to nearest even, so results are identical on every target. Negation flips the sign bit. Constants are folded with the same rounding at compile time, and a literal too large for the type is a compile error. A conversion to a half rounds from the exact `f64` (or `f32`) value and fails when a finite value is too large, as conversions to `f32` do. `print` and string templates show the shortest text that reads back as the same half (`f16(0.1)` shows `0.1`). Values of these types are equal and hashed by their numeric value in generated equality. Today the conversions are runtime calls in every build; release builds will use the native half-precision instructions where the target has them (F16C, AVX-512 FP16, Armv8.2 FP16), which give the same results, together with `Simd` lanes of these types.

## 25.10 Conformance suite

- The conformance suite is a set of Dovy programs, each with the diagnostics or the output it must produce. It lives in the compiler repository and is part of the specification.
- Every rule in this specification has at least one test that names its section. A rule without a test is a defect of the specification.
- Every test runs on every tier-1 target in both build modes, and the results must be identical except where a section says otherwise.
- **A run says what it executed.** Each part of the suite reports how many programs it executed and how many it skipped, and why: a build mode whose toolchain is missing, such as release builds without clang, is reported as skipped, never as passed. A run that claims conformance is made with `DOVY_CONFORMANCE=required`, under which a missing toolchain fails the run instead. The continuous-integration matrix makes required runs on the targets where the toolchain is installed.
- **The inventory of rules.** Each program names the sections it tests in its leading comment. The suite fails on a program that names a section the specification does not have, and generates `tests/conformance/INVENTORY.md`, which lists every numbered section with the programs that name it. A section listed with none is a known gap, the defect of the previous rule, and closing those gaps is tracked work rather than a claim of coverage.
- **Known deviations.** Where the implementation does not yet do what the text requires, the difference is listed here, dated, with the test that will check the rule once it holds. A deviation is never described in a status paragraph only, and never by changing the rule to match the implementation.

| Since | Rule | The implementation today | Test that will check it |
|---|---|---|---|
| 2026-12-07 | `Simd.fma` rounds once ([27.5](27-performance.md#275-simd-portable-vectors-first-class-from-the-first-release)) | Fused for `f32` and `f64` lanes since 2026-12-09 (`run/simd_fma.dovy`); `f16` and `bf16` lanes still multiply, then add, rounding twice | `run/simd_fma.dovy`, extended with half-precision lanes whose fused and unfused results differ |
| 2026-12-09 | A reduction skips the inactive lanes of the tail of `list.lanes` ([27.5](27-performance.md#275-simd-portable-vectors-first-class-from-the-first-release)) | The tail's inactive lanes are zero, which `sum` and `any` skip in effect, but `product`, `reduceMin`, `reduceMax` and `all` do not | `run/simd_lanes.dovy`, extended with `reduceMin` over a tail of positive values |
| 2026-12-09 | Slicing a string is O(1) ([2.3](02-types.md#23-strings)) | `s.slice(from, until)` copies the bytes, because a string's bytes follow its block header; O(1) slices need a string that can point into another's bytes | `run/string_api.dovy`, extended with a slice of a long string inside a loop measured by `dovy bench` |
| 2026-12-12 | `list[2..5]` is a List sharing storage, copied on write ([7.10](07-expressions.md#710-indexing-and-slicing)) | `list[a..<b]` is `list.slice(a, b)`, which copies the elements into a list of its own (the whole list is given back as it is); sharing needs a list that can point into another's block | `run/element_updates.dovy` |
| 2026-12-09 | File operations go through `io_uring` on Linux and the I/O thread pool elsewhere, on every system ([17.10](17-standard-library.md#1710-files-bytes-and-memory-for-systems-software)) | The `fs` package runs each operation on the I/O thread pool on Linux and macOS; on Windows every operation fails with `IoErrorKind.Unsupported` | `run/fs_files.dovy`, run on the Windows targets |
| 2026-12-09 | `Finish` is a prelude trait, and `use` on a `Finish` calls `finish()` when its block ends normally ([9.7](09-errors.md#97-deterministic-cleanup)) | `fs.File` has `finish()` and abandons a `File.create` closed without it, but `Finish` is not yet a trait: call `finish()` yourself | `run/fs_open_files.dovy`, with `use` finishing the file |
| 2026-12-09 | `file.readAt` and `file.writeAt` read into and write from `Bytes` buffers ([17.10](17-standard-library.md#1710-files-bytes-and-memory-for-systems-software)) | `readAt` and `writeAt` read and write text; `readBytesAt(offset, count)` gives new `Bytes` and `writeBytesAt(offset, bytes)` writes them, but no call reads into a buffer the caller gives | `run/bytes.dovy`, reading into a `ByteBuffer` |
| 2026-12-09 | Sockets go through `io_uring` on Linux and IOCP on Windows ([21.7](21-implementation.md#217-runtime)), with `Bytes` buffers ([17.10](17-standard-library.md#1710-files-bytes-and-memory-for-systems-software)) | The `net` package uses epoll on Linux and kqueue on macOS and FreeBSD, with data copied into each `Bytes`; on Windows every operation fails with `NetErrorKind.Unsupported` | `run/net_sockets.dovy`, run on the Windows targets |
| 2026-12-09 | Slicing `Bytes` shares the buffer, in O(1) ([28.3](28-collections-and-streams.md#283-the-collections)) | `slice`, `take` and `drop` copy the bytes: a slice would need `==` and `hash` that compare the bytes rather than the fields, which a `value` cannot yet define | `run/bytes.dovy`, with slices of a large buffer measured by `dovy bench` |
| 2026-12-09 | The current time comes from the `Clock` in context ([17.6](17-standard-library.md#176-time)) | `Instant.now()` reads the system clock directly | a `run/` program that sets `test.clock` and reads `Instant.now()` |
| 2026-12-11 | A failure of a task held only by a collection fails the block holding the collection, at its end ([11.3](11-concurrency.md#113-structured-concurrency)) | The collection's end waits for the task, and the owner fails at its next cancellation point instead | a `run/` program awaiting nothing from a `List<Task<T>>` whose task fails |
| 2026-12-11 | A `close()` that fails while its task unwinds from a cancellation is reported ([11.4](11-concurrency.md#114-cancellation-and-timeouts)) | It is attached to the cancellation, which nobody reports | a `run/` program cancelling a task whose cleanup fails |
| 2026-12-27 | Nodes authenticate each other with mutual TLS outside development runs ([29.2](29-distributed-execution.md#292-nodes-and-the-cluster)) | Nodes talk over plain TCP with no authentication: a cluster must run on a network where every peer is trusted | a cluster test in which a node without a trusted certificate is refused |
| 2026-12-27 | Capturing a Rust type that is not `Send` in another fiber, or storing it in a `shared` object, is a compile error ([15.4](15-interop.md#154-rust)) | It is checked as the program runs | an `errors/` program capturing an `Rc` from a crate in an `async` block |
| 2026-12-27 | A route handler may return `Result<Response>`, whose `Err` is answered with a 500 ([17.5](17-standard-library.md#175-a-web-service)) | A handler returns a `Response`; the example of 17.5 does not compile as written | `run/` program serving the example of 17.5 |
| 2026-12-27 | JSON encoders and decoders are generated per type and stream, with no tree in between ([24.2](24-conveniences.md#242-serialization)) | A document is parsed into a `JsonValue` first and decoded by a reflective reader | a `run/` program decoding a large array under `perf.assertMaxAllocations` |
| 2026-12-27 | A cycle of references among `shared class` instances with no `weak` link is a compile error ([10.5](10-memory.md#105-cycles)) | Not checked: such a cycle compiles, and its objects are never freed | an `errors/` program with two shared classes that hold each other in `var` fields |
| 2026-12-27 | A type may carry any condition of 32.1, wherever a type is written, and facts come from every source of 32.3 ([32.2](32-facts.md#322-types-with-a-condition)) | Conditions that compare `it` or `it.count` with integer constants, on the parameters and results of top-level functions and on `let`s, with facts about integers and counts held by `let` and `var` locals; such a type anywhere else is refused with an error ([32.16](32-facts.md#3216-what-is-built)) | `run/type_condition*.dovy` and `errors/type_condition*.dovy`, extended with each further stage |
| 2026-12-27 | A second access to a class field passed `inout` fails during the call (3.4) | Both compilers use a temporary without the dynamic exclusivity check | Access the field through a second alias while the call is active and expect failure |
| 2026-12-27 | WebAssembly preserves fiber semantics (23.5) | Without stack switching, a wait can prevent another task on the same stack from resuming | Run a two-task channel exchange on engines with and without stack switching |
| 2026-12-27 | Remote task settlement includes the drift allowance (29.4) | The caller compares local elapsed time with the lease duration alone | Withhold replies and check that expiry waits for the allowance under simulated drift |
| 2026-12-27 | SQL and event receivers enforce fencing (29.4) | SQL and event queues do not automatically check fencing tokens | Present an older token after a newer token and require both receivers to refuse the stale write |
| 2026-12-27 | Scripts are type-checked before execution (31.1) | Stage 1 checks some types during execution | Put a type error after a host call and require a load diagnostic with zero calls to the host |
| 2026-12-27 | `@Component` and `@Controller` make a class a `shared class` without the keyword ([11.6](11-concurrency.md#116-shared-class), [24.4](24-conveniences.md#244-dependency-injection)) | A component is the class as it is declared: one that several fibers use is written `shared class`, and a `@Controller` that is not one is a compile error that says so | `run/inject.dovy`, with a component written `class` used from two tasks |
| 2026-12-27 | The components that `wire` built are closed, in reverse order, when the value it returned is released ([24.4](24-conveniences.md#244-dependency-injection)) | `wire<T>()` closes nothing; `wireClosing<T>()` gives a `Closeable` that runs the `@Destroy` methods and closes the components. What was built is not closed when an `@Init` fails | a `run/` program whose component's `close()` prints, wired with `wire` |
| 2026-12-27 | `@Header` and `@Cookie` bind a request header and a cookie to a route's parameter ([24.5](24-conveniences.md#controllers)) | A header is bound with `@RequestHeader("name")`; `@Cookie` is not there, and the constraints of a route's parameters are not checked (those of its body are) | `run/` program serving a route with `@Header`, `@Cookie` and a `@Range` on a query parameter |
| 2026-12-27 | A `timeout` that has run out stops its block at the next cancellation point ([11.4](11-concurrency.md#114-cancellation-and-timeouts)) | A `checkCancelled()` reads the timers of the thread it runs on. A block that never waits and was moved to another thread is stopped only once the first thread runs again, which is late on a busy machine. The `timeout` of `@Transactional` also compares clocks, so a late transaction never commits | a `run/` program whose block moves to another thread while the first one is held, then calls `checkCancelled()` past its limit |

- A behaviour found in an implementation and not covered by the text is settled by adding a test and, where needed, a sentence to the relevant chapter, recorded in the decision log.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
