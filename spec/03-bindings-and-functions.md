# 3. Bindings and functions

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 3.1 Local bindings

```kotlin dovy
let name = "Ada"                 // immutable
var count = 0                    // mutable
let ratio: f32 = 0.5             // explicit type
let (x, y) = point               // destructuring a value or a tuple
let Point(px, py) = point        // the same, naming the type
let _ = compute()                // discard the result on purpose
```

- `let` cannot be reassigned. `var` can.
- A `let` may be declared without a value and assigned later, if the compiler can prove it is assigned exactly once before every use:

```kotlin dovy
let label: String
if score > 90 { label = "A" } else { label = "B" }
```

- Such a `let` has a written type. Every read must follow an assignment on every path that reaches it, and no path may assign it twice: an assignment in a loop is allowed only when the loop is left (`break`, `return`) before its next turn, and a lambda or an `async` block cannot assign it, though it may read it once it is assigned. A path that leaves the scope without assigning it is fine. A `var` always has a starting value. Status: implemented (`run/deferred_let.dovy`).

- Destructuring assignment works on existing variables: `(a, b) = (b, a + b)`.
- A binding may shadow one from an outer scope. Declaring the same name twice in one scope is an error.
- An unused binding is a warning. Prefix the name with `_` to silence it.

## 3.2 Constants and top-level bindings

```kotlin dovy
const MAX_RETRIES = 3
const DEFAULT_TIMEOUT = 30s
const PRIMES = [2, 3, 5, 7, 11]

lazy let config = loadConfig()   // top-level: computed once, on first use
```

- `const` is evaluated by the compiler. Its initializer may call any function that can run at compile time ([chapter 13](13-annotations-and-comptime.md)).
- A top-level binding computed at run time is written `lazy let`. It is initialized on first use, exactly once, safely from any fiber. Its type must be shareable between fibers: a value type or a `shared class`. A plain top-level `let` is an error whose fix-it offers `const` or `lazy let`.
- The word is required because run-time global initialization is where hidden costs and hidden order live: the first request that touches `config` pays for loading it, and a failure in `loadConfig` surfaces wherever that first use happens to be. `lazy` puts that fact at the declaration, with the same meaning it has on a field ([4.1](04-type-members.md#body-fields)). A failure in the initializer fails the first use, and every later use fails with the same message; it is never retried.
- There is no top-level `var`. Global mutable state is a `shared class` instance or an `Atomic<T>` held in a top-level `lazy let`, so every access is synchronized by construction.
- Fibers that read a `lazy let` while another computes it wait for it. An initializer that reads its own binding, directly or through another `lazy let`, fails at run time naming it. Values still held when `main` returns are released then, so their `close()` runs. The most recent goes first; but while tasks of a `TaskScope` that a `lazy let` holds still run, the values whose type may hold a task go before all others, so that these tasks end before what they read is released (`run/lazy_scope_ends_first.dovy`). What a function value or an `any Trait` holds is not known there: a task that such a value keeps may read a `lazy let` already released, and computes it again.
- Status: `const` and `lazy let` are implemented. Two `lazy let`s whose values each need the other, through any functions, are a compile error, as two locks taken in both orders are (11.6, `errors/lazy_order.dovy`); one that is read while it is computed fails at run time.

## 3.3 Functions

```kotlin dovy
fun area(width: f64, height: f64): f64 {
    return width * height
}

fun area(width: f64, height: f64) = width * height       // expression body

fun log(message: String) {                               // returns Unit
    print("[log] $message")
}
```

- The last expression of a block is its value, so `return` is needed only to leave early.
- Parameters are immutable inside the function.
- Parameter types are always written. The return type may be omitted only with an expression body, and never on a `pub` or recursive function ([2.17](02-types.md#217-type-inference)); a block body without one returns `Unit`.
- Functions may be declared at the top level, inside types, and inside other functions.
- Recursion is allowed. Tail calls are optimized in release builds but not guaranteed.

## 3.4 Parameters and arguments

### How arguments are passed *(Locked)*

What a function receives depends only on the parameter's type and on `inout`, never on size, and never on what the compiler can prove:

| Parameter | The function receives | Can the function change the caller's data? | Call site |
|---|---|---|---|
| A value type (primitives, `value`, `enum`, tuples, strings, collections) | Its own copy | No. Changes stay inside the function | `f(x)` |
| A class | The reference: the same object as the caller's | Yes, through the object's `var` fields, as every holder of the reference can | `f(obj)` |
| `inout` of any type | The caller's variable itself | Yes. Every change is visible to the caller | `f(&x)` |

```kotlin dovy
value Point(x: Int, y: Int)
class Counter(pub var n: Int)

fun moveAway(p: Point): Point {
    var q = p                  // q is a copy; p itself is not a `var`
    q.x += 10
    return q
}

fun bump(c: Counter) { c.n += 1 }

fun reset(p: inout Point) { p = Point(0, 0) }

fun main() {
    var origin = Point(1, 2)
    let moved = moveAway(origin)   // origin is still (1, 2)
    let counter = Counter(0)
    bump(counter)                  // counter.n is 1: the object is shared
    reset(&origin)                 // origin is (0, 0): `&` says so at the call
    print("${moved.x} ${counter.n} ${origin.x}")   // 11 1 0
}
```

- **A value argument is always a copy, as far as any program can observe.** A value parameter is immutable inside the function, like a `let`. The compiler may avoid the physical copy, by passing a pointer to the caller's storage or by sharing a copy-on-write buffer ([10.3](10-memory.md#103-copies)), but only when no program can tell the difference: it passes a pointer only when the caller's storage cannot change for the duration of the call. When it could change, for example when the argument is a `var` field of a class the function can reach, or memory another fiber can write, the compiler copies. There is no case where a value argument behaves like a reference.
- **A class argument is never copied.** Sharing is the meaning of a class ([2.5](02-types.md#25-classes-locked)); the type, not the call, tells the reader that the object may change.
- **`inout` is the only way to change the caller's variable**, and it is always visible at the call site through `&`.
- **Assigning to a value parameter is a compile error**, as for any `let`: `fun modify(p: Point) { p.x = 100 }` is rejected; copy it into a `var`, or make the parameter `inout`.
- These rules define the meaning of a call. Inlining, escape analysis, moves and copy elision may change how a call is carried out, never what it does, and the conformance suite tests every row of the table with and without optimizations.

### Default and named arguments

```kotlin dovy
fun connect(host: String, port: Int = 5432, timeout: Duration = 5s, tls: Bool = true): Connection

connect("db")
connect("db", 6432)
connect("db", timeout = 2s)
connect(host = "db", tls = false)
```

- Any parameter may be passed by name.
- Positional arguments come first. After the first named argument, the rest are named.
- A default value is an expression evaluated at each call. It may refer to earlier parameters.
- Status: implemented. A default that names an earlier parameter gets the values of the earlier arguments, each computed once and in order before it (`run/default_earlier.dovy`), in both compilers. A default does not yet read the fields of `self`.

This replaces builders and most overloads.

### Variable arguments

```kotlin dovy
fun sum(numbers: Int...): Int = numbers.sum()

sum(1, 2, 3)
sum(...list)            // spread a list
```

The last parameter may be variadic. Inside the function it is a `List<T>`.

- With no arguments it is the empty list. A variadic parameter has no default value and cannot be `inout`.
- `...list` spreads a list among the arguments, alone or mixed with single values: `sum(1, ...rest, 9)`. Passed by name, it takes the list itself: `sum(numbers = list)`.
- Status: implemented.

### `inout` parameters

```kotlin dovy
fun normalize(p: inout Point) {
    let len = p.length
    p.x /= len
    p.y /= len
}

var v = Point(3, 4)
normalize(&v)
```

An `inout` parameter lets a function mutate the caller's value. The call site marks it with `&`, so mutation is always visible where it happens. The argument must be a `var`, a `var` field reached through one, an element of a collection held in one, or a `var` field of a class.

**Exclusive access.** For the whole duration of the call, the `inout` argument is reachable only through the parameter. Nothing else may read or write the same storage until the call returns:

- The same storage cannot be passed to two `inout` parameters of one call, and cannot be passed both `inout` and as another argument of that call that is evaluated later: `swap(&a, &a)` and `swap(&list[i], &list[j])` with possibly equal indices are rejected. `list.swap(i, j)` is the method for the second.
- While the call runs, a closure the function can call cannot reach the variable, and no other fiber can: an `async` block cannot capture a `var` (3.7).
- The compiler proves these rules for local variables and their fields and elements. When the storage is a `var` field of a class, which other references to the object could reach during the call, it cannot always prove them, so the access is checked at run time: a second access to the same field of the same object while the `inout` is active fails. Release builds remove the check wherever the compiler proves that no other path exists.

**Status:** a `var` and its value fields are passed by pointer. An element of a collection (`&xs[i]`, `&ps[i].x` on a value element) and a `var` field of a class (`&account.balance`) are copied into a temporary that is passed, then stored back when the call returns, with the index computed once; two elements of one collection in one call are refused, and `list.swap(i, j)` exchanges them (`run/inout_places.dovy`, `errors/inout_places.dovy`). Not yet: the run-time check of a second access to a class field while it is passed `inout`, in both compilers.

This is what lets the compiler pass an `inout` argument as a plain pointer, keep it in a register and reorder its loads and stores, and it is why an `inout` parameter can never observe a change it did not make.

### Lazy parameters

```kotlin dovy
fun debug(message: lazy String) {
    if level <= Debug then write(message)
}

debug("state: ${expensiveDump()}")     // expensiveDump runs only if debug logging is on
```

A `lazy` parameter receives its argument unevaluated. The argument is evaluated the first time the parameter is read, and at most once. The call site looks like any other call. This is how `require`, `assert` messages, `??`-like helpers and the logging functions avoid work that is not needed. A `lazy` parameter cannot be `inout` or variadic.

This is the one place where a call does not show how an argument is treated, while `inout` shows itself with `&`. The difference is deliberate. An `inout` argument lets the callee change the caller's variable, so the caller must see it. A `lazy` argument can only run later, once, or not at all, and what it does is still written at the call: the declaration says `lazy`, and the editor and the generated documentation show it. The wording of principle 3 was narrowed to this case ([decision of 2026-12-27](decisions.md)).

- The argument may be passed on to another `lazy` parameter, which stays unevaluated, and a lambda may keep the parameter and read it later. A `lazy` parameter has no default value.
- Status: implemented. The call allocates the argument's closure and its cache; removing that allocation when the callee does not let the parameter escape is a later optimization.

### Function-typed parameters and trailing lambdas

```kotlin dovy
fun retry<T>(times: Int, delay: Duration = 1s, action: () -> T): T

let page = retry(3) { fetch(url) }
```

When the last parameter is a function, the lambda may be written after the parentheses. If it is the only argument, the parentheses may be omitted: `users.filter { it.active }`.

## 3.5 Overloading

Two functions in the same scope cannot share a name ([Q13](decisions.md#q13)). Default and named arguments, generics and traits cover the uses of overloading, and one name always means one function, which keeps type inference fast and error messages short.

The same method name on different types, and the same extension function name on different receiver types, are not overloads and are allowed.

## 3.6 Lambdas

```kotlin dovy
let double = { x: Int -> x * 2 }
let add: (Int, Int) -> Int = { a, b -> a + b }

users.filter { it.active }                       // `it` is the single implicit parameter
users.sortedBy { u -> u.name }
orders.fold(0) { total, o -> total + o.price }
```

- A lambda is `{ parameters -> body }`. Parameter types are inferred when the expected type is known.
- A lambda with one parameter may omit it and use `it`.
- `{ ... }` without `->` is a lambda where a function type is expected: an argument, a trailing lambda, a typed binding (a variable, a field, a constant), the default of a parameter, a `return`. Anywhere else it is a block, evaluated on the spot ([7.1](07-expressions.md#71-everything-useful-is-an-expression)). `{ -> body }` is a lambda without parameters anywhere: `let tick = { -> count += 1 }`.
- A parameter may be a pattern: `map.forEach { (key, value) -> ... }`, `points.map { Point(x, y) -> x + y }`. The pattern must always match, as in a `let` (3.1), and its type comes from the function type expected there. Status: implemented (`run/function_values.dovy`).
- A top-level function is a value where its name is used without a call: `xs.map(twice)`, `let f = add`. It is the lambda that calls it, `{ a, b -> add(a, b) }`, of the function's type. A generic function, or one with an `inout`, lazy or variadic parameter, is used through a lambda that says how to call it; using it as a value is a compile error that shows the lambda. Status: implemented. `print` and the conversions (`f64`, `Int`, `Char`, ...) are values too, where the context gives the parameter's type: `names.forEach(print)`, `counts.map(f64)`. `require`, `fail` and `waitUntil` are used only in calls. Status: implemented (`run/function_values.dovy`).
- The value of a lambda is its last expression.
- `return` inside a lambda returns from the lambda, not from the enclosing function.
- In the head of `if`, `while`, `for` and `match`, a trailing lambda must be inside the parentheses, so the parser can tell it from the body.

## 3.7 Closures

A lambda or local function may use bindings from the enclosing scope.

```kotlin dovy
fun report(prices: List<Int>, tax: Int) {
    fun withTax(p: Int): Int = p + p * tax / 100
    fun line(label: String, p: Int) {
        print("$label: ${withTax(p)}")
    }
    line("first", prices[0])
    print(prices.map(withTax))
}
```

- A local function is declared with `fun` inside a body. It is a `let` of a lambda with the written parameter and return types: it is in scope from the next statement to the end of the block, it captures like a lambda, and its name alone is its function value. Without a return type, a block body returns `Unit` and an `= expr` body has the type of the expression, as at the top level (3.3).
- A local function's parameters are plain and typed: no default value, `inout`, lazy or variadic parameter, and no type parameters, receiver, modifiers or annotations. Each is a compile error that says to declare the function at the top level.
- A local function cannot call itself, since a closure that holds itself would keep itself alive: a recursive helper is declared at the top level of the file. Status: implemented (`run/local_functions.dovy`).

- A captured `let` is captured by value: a copy for value types, the reference for classes.
- A captured `var` is shared with the enclosing scope, so a `forEach { sum += it.price }` can add to a `var sum` declared before it ([Q18](decisions.md#q18)). The compiler places the variable on the heap only if the closure outlives the scope.
- An `async` block cannot capture a `var`. This would be a data race, and the compiler rejects it. Copy it into a `let` first.
- A closure that captures a non-shared class instance cannot be sent to another fiber.

## 3.8 Extension functions

```kotlin dovy
fun String.shout() = upper() + "!"
fun List<T>.second<T>(): T? = self?[1]

"hello".shout()
```

- Type parameters follow the function's name, as on every generic function, and may be used in the receiver type before it: `fun List<T>.second<T>()`.
- An extension function adds a method to an existing type without modifying it. Inside, `self` is the receiver and its visible members are in scope.
- It is resolved statically from the declared type of the receiver. It cannot be overridden and it cannot access private members.
- A member of the type always wins over an extension of the same name, so declaring an extension on a type that already has a member of that name is an error, not dead code.
- An extension is visible where it is imported, like any other function. Without `pub` or `internal` it is visible in its own file only.
- A trait is not a receiver type. An extension for every type that implements a trait takes a bounded receiver: `fun T.report<T: Shape>() = "$name: ${area()}"`.
- When several extensions of one name apply, the most specific receiver wins: `Int` over `T`, `String` over `String?`. A tie is an error at the call that names both. A non-null receiver is accepted by an extension on `T?`.

Extension properties use the same form: `get String.isBlank = trim().isEmpty`.

Two extensions on every type are in the prelude:

```kotlin dovy
let user = repo.find(id)?.also { log.info("loaded ${it.name}") }   // runs the block, returns the receiver
let label = user?.run { "${it.name} <${it.email}>" } ?? "guest"     // returns the block's result
```

## 3.9 Program entry

```kotlin dovy
fun main() {
    print("Hello")
}

fun main(args: List<String>): Result<Unit> {
    let path = args?[0] ?? return Err(UsageError("missing file"))
    process(path)?
    Ok(Unit)
}
```

A program starts at `fun main` in `src/main.dovy`. It may take the command-line arguments and may return `Result<Unit>` or `Int`. An `Err` prints the error, with its causes for an `Error`, and its error return trace ([9.4](09-errors.md#error-return-traces)) and exits with status 1.

- The arguments are a `List<String>` without the program's name. An `Int` result is the exit status. An `Err` prints `error: ` and the error's `message` on the standard error; an error of a built-in type, such as `Result<Unit, String>`, is printed as its text (`run/main_result_string.dovy`).
- `main` writes its result type when it returns a value, since that value becomes the exit status: `fun main() = 3` is an error.
- `Unit` is also the name of the one value of the type `Unit`, as `()` is: `Ok(Unit)`.
- Status: implemented.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
