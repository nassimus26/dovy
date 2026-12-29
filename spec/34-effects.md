# 34. Effects in function types

[Back to the index](../SPEC.md)

An effect is something a call may do besides giving its result. Three matter enough to be proved absent: a call may **park** its fiber, **allocate** on Dovy's heap, or **fail**. [11.6](11-concurrency.md#116-shared-class) gives a mark for each, written on a function: `@NoSuspend`, `@NoAlloc`, `@NoFail`. This chapter lets the same three marks be written on a function type, and states one rule for all of them.

```kotlin dovy
fun onSample(f: @NoSuspend @NoAlloc (f32) -> f32) {
    ...
}

onSample { it * 0.5 }                  // proved
onSample { log(it) }                   // error: this lambda may park
```

**The compiler infers effects; a program writes a mark only to forbid one.** A function without a mark is never asked to declare what it does, and there is no way to write "may park". A program that uses no mark meets nothing of this chapter.

| Principle | What it decides here |
|---|---|
| Readability | A mark reads the same on a function and on a type, before what it restricts. No effect variables, no rows, no set of effects to read in a signature |
| Writability | Nothing is written on lambdas or on the functions they call. A mark is needed only where a function value is stored or handed to code that must not have the effect |
| Understandability | Whether a mark is accepted depends on the function, what it calls and the types it names, never on which lambdas happen to exist elsewhere in the program |
| Safety | A marked function or value cannot have the effect. Where the compiler cannot see, the answer is no |
| Performance | Marks are erased: a marked function value has the layout and the call of a plain one |
| Consistency | The annotations of 11.6, in the place where `@Convention(C)` already stands, with the conversions `shared` already has |
| Verifiability | An error names the path to the effect, and `dovy check --effects` prints what was inferred |

## 34.1 The rule

> **A marked body may call only what is proved free of the effect.** Its own operations are looked at directly. A call counts as follows:

| Call | Free of the effect when |
|---|---|
| A function or method the build sees | It is marked, or what is inferred for its body is free of it |
| A trait's method, or an `open` method | The method is marked where it is declared, or every implementation and override the call may reach is free of it |
| A function value whose type has the mark | Always |
| A function value the compiler can name: a lambda, a function, or a `let` bound to one in the same body | That function is |
| Any other function value: a parameter, a field, an element, a result, a `var` | Never: its type does not say so |
| Code the build cannot see | Its summary says so ([11.6](11-concurrency.md#116-shared-class)) |

A call of something marked counts for nothing, even when that function breaks its own mark: the error is given once, where the mark is.

The rule is the same for the three effects. What an operation does by itself is the list of 11.6 for each: `sleep`, `await`, a wait and a block that starts a task park; a new string, instance, closure or a growing collection allocates; `fail`, `require` and a check that is not proved away fails.

## 34.2 Marks on function types

- **Where.** One or more marks stand before a function type, in any order, and before `shared`: `@NoSuspend shared (Event) -> Unit`. The type may be that of a parameter, a field, a type argument or a result: `fun pick(): @NoFail (Int) -> Int`. A mark restricts the arrow it stands before: in `(@NoFail (Int) -> Int) -> Int`, only the parameter is restricted. Other annotations than the three marks and `@Convention(C)` are refused there, and so is the same mark twice.
- **Part of the type.** `@NoFail (Int) -> Int` and `(Int) -> Int` are two types. As type arguments they are different, like any two types: a `List<@NoFail (Int) -> Int>` is not a `List<(Int) -> Int>`.
- **A mark can be dropped.** A value whose type has more marks is accepted where fewer are asked for, as a `shared` function is accepted where a plain one is.
- **A mark is gained in one way**: a lambda, or the name of a function, written where a marked type is expected. It is then held to the mark as a marked function is. A plain function value never becomes marked, even when every function it could be is free of the effect; the program gives the marked type to the variable, field or parameter it comes from.

```kotlin dovy
class Player(pub let mix: @NoAlloc @NoSuspend (f32) -> f32)

let gain: @NoAlloc (f32) -> f32 = { it * 0.5 }   // proved here
let plain: (f32) -> f32 = gain                   // the mark is dropped
let back: @NoAlloc (f32) -> f32 = plain          // error: expected `@NoAlloc (f32) -> f32`, found `(f32) -> f32`
```

- **Inference does not add marks.** `let f = { it + 1 }` has a plain function type. A mark is written, or comes from the type expected.
- **Conditions are apart.** A parameter or result type with a condition ([32.6](32-facts.md#326-across-functions-requires-and-ensures)) stays inside the parentheses or after the arrow: `@NoSuspend (Port) -> Int`. The two never interact, except that the checked entry of a function with `requires` can fail, so such a function is not a `@NoFail` value.
- **C function pointers** take no mark beside `@Convention(C)`: what a C function does is stated on its declaration.

## 34.3 A function that takes a function

A function without a mark needs nothing. Its summary says which of its parameters it may call, itself or by handing them on, and each call answers for the function value it gives:

```kotlin dovy
fun twice(f: () -> Unit) {
    f()
    f()
}

@NoSuspend
fun tick(): Int {
    var n = 0
    twice { n += 1 }              // proved: `twice` does what its lambda does
    return n
}
```

So `map`, `filter`, `forEach` and the rest of the library serve marked and unmarked code alike, with one declaration and no annotation. This is what other languages write with effect variables; here it is inferred.

A function **with** a mark makes a promise to every caller, whatever they give it. So a parameter it calls must have the mark in its type:

```kotlin dovy
@NoSuspend
fun twiceQuick(f: () -> Unit) {   // error: `twiceQuick` is `@NoSuspend`, but may park:
    f()                           //   twiceQuick → a call through `f`, whose type is not `@NoSuspend`
    f()
}
```

- A lambda that is only stored does nothing by being stored. Calling it later, through the field or the list it went to, is a call of a function value, and the type found there decides.
- A parameter's default value is a function value the call gives, like a written one.

## 34.4 Traits and `open` methods

A mark on a trait's method, or on an `open` method, is a duty of every implementation and override: each is held to it as if it carried the mark itself, and the error names both. A call through the trait or the parent then relies on the declaration alone, so an implementation added later cannot break a caller.

```kotlin dovy
trait Sink {
    @NoSuspend
    fun put(x: Int)
}

class Remote : Sink {
    fun put(x: Int) {             // error: `Remote.put` is `@NoSuspend` as `Sink.put` is, but may park: ...
        sleep(1ms)
    }
}
```

An implementation may carry marks the trait does not: they serve calls on its own type. A lambda written where a trait with one method is expected ([5.3](05-traits-and-inheritance.md)) is held to that method's marks.

## 34.5 Packages

- What is inferred for a function is a summary, under the one rule of [21.3](21-implementation.md#inferred-summaries): it answers a proof that a mark or a lock asks for, and never changes a type.
- A function's summary in the package's metadata holds, for each effect, whether the function may have it, and which parameters it may call. It is computed, not written.
- For the comparison of two versions ([33.5](33-costs-states-compatibility.md#335-compatibility-checked-by-the-compiler)), a mark in a type is part of the type, so adding or removing one in a `pub` signature is a changed signature, which is breaking.
- Marks are never switchable by the configuration ([13](13-annotations-and-comptime.md)).

## 34.6 The listing

`dovy check --effects NAME` prints, for each function called `NAME`, the three effects, the locks of 11.6, and the parameters it may call. `dovy check --effects` with no name prints one line for each function of the project that has a mark or takes a function, constructors aside.

```text
$ dovy check --effects twice
twice
  parks as `f` does
  allocates as `f` does
  fails as `f` does
```

```text
$ dovy check --effects
twice: parks as `f` does, allocates as `f` does, fails as `f` does
quick: @NoSuspend, never parks, may allocate, never fails
```

An effect is `never`, `may`, or `as` the parameters it depends on. The report of one name adds the path to each `may`. Allocation and failure are read from the lowered program, so a generic function that nothing calls has no answer for them.

## 34.7 What is left out on purpose

| Not in the design | Why |
|---|---|
| Effect variables (`fun map<e>(f: () -> Unit with e) with e`) | 34.3 infers what they say for every function the build sees |
| Writing that a function may have an effect | It restricts nothing, and every caller up the chain would have to repeat it |
| Effects a program declares, and handlers | A second way to pass a capability; research ([roadmap](roadmap.md)) |
| Marking a plain function value by a check at run time | Nothing in a function value says what it does |
| `@NoCopy` in a function type | It also decides where the caller copies an `inout` argument ([33.1](33-costs-states-compatibility.md#331-costs-made-visible)), so it would change the call and not only restrict it. It stays on functions |

## 34.8 Compared with other languages

| | Effects are | On a function value |
|---|---|---|
| **Dovy** | Inferred; three marks forbid one each | In its type, only where written |
| **Koka** | Inferred and part of every function's type, with effect variables | Always in the type |
| **Swift** | `async` and `throws` are written on every function that has them, `rethrows` for those that pass one on | In the type, as a permission |
| **Rust** | `async` in the signature; allocation and panics are not tracked | `async` closures; nothing for the others |
| **Java** | Checked exceptions, written on every method | Not expressible for a lambda except by the interface it implements |
| **Nim** | Inferred; `raises` and `tags` restrict | In a procedure type, only where written |

Dovy is nearest to Nim here. What it takes from Koka is the inference for functions that take functions.

## 34.9 What is built

| Piece | Rust compiler | Compiler written in Dovy |
|---|---|---|
| `@NoSuspend` by the rule of 34.1, on functions, trait methods and `open` methods | Built (`errors/function_effects.dovy`) | Built, with the same messages |
| `@NoSuspend` in function types | Built (`run/function_effects.dovy`, `errors/function_effects_lambdas.dovy`, `errors/function_effect_types.dovy`) | The same |
| `@NoAlloc` and `@NoFail` by the same rule, on functions, trait methods and `open` methods, and in function types | Built, on the lowered program (`run/function_effects_alloc_fail.dovy`, `errors/function_effects_alloc_fail.dovy`) | The same |
| Calls that are not written ([11.6](11-concurrency.md#116-shared-class)): `show()` in a string, reading a `lazy let`, `close()` when an object, or a lambda that holds one, is let go of | Count for `@NoSuspend`, `@NoAlloc`, the proof that nothing parks under a lock and the order in which locks are taken (`run/hidden_calls.dovy`, `errors/hidden_calls_locks.dovy`, `errors/hidden_calls_no_suspend.dovy`, `errors/hidden_calls_no_alloc.dovy`, `errors/hidden_calls_lock_order.dovy`, `errors/hidden_calls_lock_pairs.dovy`, `errors/hidden_calls_lock_lambdas.dovy`, `run/hidden_calls_lock_pairs.dovy`, `errors/locks_subclass.dovy`, `errors/locked_no_order.dovy`, `run/locked_classes.dovy`, `run/hidden_calls_lambdas.dovy`, `errors/hidden_calls_lambdas.dovy`, `errors/hidden_calls_lambdas_followed.dovy`, `run/hidden_calls_lambdas_collections.dovy`, `errors/hidden_calls_lambdas_collections.dovy`, `errors/hidden_calls_lambdas_places.dovy`, `run/hidden_calls_lambdas_moved.dovy`, `errors/hidden_calls_lambdas_inout.dovy`, `errors/hidden_calls_lambdas_locks.dovy`) | The same |
| A function given to a collection of the standard library that runs it under its own lock: `getOrPut`, `compute`, `merge` and `removeIf` of a `ConcurrentMap`, `getOrPut` of a `Cache` ([11.6](11-concurrency.md#116-shared-class)) | What it takes is in the order of the locks, also when other functions give it on (`errors/locks_collections.dovy`, `errors/locks_map_merge.dovy`, `errors/locks_map_remove_if.dovy`, `errors/locks_map_two_keys.dovy`, `errors/locks_cache_through.dovy`, `run/locks_collections.dovy`) | The same |
| The `close()` of a value that a `ConcurrentMap`, a `Cache`, a `Channel` or a `Topic` lets go of ([11.6](11-concurrency.md#116-shared-class)) | It runs once the fiber holds no lock, so it cannot wait for a lock that waits for it (`run/locks_map_close.dovy`, `run/locks_collections_close.dovy`) | The same |
| `lazy let` in the order of the locks ([11.6](11-concurrency.md#116-shared-class)): two that each need the other, or one computed with a lock that is held where it is read | An error (`errors/lazy_order.dovy`, `errors/lazy_lock_order.dovy`, `run/lazy_order.dovy`) | The same |
| A function that takes a function and runs it under a lock, when it is called through a value: a lambda or local function kept in a variable, a list, a field or a tuple, returned, or given on ([11.6](11-concurrency.md#116-shared-class)) | What it is given runs under that lock, and what it takes is in the order of the locks (`errors/locks_function_wrappers.dovy`, `errors/locks_function_wrappers_made.dovy`, `errors/locks_function_wrappers_each.dovy`, `errors/locks_function_wrappers_locked.dovy`, `run/locks_function_wrappers.dovy`) | The same |
| A cycle of the locks that needs a guess: which function a value is, which type is behind an `any Trait`, which of two maps of one type ([11.6](11-concurrency.md#116-shared-class)) | A warning, `possible lock-order cycle` (`run/locks_possible.dovy`); a generic function or class counts apart for each set of type arguments (`run/locks_generic_apart.dovy`) | The same |
| A trait's method called on a type parameter (`a > b` with `T : Ord`) | Counts for the type `T` stands for in each use (`run/waiting_compare.dovy`, `errors/hidden_calls_generic.dovy`) | The same |
| `dovy check --effects` | Built, by name and for the whole project, with those calls | The same |

The lock proof of 11.6 counts a function value the same way: under a lock, `each(self.handler)` is refused when a function of that type may park, as `self.handler()` is, and handing it to a function that only keeps it is not (`errors/lock_given_function.dovy`).

A failure in the `close()` of an object let go of does not count for `@NoFail`: it is reported and the cleanup goes on ([10.12](10-memory.md#1012-owners-the-cycle-collector-and-destruction)), so the function itself does not fail (`run/close_failure.dovy`). In a `use` block, where such a failure does leave the function, it counts.

What a lambda holds is not known from its type, since `() -> Unit` is the type of many lambdas that have nothing in common. So the compiler follows which lambda a value is: through variables, parameters, results, what other lambdas captured, the fields of classes, collections, and calls of function values. A field counts as every lambda the program puts in that field, in any object, and a collection as every lambda that is put in it. In the function that makes a lambda, what it captured and something else still holds does not end with it. A function that lets go of a lambda it was given, such as one that writes an `inout` parameter, is refused when a caller gives it one that holds such an object.

```dovy
class Line(pub let n: Int) : Closeable {
    pub fun close() {
        sleep(1ms)
    }
}

@NoSuspend
fun read(line: Line): Int {
    let f: @NoSuspend () -> Int = { line.n }     // the caller holds `line`
    return f()
}
```

So clearing a list is refused only when the program puts in it a lambda that holds such an object:

```dovy
class Handlers {
    var all: List<() -> Int> = []

    pub fun on(f: () -> Int) {
        all.add(f)
    }

    @NoSuspend
    pub fun clear() {
        all.clear()     // refused if the program gives `on` a lambda that holds a `Line`
    }
}
```

A function that only reads or moves lambdas ends none of them. So these can promise that they do not park, whatever the lambdas hold: calling, copying and passing on a parameter, going through a list or a map that was given, `insert`, `add`, `swap`, `sort` and `sortWith` on a list, and two elements or two fields swapped by hand (`run/hidden_calls_lambdas_moved.dovy`):

```dovy
class Line(pub let n: Int) : Closeable {
    pub fun close() {
        sleep(1ms)
    }
}

@NoSuspend
fun swapFirst(xs: inout List<() -> Int>) {
    let t = xs[0]
    xs[0] = xs[1]     // `t` holds what was there
    xs[1] = t         // and `xs[0]` this
}

@NoSuspend
fun stopFirst(xs: inout List<() -> Int>) {
    xs[0] = { 0 }     // refused if a caller's list has a lambda that holds a `Line`
}
```

The compiler sees that the swap ends nothing when the reads and the writes follow each other with no other call and no loop between them. A new list made from the lambdas of a field or of an `inout` parameter, as `xs.filter(…)` and `xs.indexed()` make one, still counts as letting go of them, since the field may hold others by then.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
