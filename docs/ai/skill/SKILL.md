---
name: dovy
description: Write, read and fix code in the Dovy programming language (.dovy files, dovy.toml projects, the `dovy` command). Use whenever a task touches Dovy source, its standard library or its compiler written in Dovy.
---

# Writing Dovy

<!-- Generated from docs/ai/dovy-essentials.md by src/compiler-rs/dovy_cli/tests/tutorials.rs. Do not edit. -->

Dovy is a statically typed, compiled language with a Kotlin-like look and its own rules. This page is for language models and coding assistants that write Dovy: what code looks like, the rules a model trained on Kotlin, Swift, Rust or Python is most likely to get wrong, and where the full reference is. Every program on this page is run against the compiler by the documentation's tests, and every "not that" form below is one the compiler rejects.

## The basics

- Install the `dovy` command with `brew install nassimus26/dovy/dovy` (macOS, Linux), `curl -fsSL https://dovy.cc/install.sh | sh` (macOS, Linux), `curl -fsSL https://dovy.cc/apt.sh | sudo sh` then `sudo apt install dovy` (Debian, Ubuntu) or `irm https://dovy.cc/install.ps1 | iex` (Windows); dnf, Scoop, winget, Nix (`nix profile install github:nassimus26/dovy-packages`) and container images (`ghcr.io/nassimus26/dovy`, `dovy:alpine`, and the servers `dovy-db`, `dovy-cache`, `dovy-broker`) are on https://dovy.cc/docs/24-tools-and-plugins.html.
- `dovy run --watch` rebuilds and restarts the program at every change (a failed build leaves the last one running); `dovy task NAME` runs a `dovy` command named under `[tasks]` in `dovy.toml`, such as `dev = "run --watch"`.
- Source files end in `.dovy`. `dovy run app.dovy` runs one file (a script: top-level statements with `args` in scope when it has no `main`, dependencies as `//! dep: http = "2.1"` comment lines at its top, locked in `app.dovy.lock`); `dovy new NAME` makes a project (a `dovy.toml` and `src/main.dovy`), in which `dovy run`, `dovy check`, `dovy test` and `dovy fmt` work on the whole project.
- A program starts at `fun main()`, which may return `Result<Unit>`: an `Err` prints `error: ` and the message, and exits with status 1.
- No semicolons, no `new`, no exceptions, no `null` without a `?` type, no garbage collector pauses and no borrow checker.
- Safe code is memory-safe: an index out of range and an integer overflow are failures (in release builds too), a `T?` must be checked before use, a variable is assigned before it is read, and a task can capture only values and `shared class` objects, never a plain object or a `var`. C and C++ functions and unchecked reads are called only inside `unsafe { }` ([what is guaranteed](https://dovy.cc/docs/29-memory-safety.md)).
- Code blocks in Dovy's own documentation are fenced as `kotlin dovy`, so Kotlin highlighting applies; write `dovy` when that is not needed.

```kotlin dovy
value Point(x: Int, y: Int)

enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

fun area(s: Shape): f64 = match s {
    Circle(r) -> 3.0 * r * r
    Rect(w, h) -> w * h
}

fun main() {
    let name = "Ada"
    var visits = 1
    visits += 1
    print("$name visited $visits times")
    let p = Point(1, 2)
    print(p.copy(y = 5))
    print(area(Shape.Rect(2.0, 3.0)))
    let big = [3, 12, 7].filter { it > 5 }.map { n -> n * 10 }
    print(big)
}
```

```text
Ada visited 2 times
Point(x=1, y=5)
6
[120, 70]
```

## Write this, not that

| Write | Not | Why |
|---|---|---|
| `a and b`, `a or b`, `not a` | `&&`, `\|\|`, `!a` | Logic operators are words; there is no `!` operator at all |
| `if x > 2 then "big" else "small"` | `x > 2 ? "big" : "small"` | `if` is an expression; `then` writes it on one line |
| `match x { ... }`, `match { cond -> ... }` | `when`, `switch` | `match` must cover every case; without a subject each arm is a condition |
| `while true { ... }` | `loop { ... }` | There is no `loop` |
| `if x is Circle { ... }`, `let y = x ?? return` | `if let y = x` | There is no `if let` |
| `x ?? fallback`, `x?.name` | `x!!`, `x!` | There is no force-unwrap; narrow with `!= null` or use `??` |
| `Result<T>`, `?`, `match` on `Ok`/`Err` | `try`, `catch`, `throw` | There are no exceptions |
| `Counter()` | `new Counter()` | Constructors are plain calls |
| `"cost \$5"` | `"cost $5"` | `$` always starts an interpolation; a literal `$` is escaped |
| `"n = $n"`, `"a" + n.toString()` | `"a" + n` | `+` does not convert a number to a string |
| `list.count`, `list.isEmpty`, `list.first` | `list.size`, `list.isEmpty()`, `list.first()` | These are properties, not methods |
| `s.byteCount`, `s.charCount()` | `s.length`, `s.count`, `s[i]` | A string's length always names its unit; iterate with `s.chars()` |
| `f64(i) * f`, `Int(x)`, `u8(n)` | `i * f`, `x as Int`, `x.toInt()` on a float | No implicit mixing of number types; conversions use the type's name |
| `printError("...")` | `printErr`, `eprintln` | Standard error |
| `const MAX = 3`, `lazy let config = load()` | `let X = 3` or `var X = 3` at the top level | No top-level `let` or `var`; global state is a `shared class` or an `Atomic` in a `lazy let` |
| `pub const N: Int = 3` | `pub const N = 3` | Anything `pub` spells out its types |
| `2 -> { n = 5 }`, one arm per line | `2 -> n = 5`, or all arms on one line | An arm holds an expression; an assignment needs a block, and each arm ends its line |

## Values, classes and passing arguments

- An enum may hold itself (`enum Expr { Num(value: Int), Add(left: Expr, right: Expr) }`, also `next: Chain?` or a generic `Tree<T>`): the compiler boxes the field, with nothing to write. A `value` cannot hold itself.
- A `value` is copied on assignment and compared by its fields; its fields are as visible as the value itself. Change a field of a `var` copy, or make a changed copy with `copy(field = ...)`. Its fields are never declared `var`.
- A `class` is shared by reference. Its members are private unless marked `pub` (or `internal`, `protected`): `class Counter(pub var count: Int = 0)`.
- `List`, `Map`, `Set`, `String` and tuples are values too: copying one is cheap (copy-on-write), and a change never shows through another copy.
- `@Soa value P(x: f64, ...)` declares `PSoa`, a list of `P` kept as one public `List` per field (`ps.x[i]`), with `ps[i]`, `ps[i] = p`, `add`, `for p in ps` as on a `List<P>`; only on value types with fields.
- An empty `[]` or `[:]` takes its type from where it goes: a written type (`let xs: List<Int> = []`), a parameter or result, the other branch of an `if`, or the other arms of a `match`. With none of those it is an error.
- Properties: `get area: f64 = w * h` is computed on each read; `set area(v) { ... }` makes it assignable. A `set age(v) { require(...); field = v }` named like a `var` field guards every write, the constructor's too (`field` is the storage). `lazy let index = build()` in a class is computed on first read. Setters and guards exist only in classes; write the type of a property or field that has one.
- Nested types: a type may declare types in its body (`pub enum Token { ... }` inside `class Parser`). Inside it they are `Token`, outside `Parser.Token` (also `Parser.Token.Plus`, `Graph.Edge(1, 2)`); without `pub` they are private to the outer type. A trait may be declared there too (`class Printer : Parser.Visitor`), and nesting goes to any depth (`Outer.Middle.Level.Low`).
- Static members: `pub static const BLACK: Color = Color(0, 0, 0)`, `static lazy let cache: Cache = Cache()` (computed on first read), `static fun of(...)`; read as `Color.BLACK` outside the type, `BLACK` inside. No `static var`, `static let` or companion objects; a constant in a type must be `static const`.
- Conditional compilation: `@When(os = "linux")`, `@When(feature = "tracing")`, `@When(test)`, `@When(os == "linux" or os == "macos")`, `@When(not feature("x"))` on a declaration, import or member; not `#[cfg]`, `#if` or `all(...)`/`any(...)`. Declaring one function per target under different `@When`s is the way to write platform code; an import under `@When` for another system or a feature left off brings nothing in (no header read, no library linked). Features are declared in `[features]` of `dovy.toml` (`default = ["json"]`, `fast = ["json/simd"]`), chosen with `--features a,b` for the project, and for a dependency in its entry: `postgres = { version = "0.9", features = ["tls"], default-features = false }`. A package reads only its own features, and is built once with all that its users ask for. `optional = true` on a dependency leaves it out of the build until the feature named by its key is enabled; code using it goes under `@When(feature = "key")`, imports included.
- Parameters are immutable. A function that must change the caller's variable takes it `inout`, and the call says so with `&`.
- Objects that point at each other (graph nodes, entities) can live in a `collections.Pool<T>` and name each other by `Handle<T>`: `let h = pool.insert(x)`, `pool[h]`, `pool.remove(h)`. A handle to a removed element fails when used (`pool.find(h)` gives `null`); handles hold no reference, so they make no cycles.

```kotlin dovy
class Counter(pub var count: Int = 0) {
    pub fun bump() {
        count += 1
    }
}

fun addOne(xs: inout List<Int>) {
    xs.add(1)
}

fun main() {
    let c = Counter()
    let same = c
    same.bump()
    print(c.count)
    var xs = [7]
    let before = xs
    addOne(&xs)
    print("$before $xs")
}
```

```text
1
[7] [7, 1]
```

A function that calls `add` on a plain `List` parameter does not compile ("changes `xs`, which is not a `var`").

## Null and errors

- `T?` may be `null`. `a?.b` reads through it, `a ?? b` gives a fallback, `let x = a ?? return` leaves early, `a ?? fail("...")` stops on a bug.
- `??` binds tighter than every other binary operator: `a ?? 0 + 1` is `(a ?? 0) + 1`. Using `??` on a type that cannot be null is an error.
- `let x: T` without a value must be assigned once on every path before it is read (not from a lambda, not again in a loop turn); a `var` always needs a starting value.
- Patterns take apart values (`Point(x, _)`), enum variants and classes (by the fields in the class header: `User(name, _)`), lists (`[first, ...rest]`) and tuples.
- `if x != null` narrows a `let`, not a `var`: copy a `var` into a `let` first, or use `??`.
- A test whose answer is already known (`port > 0` when `port` is a `Port`, a second `x != null`) gives the warning `known-condition`: remove the test.
- `map[key]` gives `V?`. `list[i]` out of range is a failure, not `null`: check `i < list.count` first.
- An error type is a value implementing the `Error` trait, with a `message`. `Error` itself is a trait and cannot be constructed.
- `Result<T>` is `Result<T, any Error>`. Postfix `?` returns the `Err` to the caller. `.ok()` turns a result into `T?`. An `Err` that ends `main` or a `test` prints its error return trace: where the `Err` was made, then each `?` that passed it on (only `?` adds a line, not `return r`).
- A bug (index out of range, integer overflow, a failed conversion, division by zero) is a *failure*: it stops the program with a stack trace. `catchFailure { ... }` turns one into an `Err` at a boundary such as a request handler.
- Integer `+`, `-` and `*` fail on overflow. For hashes and checksums write `h.wrappingMul(p)` / `wrappingAdd` / `wrappingSub`; `a.checkedAdd(b)` (also `Sub`, `Mul`) gives `T?`; `a.saturatingAdd(b)` holds at the type's end. They are methods of every integer type, not operators (`&+` does not exist). `u8(n)` fails when `n` does not fit; `u8.wrapping(n)` keeps its low bits and `u8.saturating(n)` holds it at the type's end, on every integer type. Java's `n >>> 2` is `Int.wrapping(u64.wrapping(n) >> 2)`.

```kotlin dovy
value BadPort(text: String) : Error {
    get message = "not a port: $text"
}

fun parsePort(text: String): Result<Int, BadPort> {
    let n = text.toInt() ?? return Err(BadPort(text))
    if n < 1 or n > 65535 {
        return Err(BadPort(text))
    }
    return Ok(n)
}

fun main(): Result<Unit> {
    let nick: String? = null
    print(nick?.upper() ?? "no nickname")
    print(parsePort("http"))
    print(parsePort("99999").ok() ?? 80)
    let port = parsePort("8080")?
    print(port + 1)
    return Ok(())
}
```

```text
no nickname
Err(BadPort(text=http))
80
8081
```

## Conditions the compiler checks

- `type Port = Int where it in 1..65535` is still an `Int`, with a condition. Where a `Port` is expected the compiler proves it, refuses it (`let p: Port = 0`), or checks it when the program runs. Test a value yourself with `n is Port`, `n as? Port` (null when it is not one) or `Port(n)` (fails).
- A condition is about numbers, `it.byteCount` of a string, `it.count` of a collection, or the fields of a value: `type Ordered = Span where it.lo <= it.hi`. It is built from comparisons with `and`, `or`, `not`, `+`, `-` and `*`, `/`, `%` by a constant. A class has none, but its fields may.
- It goes inside other types: `List<Port>`, `Port?`, `Map<String, Port>`, `NonEmpty<Int>`. A `List<Int>` is not a `List<Port>`: write `numbers.map { Port(it) }`.
- A `var` or a field keeps its condition at every change: `span.hi = 12` is proved or checked before the write. Passing a `Port` to an `inout Int`, or `removeLast()` on a list that may then be empty, is an error: change a copy and assign it back.
- `extend Port { fun next(): Port = ... }` adds members to the type with the condition.
- `requires` says what the caller must respect and `ensures` what the function promises, between the signature and a body in braces: `result` is the result, `old(x)` is `x` before the call. The body may count on `requires`, so do not test it again.
- A decoder checks the conditions of fields: `json.decode<Server>(text)` is an `Err` when `port` is 0. `json.encode<Port>(n)` works; `json.decode<Port>(text)` is an error, since it makes an `Int`: decode a type that has a `Port` field, or test the number.

```kotlin dovy
import dovy.format.json

type Port = Int where it in 1..65535
type NonEmpty<T> = List<T> where it.count > 0

value Span(lo: Int, hi: Int)
type Ordered = Span where it.lo <= it.hi

value Server(name: String, port: Port, backups: List<Port> = [], admin: Port? = null)

extend Port {
    fun next(): Port = if self < 65535 { self + 1 } else { 1 }
}

fun average(xs: NonEmpty<Int>): Int = xs.sum() / xs.count

fun take(n: Int, stock: Int): Int
    requires 0 <= n and n <= stock
    ensures result == stock - n
{
    return stock - n
}

fun main(): Result<Unit> {
    let s = Server("api", 8080, backups = [8081, 8082])
    print(s.port.next())
    print(average([2, 4]))
    print(take(2, 5))
    let typed = "70000".toInt() ?? 0
    print((typed as? Port) ?? 80)
    let numbers = [22, 443]
    let ports: List<Port> = numbers.map { Port(it) }
    print(json.encode<List<Port>>(ports))
    print(json.decode<Server>("""{"name": "web", "port": 0}""").ok() == null)
    var span: Ordered = Span(1, 9)
    span.hi = 12
    print(span.hi - span.lo)
    return Ok(())
}
```

```text
8081
3
3
80
[22,443]
true
11
```

- What numbers cannot say is a predicate, a `Bool` function without side effects: `type Sorted = List<Int> where isOrdered(it)`. The compiler never runs it by itself, so a plain list given where a `Sorted` is expected is an error: test it with `if xs is Sorted { ... }`, or make one with `Sorted(xs)`.
- A named fact says what was done to a value, such as a payment: `fact Paid on Order depends id, total`. Only functions marked `@Gives`, in the package that declares it, give it; a parameter `o: Order[Paid]` asks for it, and a call without it does not compile. It is kept in a `let`, not in a `var`, and `copy` drops it when a field it depends on changes.

```kotlin dovy
fun isOrdered(xs: List<Int>): Bool {
    for i in 1..<xs.count {
        if xs[i - 1] > xs[i] {
            return false
        }
    }
    return true
}

type Sorted = List<Int> where isOrdered(it)

fun smallest(xs: Sorted): Int? = xs.first

value Order(id: Int, total: Int)

@WhenMissing("call `pay(order, amount)` first")
fact Paid on Order depends id, total

@Gives
fun pay(o: Order, amount: Int): Result<Order[Paid], String> =
    if amount >= o.total { Ok(o) } else { Err("${o.total} due") }

fun ship(o: Order[Paid]): String = "shipped ${o.id}"

fun main(): Result<Unit, String> {
    let xs = [1, 3, 7]
    if xs is Sorted {
        print(smallest(xs) ?? 0)
    }
    let order = pay(Order(7, 50), 60)?
    print(ship(order))
    return Ok(())
}
```

```text
1
shipped 7
```

- To see what the compiler knows: `dovy check --facts NAME` lists each condition in the functions called NAME, proved or checked, and why. `unproved-condition = "deny"` under `[lints]` in `dovy.toml` refuses the checked ones. `dovy audit` lists the named facts the program trusts and who gives them.

## Numbers

- `Int` is 64 bits; `i8` to `i64`, `u8` to `u64`, `f64`, `f32`, `f16`, `bf16`. A literal takes its type from where it is used (`let x: f64 = 1` is fine), but a variable is never converted implicitly.
- Overflow, division by zero and a conversion that would lose the value (`Int(3.7)`, `u8(300)`) are failures. There is no silent wrapping.
- `7 / 2` is `3` on integers; `**` is the power operator. A whole `f64` prints without `.0` (`3.0` prints `3`).
- Durations are literals: `250ms`, `5s`, `2min`, `1h + 30min`.
- `min(a, b)`, `max(a, b)` and `clamp(x, low, high)` work on any `Ord` and compile to a branch-free select on numbers; three values are `min(a, min(b, c))`, a list's smallest is `list.min()` (which gives `T?`). There is no `minOf` or `Math.min`.

## Strings

- `"$name"` and `"${expr}"` interpolate; `"""..."""` is multi-line with its indentation removed; `r"..."` is raw.
- Strings are UTF-8 and have no integer index. Use `byteCount`, `charCount()`, `chars()`, `split`, `trim`, `upper`, `lower`, `contains`, `startsWith`, `replace`, `toInt()` (which gives `Int?`).
- A `Char`'s Unicode properties are properties, not methods: `c.isLetter`, `c.isNumeric`, `c.isAlphanumeric`, `c.isUpperCase`, `c.generalCategory` (`"Lu"`), `c.combiningClass`; `c.isDigit` is ASCII only. `Regex` takes `\p{L}`, `\p{N}`, `\p{Lu}` and `\P{L}`, look-ahead `(?=...)`/`(?!...)` and fixed-width look-behind `(?<=...)`/`(?<!...)`; share a pattern as `lazy let WORD = Regex(r"\w+")` (one `Regex` serves every fiber), not as a `const`.
- `s.byteAt(i)` reads one UTF-8 byte as a `u8` without copying (`s.bytes()` copies the whole string). `s.indexOfAny(",;")` finds the first of several characters, `Bytes.indexOf(byte)` and `indexOfAny(set)` search bytes, all sixteen bytes at a time. `a.editDistance(b)` is the Levenshtein distance, bit-parallel on short ASCII strings. A hand-written two-row Wagner-Fischer function over bytes is recognised and run bit-parallel; `@AsWritten` keeps it as written.

## Control flow and lambdas

- `if` and `match` are expressions; the last expression of a block is its value, so `return` is only needed to leave early.
- `for i in 0..<n` (end excluded), `for i in 1..n` (end included), `for (key, value) in map`, `for x in list`. Maps keep insertion order.
- A lambda is `{ a, b -> ... }`, or `{ ... it ... }` with one parameter; a lambda last argument goes after the parentheses. In the head of `if`, `while`, `for` and `match` a lambda argument must be inside the parentheses.
- `return` inside a lambda returns from the lambda, not from the enclosing function.
- A lambda shares a captured `var` with its scope, but an `async` block cannot capture a `var`: copy it into a `let`.
- A `fun` inside a body is a local function: typed parameters (no defaults, `inout`, lazy or variadic), it captures like a lambda, and it cannot call itself (put a recursive helper at the top level). A top-level function's name alone is its function value: `xs.map(double)`, and so are `print` and the conversions where the parameter type is known: `xs.forEach(print)`, `xs.map(f64)`.
- A type has one constructor, so other ways to build one are named: `List.generate(n) { i -> ... }`, `Set.of(xs)` or `xs.toSet()`, `set.toList()`; `s.chars().indexed()` and `s.chars().take(n)` read characters with positions. An `assert` message follows a comma: `assert n > 0, "n is $n"`.
- `1..5`, `0..<n`, `2..` are `Range<Int>` values too: `for i in r`, `x in r`, `(0..<100).step(10)`, `r.toList()`; `'a'..'z'` iterates characters.
- `type Headers = Map<String, List<String>>` (and `type Pair<T> = (T, T)`) names a type; `Headers()` makes one. For a distinct type use a one-field `value`.
- `x ??= v` sets `x` only when it is null; `cache[key] ??= compute(key)` adds an absent map key.
- `==` compares a `T?` with a `T` directly (`name == "Ada"` is false when `name` is null).
- `seq { ... yield(x) ... }` is a lazy `Seq`; without a written type its elements have the type of the yielded values, and a `?` inside makes it a `Seq<T, E>` (no final `Ok(())` needed).
- A line starting with `.`, `?.` or a binary operator such as `+` continues the previous line. A line starting with `(`, `[`, `{`, `?` or `-` starts a new statement, so a call's parentheses and a trailing lambda stay on the line of what they apply to.

```kotlin dovy
fun firstLong(words: List<String>): String? {
    for w in words {
        if w.byteCount > 4 {
            return w
        }
    }
    return null
}

fun main() {
    let stock = ["apples": 3, "pears": 0]
    for (fruit, n) in stock {
        let label = match {
            n == 0 -> "out"
            n < 5 -> "low"
            else -> "ok"
        }
        print("$fruit: $label")
    }
    print(stock["kiwis"] ?? 0)
    let total = [1, 2, 3, 4]
        .filter { it % 2 == 0 }
        .fold(0) { a, b -> a + b }
    print(total)
    print(firstLong(["a", "dovy", "language"]) ?? "none")
    var sorted = [3, 1, 2]
    sorted.sort()
    print("$sorted ${[9, 8].sorted()}")
}
```

```text
apples: low
pears: out
0
6
language
[1, 2, 3] [8, 9]
```

## Declarations and visibility

- Everything is private unless it says otherwise. A top-level declaration with no modifier is private to its *file*; `internal` opens it to the package (the directory), `pub` to everyone who imports it. Forgetting `internal` is the usual cause of "`helper` is private to the file that declares it".
- Return types may be left out only on an expression body, and never on a `pub` or recursive function.
- Extensions: `fun String.shout(): String = self + "!"` adds a method to any type; `extend T : Trait { ... }` implements a trait for a type you did not write, built-in types included (`extend Int : Describe { fun describe(): String = ... }`, then `5.describe()`, `T: Describe` and `any Describe` all work). `Show`, `Hash`, `Eq` and `Ord` of built-in types cannot be replaced.
- Traits are interfaces and abstract classes at once (they may carry fields); there is no `interface` or `abstract`. A trait's fields are in its header, `trait Entity(pub id: Int, var version: Int = 0) { init { require(id > 0, "bad id") } }`; a type passes them after the trait's name, `class Customer(id: Int, var name: String) : Entity(id)` (a value too), holds them first, and takes fields from one parent only (one trait with fields or a superclass). Its members change a `var` field in a `mut fun`; the fields are private to the trait unless `pub` or `protected`. `any Trait` is a boxed value of any implementing type; generics `fun f<T: Ord>(x: T)` are compiled per type. A trait's `static fun empty(): Self` is called on a type: `Total.empty()`, `T.empty()` in a generic function, `Self.empty()` inside the trait; never on a value, and such a trait cannot be used with `any`. A trait's `static get symbol: String` is read the same way without parentheses (`Celsius.symbol`, `T.symbol`); it cannot be named like what reflection reads on a type (`name`, `kind`, `fields`...). A trait's `pub static const MAX: Int = 12` (or `static lazy let`) is one value for the trait: `MAX` inside it, `Shape.MAX` outside; never on an implementing type. Types declared in a trait work the same way: `Kind` in the trait's members, `Shape.Kind` everywhere else (implementing types included), private unless `pub`. Delegation: `class Car(engine: Engine) : Drivable by engine` forwards every member of `Drivable` that `Car` does not write to `engine` (a field, not `var`); replacing a forwarded member takes `override`.
- Compile-time reflection works in a generic function, an extension or a method, of a generic type too, and in the default of a trait's member (`Self.fields`): `comptime for f in T.fields { ... x.get(f) ... x.set(f, v) }`, `comptime if T.kind == Class`, `T.name`, `T.constructor` (params: `name`, `type`, `hasDefault`), `T.methods` (`name`, `params`, `returnType`, `isMut`, `isStatic`; call with `x.call(m, args...)`), `T.traits` (`name`), `T.hasSupertype` and `T.supertype`, `x.annotation<A>()?.param`, `x.annotations` (each with `name`), `f.visibility == Visibility.Pub`, `T.implements<Show>()`; `break` and `continue` work in `comptime for`. A meta-object (`T.methods`, a field) is never a value; the function's result type must be written. An annotation `on Type` checks its types with `comptime fun apply(target: TypeDecl) { for f in target.fields { if f.type.isNullable { f.error("...") } } }`: `if`/`for` there run while compiling, the annotation's parameters hold the use's arguments, and `error`/`warning` on the type, a field, method or parameter report at that declaration. The same `apply` generates methods with `target.addMethod(quote { fun describe(): String = "${target.name}" })` and `target.addStaticMethod(quote { ... })`: `$x`/`${expr}` splice a name, type, string literal or code, `$(list)` splices each element (commas inside brackets), and inside a quoted string `${f.name}` splices the text; a hand-written method of the same name wins. Test an annotation in a test block with `assertCompileError("""@Entity("t") value U(@Id id: Int?)""", contains = "nullable", at = "id")`, `assertCompiles(src)` or `assertCompileWarning(...)` (the snippet sees the package's declarations); `dovy expand file.dovy` prints the generated members. A wrapping annotation (`on Function`, with `target.wrap { call -> ... call.proceed() }`) written on a class or value wraps its `pub` methods: `@Timed(only = ["find*"], except = ["health"])`, `@Unwrapped(Timed)` on a method opts out, a method's own use replaces the type's; it may stand on an `extend` block, a static function, an extension or a generic function too. In the block: `call.args`, `call.proceedWith(args)`, `call.receiver`, `target.declaringType`. A composed annotation bundles several: `annotation Service(name: String) = [Component, Timed(name = name)]`; `dovy explain wrappers file.dovy` lists them.
- Run-time reflection is opt-in: `@Derive(Reflect)` on a type (`Reflect(include = Internal)` or `All` for more than the `pub` members), then `let r = reflect(x)`, `r.get("name")?` (a `dyn`), `r.set("name", v)?`, `r.invoke("rename", ["Ada"])?`, `r.type.fields`, `r.type.construct(["id": 2])?`, `TypeInfo.find("shop.Customer")`, `TypeInfo.all()`, `Reflected.of(d)` for a `dyn`; each failure is an `Err(ReflectError)`. `reflect(x)` on an unmarked type is a compile error; annotations are kept only when declared `@Runtime annotation ...`. `test.reflect(x)` reaches every member in a test. Prefer compile-time reflection.
- Imports name packages: `import dovy.http.{Server, Router}`, `import dovy.format.json`. The prelude (`List`, `Map`, `Set`, `String`, `Result`, `Duration`, `print`...) needs no import.
- Every package Dovy publishes has one official name under the root `dovy`, which is the one to write: `import dovy.fs`, `import dovy.http.{Server}`, `import dovy.format.json` (then `json.encode`), `import dovy.observe.log`, `import dovy.postgres`, `import dovy.db.sql` (then `dovydb_sql.`), `import dovy.cache` (Dovy-Cache), `import dovy.flow` (then `dovyflow.`), `import dovy.ui`, `import dovy.ui.shell` (then `uishell.`). The caching library is `import dovy.caching` (then `cache.`). The package's own name qualifies its members. Names without the root (`json` after `import`) still compile, and `dovy.toml` names dependencies as before.
- Standard packages that belong together also have a name under their group, and both names give the same declarations: `format.json` (also `yaml`, `toml`, `xml`, `csv`, `avro`, `proto`, `parquet`), `interop.go`, `interop.python`, `interop.rust`, `interop.cpp`, `interop.java` (for `golang`, `python`, `rustbridge`, `cppbridge`, `javalib`), `observe.log` (also `metrics`, `trace`, `otel`, `perf`), `ai.ml` (also `learn`, `tensor`, `gpu`), `media.image` (also `audio`, `video`). After `import dovy.format.json`, write `json.encode<T>(x)`. The short names (`import dovy.format.json`) stay valid.
- Other languages are imported by kind and path: `import c "sqlite3.h"`, `import py "numpy"`, `import go "strings"`. Go's standard library needs nothing more; a Go module goes in `[go-dependencies]` with `dovy add --go github.com/google/uuid` (`--path go/mod` for a local one), and the package is named by its last path element (`uuid`, `yaml` for `gopkg.in/yaml.v3`). Go's `error` result is `Result<T, golang.GoError>` (`e.message`, `e.type`, `e.value` for `errors.Is`); structs, pointers and interfaces are handle classes, nullable (`Shape?`) where Go allows `nil`, with field getters `Name()` and setters `setName(v)`, and package variables are functions (`io.EOF()`). A Go panic fails the fiber (`catchFailure` catches it). A Go `func` parameter takes a `shared` lambda or `null` (`strings.Map({ c -> ... }, s)`, an `error` result being `Result<T, golang.GoError>`), a Go func result is a Dovy function, a Go channel is a `Channel<T>` when its direction is known, and a `[]byte` parameter Go writes into is `inout Bytes`, so `r.Read(&buf)` fills `buf`, while one Go only reads takes the bytes as they are (`bytes.NewReader(data)`). Generic Go functions and types are bound only for the instances `[go] instantiate` lists in `dovy.toml` (`instantiate = ["slices.Max[[]int]", "slices.Index[[]string] as IndexOf"]` gives `slices.Max_ints(xs)` and `slices.IndexOf(s, v)`); the generated binding in `target/<profile>/go/` lists what was left out. A Go value, or a Go func result, stays on its fiber: an `async` block, a `shared` lambda or a list that crosses fibers cannot take one. Read what the task needs first (`let host = u.Host()`) or make the value in the task, which may return it; a type Go documents as safe for concurrent use goes in `[go] concurrent = ["net/http.Client"]`, and its values cross fibers.
- A Rust crate goes in `[rust-dependencies]` with Cargo's keys (`dovy add --rust itoa`, `--path crates/mylib`), and `import rust "crate"` or `import rust "crate::module"` binds it by its last segment (`geo` for `"textkit::geo"`). It binds functions, constants, structs and enums (a `value` or `enum` when they are plain data, else a class that owns the Rust value), methods, traits, closures, iterators, collections, `&mut` as `inout`, and `async fn`; `Result<T, E>` is `Result<T, rustbridge.RustError<E>>` (`e.message`, `e.type`, `e.error`), and a Rust panic fails the fiber. A function over serde's `Serialize` or `Deserialize` takes any Dovy type JSON handles: `serde_json.to_string(x)`, `toml.from_str<Settings>(text)`. A generic Rust function or method is a generic Dovy one (`kit.largest([3, 9])`, `kit.parsed<Int>("41")`), built for the types used, and a generic type a generic class: `indexmap.IndexMap<String, Int>.new()`. `[rust-instances]` names an instance: `kit = ["Floats = Stack<f64>"]`. What is left out is listed, with the reason, at the end of the generated package in `target/<profile>/rust/`.
- Tests sit beside the code: `test "name" { assert 1 + 1 == 2 }`, run with `dovy test`. A ` ```dovy ` block in a `///` comment is a test too, named `doc: NAME` (`dovy test --doc` runs only those). `dovy test --watch` runs them again at every change, `dovy test --changed` runs the tests uncommitted changes can affect, `--release` tests the optimized build, `--target linux-arm64` builds the tests for another target and runs them through qemu, wine or the `runner` of `[target.NAME]` in `dovy.toml`.

## Concurrency

- Every call may block; blocking parks a lightweight fiber, never a thread. There are no `async` functions and no colored functions.
- `let t = async { work() }` starts a task and `await t` gets its value; tasks are structured, so a scope waits for the tasks it started. `list.parMap(limit = 8) { fetch(it) }` runs work in parallel.
- Mutable state shared between fibers is a `shared class` (its methods take its lock) or a type from `sync` such as `Atomic`; channels connect producers and consumers. A generic one is safe to share only when the types it is given are: `sync.ConcurrentMap<Int, Node>` of a plain `class Node` stays in its fiber, and so does a class that extends `Store<Node>`.
- The concurrent stages of a `Seq` (`buffer`, `merge`, `mapConcurrent`, `batch`, `timeout`...) pull what comes before them in another fiber: the lambdas there follow the rules of an `async` block (no plain object, no `var`), and the variable that held the sequence is not used again. A plain object made in a function that returns the sequence is fine.
- A `ContextKey` carries a value to everything a block calls and every task it starts: `lazy let tenant = ContextKey<String>()`, `tenant.with("ana") { }`, then `tenant.get()` (null outside), `tenant.require()` (fails), `tenant.isBound()`. Several at once: `with(tenant.to("ana"), depth.to(1)) { }` (there is no `a to b`). `DefaultKey("en")` always has a value. `@Requires(tenant)` on a function makes the compiler refuse a call outside the key's block, `@Binds(tenant)` marks a function that binds it around its block; `clearingContext { }` runs with none. `sql.openTransaction` is the database of the open transaction, `security.signedIn` a key for `@Requires`.
- A server ends in order: `Server(port = 8080).serveUntilShutdown(router)?` serves until Ctrl-C or `SIGTERM`, answers the requests it has and returns; `os.awaitShutdown()` parks a fiber until the program is asked to end, for anything else to close. A second request ends the program at once. `os.signals(Signal.Hangup)` gives the arrivals of `SIGHUP` (also `Signal.User1`, `Signal.User2`): `.next()` parks until one comes, `.arrived()` asks without waiting; nothing arrives on Windows.
- Programs that share files agree through a file lock: `use lock = fs.File.update("state.lock")?` then `lock.lock()?` parks until no other holder (`lock(shared = true)` for readers, `tryLock()` to not wait, `timeout(5s) { lock.lock() }` to bound it); closing the file or the end of the program gives it back. It is advisory and belongs to the open file.
- `fs.removeAll(path)` deletes a file or a whole directory tree, never follows symbolic links, and succeeds when nothing is there; `fs.remove` is for one file, `fs.removeDir` for an empty directory.
- In a workspace `dovy build`, `dovy check` and `dovy test` take `--group NAME[,NAME]`, `--group all` or `-p MEMBER`; build and check work on several members at once (`--jobs N`) and print them in order. A workspace has one `dovy.lock`, at its root; its members have none. `dovy test` over several members builds them at once and runs their tests one member after the other, in order.
- A `shared class` method must not start a task or call a function value while it holds the lock (the compiler reports it may park): return what the caller needs (`(queue, isNew)`) and spawn or call outside, in a method of an object without a lock.
- Constraints are annotations on fields (no import), checked wherever a value is made: the constructor, `copy` and an assignment fail like `require`; `T.checked(...)` takes the constructor's arguments and returns `Result<T, ValidationErrors>` with every violation; decoders return an `Err`. A constant that breaks one is a compile error. A rule over several fields is `check(cond, "message", field = "name")` in `init`; a field it reads cannot be assigned alone, use `x.copy(...)`. The constraints: `@Range(1..10)` (bounds in the field's type: `@Range(0.5..1.5)` on an `f64` or a `Decimal`, `@Range(1s..5min)` on a `Duration`; one bound is `min =` or `max =`), `@Positive`, `@NonNegative`, `@Negative`, `@Digits(4, fraction = 2)`, `@Length(3..30)`, `@NotEmpty`, `@NotBlank`, `@Pattern("[a-z]+")`, `@Email`, `@Url`, `@Uuid`, `@Hostname`, `@IpAddress`, `@OneOf("eur", "usd")`, `@Distinct` (lists), `@Past`, `@PastOrPresent`, `@Future`, `@FutureOrPresent`. On a `T?` field they apply when there is a value; nested values and lists are always checked. On a type argument of a field's `List`, `Set` or `Map` a constraint checks each element, key or value: `List<@Email String>`, `Map<@Length(3..3) String, @Positive Int>`. Your own: composed, `annotation Username = [Length(3..30), Pattern("[a-z]+")]` (`@ReportAs("one message")` before it reports once; parameters are passed on by name); with a rule, `import dovy.validation.Constraint` then `annotation MultipleOf(n: Int) on Field, TypeArgument : Constraint<Int> { fun isValid(value: Int): Bool = value % n == 0  fun message(): String = "..." }` (one function per line; `isValid` must be pure); on a type, `on Type : Constraint<some HasPeriod>` with `fun field(): String = "end"`, for types implementing the trait. Errors: a `Violation` has `path`, `code` (`length.min`, `email`, `multipleOf` for your `@MultipleOf`), `message`, `args`, `rejected`; `errors.of("email")`, `errors.byField()`, `errors.add(path, message, code = "x.taken")`, `validation.validate(x, failFast = true)`. Every built-in constraint but `@OneOf` takes `message = "between {min} and {max}"` or `messageKey = "signup.age"`, whose texts are added with `i18n.addMessages(i18n.fr, ["signup.age": "..."])`; `i18n.withLocale(locale) { ... }` sets the language of `show()`, `of` and `byField`. For one action only: `const OnCreate: Group = Group("create")`, `@Length(min = 12, groups = [OnCreate])`, checked by `validation.validate(x, [OnCreate])`, `validation.checked([OnCreate]) { T(...) }`, `json.decode<T>(text, groups = [OnCreate])` and `@Validated(OnCreate) @Body form: T`, never by the constructor. On a function: `fun pay(@Positive amount: Int): @NotEmpty List<String>` checks the arguments before the body runs and the result when it returns; it fails like `require`, or returns an `Err` when the error type is `ValidationErrors` or has `From<ValidationErrors>`; a trait method's constraints hold for every implementation. A rule that needs a database is a component, `@Component shared class NameFree(users: Users) : Check<SignUp> { fun check(value: SignUp, errors: inout ValidationErrors) { ... } }` (`import dovy.validation.{Check, ValidationErrors}`): a controller built by `wire` runs it on every `@Body` of that type whose constraints hold, and `validation.validate(x, checks = [c])` elsewhere. Controllers answer a broken constraint, or an `Err(ValidationErrors)`, with a 400 `application/problem+json` holding `errors` (path, code, message) in the language of `Accept-Language`. `@Phone(region = "FR")`, `@Iban`, `@Bic`, `@PostalCode("FR")`, `@VatId`, `@NationalId("ES")`, `@CardNumber`, `@Isbn` and `@Ean` are in the `validators` package (`src/packages/validators`). `validation.rules<T>()` lists what a type asks (`path`, `code`, `message`, `args`), and `json.schemaOf<T>()` is its JSON Schema. There is no `@NotNull` (a type without `?`), `@Size`, `@Min` or `@Valid`. A constraint on a type it cannot check is a compile error.
- `@Cached` results are dropped with `cache.invalidate(f)`, naming the function itself (not a lambda or a variable): in the process, and in every store registered with `cache.useStore`, for every process sharing it. A library function can take a function by name the same way with a `@FunctionName name: String = ""` parameter right after it, which the compiler fills with the function's qualified name.
- Formats read the same field annotations: `@Name("x")`, `@Naming(Snake)` on a type, `@Skip` (neither written nor read, in every format), `@Skip(Format.Json, Format.Xml)` (in those formats), `@Skip(on = Encode)` (read, never written back: a password), `@Skip(on = Decode)` (written, never taken from the input: a role), `@SkipNull` on a nullable field or a type (a null is left out). A field that is not read has a default. No import is needed. Compact formats: `@Derive(Json, Binary, Avro)` checks the type; `import dovy.encoding.binary` gives `binary.encode(x)` (`Bytes`) and `binary.decode<T>(data)`, `import dovy.format.avro` gives `avro.encode`, `avro.decode<T>` and `avro.schemaOf<T>()`; `@Derive(Proto)` with `import dovy.format.proto` gives `proto.encode`, `proto.decode<T>` and `proto.schemaOf<T>("package")`, the `.proto` text for other languages; number every field with `@Id(1)` (`import dovy.encoding.binary.{Id}`), or none. A decoder returns an `Err` for damaged data. `import dovy.encoding`: `encoding.encode(x, Format.Avro)` and `encoding.decode<T>(data, format)` take the format as a value and return a `Result`. A controller answers in the format of `Accept` among those the result derives (JSON by default) and reads a `@Body` in that of `Content-Type`; `@Produces(Format.Csv)` on a route fixes it. `Instant`, `Date`, `Duration`, `Decimal` and `Uuid` are written as text (`"2026-12-25"`, `"PT1H30M"`, `"12.5"`); `@EncodedAs(String)` does it for your type, which needs `fun show(): String` and `pub static fun parse(text: String): T?` (or a `Result<T, E>`). It also goes on one field. For any other form, `import dovy.encoding.codec.{Codec, CodecError, Reader, Writer, Shape}` and write `value MoneyCodec() : Codec<Money> { fun encode(x: Money, out: Writer) = out.text("..."); fun decode(input: Reader): Result<Money, CodecError> { let text = input.text()? ... } }`, then `@Codec(MoneyCodec)` on the type or a field (`format = Format.Json` for one format); a codec that writes no text says so with `override fun shape(): Shape = Shape.Int`. `annotation Hidden(keep: Int) on Field : Codec<String> { ... }` is a codec with settings, `annotation Internal on Field : FieldRule { fun include(format: Format, direction: Direction): Bool = ... }` decides whether a field is written, and `annotation Secret = [Skip(on = Encode), Name("pwd")]` names several.
- Background jobs are Dovy-Flow, the `dovyflow` package (`products/flow/flow`): `@Job(queue = "mail", attempts = 8) fun sendMail(mail: Mail): Result<Unit>` takes one JSON argument; `dovydb_flow.enqueue(tx, mail, sendMail, after = 10min)?` adds it in the transaction `tx`, and `dovyflow.Workers(dovydb_flow.backend(db), concurrency = 64).run()` runs it. `dovycache_flow.backend(client)` keeps the queue in Dovy-Cache or Redis instead. In Dovy-DB, `create table s (...) with (expire_after = '30 minutes')` makes rows expire, and `db.counters().add("hits")` (or `addExact`, or SQL `counter_add`) raises a counter many clients share.
- Workflows are the same package: `let flow = Flow("sales", cron = "0 3 * * *", zone = "Europe/Paris")`, `let rows = flow.step("rows") { run -> Ok([1, 2]) }`, `flow.step("sum", after = [rows]) { run -> Ok(run.result(rows).sum()) }` and `Flows(db, [flow], limits = ["old server": 3]).run()` on any `sql.Database`. `after` takes steps, not names; use `run.at` and `run.since`, not the clock. `flow.each("sizes", files, most = 10) { run, file -> ... }` runs once per item, `onlyIf` skips a step, `whenever = When.AnyFailed` runs after a failure, `Err(Later(5min))` asks again without counting an attempt, `run.commit(db) { ... }` writes and ends the step in one transaction, and `flows.backfill(flow, from, to)` runs past dates. `flow.onFiles(dir)`, `flow.onRows("orders", "id") { Ok(pool.database()) }` and `flow.onRunOf("sales")` start a run per event, whose steps read `run.input<T>()`; `flow.approval("ok", after = [total], role = "manager") { run -> Ok("Pay?") }` waits for a person, and `flow.program<Int>("total", ["python3", "total.py"], after = [rows])` runs a program that reads JSON and prints its result last. `dovyflow_web.flowPages(look = rule, change = rule) { Flows(...) }` gives the web pages, for `Security.protect`.
- `@MustConsume` on a class makes every instance reach one of its `@Consumes` methods (`commit`, `rollback`) on every normal path out of the local holding it, or be handed on; forgetting one is a compile error.
- `@Live` on a method of a `Closeable` class (or one with a `@Consumes` method) says that it needs an open object: calling it through a name after `name.close()`, or after a `@Consumes` call such as `file.finish()?`, is a compile error, and the warning `maybe-finished` when only some paths closed it. Files, sockets and HTTP streams are marked: read before you close, and use `@Suppress("maybe-finished")` only where the paths cannot meet.
- `@NoSuspend` on a function makes the compiler prove it never parks (sleep, I/O, `await`, channels), through every call; `dovy check --effects NAME` shows what a function may do and through which call (no NAME: the whole project). It also goes before a function type, `f: @NoSuspend () -> Unit`, which a `@NoSuspend` function needs for a parameter or field it calls, and on a trait's method, where it binds every implementation.
- `@NoCopy` on a function refuses a hidden copy of a list, map, set or string buffer (a change while something else holds it), through every call; write `xs.copy()` where a copy is meant, and start text you add to from `var t = ""`. `dovy check --costs NAME` shows what each line costs, `--deep` with the functions it calls, `--counts` with the reference counts and large copies that are left.
- `@NoCount` on a function refuses to raise a reference count, through every call: read through parameters and `let` locals, make objects where they are kept, give a local away at its last use. The error names the reference that needs a count. For an `inout` list of objects, and for a `Map` or a `Set`, write `@NoCopy @NoCount`.
- The function given to `getOrPut`, `compute`, `merge` or `removeIf` of a `ConcurrentMap`, and to `getOrPut` of a `Cache`, runs under a lock of the collection. Changing the same map in it is a compile error, `lock-order cycle`; changing another map of the same types gives the warning `possible lock-order cycle`. Keep the function to computing the value, and do the rest before or after the call.
- A failure that shows once: `dovy run --record` writes a `.dovytrace` file, and `dovy replay FILE` runs the same build again with the same random numbers, times, files, network answers and task order (`--until N` stops at step N).
- Before publishing a package, `dovy check --compatibility 1.4.0` compares its public API with that version: signatures, conditions, `requires` and `ensures`, and what functions may do (park, take a lock, allocate, fail). `dovy release` refuses a breaking change under a version number that does not say so.
- `dovy fix` applies the fixes that keep what the program does (class `proven`) and lists those that change it (class `compiles`); `dovy check --json` gives every problem with its fixes and `cause`, the first problem the same change fixes. Apply proven fixes first, then choose once per cause.
- `Simd` integer lanes fail on overflow like scalars; `a.wrappingAdd(b)`, `wrappingSub`, `wrappingMul` wrap and stay fast. `v.sqrt()` takes each lane's root in one vector instruction.
- A `@Differentiable` function may take a `value` of tensors and scalars (and nested such values), such as a model's parameters: `grad(loss, wrt = (0))(params, x)` gives a value of the same type, field for field. In the body read it through its fields (`p.layer.weight`) or pass it whole to another `@Differentiable` function; `let q = p` is refused. `jvp(f)(p, x, dp, dx)` takes a tangent value of the same type, `jacobian(f)(p)` gives a value (each field the jacobian by that field), and `valueAndStep(f, opt, wrt = (0))` gives `opt` the value's tensors in field order, so build the optimizer's `Parameter` list in that order.
- A `@Differentiable` function may take a `List<Tensor<f64>>` (or `f32`), such as the weights of a stack of layers; its gradient is a list of the same length. Loop over it (`for w in ws`), read it by index (`ws[i]`) or pass it whole to another `@Differentiable` function; `jacobian`, `valueAndStep` and forward mode of such a function are not compiled yet.
- In a `@Differentiable` function, write `select(mask, a, b)` for `torch.where` (`where` is a keyword), `x.atLeast(k)` / `x.atMost(k)` for `maximum`/`minimum` with a scalar (`maximum(other)` takes a tensor), and `ml.GELU(exact = true)` for PyTorch's default GELU (`gelu()` is the tanh form). A scalar may stand on the left of a tensor operator: `f32(1) - x`. Tensors have `sin()`, `cos()`, `asinh()` and `log1p()` element by element, differentiated like `exp()` and `log()` (`torch.sin`, `torch.asinh`, `torch.log1p`).
- In a `@Differentiable` function `a @ b` may be batched (`[b, h, n, d] @ [b, h, d, m]`, or one side broadcast): gradients come back in each operand's own shape. Prefer `GELU(exact = true)` when porting PyTorch models (its default); it is as fast as the tanh form.
- In a `@Differentiable` function, `if` statements can assign `var`s, declare `let`s and `var`s and hold loops and other `if`s; a branch holds no `return`. `break` and `continue` may go anywhere in a loop's `if` statements, not inside an `if` expression. A tensor on a mesh made inside a branch needs a value of its kind named in that `if`, or the branch to name the `Mesh` itself.
- A chain of element-wise operations written as one expression on `Tensor<f32>` or `DeviceTensor` values, `(a * b + k).tanh() - a`, is computed in one pass (one kernel on a device) with no tensor in between; nothing to mark. A `let` in the middle ends the chain; a call of a function whose body is one such expression does not. Operations chosen by loops and conditions: `var y = deferred(x)` (`import tensor.{deferred}`), the same operators, then `y.value()` (CPU tensors).
- `@Fused fun f(a: Tensor<f32>, b: Tensor<f32>, s: f32): Tensor<f32> = (a * b + s).tanh()` runs the body as one loop over the elements, compiled through MLIR when its tools are found. Parameters: tensors of one shape and scalars of their element type. Result: one tensor, or a tuple of them from the same loop (`: (Tensor<f32>, Tensor<f32>) = (a * s, a + b)`). Body: `let`s and the result, made of `+ - * /`, literals, `exp`, `log`, `log1p`, `tanh`, `sqrt`, `sin`, `cos`, `abs`, `relu`, `neg`. A result may end in `sum()` or `mean()` (`: Tensor<f32> = ((a - b) * (a - b)).mean()`), which gives a tensor of no dimension, or in `sum(axis)` or `mean(axis)` with the axis a number literal and an optional `keep = true` (`(d * d).sum(-1)`), all along the same axis; nothing is computed from a sum in the function. The tensors may all be `RaggedTensor`s with the same rows: an element-wise result is then a `RaggedTensor`, and a result may end in `rowSums()` or `rowMeans()`, a `Tensor` with one item per row. Not `@`, `var`s or loops. Its `f32` `exp` and `tanh` give the same bits as `tensor`'s, compiled or not, and its `f32` `log` and `log1p` are vector polynomials too.
- `v.bits<i32>()` reads each lane's bits as another type of the same size (an `f32`'s representation, or `n.shl(23).bits<f32>()` for 2^n); `convert<U>()` converts values instead. In a training loop call `model.backwardParameters(loss.grad)`: it skips the input gradient of the first layer, which `backward` computes.
- In `ml`, recurrent models use `GRU`/`LSTM` (`run(x)` gives the outputs, then the last hidden state, and for `LSTM` the last cell state) or step a `GRUCell`/`LSTMCell` with `stepApply`; attention over other keys and values is `attention.attend(q, k, v, mask)` with `causalMask(n)` or `paddingMask(lengths, steps)` (a mask is added to the scores), and `TransformerDecoderLayer` runs with `decode(target, memory)`, not `forward`.
- In `ml`, a layer applied more than once before `backward` (an unrolled recurrence, a shared encoder) uses `let (y, back) = layer.apply(x)` and `back(dy)`, or `Tape` (`tape.apply(layer, x)`, `tape.addGrad(step, g)`, `tape.backward(dy)`): `forward`/`backward` keep only the last call.
- `ml` names layers as `torch.nn` does, with PyTorch's arguments in camel case: `nn.LeakyReLU(negative_slope=0.2)` is `LeakyReLU(negativeSlope = f32(0.2))`, `nn.LogSoftmax(dim=1)` is `LogSoftmax(1)`, `F.glu` is `glu`; a SwiGLU written with `chunk(2)` is `SwiGLU(dim)`. Float arguments are `f32`.
- An `ml` loss returns its value and gradients, never a tensor to call `backward` on: `let loss = l1(y, target)` then `model.backward(loss.grad)`; losses of several inputs (`marginRanking`, `tripletMargin`, `cosineEmbedding`, `gaussianNll`) return a `MultiLoss` whose `grads` follow the argument order. PyTorch's `reduction="sum"` is `reduction = Reduction.Sum`.
- `ml` optimizers spell PyTorch's arguments out: `lr` is `rate`, `betas=(0.9, 0.99)` is `beta1 = f32(0.9), beta2 = f32(0.99)`; a schedule is made over the optimizer and its `step()` sets the rate (`let sched = StepLR(opt, 30)`, then `sched.step()` each epoch); `ReduceLROnPlateau` steps with the metric.
- `ml` convolutions take PyTorch's options by name: `padding="same"` is `padding = SAME`, `bias=False` is `useBias = false` (a field is named `bias`), `padding_mode="reflect"` is `paddingMode = PaddingMode.Reflect`; a kernel is one `Int` for every dimension.
- `ml` pooling takes PyTorch's options by name (`ceil_mode=True` is `ceilMode = true`); there is no `return_indices`: read `pool.indices` after `forward`. `interpolate` and `Upsample` take `mode = Interpolation.Bilinear` (an enum, not a string) and `scaleFactor = f32(2)`.
- `ml.scaledDotProductAttention` takes an additive `mask` (0 or `MASKED`), not a boolean one; its gradients come from `scaledDotProductAttentionApply`, whose pullback gives `(dq, dk, dv)`.
- `ml` recurrent layers are batch first; sequences of different lengths go through `layer.runPacked(packPadded(x, lengths))`, and `GRU` and `LSTM` take `bidirectional = true` by name (it comes after `seed`).
- An `ml.Embedding(..., sparse = true)` puts its gradient in `sparseGrad` (a `RowGradient`), not `weight.grad`: step it with `SparseAdam`, whose `zeroGrad()` clears it.
- To fine-tune part of an `ml` model, `freeze(layer)` and build the optimizer over `trainable(model)`; PyTorch's `requires_grad_(False)` has no other spelling. A `Pruning` from `l1Unstructured` needs `apply()` after each optimizer step.
- `ml` quantization follows PyTorch to the bit: scales are `f32` values, rounding goes half to even, and `QuantizedLinear.fromLinear(linear, bits = 4, groupSize = 128)` keeps a QAT model's weights as `qat.quantized()` gives them.
- `ml`'s functions (`normalize`, `cosineSimilarity`, `gridSample`, `gumbelSoftmax`...) return `(result, pullback)` as a layer's `apply` does: `let (y, back) = normalize(x)`, then `back(grad)`; two-input ones give a pair of gradients.
- In `src/std/tensor` and `ml`, prefer the in-place methods in training loops (`accumulate`, `scaledAdd`, `scaleBy`, `fill`, `adamApply`): a training step should make no new tensor for its parameters and gradients. `text.localAlignmentScore`/`globalAlignmentScore` and `math.dtw` are SIMD wavefront kernels: use them instead of hand-written DP loops.
- A registry by name (Python's `@register("relu")` pattern) is injection: mark each class `@Component @Named("relu")`, and a component taking `Map<String, any Activation>` from `wire<T>()` receives them all by name (`List<any Activation>` without names). There is no `@Register`.
- Zip archives: `import dovy.compress.zip.{ZipReader, unzip, unpackZip, writeZip}`; `ZipReader.open(path)?` reads only the directory, `zip.read(entry)?` / `zip.readFile(name)?` one entry (CRC checked); `unzip(bytes)?` gives `Map<String, Bytes>`. The HTTP client follows `HTTPS_PROXY`/`HTTP_PROXY`/`NO_PROXY` by default; `Client(proxy = Proxy.none())` or `Proxy(https = "http://host:3128")` to choose.
- Media for models: `image.read(path)?` (PNG, baseline JPEG) gives an `Image` value (`toTensor(channelsFirst = true)`, `resize(img, w, h, Filter.Area)`, `image.writePng`); `audio.read(path)?` (WAV, FLAC) gives an `Audio` of interleaved `f32` samples (`mono()`, `resample(a, 16000)`, `stft`, `melSpectrogram(a.samples, a.rate)`, `audio.writeWav`/`writeFlac`); `video.Ffmpeg()` drives the `ffmpeg` program (`info`, `frames(path, every = 10, size = (224, 224))`, `eachFrame { i, img -> more }`, `audio`, `write`). Progressive JPEG is refused.
- A block sent to another node (`on.run(node) { ... }`) cannot capture function values; it calls named functions, which every node has. Import the types it captures and returns in its file (`import dovy.ai.ml.{WorkerResult}`), even when they are only inferred. To train an `ml` model on a cluster use `ml.cluster.DataParallel`: `trainer.step(x, y) { node, job -> on.run(node) { runJob(makeNet(), job, lossOf) } }?`, plus `trainer.save(path)` and `trainer.resume(path)`. The workers keep the run and add the gradients up between themselves, so the caller's `net` is stale until `trainer.pull()?` (`save` pulls). `ml.cluster.SyncBatchNorm2d` in the model gives the whole batch's statistics; `trainer.stepLoaded(batch, rows) { node, job -> on.run(node) { runJob(makeNet(), job, lossOf, data = load) } }` has the workers load their rows with a named `fun load(r: Rows): (Tensor<f32>, Tensor<f32>)`. Tensor parallelism: build the model with `ColumnLinear`/`RowLinear` and train with `TensorParallel(on, shards, adam(rate = ...))` and `{ node, job -> on.run(node) { runShard(job, makeNet, lossOf) } }`; pipelines: `PipelineParallel(on, stages, sgd(...), micro = 4)` with `runStage(job, makeStage, lossOf)` and `fun makeStage(i: Int): any Layer`. `ShardedAttention(size, heads, seed = s)` is `MultiHeadAttention` split by heads; `replicas = 2` adds data parallelism, `PipelineParallel(shards = 2)` tensor-parallel stages; `save(path)` and `resume(path)` keep the optimizer state. `DataParallel(..., zero = 3)` shards optimizer state, gradients and parameters across the workers (1 and 2 shard less); `PipelineParallel(stages = 4, chunks = 2)` runs interleaved 1F1B, two stages per node; sequence parallelism wraps the TP layers with `SequenceSplit()` ... `SequenceGather()`, uses `ColumnLinear(..., sequence = true)`/`RowLinear(..., sequence = true)` and `SequenceShared(LayerNorm(n))`.
- `@NoAlloc` and `@NoFail` make the compiler prove a function never allocates, or never fails, through every call; in a `@NoFail` function use `wrappingAdd` and the like (plain `+` may overflow), loop with `for x in xs` or over a range, and avoid `xs[i]` with an `i` the compiler cannot prove in range. Both can stand before a function type (`f: @NoFail (Int) -> Int`), which a marked function needs for a parameter it calls.
- Events in a transaction: `@On` handlers run after commit; `@On(phase = Phase.BeforeCommit)` inside it (failure rolls back), `Phase.AfterRollback`, `Phase.AfterCompletion` (`import dovy.events.{On, Phase}`).
- ORM composite key: `value LineKey(orderId: Int, line: Int)`, `@Id @Embedded key: LineKey`, `Crud<OrderLine, LineKey>`; relations to it name an `@Embedded` field of that type: `@HasMany(by = "line")` with `@Embedded line: LineKey` on the child.
- In a `test` block, `test` holds that test's fakes: `let clock = test.clock` puts a virtual clock in place for the rest of the test (`clock.advance(1h)` moves it; a sleep waits for it), `test.realClock()` puts the real one back, and with `import dovy.sql.{database, conflict}`, `test.database()` is a fresh in-memory database with `migrations/` applied and `test.conflict(db)` makes its next write conflict. A test that never asks for `test.clock` keeps the real clock. `test.env.set("PORT", "9090")` / `remove` / `clear()` change what `os.env`, config and started programs see; `test.random(seed = 42)` makes `math.Random()` (no seed), `Uuid.v4()`/`v7()` (and `crypto.random` with `crypto = true`) repeat.
- Random numbers: `import dovy.math.{Random}`; `Random(seed = 7)` repeats everywhere, `Random()` draws its seed (`startSeed`); `below(n)`, `between(a, b)`, `double()`, `bool()`, `gaussian()`, `pick(list)` (T?), `shuffled(list)`, `sample(list, k)`, `bytes(n)`. Never for secrets: use `crypto.random`.
- In tests, other machines are refused (`test.network.allow("host:port")` opens one, `refuse` closes one); `test.http.on("GET", url).returns(200, body)` / `.fails(msg)` answers `http` and `@HttpClient` calls, `test.http.requests` records them; `import dovy.fs.{disk, realDisk}` then `test.disk.write(path, text)` gives the test its own in-memory disk.
- Test doubles are generated by the compiler, in test code only (a `test` block or a `_test.dovy` file): `let m = mock<Mailer>()` for a trait or a class (`mock<Mailer>(relaxed = true)` answers unplanned calls with empty values; a strict one fails them), `m.returns(Mailer.send, Ok(()))`, `m.fails(Mailer.send, "down")`, `m.answers(Mailer.send) { call -> ... }`, each with an optional `where = { it.to == "ada" }` (the last matching one wins); `m.calls(Mailer.send)` is a list of records with one field per parameter (`[0].to`), `m.calls()` every call, `m.assertNoOtherCalls()`, `assertCallOrder(a.calls(A.open), b.calls(B.write))`. `spy(Ledger())` is the real object, recorded and stubbable the same way. `stub(fetchRate) { from, to -> Err(Timeout()) }` replaces a top-level function and `stub(settings, Settings(...))` a `lazy let` until the test ends. Values and enums are never mocked. With `import dovy.http.{StubServer}`, `use api = StubServer.start()?` is a real HTTP server on a free port: `api.on("GET", "/rates").returns(200, body)` (`.after(50ms)`, `.fails()`), `api.url`, `api.requests`, `api.requestsTo("GET", "/rates")`, `api.unmatched`.
- Notebooks: `dovy jupyter install` adds Dovy to Jupyter. A cell is top-level statements with no `main`; it runs once, and later cells see its values, `var`s, open `use` resources and `TaskScope.root` tasks. The last expression is shown; `jupyter.Rich` (`fun richDisplay()` calling `jupyter.html`, `svg`, `png`) shows a type your way.
- Scripts at run time: `import dovy.script.{ScriptHost, ScriptApi, ScriptValue, Allow, Limits, HostCall}`; `ScriptApi("shop", version = 1).function("ordersOf", ["customer: String"], result = "Int", call = f)` where `f(call: HostCall): Result<ScriptValue, String>`; `ScriptHost(api = api, allow = Allow(packages = ["math"]), limits = Limits(time = 100ms))`, then `host.load(path)?` or `host.compile(name, source)?` (checked before anything runs), `script.call("fn", [ScriptValue.int(3)])` and `host.eval("a * b", ["a": ScriptValue.int(2), "b": ScriptValue.int(3)])` give `Result<ScriptValue, ScriptFailure>`. Script source written inside a Dovy string escapes its own interpolations (`"\${x}"`). A script names its API version on a first line: `// script: shop 1`. The default `Engine.Auto` runs a script in the compact interpreter when it can; one using classes, traits, tuples or generics goes to the full engine (`dovy script-worker`, the compiler's front end and MIR interpreter, found through `DOVY_SCRIPT_WORKER` or the `PATH`), which needs every field and parameter of the `ScriptApi` typed (`.record("Order", ["customer: String", "total: Int"])`); `ScriptHost(engine = Engine.Full)` forces it, `script.engine` says which ran.
- Web pages: `dovy serve site` serves `site/x.dovy` at `/x` (a script with `import page`: `page.query`, `page.form`, `page.param`, `page.escape`, `page.redirect`, `page.session`/`setSession`; what it prints is the response) and every other file as is; `data/`, `private/`, `site.toml`, `cgi-bin/` and dotfiles are never served; `--fastcgi HOST:PORT` for nginx/Apache, CGI when started by a web server. A page that is mostly HTML is a template `x.dhtml`: `{{ v }}` writes `v` escaped (no `page.escape`), `{{{ v }}}` raw, `{% if c %}`/`{% else %}`/`{% for x in xs %}`/`{% end %}` wrap HTML, `{% include "_header.dhtml" %}` puts in a part (names starting with `_`; it sees the page's variables), `{% code %}` holds any Dovy, `{# #}` is a comment; `import page` is implied, and a function in a template reads only `const`s, not the page's `let`s.
- Interfaces with `ui` (`@View fun Name(...)`): the compiler rejects three mistakes. A component called by each turn of a loop needs `key = item.id` (or `key(item.id) { ... }` inside the loop). `ambient<T>()` needs a `provide(value) { ... }` of a `T` above every path from the window's content (`render { }`, `openWindow { }`), or `ambientOr(default)`; `theme()` always has one. `Modifier.weight(...)` goes only on a child of a `Row` or `Column`, `Modifier.span(...)`/`Modifier.cellAt(...)` only on a child of a `Grid`, never in a `Stack`, `Box`, `Flow`, `Scroll` or lazy list.
- Fluent assertions need no import: `assertThat(xs).hasSize(3).containsExactly(1, 2, 3)`, `assertThat(text).startsWith("a")`, `assertThat(x).isNotNull().isEqualTo(5)`, `assertThat(r).isOk()`, `assertThat { f() }.failsWith("msg")` (the block must have a type: not just `fail(...)`), `assertThat { find(9) }.failsAs<NotFound>()`, `assertThat(a).usingRecursiveComparison().ignoringFields("id").isEqualTo(b)`, `assertThat(a).isEqualToIgnoring(b, "id")`, `softly { ... }` or `@Softly` on the test for every failure at once. `import dovy.format.json.{isEqualToJson}`, `import dovy.fs.{exists, hasContent}`, `import dovy.ai.tensor.{hasShape, isCloseTo}` add the checks of those packages. Own checks: `extend Subject<T> { pub fun isPaid(): Subject<T> { ...; failWith("..."); return self } }`.
- Performance tests: `import dovy.observe.perf.{measure, consume, assertNoAllocation, assertMaxAllocations, memoryDelta}`; `assertNoAllocation { total(xs) }`, `let r = measure(runs = 200) { parse(text) }` then `r.allocationsPerRun`, `r.median`, `r.p99`; `memoryDelta { ... }.liveBlocks == 0` checks for leaks. `bench "name" { measure("label") { consume(f(x)) } }` blocks run with `dovy bench` (release, one at a time); `dovy test` skips them; `dovy bench --save baseline`, then `dovy bench --check` fails when one got slower or allocates more. `measureFor(1s) { }` runs for a time, `measureFibers(64) { }` from 64 fibers; `assertWithin(200us, m)` checks in release builds only. Allocation counts are exact; short strings are stored inline and allocate nothing.
- The runtime's own counters: `import dovy.runtime`, then `let s = runtime.stats()` (always on, every build): `s.memory` (`allocatedBlocks`, `freedBlocks`, `liveBlocks`, `liveBytes`, `classes` by size), `s.cycles`, `s.fibers` (`started`, `finished`, `live`), `s.scheduler` (`switches`, `steals`, `blockingCalls`), `s.locks` (`waits`, `channels`, `conditions`, `tasks`), `s.io`, `s.process` (`residentBytes`, `cpuTime`), `s.build`. Counters only grow: compare two snapshots. For Prometheus: `Server(port = 8080, metrics = true)` serves `/metrics` with the runtime's counters (`process_*`, `dovy_*`), or call `metrics.runtime()` once and `metrics.render()`. Also `metrics.summary`, `metrics.nativeHistogram`, `metrics.info`, and `push.push(gateway, job)` of `metrics.push` for batch jobs.
- A program that runs (macOS, Linux; dev and release, no flag): `dovy monitor` lists them, `dovy monitor PID --once` shows one, `--stacks` prints the stack of every fiber (find a deadlock with it), `dovy profile cpu|wall|locks|memory PID --for 10s` records it, `dovy profile dump PID` reads the flight recorder (`[profile] flight-recorder = false`, or `{ rate = 50, size = "8 MB" }`, in `dovy.toml`). A program that ran 10 s or more and fails says where it left its flight recording: read it with `dovy profile show FILE`.
- GPU kernels: `import dovy.ai.gpu.{Device, GpuSlice, Thread}`, then `@Kernel fun saxpy(thread: Thread, a: f32, x: GpuSlice<f32>, y: GpuSlice<f32>) { let i = thread.global.x; if i < x.count { y[i] = a * x[i] + y[i] } }`. The first parameter is always the `Thread`; there is no global `thread`, no `saxpy.launch(...)` and no `inout` slice. Launch with the generated `launchSaxpy(2.0, x.slice, y.slice, on = dev, threads = n, block = 256)?` where `dev = Device.best()?` (CUDA, else the CPU) and `x = dev.upload(list)?` / `dev.allocate<f32>(n)?`, read back with `y.download()?`. Kernels use numbers, `@Layout(C)` values, `GpuSlice` and helper functions; strings, lists, classes, recursion and lambdas are refused. Generic code reading `Ptr<T>` writes `T: CLayout`.
- Training on GPUs (`ml.device`): `let net = onDevice(model, Device.best()?)?`, `let opt = DeviceAdam(net.parameters(), rate = 0.001)`, then each step `let made = crossEntropy(net.forwardFrom(x), DeviceIds(labels, [labels.count], net.device))`, `net.backwardParameters(made.grad)`, `opt.step()`; `net.pull()` brings the parameters back. `dev.useMixedPrecision(kept = true)` keeps what the backward pass reads in `bf16`, in half the memory. On several: `Device.all()` lists the GPUs (`info.open()?`), `replicasOn(model, devices) { ps -> DeviceAdam(ps, rate = 0.001) }?` keeps a replica on each, and `team.step(rows) { r -> ... }?` takes one step with their gradients averaged (`r.net`, `r.share(x)` for a tensor, `r.shareOf(labels)` for a list, `r.rows`).
- Inside a `@Kernel` call the math methods as anywhere (`x.exp()`, `x.tanh()`, `x.pow(y)`, `x.erf()`, `y.atan2(x)`, on `f32` and `f64`): they compile for CUDA and Metal. `gamma`, `lnGamma` and any other C call in a kernel are compile errors; Metal has no `f64`, so keep Metal kernels in `f32`.
- A block's shared memory in a kernel is `let tile = thread.shared<f32>(256)` (a `GpuSlice`, the count a constant) and its barrier `thread.sync()`; call both in the kernel's own body, not in a helper, and launch a multiple of the block size. Not `__shared__`, `__syncthreads()` or `gpu.shared`. The `gpu` package's own `matmul`, `softmaxRows` and `layerNormRows` take row-major `f32` `GpuSlice`s and the sizes (`matmul(a.slice, b.slice, c.slice, m, k, n, on = dev)?`). Fused attention is `gpu.attention(q, k, v, out, lse, batchHeads, seqQ, seqK, dim, causal, on = dev)?` (head size up to 128; `lse` feeds `gpu.attentionBackward`).
- Choosing code per device: `dev.has(Feature.Tma)`, `dev.cuda?.computeCapability` (`null` off CUDA), and `gpu.Op<A, R>(name, reference)` with `op.impl(Backend.Cuda, f, minCapability = Capability(9, 0))`, then `op.call(a, on = dev)`; `Device.cuda()` is `Device.openCuda()`. Declared on the functions instead: `@Kernel(variantOf = "scale", on = "Cuda", minCapability = "sm_90")` (same parameters as `scale`, run by `launchScale` on such a device), `@Op fun f(...)` with `@OpImpl(of = "f", on = "Metal")` and `@OpGrad(of = "f")`, called as `fOn(..., on = dev)` or `fOp()`; the arguments are strings. `dovy test --device cuda` compares each variant with its portable kernel; `dev.compareVariants()` does in a program. Kernels already in CUDA C++, HIP or Metal: `[gpu] sources = ["kernels/f.cu"]` in `dovy.toml`, then `dev.built("package.f")?.launch("f", args, blocks = n, block = 256)?` (`use args = Args()`, `args.slice(x.slice)`, `args.value(f32(2))`). A `@BackendOnly(on = "Cuda")` function is callable only from code of that backend.
- Warp, wave, SIMD group and subgroup operations: `import gpu.metal`, then `metal.sum(x)`, `metal.lane()`, `metal.any(c)`, in a variant `on = "Metal"` only; `gpu.cuda` (`shuffle`, `shuffleXor`, `ballot`, `clock`), `gpu.rocm` (`readLane`, `readFirst`), `gpu.vulkan` and `gpu.webgpu` alike.

## Reading rows with SQL

- `db.query(sql, params)?` returns a `sql.Rows`: `.rows` is a `List<List<SqlValue>>`, one list per row with its columns in the order of the `select`, `.columns` their names and `.count` the number of rows. There is no `row["what"]` and no `row.what`: read `row[0]`, or `row[i]` with `found.column("what")`, an `Int?`.
- A column is a `SqlValue`: `Null`, `Integer(Int)`, `Real(f64)`, `Text(String)` or `Boolean(Bool)`. Take the value out with `match`; `.show()` gives a text for a log, with quotes around a `Text`. Parameters are `SqlValue`s too, one per `?`.
- `db.execute(sql, params)?` is for statements that return no rows: `.rows` is how many it changed, an `Int`.

```kotlin dovy
import dovy.sql
import dovy.sql.{SqlValue, Migration}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table notes (id integer primary key, what text not null, stars integer)")])?
    db.execute("insert into notes (what, stars) values (?, ?)", [SqlValue.Text("tea"), SqlValue.Integer(5)])?
    db.execute("insert into notes (what) values (?)", [SqlValue.Text("milk")])?

    let found = db.query("select what, stars from notes order by id", [])?
    print("${found.count} rows of ${found.columns}")
    for row in found.rows {
        let what = match row[0] {
            SqlValue.Text(s) -> s
            else -> ""
        }
        let stars = match row[1] {
            SqlValue.Integer(n) -> "$n stars"
            SqlValue.Null -> "no stars"
            else -> row[1].show()
        }
        print("$what: $stars")
    }
    return Ok(())
}
```

```text
2 rows of [what, stars]
tea: 5 stars
milk: no stars
```

## Transactions and loaded rows

- `@Transactional` on a method of a class with a `sql.Database` field, returning a `Result`: it commits on `Ok` and rolls back on `Err` or a failure. A method called inside another joins its transaction; when it fails, the whole transaction rolls back, even if the caller handles the error.
- `propagation = Propagation.RequiresNew` runs in a transaction of its own, on a second connection: what it commits stays when the caller rolls back, and it does not see what the caller has not committed. `Propagation.Nested` rolls back alone, on the caller's connection.
- `isolation = Isolation.Serializable` (or `RepeatableRead`, `ReadCommitted`) gives that level or a stronger one, or an error: never less. `timeout = 5s` rolls back and returns an `Err` of the kind `TimedOut`. `@Retry(times = 3)` above it runs the whole transaction again after a conflict. Do not write `begin` or `commit` inside.
- A relation read with `@Load("orders")`, `repo.load(c, "orders")` or `query().load("orders")` is its rows: `c.orders`, not `c.orders.value`. Reading one that is not loaded does not compile.

```kotlin dovy
import dovy.sql
import dovy.sql.{SqlValue, Migration}

value NoStock(message: String) : Error

class Shop(db: sql.Database) {
    fun add(what: String): Result<Unit> {
        db.execute("insert into notes (what) values (?)", [SqlValue.Text(what)])?
        return Ok(())
    }

    @Transactional(isolation = Isolation.Serializable, timeout = 5s)
    pub fun order(): Result<Unit> {
        add("order")?
        audit("order tried")?
        return Err(NoStock("no stock"))
    }

    @Transactional(propagation = Propagation.RequiresNew)
    pub fun audit(what: String): Result<Unit> = add(what)
}

fun main(): Result<Unit> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table notes (id integer primary key, what text not null)")])?
    let shop = Shop(db)
    print(shop.order())
    for row in (db.query("select what from notes")?).rows {
        print(row[0].show())
    }
    return Ok(())
}
```

```text
Err(no stock)
'order tried'
```

## Data shared between services

- The owner decides who may copy a table, each consumer where its copy goes. (1) The owner's `config/app.toml` lists the databases it shares with: `[subscribers.billing]` with `password = "${env:BILLING_SYNC_PASSWORD}"`, read into a `subscribers: Map<String, dovydb_replicate.Subscriber>` field of its `@Derive(Config)` type. (2) The owner's type names who may copy it: `@Published("customers", version = 1, to = ["billing", "shipping"])` with `@Table("customers")` (or `query = "select ..."`, any query with joins and groups; a long one as a `"""` string or a `const`); every name in `to` must be listed in `[subscribers]` or the build fails. At start it runs `customerV1Publication()` (`create or replace publication ... to billing, shipping as select ...`) and serves with `PgServer.start(db, users = subscriberUsers(cfg.subscribers), replication = { Publisher() })`. (3) The consumer names the source and its own table: `@Table("customers") @Replicated(from = "accounts", publication = "customers", version = 1, filter = "active", maxLag = 5s)` on a value whose fields are the columns it keeps (`@Computed("lower(email)")` for computed ones), runs `billingCustomerSubscription(url, "password_from = 'env:ACCOUNTS_SYNC_PASSWORD'")` with the URL's user being the name the owner gave it (`postgresql://billing@accounts-db:5432/accounts`), then `Replications.start(db)`. Its repositories extend `sql.Repository` (read-only), never `Crud`.
- A database removed from `to` is cut off at its next batch; a server started without `users` serves only publications granted to `public`. `dovy doc --data --with ../billing -o datamap.html` draws every service's tables, publications and copies as one zoomable HTML page.

## Who may call a route

- Import from `security`: `import dovy.security.{Security, Principal, Auth, Public, Allow}`. Then every route of every `@Controller` needs `@Auth`, `@Auth(role = "...", scope = "...", permission = "...")`, `@Allow(...)` or `@Public`, on itself or on its class; one with none does not compile. A route's own annotation replaces its class's.
- `@Owned(by = "customer")` on a `@Table` type: its repository reads and writes the caller's rows only (write `import dovy.security` as well as `import dovy.security.{Owned}`). `security.asSystem("why") { ... }` reaches all rows; `@Query` methods on such a type work only inside it.
- `@Allow(owner = "order.customerId")` names a parameter, or on a `@Get` the returned value by its type's name in lower case. `@Allow(rule = "canRefund")` names a function taking the `Principal` and any of the route's parameters by name. Both take plain string literals.
- Serve `Security([authenticators]).protect(OrderApi())`, never the controller itself: the server refuses routes with rules that nothing protects. Routes written by hand go in `security.Routes().get("/health", Rule.public()) { ... }`.
- Bearer tokens: `Security([bearer(JwtVerifier(issuer = "...", audience = "...", algorithm = JwtAlgorithm.Rs256, keys = KeySource.discover("https://...")))])`. Never check a JWT by hand.
- Browser sessions: `let sessions = Sessions(memorySessions())` (or `sharedSessions("name")` over `cache.useStore`), `Security([sessions.authenticator()])`, then `sessions.signIn(request, Principal(id), response)` after checking the password, and `sessions.signOut(request, response)`.
- `protect` refuses cross-site `POST`, `PUT`, `PATCH`, `DELETE` and sockets, and adds the security headers; add no CSRF token. In a test, a request with a session cookie that changes something needs the header `Sec-Fetch-Site: same-origin`. Inline scripts need `nonce="${cspNonce()}"`. Other origins: `Security(..., defences = Defences(cors = Cors(["https://app.example.com"])))`.
- API keys: `ApiKeys({ id -> recordOrNull }, prefix = "shop")`, `.create(owner, scopes, lasts = 90d)` gives `key` (show once) and `record` (store), `.authenticator()` for `Security`. One-time codes: `SecondFactor(Totp("Shop"), store).check(userId, secret, typed)` is `Accepted`, `Wrong` or `Locked`; do not call `Totp.accepts` without counting attempts.
- Signing in elsewhere: `OidcLogin(issuer, clientId, clientSecret, redirect = "...", store = ...)` with `begin(request)` and `finish(request)`; the id to keep is `back.id`. Passkeys: `Passkeys(domain, name, store = ...)` with `offer`, `register`, `challenge`, `verify`.
- Passwords: `Passwords().hash(password)` to store, `PasswordSignIn({ login -> accountOrNull }, store).check(login, password)` is `SignIn.Accepted(principal)`, `Wrong` or `Locked`; `Account(principal, storedHash)`. Do not compare hashes by hand.
- Settings: `import dovy.security.settings`, `settings.load()?` reads `[security]` of `config/app.toml` (`authentication = ["session", "bearer"]`, `[security.bearer]`, `[security.session]`, `[security.oidc.NAME]`) and gives `.security`, `.sessions` and `.login("NAME")`. `dovy explain security FILE` lists every route with its rule; `dovy security key new --owner ID` makes an API key.
- Mutual TLS: `TlsServerConfig(..., clients = TrustStore.fromPem(authority))` with `Security([mutualTls()])`; a client sends `TlsConfig(certificate = TlsIdentity.fromPem(chain, key)?)`. Opaque tokens: `introspected(Introspection(url, clientId, secret, audience = "..."))`.
- Company logins are packages: `security_ldap` (`LdapSignIn(LdapServer(host), base, store).check(login, password)`, filters are values such as `Filter.Equal("uid", login)`), `security_saml` (`SamlLogin(provider, entityId, redirect, store)` with `begin`/`finish`) and `security_kerberos` (`KerberosSignIn("HTTP/host@REALM", keytab, store).negotiate(overHttps = true)`).
- Tests: `asUser("ana", roles = Set.of(["admin"])) { ... }`, `routerAs(security, app, principal)` for requests, and `everyRoute(security, app, open = ["GET /health"])`.
- The caller is `Principal.current()` (null when nobody), or a route's `by: Principal` parameter. Tests and jobs use `actingAs(Principal("ana")) { ... }`.

## Where to read more

- The language guide: https://dovy.cc/docs/08-language-guide.html
- The specification, chapter by chapter, as Markdown: https://dovy.cc/llms.txt lists every page
- Everything an assistant needs in one file: https://dovy.cc/llms-full.txt
- The source, the standard library (`src/std/`) and thousands of conformance programs (`tests/conformance/`): https://github.com/nassimus26/dovy

## In this repository

- The spec is the authority: `SPEC.md` and `spec/NN-*.md` (chapter 22 is the grammar, 25 the semantics). The prelude is `src/compiler-rs/dovy_hir/src/prelude.dovy`; the standard library is `src/std/`.
- Thousands of small programs with their expected output are in `tests/conformance/run/` (and the expected errors in `tests/conformance/errors/`): grep them for a working example of any feature before guessing.
- A member that says "is not compiled yet" is specified but not built: find another way rather than working around the compiler.
- Check a file quickly with `dovy check FILE` or run it with `dovy run FILE` (build `dovy` with `cargo build -p dovy_cli --bin dovy`).
