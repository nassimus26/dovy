# 9. Short versions

## Intro

A value that may be absent is a `T?`, an operation that may fail returns a `Result`, and a bug stops the task. There are no exceptions.

## Handling a result

A `Result` holds a value or an error. You choose what to do with the error; it is never lost in silence.

{table}

## 9.4

`?` after an expression leaves the function early when the value is missing or the operation failed.

{example}

- In a function that returns a `Result`, `?` passes the `Err` on.
- In a function that returns a `T?`, `?` passes the null on.
- To go from one to the other, say it: `r.ok()?`, or `a ?? return Err(...)`.

## Error return traces

When `main` or a test ends with an error, Dovy prints the way the error came, one line for each `?` it went through:

{example}

It works in release builds too, and costs nothing as long as no error happens.

## 9.5

An error is any type that implements `Error`, most often an enum:

{example}

`any Error` holds any of them. Add a message on the way with `r.context("...")`, and read the first cause with `e.cause`.

## 9.7

{example}

- `use` closes a file, a socket or a transaction at the end of the block, whatever happens: `return`, `?`, a failure or a cancellation.
- Several `use` close in reverse order.
- `close()` runs once at most, even if you also call it yourself.
