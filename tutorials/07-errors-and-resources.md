# Errors and resources

**Level 7 · Intermediate.** Errors you expect, as values; bugs, as failures; and resources that close themselves.

Dovy separates two kinds of trouble. An **error** is something that can happen in a correct program: a file that is missing, text that is not a number. It is a value of type `Result`, which the caller must look at. A **failure** is a bug: an index out of range, a broken assumption. It stops the program with a stack trace, unless the code around it catches it on purpose.

## Errors as values

```kotlin dovy
enum ParseError : Error {
    Empty
    NotANumber(text: String)
    TooLarge(value: Int)

    pub get message: String = match self {
        Empty -> "the input is empty"
        NotANumber(t) -> "'$t' is not a number"
        TooLarge(v) -> "$v is more than 100"
    }
}

fun parsePercent(text: String): Result<Int, ParseError> {
    if text.byteCount == 0 {
        return Err(ParseError.Empty)
    }
    let n = text.toInt() ?? return Err(ParseError.NotANumber(text))
    if n > 100 {
        return Err(ParseError.TooLarge(n))
    }
    return Ok(n)
}

fun average(texts: List<String>): Result<Int, ParseError> {
    var total = 0
    for t in texts {
        total += parsePercent(t)?
    }
    return Ok(total / texts.count)
}

fun main() {
    for input in ["42", "", "abc", "250"] {
        match parsePercent(input) {
            Ok(n) -> print("ok: $n%")
            Err(e) -> print("error: ${e.message}")
        }
    }
    print(average(["10", "20", "60"]))
    print(average(["10", "oops"]))
    let fallback = parsePercent("x").ok() ?? 0
    print(fallback)
}
```

```text
ok: 42%
error: the input is empty
error: 'abc' is not a number
error: 250 is more than 100
Ok(30)
Err(NotANumber(text=oops))
0
```

- `Result<Int, ParseError>` is either `Ok(value)` or `Err(error)`. An error type implements the trait `Error`, which asks for a `message`.
- `?` after a `Result` gives its value, or returns its error from the current function at once. `average` stays as short as if nothing could go wrong, and every error still reaches the caller.
- `?? return Err(...)` leaves a function early when a value is `null`.
- `.ok()` turns a `Result` into a nullable value, dropping the error on purpose: `parsePercent("x").ok() ?? 0`.
- A `match` on a `Result` handles both cases explicitly.

There are no exceptions: a function that can fail says so in its type, and the compiler makes sure every error is handled or passed on.

When `main` itself returns `Result<Unit>` and ends with an `Err`, the program prints the error and the way it came, from where the `Err` was made through each `?` that passed it on, then exits with status 1:

```text
error: 'oops' is not a number
  at parsePercent  main.dovy:20
  at average       main.dovy:30
  at main          main.dovy:45
```

This error return trace is the same in dev and release builds, and a failing `test` prints it too.

## Failures and resources

```kotlin dovy
class Connection(pub let name: String) : Closeable {
    pub fun send(text: String) {
        print("[$name] $text")
    }

    fun close() {
        print("[$name] closed")
    }
}

fun checkedDivide(a: Int, b: Int): Int {
    if b == 0 {
        fail("division by zero: $a / $b")
    }
    return a / b
}

fun main() {
    use conn = Connection("db")
    conn.send("hello")
    print(checkedDivide(10, 2))
    let caught = catchFailure { checkedDivide(1, 0) }
    match caught {
        Ok(v) -> print("got $v")
        Err(f) -> print("caught a failure: ${f.message}")
    }
    print("still running")
}
```

```text
[db] hello
5
caught a failure: division by zero: 1 / 0
still running
[db] closed
```

- `fail(message)` stops the program: use it for situations that mean a bug. Index errors, overflows and divisions by zero fail the same way.
- `catchFailure { ... }` runs a block and gives its failure as a `Result`, for the places that must survive a bug, such as a server handling one request.
- `use conn = ...` closes `conn` when the enclosing block ends, however it ends: by returning, with an error, or with a failure. Any type that implements `Closeable` works with `use`.

Previous: [Traits and generics](06-traits-and-generics.md) · Next: [Closures and pipelines](08-closures-and-pipelines.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
