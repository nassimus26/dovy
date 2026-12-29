# 8. Control flow and pattern matching

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 8.1 `if`

```kotlin dovy
if user.isAdmin {
    audit(user)
} else if user.isGuest {
    limit(user)
} else {
    serve(user)
}

let label = if score > 90 then "A" else "B"      // one-line form
if name == null then return
```

- The condition is a `Bool`. There are no parentheses around it.
- The body is a block, or `then` followed by a single expression ([Q1](decisions.md#q1)).
- Used as an expression, `if` needs an `else`.
- Its type joins the types of the two branches. An empty `[]` or `[:]` in one branch takes the type of the other, so `if done then [] else pending` needs no written type (`run/empty_branch_literals.dovy`).

A condition may test and destructure with `is`. The bindings are in scope in the body:

```kotlin dovy
if response is Ok(body) {
    print(body)
}

if shape is Circle and shape.radius > 10 {       // shape is narrowed to Circle
    warn("large circle")
}
```

## 8.2 `match`

```kotlin dovy
let description = match shape {
    Circle(r) if r > 100 -> "huge circle"
    Circle(r)            -> "circle of radius $r"
    Rect(w, h)           -> "rectangle $w by $h"
    Empty                -> "nothing"
}
```

- Arms are tried top to bottom. The first that matches is taken.
- An arm is `pattern -> expression` or `pattern -> { block }`.
- `match` must be exhaustive. The compiler checks enums, `Bool`, nullable types and tuples of them completely. For other types an `else ->` arm is required.
- An arm that can never match is an error. It is almost always a typo or an arm placed after a broader one.
- Adding a variant to an enum makes every non-exhaustive `match` on it a compile error, which is how the compiler finds the code to update.

### `match` without a subject

```kotlin dovy
let fee = match {
    total > 1000      -> 0
    customer.isMember -> 5
    else              -> 10
}
```

Each arm is a `Bool` condition, tried top to bottom. An `else` arm is required. This replaces chains of `else if` that compute a value.

### Patterns

```kotlin dovy
match value {
    0                       -> "zero"                      // literal
    1..9                    -> "one digit"                 // range
    "GET" | "HEAD"          -> "read"                      // alternatives
    null                    -> "nothing"                   // null
    n if n < 0              -> "negative"                  // binding with a guard
    Circle(r)               -> "circle"                    // enum variant, by position
    Rect(height = h)        -> "rect of height $h"         // by field name; other fields ignored
    Point(0, y)             -> "on the y axis"             // value destructuring
    (x, _)                  -> "pair starting with $x"     // tuple, with a wildcard
    []                      -> "empty list"                // list patterns
    [only]                  -> "one element"
    [first, ...rest]        -> "starts with $first"
    is Admin                -> "an admin"                  // type test; narrows the subject
    u is User               -> "user ${u.name}"            // type test with a binding
    else                    -> "something else"
}
```

- **Case decides, never scope.** A name that starts with a lowercase letter or `_` always binds a new variable. A name that starts with an uppercase letter is never a binding: it must resolve to an enum variant, a `const` or a type, and is a compile error otherwise. So a misspelt variant, `Circel`, is an error rather than a catch-all that silently swallows every case, and adding or removing an import can never turn a comparison into a binding. To compare against a value held in a lowercase binding, use a guard: `n if n == limit`.
- A range pattern may be open at either end, and a bound is a literal or the name of a `const`: `..<0`, `1..`, `0..<LIMIT`. Ranges count toward exhaustiveness: `..<0`, `0` and `1..` cover every `Int`. Status: implemented, open ends and `const` bounds included, and ranges count toward exhaustiveness and unreachable arms.
- A `const` used as a pattern or a bound is matched by its value, which the compiler computes at compile time (13.4), so `match n { LIMIT -> ... }` behaves like `match n { 10 -> ... }`. Its value must be a number, character, `Bool` or string of the type matched; a constant of any other type is a compile error that suggests a guard (`p if p == ORIGIN`). An arm repeating a constant's value, written either way, is reported as never matching. Status: implemented.
- A named class pattern such as `Node(v, rest)` works without `@Data`. The tuple pattern `(v, rest)` on a class requires `@Data` (2.7). A named pattern uses the fields the constructor’s header declares, in their order or by name: `User(name, 36)`, `Node(v, rest)`, `Pair(first = 1)`. A field the code here cannot see is a compile error unless the pattern is `_`. A subclass instance matches its superclass's pattern. The pattern reads the fields where they are; the object is not copied. Status: implemented (`run/class_patterns.dovy`).
- Patterns nest: `Ok(Point(x, 0))`, `[Circle(r), ...rest]`.
- Status: literal, range, binding, variant, value, class, tuple, `null` and type-test (`is T`, `u is T`) and list patterns (`[]`, `[x]`, `[first, ...rest]`, `[..., last]`, `[a, ...middle, z]`) are implemented. List patterns count toward exhaustiveness by length, so `[]` and `[head, ...tail]` cover every list. A `...rest` binding may be read in the arm's guard, and bound in every alternative of `|` when each leaves out as many elements before and after it: `["a", ...rest] | ["b", ...rest]`.
- All alternatives in `a | b` must bind the same names with the same types.
- A guard `if cond` may use the names the pattern binds.
- The value of a `match` joins the types of its arms. An arm that is an empty `[]` or `[:]` takes the type of the other arms, so `match n { 0 -> [], _ -> [n, n] }` needs no written type (`run/empty_branch_literals.dovy`).

A path may name a type of another package, or one declared inside another type: `e is sql.DbError`, the arm `ports.Port ->`, `geo.Point(x, y) ->`.

Patterns are also used in `let`, in `for` and after `is`:

```kotlin dovy
let (q, r) = divmod(a, b)
for (key, value) in map { ... }
if event is KeyPress(key = Enter) { submit() }
```

## 8.3 Loops

```kotlin dovy
for user in users { ... }
for i in 0..<count { ... }
for (i, user) in users.indexed() { ... }
for (key, value) in map { ... }
for line in file.lines()? { ... }        // an I/O error leaves the function

while queue.isNotEmpty {
    process(queue.removeFirst())
}

while true {
    let line = readLine() ?? break
    handle(line)
}
```

- `for` works on anything that implements `Iterable<T>`.
- `while true` is the infinite loop. There is no `do ... while` and no C-style `for (;;)`.
- Loops are statements. To build a value from a loop, use the collection methods: `map`, `filter`, `fold`, `sumOf` and the rest.
- A loop body that waits (a request, a query) runs its iterations one after the other, and `?` in it leaves at the first error, as in any other code: functions are not marked `async` ([11.2](11-concurrency.md#112-async-and-await)), so there is no "await in a loop" to get wrong. To run iterations at once, use `parMap`, `tryParMap` or `parEach` instead of `for`; how their errors end the loop is in [11.3](11-concurrency.md#errors-from-work-run-at-once).

```kotlin dovy
for id in ids {
    let page = fetch(id)?                     // one at a time; the first error leaves
    save(page)
}
let pages = ids.tryParMap(limit = 8) { fetch(it) }?   // 8 at a time; the first error cancels the rest
```

### `break`, `continue` and labels

```kotlin dovy
search: for row in grid {
    for cell in row {
        if cell.isTarget {
            found = cell
            break search
        }
        if cell.isBlocked then continue search
    }
}
```

`break` and `continue` apply to the innermost loop, or to the loop whose label they name. A label is written before `for` or `while` (`search: for ...`); a loop inside a loop with a label cannot reuse it, and naming a label no loop around the `break` or `continue` has is a compile error that lists the labels in reach. A label does not reach into a lambda: inside one, `break` and `continue` are about the lambda's own loops. Status: implemented (`run/labelled_loops.dovy`, `errors/labelled_loops.dovy`), compile-time code included.

## 8.4 `return`

`return` leaves the enclosing function, or the enclosing lambda if there is one. `return` with no value returns `Unit`. `return`, `break`, `continue` and `fail(...)` are expressions of type `Never`, so they may appear on the right of `??`, in an `if ... then` and in a `match` arm.

## 8.5 Scoped cleanup with `use`

```kotlin dovy
use file = File.open(path)?
use lock = mutex.lock()
```

`use` binds a `Closeable` and closes it when the enclosing block ends, on every path. Several `use` bindings close in reverse order. See [chapter 9](09-errors.md#97-deterministic-cleanup).

## 8.6 Sequences and `yield`

```kotlin dovy
fun fibonacci(): Seq<Int> = seq {
    var (a, b) = (0, 1)
    while true {
        yield(a)
        (a, b) = (b, a + b)
    }
}

fibonacci().take(10).toList()
```

`seq { ... }` builds a lazy `Seq<T>`, or a `Seq<T, E>` when it uses `?` on a `Result` ([28.6](28-collections-and-streams.md#286-sequences-lazy-pull-based-streams)). Each `yield(x)` produces one element and suspends until the next is requested. The compiler turns the block into a state machine, so a sequence costs no fiber and no allocation per element.

A `seq` block may call functions that park, such as reading a socket or querying a database. The consumer's fiber parks with it, so a paged API or a stream of rows is an ordinary `Seq` read with `for`, with no separate asynchronous stream type:

```kotlin dovy
fun allCustomers(api: CrmApi) = seq {
    var page = api.customers(page = 1)?
    while true {
        for c in page.items { yield(c) }
        page = api.customers(page = page.next ?? break)?
    }
}
```

**Status:** `seq { ... }` blocks are in: the block's elements have the type of the expected `Seq<T>`, written where it is used (`fun f(): Seq<Int> = seq { ... }`, `let s: Seq<Int> = seq { ... }`); `yield(x)` sends `x` to the consumer and parks until the next element is asked for; under an expected `Seq<T, E>` the block's value is a `Result<Unit, E>` (a block that ends without a value ends with `Ok(())`), and an `Err`, by `?` or returned, ends the sequence. Without a written type, as in `allCustomers` above, the elements have the type all the yielded values fit, and the error the type of the errors its `?`s return (`Never` without one); a block that yields nothing needs its type written. The block runs as a producer task that parks between elements, not yet as a state machine, so it captures what an `async` block may capture: no `var` of the enclosing function, and only values safe to share (`run/seq.dovy`, `errors/seq_blocks.dovy`). (`run/seq_inferred.dovy`).

Collection pipelines are eager by default, and release builds fuse them into one loop. `list.lazy()` gives a `Seq` whose `map` and `filter` run element by element. Concurrent stages, push-based streams, parallel pipelines and I/O streams are in [chapter 28](28-collections-and-streams.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
