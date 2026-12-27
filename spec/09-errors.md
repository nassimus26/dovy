# 9. Null, errors and cleanup

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 9.1 Three kinds of "it did not work"

| Situation | Representation | Example |
|---|---|---|
| A value may be absent | `T?` | `map["key"]`, `list.first` |
| An operation may fail in an expected way | `Result<T, E>` | Reading a file, parsing input, calling a service |
| The program has a bug | `fail(...)` | Broken invariant, impossible state |

There are no exceptions. A function's signature says whether it can fail and how.

## 9.2 Null operators *(Locked)*

| Need | Dovy |
|---|---|
| Default if null | `a ?? "x"` |
| Assign default if null | `a ??= "x"` |
| Call only if not null | `a?.method()` |
| Chain safely | `user?.address?.city ?? "?"` |
| Safe index | `list?[0]` |
| Leave early if null | `let x = a ?? return` |
| Fail if null | `let x = a ?? fail("msg")` |
| Run a block if not null | `if a != null { use(a) }` |

`??` binds tighter than every other binary operator, arithmetic and comparison included: `print(a ?? "none" + suffix)` means `(a ?? "none") + suffix`, and `if count ?? 0 > 3` means `if (count ?? 0) > 3` ([chapter 7](07-expressions.md#72-precedence)).

## 9.3 `Result`

```kotlin dovy
enum Result<T, E = any Error> {
    Ok(value: T)
    Err(error: E)
}
```

`Result<T>` is short for `Result<T, any Error>`, where `any Error` holds any error type. Application code usually uses the short form; libraries name their error type.

```kotlin dovy
fun parsePort(text: String): Result<Int, ConfigError> {
    let n = text.toInt() ?? return Err(InvalidNumber(text))
    if n not in 1..65535 then return Err(OutOfRange(n))
    Ok(n)
}
```

### Handling a result

```kotlin dovy
match parsePort(input) {
    Ok(port)            -> listen(port)
    Err(OutOfRange(n))  -> print("port $n is out of range")
    Err(e)              -> print("bad port: ${e.message}")
}

let port = parsePort(input)?                        // pass the failure to my caller
let port = parsePort(input).ok() ?? 8080            // drop the error on purpose, then default
let port = parsePort(input).orElse { e -> fallbackPort(e) }   // compute a value from the error
let port = parsePort(input).orFail("bad config")    // treat failure as a bug; the message includes the error
```

`??` works on `T?` only. A `Result` never loses its error without a word in the source that says so: `.ok()`, `orElse`, `orFail` or a `match`. This is the same rule that makes `?` on a `Result` inside a function returning `T?` an error (9.4), applied to `??` as well, so the two operators agree.

| Method | Gives |
|---|---|
| `r.ok()` | `T?`, dropping the error |
| `r.err()` | `E?` |
| `r.isOk()` / `r.isErr()` | Whether it holds a value or an error, dropping neither |
| `r.map { ... }` / `r.mapErr { ... }` | A result with the value or the error transformed |
| `r.orElse { e -> ... }` | The value, or the result of the lambda |
| `r.orFail("message")` | The value, or a failure whose message is the given text followed by the error's message and cause chain |
| `r.context("reading config")` | The same result, with a message added to the error |
| `results.allOk()` on a `List<Result<T, E>>` | `Ok` of every value, or `Err(Errors<E>)` with every error and its index |
| `results.oks()` / `results.errs()` | The values, or the errors, in order, dropping the others (partial results) |

An unused `Result` is a compile error. Assign it to `_` to ignore it on purpose.

**Status:** every method of the table is in the prelude; `map`, `mapErr`, `andThen`, `err` and `context` are extensions of `Result` (`run/result_methods.dovy`), and `context`'s error is a `ContextError` whose `cause` is the original. A lambda given to `andThen` gets the known part of its `Result` type, so `Ok(x)` and `Err(e)` there need no written type. `orFail`'s failure reads `message: error`, the error's own message and, for an `Error`, its causes joined by `; caused by: ` (`run/or_fail_message.dovy`); an error of another type is shown as its text. `orElse` takes a value or a lambda from the error, trailing or in parentheses (`run/result_or_else_lambda.dovy`). An `Err` returned from `main` is printed the same way, its causes included (`run/main_context_error.dovy`). The help of `?` on an error the function's declared error type does not take suggests implementing `From` (`errors/question_from.dovy`). The help of an unused `Result` and of `?` in a function returning `T?` suggests `.ok()?`, which drops the error on purpose.

## 9.4 Postfix `?`

Postfix `?` has one meaning: **leave the function early with the absence or the failure.**

| Applied to | In a function returning | Effect |
|---|---|---|
| `T?` | `U?` | Returns null if the value is null |
| `Result<T, E>` | `Result<U, F>` | Returns the `Err`, converted to `F` |

```kotlin dovy
fun loadUser(id: Int): Result<User> {
    let row = db.queryOne("select * from users where id = ?", id)?
    let user = User.fromRow(row)?
    Ok(user)
}
```

- The error is converted with `From`: if `F` implements `From<E>`, or `F` is `any Error`, the conversion is automatic. `From<T>` is a prelude trait with `static fun from(value: T): Self` (`run/result_methods.dovy`). Not yet: a type implementing `From` for several types, which needs a trait implemented twice with different arguments.
- `?` on a `Result` inside a function returning `T?` is rejected, because it would discard the error silently. Write `r.ok()?`.
- `?` on a `T?` inside a function returning `Result` is rejected. Write `a ?? return Err(...)`, which says what the error is.
- "The function" is the innermost enclosing function or lambda, as for `return` ([8.4](08-control-flow.md#84-return)): inside a lambda, `?` leaves the lambda, whose result type must then be nullable or a `Result`. The result type of a lambda without a written type is that of its last value and of the values it `return`s, so `{ x: Int -> g(x)? }`, whose last value is the value inside the `Result`, is an error, and `{ x: Int -> g(g(x)?) }` gives `g`'s `Result` (`run/lambda_inferred_exits.dovy`, `errors/lambda_exits.dovy`). A `test` body and a `main` that returns `Result<Unit>` count as functions returning `Result`.
- In a `seq` block, `?` on a `Result` ends the sequence with that error instead ([28.6](28-collections-and-streams.md#286-sequences-lazy-pull-based-streams)).
- On a fallible sequence `rows: Seq<T, E>`, `?` is allowed in one place only: as the sequence of a `for` loop, `for row in rows? { ... }`. The loop pulls each element with `next()`, and an `Err` from it leaves the function there, at the loop, like `?` on any `Result`: the loop's own `use` bindings and locals are cleaned up as for a `return`, then the sequence's sources are closed. `rows?` anywhere else (stored, returned, passed to a function, captured) is a compile error, `fallible-seq-escapes`, with the fix: consume it with a terminal operation, which returns a `Result` (`rows.toList()?`), or keep it a `Seq<T, E>`. So `?` never leaves a function that has already returned, never runs on another fiber, and never adds a hidden return to a helper's stack. `break` out of such a loop closes the sources and is not an error.

**What `?` cleans up.** Leaving early through `?` is an ordinary `return`, with the same cleanup at every point of a chain such as `a()?.b()?.c()?`:

1. The temporaries of the current statement that are already built (the results of `a()` and `b()` when `c()` fails) are released, in reverse order of creation.
2. The `use` bindings of every block being left are closed, innermost block first and in reverse order within a block; a `Finish` among them is abandoned, not finished ([9.7](#97-deterministic-cleanup)).
3. The function's other locals that are still held are released, in reverse order of declaration. A local already released at its last use ([25.5](25-semantics.md#255-order-of-evaluation-and-initialization)) is not touched again.

Nothing that was built is leaked, and nothing that was not built is released. The same order applies to `return`, `break`, a failure and cancellation.

### Error return traces

An error says what went wrong; its **error return trace** says which way it came. Making an `Err` starts the current fiber's trace with the site where it was made, and each `?` that passes an `Err` on adds its own site. When `main` ends with an `Err`, and when a `test` body does, the trace is printed under the message, innermost site first, each with its function:

```text
error: not a digit: x
  at digit  parse.dovy:12
  at total  parse.dovy:20
  at main   parse.dovy:45
```

- The trace is recorded in every build mode, so dev and release builds print the same output. It costs nothing while no error happens: only the code that makes an `Err` and the branch of `?` that passes one on touch it.
- It belongs to the fiber, beside its failure state, so concurrent fibers never mix their traces. An error handled without being passed on is forgotten: the next `Err` made starts a new trace.
- An `Err` returned as a value (`return r`, `return other()`) adds no site: only `?` does. An `Err` made again from another (`mapErr`, a `match` that wraps it) starts a new trace where it is made.
- Sites in the prelude are left out, as in failure traces ([20.4](20-debugging.md#204-stack-traces)). A trace keeps its first 16 sites and counts the rest: `... 7 more`.

## 9.5 Error types

```kotlin dovy
trait Error {
    get message: String
    get cause: any Error? = null
    get isTransient: Bool = false      // worth retrying: a timeout, a dropped connection
    get kindName: String = ""          // the kind by name, for `@Retry(on = [...])`
}

enum ConfigError : Error {
    Missing(key: String)
    InvalidNumber(text: String)
    OutOfRange(value: Int)

    get message = match self {
        Missing(key)        -> "missing setting '$key'"
        InvalidNumber(text) -> "'$text' is not a number"
        OutOfRange(value)   -> "$value is out of range"
    }
}
```

- An error is any type that implements `Error`. Enums are the usual choice, since `match` can then handle each case.
- `any Error` holds any error; `any Error?` means `(any Error)?`, as for every `any` type. Where it came from is its error return trace, recorded the same way in every build mode ([above](#error-return-traces)); no stack trace is taken when an error is converted.
- `e.cause` chains errors. `r.context("...")` wraps an error with a message and keeps the original as the cause.
- `e is ConfigError` and `e as? ConfigError` recover the concrete type from an `any Error`.

### Several errors at once

Work run at once can end with more than one error. `Errors<E>` keeps them together: `errors` (in index order), `indexes` (the element or body each came from) and `total` (how many there were). It is an `Error`: its message says how many failed and gives the first (`"2 of 9 failed; the first, at 2: item 3: not found"`), its `cause` is the first error, and it is transient only when every error is. It is what `allOk()` and `raceOk` give ([11.3](11-concurrency.md#errors-from-work-run-at-once)), and the counterpart of Python's `ExceptionGroup` and Dart's `ParallelWaitError`, as a value: a `match` on `errors.errors` replaces `except*`.

## 9.6 Bugs: `fail`, `require`, `assert`

| Form | Use | Checked in |
|---|---|---|
| `fail("message")` | An impossible state was reached | All builds |
| `require(cond, "message")` | A caller broke the contract of this function | All builds |
| `check(cond, "message", field = "x")` | A validation rule in an `init` block: collected into `ValidationErrors` when the value is built through `checked` or a decoder, a failure like `require` otherwise ([chapter 24](24-conveniences.md#241-validation)) | All builds |
| `assert cond` | An internal invariant; the failure message shows the values involved | All builds |
| `debugAssert(cond)` | An expensive check | Dev builds |
| `todo()` | Not written yet; type `Never` | All builds |
| `unreachable()` | The compiler cannot see that this point is never reached | All builds |

A failure is not a return value. It:

1. unwinds the current fiber, running every pending `use` cleanup;
2. marks the fiber's task as failed, with the message and stack trace;
3. cancels the other tasks started by the same call, and fails the owning fiber at its next cancellation point, with any later sibling failure attached ([11.3](11-concurrency.md#113-structured-concurrency)).

In `main`, an unhandled failure prints `failure: ` with the message, then the stack trace ([20.4](20-debugging.md#204-stack-traces)), and exits with status 70. An `Err` returned from `main` is not a failure: it prints `error: ` with the error's message and its error return trace ([9.4](#error-return-traces)) and exits with status 1 ([3.9](03-bindings-and-functions.md#39-program-entry)). Failures that are always bugs include an index out of range, an integer overflow, a failed `as`, and division by zero.

A boundary that must survive a bug in the code it runs, such as a server handling one request, isolates it:

```kotlin dovy
match catchFailure({ handle(request) }) {
    Ok(response) -> send(response)
    Err(failure) -> send(Response.error(500))        // failure.message, failure.trace
}
```

`catchFailure` runs the block in the current fiber and turns a failure into an `Err`: the failure unwinds only the frames inside the block, running their cleanups. It is for boundaries, not for control flow.

**Stack overflow.** Calls nested until the stack of the fiber is full (a recursion that does not end) end the whole program: it prints `failure: stack overflow` with the 16 innermost calls and exits with status 70. Nothing can be unwound from a full stack, so `catchFailure` does not catch it, no cleanup runs and the other fibers end with the program. Recursion over data whose depth an input decides (a parser, a tree walk) therefore bounds its depth with `require`, or uses a list as its stack. On Linux and macOS the test is in the compiled code: every stack is 8 MB at a multiple of 8 MB, so the low bits of the frame pointer are the bytes left under a frame, and a function whose frame would leave fewer than 64 KB (kept for the runtime's own functions) reports the overflow instead of running; a frame of 4 KB or more counts itself in. The first thread's `fun main` runs on such a stack too, whatever the system's limit for the thread's own. On Windows the system's guard page finds the overflow.

**Status:** done on Linux and macOS (x86-64 and ARM64), in dev and release builds, on the first thread's stack and on fiber stacks. On Windows the system finds the overflow at the stack's guard pages, on the first thread and on fibers, and the program ends with the same message and status.

## 9.7 Deterministic cleanup

```kotlin dovy
trait Closeable {
    fun close()                        // release: cannot fail
}

trait Finish : Closeable {
    fun finish(): Result<Unit>         // complete the work: may fail
}

fun copy(from: Path, to: Path): Result<Unit> {
    use input = File.open(from)?
    use output = File.create(to)?
    output.write(input.readAll()?)?
    Ok(Unit)
}           // success: output is finished, then input closed. Any error: output is abandoned
```

- `use` binds a `Closeable` and calls `close()` when the block ends: on normal exit, on `return`, on `?`, on `break`, on a failure and on cancellation. One runtime is the exception: in a `freestanding` program a failure ends the program at once and runs no `close()` ([23.8](23-targets-and-execution.md#238-embedded-and-freestanding-programs)); every other exit closes as here.
- Several `use` bindings close in reverse order.
- Only a class can implement `Closeable`: a value is copied and has no last reference, so there is no one moment to close it.
- `close()` runs at most once per object, whichever of `use`, an explicit call or the last release reaches it first; later calls do nothing.
- If `close()` fails while a failure is already unwinding, the first failure goes on and the second is attached to it as suppressed, shown with it in the report. The remaining cleanups still run. The full destruction rules are in [10.12](10-memory.md#1012-owners-the-cycle-collector-and-destruction).
- A `Closeable` that is not bound with `use` is closed when its last reference goes away, which reference counting makes prompt. `use` guarantees the moment, and using the object afterwards is a compile error where the compiler can see it ([33.2](33-costs-states-compatibility.md#332-a-method-that-needs-a-live-object)) and a failure otherwise.

**Releasing cannot fail; completing can.** Closing a lock, a reader or a socket that is being read releases it and has nothing to report. Closing a file being written, a transaction or a compressed stream is different: it flushes, syncs or commits, and that can fail. A cleanup that hides that failure loses data silently, and a cleanup that raises it from a destructor loses the original error. Dovy separates the two:

- `Closeable.close()` releases and cannot fail.
- `Finish.finish()` completes the work and returns a `Result`. Writers, transactions and encoders implement `Finish`.
- `use` on a `Finish` calls `finish()` when the block ends normally: at its end, on `break` and `continue`, and on a `return` whose value is not an `Err`. If `finish()` fails, its error leaves the function as `?` would, and the bindings still pending are closed, not finished. So `use` of a `Finish` requires a function that returns `Result`; elsewhere, call `finish()` yourself and handle its result.
- When the block is left by an `Err` (through `?` or `return`), a failure or cancellation, `use` calls only `close()`, which abandons the work: a transaction rolls back, and a file from `File.create` is never put in place, because it is written beside its target and renamed over it only by `finish()`. A failed copy never leaves a half-written file.
- A `Finish` value released without `finish()` having been called is abandoned, never completed silently. A lint reports one that is not bound with `use` and not finished on every path.

**The life of a `Finish`.** Every `Finish` object is in one of six states, kept by the runtime in the object, and each call moves it as the table says. `close()` keeps its rule of at most once.

| State | `finish()` | `close()` | Reached by |
|---|---|---|---|
| `open` | runs it: `finishing`, then `finished` on `Ok` or `failed` on `Err` | abandons: `abandoned`, then `closed` | creation |
| `finishing` | another fiber: parks until the first call ends and returns its result; the same fiber (re-entry from inside `finish()`): a bug failure | waits for `finish()` to end, then closes | a `finish()` under way |
| `finished` | `Ok(Unit)`, doing nothing | releases: `closed` | `finish()` returned `Ok` |
| `failed` | returns the same error again, doing nothing | abandons what is left: `closed` | `finish()` returned `Err` |
| `abandoned` | `Err(Abandoned)` | does nothing | `close()` before any successful `finish()` |
| `closed` | `Ok(Unit)` if it had finished, else `Err(Abandoned)` | does nothing | `close()` |

- **Explicit and automatic.** An explicit `finish()` inside a `use` block that succeeded makes the automatic one at the end a no-op; then `close()` releases. So a `Finish` is finished at most once and closed exactly once, whoever asks.
- **Aliases.** Two `use` bindings of one object (`use a = w; use b = w`) are one object with one state: the inner block's end finishes it, the outer finds it `finished` or `closed` and does nothing more. A lint reports the second `use`.
- **Returning the resource.** `use` takes the object for the block: returning it, storing it, or passing it to a function that keeps it is a compile error (`use-escapes`). To hand a resource on, bind it with `let` and let the receiver `use` it.
- **Several resources are not a transaction.** Each `Finish` completes on its own, in reverse order of the bindings. If the second `finish()` fails after the first one committed, the first stays committed, the rest are abandoned, and the function returns the second error. Atomic completion across resources is the job of a transaction that spans them ([24.6](24-conveniences.md#246-databases)).
- **Which outcome wins.** When several things end a block at once, the function's result is decided in this order: (1) a bug failure or a cancellation goes on unwinding, and every `Err` met during cleanup is attached to it as suppressed; (2) otherwise an `Err` already being returned is kept, and a `finish()` is not even attempted (the resources are abandoned); (3) otherwise the first `finish()` that fails gives the result, and the value that would have been returned is released. `close()` cannot fail, so it never changes the outcome.
- **Cancellation during `finish()`.** A `finish()` that has started runs to its end: cancellation is checked before it starts and after it returns, never inside, so a commit is never torn in half by a cancel; its result then follows rule (1) or (3).

This replaces `finally`, try-with-resources, context managers and Go's `defer`.

## 9.8 Migration mapping for exceptions

| Source | Dovy |
|---|---|
| `throw new NotFound(id)` | `return Err(NotFound(id))` |
| `throws IOException` | `: Result<T, IoError>` |
| `try { ... } catch (E e) { ... }` | `match`, `orElse`, `.ok() ??` |
| Rethrow | `?` |
| `finally`, try-with-resources, `with` | `use` |
| `NullPointerException` | Cannot happen: `T` is never null |
| `IllegalArgumentException` | `require(...)` |
| `IllegalStateException`, `AssertionError` | `fail(...)`, `assert` |
| A catch-all at the top of a request handler | `catchFailure { ... }` |

Migrated code that depends on exception semantics uses the compatibility library first; see [chapter 16](16-migration.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
