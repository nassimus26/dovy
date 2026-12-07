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
enum Result<T, E = Error> {
    Ok(value: T)
    Err(error: E)
}
```

`Result<T>` is short for `Result<T, Error>`, where `Error` accepts any error type. Application code usually uses the short form; libraries name their error type.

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

let port = parsePort(input) ?? 8080                 // default on failure
let port = parsePort(input)?                        // pass the failure to my caller
let port = parsePort(input) ?? fail("bad config")   // treat failure as a bug
```

| Method | Gives |
|---|---|
| `r.ok()` | `T?`, dropping the error |
| `r.err()` | `E?` |
| `r.map { ... }` / `r.mapErr { ... }` | A result with the value or the error transformed |
| `r.orElse { e -> ... }` | The value, or the result of the lambda |
| `r.context("reading config")` | The same result, with a message added to the error |

An unused `Result` is a compile error. Assign it to `_` to ignore it on purpose.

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

- The error is converted with `From`: if `F` implements `From<E>`, or `F` is `Error`, the conversion is automatic.
- `?` on a `Result` inside a function returning `T?` is rejected, because it would discard the error silently. Write `r.ok()?`.
- `?` on a `T?` inside a function returning `Result` is rejected. Write `a ?? return Err(...)`, which says what the error is.

## 9.5 Error types

```kotlin dovy
trait Error {
    get message: String
    get cause: Error? = null
    get isTransient: Bool = false      // worth retrying: a timeout, a dropped connection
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
- `Error`, used as a type, holds any error. In dev builds it records a stack trace at the point where the concrete error was converted.
- `e.cause` chains errors. `r.context("...")` wraps an error with a message and keeps the original as the cause.
- `e is ConfigError` and `e as? ConfigError` recover the concrete type from an `Error`.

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
3. cancels the sibling tasks in the same scope, and fails the parent when it awaits the task.

In `main`, an unhandled failure prints the message and the stack trace and exits with a non-zero status. Failures that are always bugs include an index out of range, an integer overflow, a failed `as`, and division by zero.

A boundary that must survive a bug in the code it runs, such as a server handling one request, isolates it:

```kotlin dovy
match catchFailure({ handle(request) }) {
    Ok(response) -> send(response)
    Err(failure) -> send(Response.error(500))        // failure.message, failure.trace
}
```

`catchFailure` runs the block as a child task and turns a failure into an `Err`. It is for boundaries, not for control flow.

## 9.7 Deterministic cleanup

```kotlin dovy
trait Closeable {
    fun close()
}

fun copy(from: Path, to: Path): Result<Unit> {
    use input = File.open(from)?
    use output = File.create(to)?
    output.write(input.readAll()?)?
    Ok(Unit)
}                              // output is closed, then input, on every path
```

- `use` binds a `Closeable` and calls `close()` when the block ends: on normal exit, on `return`, on `?`, on `break`, on a failure and on cancellation.
- Several `use` bindings close in reverse order.
- A `Closeable` that is not bound with `use` is closed when its last reference goes away, which reference counting makes prompt. `use` guarantees the moment, and using the object afterwards is a compile error where the compiler can see it and a failure otherwise.

This replaces `finally`, try-with-resources, context managers and Go's `defer`.

## 9.8 Migration mapping for exceptions

| Source | Dovy |
|---|---|
| `throw new NotFound(id)` | `return Err(NotFound(id))` |
| `throws IOException` | `: Result<T, IoError>` |
| `try { ... } catch (E e) { ... }` | `match`, `??`, `orElse` |
| Rethrow | `?` |
| `finally`, try-with-resources, `with` | `use` |
| `NullPointerException` | Cannot happen: `T` is never null |
| `IllegalArgumentException` | `require(...)` |
| `IllegalStateException`, `AssertionError` | `fail(...)`, `assert` |
| A catch-all at the top of a request handler | `catchFailure { ... }` |

Migrated code that depends on exception semantics uses the compatibility library first; see [chapter 16](16-migration.md).
