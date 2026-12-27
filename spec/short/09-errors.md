# 9. Short versions

## Intro

A value that may be absent is a `T?`, an operation that may fail returns a `Result`, and a bug stops the task. There are no exceptions.

## Handling a result

A `Result` holds a value or an error. You choose what to do with the error; it is never lost in silence.

{table}

```kotlin dovy
enum AgeError : Error {
    NotANumber

    get message = "not a number"
}

fun age(text: String): Result<Int, AgeError> {
    let n = text.toInt() ?? return Err(NotANumber)
    Ok(n)
}

fun main() {
    match age("36") {
        Ok(n)  -> print("age $n")
        Err(e) -> print(e.message)
    }
    print(age("abc").ok() ?? 18)      // a value to use instead
}
```

```text
age 36
18
```

## 9.4

`?` after an expression leaves the function early when the value is missing or the operation failed.

```kotlin dovy
enum InputError : Error {
    NotANumber(text: String)

    get message = match self { NotANumber(text) -> "not a number: $text" }
}

fun number(text: String): Result<Int, InputError> {
    let n = text.toInt() ?? return Err(NotANumber(text))
    Ok(n)
}

fun add(a: String, b: String): Result<Int, InputError> {
    Ok(number(a)? + number(b)?)       // each `?` leaves here on an error
}

fun main() {
    print(add("2", "3"))
    print(add("2", "x"))
}
```

```text
Ok(5)
Err(NotANumber(text=x))
```

- In a function that returns a `Result`, `?` passes the `Err` on.
- In a function that returns a `T?`, `?` passes the null on.
- To go from one to the other, say it: `r.ok()?`, or `a ?? return Err(...)`.

## Error return traces

When `main` or a test ends with an error, Dovy prints the way the error came, one line for each `?` it went through:

{example}

It works in release builds too, and costs nothing as long as no error happens.

## 9.5

An error is any type that implements `Error`, most often an enum:

```kotlin dovy
enum ConfigError : Error {
    Missing(key: String)
    TooBig(key: String, max: Int)

    get message = match self {
        Missing(key)     -> "missing setting: $key"
        TooBig(key, max) -> "$key must be at most $max"
    }
}

fun main() {
    let errors: List<any Error> = [ConfigError.Missing("port"), ConfigError.TooBig("workers", 64)]
    for e in errors { print(e.message) }
}
```

```text
missing setting: port
workers must be at most 64
```

`any Error` holds any of them. Add a message on the way with `r.context("...")`, and read the first cause with `e.cause`.

## 9.7

```kotlin dovy
class Door(name: String) : Closeable {
    pub fun enter() { print("in $name") }
    fun close() { print("$name closed") }
}

fun visit() {
    use front = Door("front")
    use back = Door("back")
    front.enter()
}                              // both close here, the last one first

fun main() {
    visit()
    print("done")
}
```

```text
in front
back closed
front closed
done
```

- `use` closes a file, a socket or a transaction at the end of the block, whatever happens: `return`, `?`, a failure or a cancellation.
- Several `use` close in reverse order.
- `close()` runs once at most, even if you also call it yourself.
