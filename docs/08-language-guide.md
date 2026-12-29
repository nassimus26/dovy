# Language guide

This guide is a compact tour of the whole language, for readers who already program. Every program on this page is run against the compiler by the documentation's tests. The [tutorials](../tutorials/README.md) teach the same things step by step, and the [specification](../SPEC.md) gives the exact rules.

## Values, variables and types

`let` names a value that does not change and `var` a variable. Types are inferred, and written after a colon when you want them.

```kotlin dovy
fun main() {
    let name = "Ada"
    var visits = 1
    visits += 1
    let ratio: f64 = 2.0 / 3.0
    let big: Int = 9_000_000_000
    let small = i8(100)
    print("$name visited $visits times, ratio ${ratio > 0.6}, $big, $small")
    print("${name.byteCount} bytes, upper ${name.upper()}")
}
```

```text
Ada visited 2 times, ratio true, 9000000000, 100
3 bytes, upper ADA
```

- A `let` may get its value later, once on each path, when that is clearer than a nested expression. The compiler checks that it is assigned before every read and never twice.

```kotlin dovy
fun main() {
    let score = 72
    let grade: String
    if score >= 90 {
        grade = "A"
    } else if score >= 60 {
        grade = "B"
    } else {
        grade = "C"
    }
    print(grade)
}
```

```text
B
```

- Integers are `Int` (64 bits), `i8` to `i64`, `u8` to `u64`; floats are `f64`, `f32`, `f16` and `bf16`.
- Floats have the usual functions as methods, with no import: `x.sqrt()`, `x.exp()`, `x.log()`, `x.sin()`, `y.atan2(x)`, `x.floor()`, `x.round()`, `x.gamma()`, `x.erf()`, `x ** y` and the others of the C math library; `math` gives `PI`, `TAU`, `E` and the aliases `π` and `τ`.

```kotlin dovy
import math.{PI}

fun main() {
    let r = 2.0
    print((PI * r ** 2.0).round())
    print((PI / 2.0).sin())
    print(10.0.log10())
}
```

```text
13
1
1
```

- Integer overflow and division by zero stop the program with a clear failure, and conversions that would lose the value fail too. When another behaviour is wanted, say so: `h.wrappingMul(p)` wraps around (hashes, checksums), `a.checkedAdd(b)` gives null when the sum does not fit, `level.saturatingSub(1)` stops at the end of the type; each also for `Add`, `Sub` and `Mul`, on every integer type.
- `String` is UTF-8; `"$x"` and `"${expr}"` interpolate, and a format specification after a colon pads, aligns, rounds and groups: `"${price:.2}"`, `"${total:>12,.2}"`, `"${name:<10}"`, `"${n:08b}"`.

```kotlin dovy
fun main() {
    for (item, price) in [("tea", 3.5), ("cake", 12.25)] {
        print("${item:<6}${price:>8.2}")
    }
    print("${1234567:,} ${255:x} ${7:03}")
}
```

```text
tea       3.50
cake     12.25
1,234,567 ff 007
```

`type` gives a type another name, which is the same type under it. It may take type parameters, and calling it makes the type it names:

```kotlin dovy
type Headers = Map<String, List<String>>
type Pair<T> = (T, T)

fun swap<T>(p: Pair<T>): Pair<T> = (p.1, p.0)

fun main() {
    var headers = Headers()
    headers["accept"] = ["json"]
    print(headers)
    print(swap((1, 2)))
}
```

```text
[accept: [json]]
(2, 1)
```

## Functions

Functions take named and default arguments, and a function of one expression is written with `=`.

```kotlin dovy
fun area(width: f64, height: f64 = 1.0): f64 = width * height

fun greet(name: String, greeting: String = "Hello"): String {
    return "$greeting, $name"
}

fun main() {
    print(area(3.0))
    print(area(2.0, height = 5.0))
    print(greet("Bob", greeting = "Hi"))
}
```

```text
3
10
Hi, Bob
```

`if` and `match` are expressions, `for` walks ranges and collections, and `while` loops. A `match` arm can name a `const`, alone or as a range bound, and a label on a loop lets `break` and `continue` leave or resume an outer one.

```kotlin dovy
const PASS = 50
const TOP = 90

fun mark(score: Int): String = match score {
    TOP.. -> "excellent"
    PASS..<TOP -> "pass"
    else -> "fail"
}

fun main() {
    print(mark(95))
    print(mark(PASS))
    rows: for r in 0..<3 {
        for c in 0..<3 {
            if c > r {
                continue rows
            }
            if r == 2 {
                break rows
            }
            print("$r,$c")
        }
    }
}
```

```text
excellent
pass
0,0
1,0
1,1
```

A range is also a value, `Range<Int>` or `Range<Char>`, to keep, pass and step through:

```kotlin dovy
fun main() {
    let hours = 9..<17
    print("$hours ${12 in hours} ${hours.size()}")
    print((0..<100).step(25).toList())
    print(('a'..'e').toList())
}
```

```text
9..<17 true 8
[0, 25, 50, 75]
[a, b, c, d, e]
```

## Classes, values and enums

A `value` is copied like a number and compared by its fields. A `class` is shared by reference. An `enum` lists cases, which can carry data, and `match` must cover every case.

```kotlin dovy
value Point(pub x: Int, pub y: Int)

class Counter(pub var count: Int = 0) {
    pub fun bump() {
        count += 1
    }
}

enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
}

fun area(s: Shape): f64 = match s {
    Circle(r) -> 3.0 * r * r
    Rect(w, h) -> w * h
}

fun main() {
    let a = Point(1, 2)
    print(a == Point(1, 2))
    let c = Counter()
    let same = c
    same.bump()
    print(c.count)
    print(area(Shape.Rect(2.0, 3.0)) + area(Shape.Circle(1.0)))
    let Counter(n) = c
    print(match a {
        Point(0, y) -> "on the y axis at $y"
        Point(x, _) -> "at x = $x"
    })
    print(n)
}
```

```text
true
1
9
at x = 1
1
```

Patterns take values and classes apart by their fields: `Point(x, _)`, and `Counter(n)` reads the fields a class declares in its header.

An enum may hold itself: `enum Expr { Num(value: Int), Add(left: Expr, right: Expr) }` is a tree, and `match` walks it as any enum (`Add(Num(a), b) -> ...`). The compiler stores such a field behind a pointer, so the enum keeps a fixed size; a `value` cannot hold itself, since it is stored in place.

Fields are private unless marked `pub`; `internal` makes a member visible to its whole package. Classes can be `open` and extended, override members and call `super`. A subclass's fields and `init` read the fields it inherits by name, once the parent part has run (a `private` field of the parent stays hidden):

```dovy
open class Shape(pub sides: Int)

class Square(pub length: Int) : Shape(4) {
    pub let perimeter = sides * length
}
```

A `get` property is computed on each read; `set name(v) { }` makes it assignable. A `set` named like a `var` field guards it: it runs on every write, the constructor's, `inc(&x.name)` and a change of a part such as `x.name.add(1)` included, and `field` is the storage. A `lazy let` field is computed the first time it is read:

```kotlin dovy
class Person(pub name: String, pub var age: Int) {
    pub get decade: Int = age / 10
    set decade(d) {
        age = d * 10
    }
    set age(v) {
        require(v in 0..150, "age out of range: $v")
        field = v
    }
    pub lazy let greeting: String = "Hello, $name"
}

fun main() {
    let p = Person("Ada", 36)
    p.decade = 4
    p.age += 1
    print("${p.age} ${p.greeting}")
}
```

```text
41 Hello, Ada
```

A type can declare the types it works with in its body. Inside it they go by their short name; elsewhere they are `Outer.Inner`, and only a `pub` one is seen outside:

```kotlin dovy
class Graph {
    pub value Edge(pub from: Int, pub to: Int)
    var edges: List<Edge> = []

    pub fun link(from: Int, to: Int) {
        edges.add(Edge(from, to))
    }

    pub fun first(): Edge = edges[0]
}

fun main() {
    let g = Graph()
    g.link(1, 2)
    let e: Graph.Edge = g.first()
    print(e.to)
    print(Graph.Edge(3, 4))
}
```

```text
2
Graph.Edge(from=3, to=4)
```

A trait can be declared there too, and goes by the same rules: `Visitor` inside, `Parser.Visitor` outside, as a parent, a bound or `any Parser.Visitor`.

```kotlin dovy
class Parser(source: String) {
    pub trait Visitor {
        fun visit(c: Char): String
    }

    pub fun walk(v: any Visitor): List<String> {
        var out: List<String> = []
        for c in source.chars() {
            out.add(v.visit(c))
        }
        return out
    }
}

class Upper : Parser.Visitor {
    fun visit(c: Char): String = "$c".upper()
}

fun main() {
    print(Parser("ab").walk(Upper()))
}
```

```text
[A, B]
```

`static` members belong to the type, not to each value. A `static const` is computed by the compiler; a `static lazy let` is computed the first time it is read, once. A type has no `static var`: state that changes lives in a `shared class` or an `Atomic` held by a `static lazy let`.

```kotlin dovy
value Color(pub r: Int, pub g: Int, pub b: Int) {
    pub static const BLACK: Color = Color(0, 0, 0)
    pub static lazy let palette: List<Color> = loadPalette()

    pub static fun gray(level: Int): Color = Color(level, level, level)
}

fun loadPalette(): List<Color> {
    print("loading")
    return [Color.BLACK, Color.gray(128)]
}

fun main() {
    print(Color.BLACK)
    print(Color.palette.count)
    print(Color.palette[1])
}
```

```text
Color(r=0, g=0, b=0)
loading
2
Color(r=128, g=128, b=128)
```

## Nullable types and errors

`T?` may be `null`. `?.` reads through it and `??` gives a fallback. Errors are values of `Result<T, E>`, and `?` returns the error to the caller.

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

fun config(): Result<Int, BadPort> {
    let port = parsePort("8080")?
    return Ok(port + 1)
}

fun main() {
    let nick: String? = null
    print(nick?.upper() ?? "no nickname")
    print(config())
    print(parsePort("http"))
    print(parsePort("99999").ok() ?? 80)
    var cache = ["a": 1]
    cache["b"] ??= 2
    cache["a"] ??= 10
    print(cache)
}
```

```text
no nickname
Ok(8081)
Err(BadPort(text=http))
80
[a: 1, b: 2]
```

`x ??= v` sets `x` only when it is null, and on a map adds a key only when it is absent.

A bug, such as an index out of range, is not an error to handle: it is a *failure*, which stops the program with a stack trace. `catchFailure` catches one at a boundary, such as a request handler. When an index may be out of range on purpose, `?[` reads the element as a `T?` instead:

```kotlin dovy
fun main() {
    let args = ["build"]
    print(args?[0] ?? "help")
    print(args?[1] ?? "no target")
}
```

```text
build
no target
```

## Conditions the compiler checks

A condition says what is true of a value. The compiler proves it where it can, refuses the program where it is false, and checks the rest when the program runs.

### On a type

Write the condition after `where`; `it` is the value. It can be about a number, the length of a text or the size of a collection:

```kotlin dovy
type Port = Int where it in 1..65535
type Ratio = f64 where 0.0 <= it and it <= 1.0
type Name = String where it.byteCount in 1..20
type Team = List<String> where it.count > 0

value Server(name: Name, port: Port, load: Ratio = 0.0)

fun leader(team: Team): String = team[0]

fun main() {
    let s = Server("api", 8080, 0.25)
    print("${s.name} listens on ${s.port}")
    print(leader(["Ada", "Grace"]))
    let typed = 70_000
    print((typed as? Port) ?? 8080)
}
```

```text
api listens on 8080
Ada
8080
```

| You write | What happens |
|---|---|
| `let p: Port = 0` | An error when you build |
| `let p: Port = n` | Proved, or checked when the program runs |
| `n is Port` | A test: `n` is a `Port` where it is true |
| `Port -> open(n)` in a `match` | The same test: `n` is a `Port` in that arm |
| `n as? Port` | `null` when the condition is false |

`team[0]` needs no check, because a `Team` is never empty. A class cannot have a condition, but its fields can.

### On data you read

A decoder checks the conditions of the fields, and reports every one that is broken. A `Server` with port 0 is never built:

```kotlin dovy
import json

type Port = Int where it in 1..65535
type Name = String where it.byteCount in 1..20

@Derive(Json)
value Server(name: Name, port: Port)

fun main() {
    for text in ["{\"name\": \"api\", \"port\": 8080}", "{\"name\": \"\", \"port\": 0}"] {
        match json.decode<Server>(text) {
            Ok(s)  -> print("${s.name} on ${s.port}")
            Err(e) -> print(e.message)
        }
    }
}
```

```text
api on 8080
$.name: byteCount must be between 1 and 20; $.port: must be between 1 and 65535
```

### On a function

`requires` is what the caller must respect. `ensures` is what the function promises, where `result` is what it returns and `old(x)` is `x` before the call:

```kotlin dovy
fun average(marks: List<Int>): Int
    requires marks.count > 0
{
    return marks.sum() / marks.count
}

fun take(stock: inout Int, n: Int): Int
    requires 0 <= n and n <= stock
    ensures stock == old(stock) - result
{
    stock -= n
    return n
}

fun main() {
    print(average([12, 15, 18]))
    var stock = 10
    print("took ${take(&stock, 4)}, $stock left")
}
```

```text
15
took 4, 6 left
```

`average([])` does not compile. Because of `requires`, the division in `average` can never be by zero.

A method names the fields of its object as its body does. In a `mut fun`, `old(level)` is the field before the call:

```kotlin dovy
value Tank(level: Int, size: Int) {
    pub mut fun fill(by: Int)
        requires by >= 0 and level + by <= size
        ensures level == old(level) + by
    {
        level += by
    }
}

fun main() {
    var tank = Tank(2, 10)
    tank.fill(5)
    print(tank.level)
}
```

```text
7
```

A trait states a clause once, for every type that implements it. It may name the fields in the trait's header:

```kotlin dovy
trait Stock(pub count: Int) {
    fun take(n: Int): Int
        requires 0 < n and n <= count
        ensures result >= 0
}

value Shelf(count: Int) : Stock(count) {
    fun take(n: Int): Int = count - n
}

fun halve(s: any Stock): Int
    requires s.count > 1
{
    return s.take(s.count / 2)
}

fun main() {
    print(halve(Shelf(9)))
}
```

```text
5
```

A clause can also ask whether a `Bool` is true, or whether a value is `null`:

```kotlin dovy
fun price(cents: Int, member: Bool, discount: Int): Int
    requires discount == 0 or member
{
    return cents - discount
}

fun greet(name: String?): String
    requires name != null
{
    return "Hello, ${name.upper()}"
}

fun main() {
    print(price(500, true, 50))
    print(greet("Ada"))
}
```

```text
450
Hello, ADA
```

It can ask for the condition of a type, by its name:

```kotlin dovy
type Port = Int where it in 1..65535

fun open(n: Int): String
    requires n is Port
{
    return "open $n"
}

fun main() {
    let n = "8080".toInt() ?? 0
    let door = match n {
        Port -> open(n)
        else -> "not a port"
    }
    print(door)
}
```

```text
open 8080
```

A type of another package is named by its path: `n is ports.Port`, and the arm `ports.Port ->`. On a route of a controller, a request that breaks a `requires` is answered with a 400 that says what it broke, and the route is not called. A field of a `@GraphQL` class answers with an error in the same way. A function that an annotation has called for you, such as an `@Init` or a `@Provides`, has clauses too: they are checked where it is called.

After `requires name != null`, the body uses `name` as a `String`. `greet(null)` does not compile.

Or which case of an enum a value is, and of which type an object is:

```kotlin dovy
enum Order {
    Draft
    Paid(cents: Int)
    Sent
}

fun send(order: Order): Order
    requires order is Paid
    ensures result == Order.Sent
{
    return Order.Sent
}

open class Animal(pub let name: String)

class Dog(name: String, pub let tricks: Int) : Animal(name)

fun show(animal: Animal): String
    requires animal is Dog
{
    return "${animal.name} knows ${animal.tricks} tricks"
}

fun main() {
    print(send(Order.Paid(500)))
    print(show(Dog("Rex", 3)))
}
```

```text
Sent
Rex knows 3 tricks
```

`send(Order.Draft)` does not compile, and neither does `send(send(order))`: the first call ensures that its result is `Sent`. After `requires animal is Dog`, the body uses `animal` as a `Dog`.

### A property you name

"This list is ordered" is too much for the compiler to prove. Write a function that tests it, and use it as a condition:

```kotlin dovy
fun isOrdered(xs: List<Int>): Bool {
    for i in 1..<xs.count {
        if xs[i - 1] > xs[i] { return false }
    }
    return true
}

fun find(xs: List<Int>, wanted: Int): Int?
    requires isOrdered(xs)
{
    var low = 0
    var high = xs.count
    while low < high {
        let middle = (low + high) / 2
        if xs[middle] < wanted {
            low = middle + 1
        } else {
            high = middle
        }
    }
    return if low < xs.count and xs[low] == wanted then low else null
}

fun main() {
    let ages = [18, 25, 31, 47]
    if isOrdered(ages) {
        print(find(ages, 31))
    }
}
```

```text
2
```

The compiler never runs `isOrdered` behind your back. Calling `find` without the test is an error, so the cost of the test is always in your code.

A function that puts a list in order can promise it, and then the caller needs no test:

```kotlin dovy
fun isOrdered(xs: List<Int>): Bool = xs == xs.sorted()

fun order(xs: inout List<Int>)
    ensures isOrdered(xs)
{
    xs.sort()
}

fun least(xs: List<Int>): Int?
    requires isOrdered(xs)
{
    return xs.first
}

fun main() {
    var ages = [47, 18, 31]
    order(&ages)
    print(least(ages))
}
```

```text
18
```

The promise is tested once, where `order` ends.

### A step that must come first

A **named fact** says that something was done to a value. Here, only `pay` gives `Paid`, and `ship` asks for it:

```kotlin dovy
value Order(id: Int, total: Int, note: String = "")

fact Paid on Order depends id, total

@Gives
fun pay(o: Order, amount: Int): Order[Paid]? = if amount >= o.total then o else null

fun ship(o: Order[Paid]): String = "order ${o.id} is on its way"

fun main() {
    let order = Order(1, 30)
    let paid = pay(order, 30)
    if paid != null {
        print(ship(paid))
        print(ship(paid.copy(note = "ring twice")))
    }
}
```

```text
order 1 is on its way
order 1 is on its way
```

`ship(order)` does not compile. The copy is still paid, because `Paid` depends on `id` and `total`, and only `note` changed. A fact depends on every field that says which thing it is about: without `id`, a copy with the number of another order would be paid too. Facts exist only in the compiler: they cost nothing when the program runs. `dovy audit` lists them, with the functions that give them.

`dovy check --facts` shows what was proved and what stays a check: see [the dovy command](06-the-dovy-command.md#what-the-compiler-knows). Read more: [conditions and facts](../spec/32-facts.md), [named facts](../spec/13-annotations-and-comptime.md#136-annotations-that-act).

## Traits and generics

A trait declares what a type can do. Generic functions and types are compiled once per type they are used with, so they cost nothing at run time. `any Trait` is a value of any type that implements it.

```kotlin dovy
trait Shape {
    fun area(): f64
    fun describe(): String = "a shape of area ${area()}"
}

value Square(side: f64) : Shape {
    pub fun area(): f64 = side * side
}

value Circle(r: f64) : Shape {
    pub fun area(): f64 = 3.0 * r * r
}

fun largest<T: Shape>(shapes: List<T>): f64 = shapes.fold(0.0) { best, s -> if s.area() > best { s.area() } else { best } }

fun main() {
    let mixed: List<any Shape> = [Square(2.0), Circle(1.0)]
    for s in mixed {
        print(s.describe())
    }
    print(largest([Square(1.0), Square(3.0)]))
}
```

```text
a shape of area 4
a shape of area 3
9
```

A trait may also require a `static fun`, called on the type rather than on a value: on the type itself, `Total.empty()`, or on a type parameter, `T.empty()`.

```kotlin dovy
trait Monoid {
    static fun empty(): Self
    fun combine(other: Self): Self
}

value Total(n: Int) : Monoid {
    static fun empty() = Total(0)
    fun combine(other: Total) = Total(n + other.n)
}

fun sum<T: Monoid>(items: List<T>): T {
    var acc = T.empty()
    for x in items {
        acc = acc.combine(x)
    }
    return acc
}

fun main() {
    print(sum([Total(2), Total(5)]).n)
    print(sum<Total>([]).n)
}
```

```text
7
0
```

A `static get` works the same way, read without parentheses: `Celsius.symbol`, or `T.symbol` on a type parameter.

```kotlin dovy
trait Temperature {
    static get symbol: String
    get degrees: Float
}

value Celsius(degrees: Float) : Temperature {
    pub static get symbol: String = "C"
}

fun show<T: Temperature>(t: T): String = "${t.degrees} ${T.symbol}"

fun main() {
    print(Celsius.symbol)
    print(show(Celsius(21.5)))
}
```

```text
C
21.5 C
```

A trait can declare types too. Its own members name them by their short name; everywhere else, implementing types included, they are `Trait.Name`, and one without `pub` is private to the trait.

```kotlin dovy
trait Shape {
    pub enum Kind { Round, Angular }
    fun kind(): Kind
    fun describe(): String = if kind() == Kind.Round { "round" } else { "angular" }
}

class Circle(r: Float) : Shape {
    fun kind(): Shape.Kind = Shape.Kind.Round
}

fun main() {
    print(Circle(1.0).describe())
    print(Circle(1.0).kind())
}
```

```text
round
Round
```

A trait may hold constants too, one value for the trait whatever implements it: `static const` computed by the compiler, `static lazy let` on first read. Its members name them by their short name; elsewhere they are read through the trait, and only the `pub` ones.

```kotlin dovy
trait Shape {
    pub static const MAX_SIDES: Int = 12
    static const UNIT = "cm"

    fun sides(): Int
    fun describe() = "${sides()} sides in $UNIT, at most $MAX_SIDES"
}

value Square(side: Int) : Shape {
    fun sides() = 4
}

fun main() {
    print(Square(2).describe())
    print(Shape.MAX_SIDES)
}
```

```text
4 sides in cm, at most 12
12
```

A type can also implement a trait by handing it to a part it holds: `Drivable by engine` forwards every member of `Drivable` that the type does not write itself, and `override` replaces one.

```kotlin dovy
trait Drivable {
    fun speed(): Int
    fun status() = "moving at ${speed()}"
}

class Engine(var rpm: Int) : Drivable {
    fun speed() = rpm / 40
}

class Car(engine: Engine, name: String) : Drivable by engine {
    override fun status() = "$name: ${engine.status()}"
}

fun main() {
    let car = Car(Engine(800), "red car")
    print(car.speed())
    print(car.status())
}
```

```text
20
red car: moving at 20
```

## Closures and collections

Lambdas are written in braces, and a lambda that is the last argument goes after the call. `it` names a single parameter, a parameter can take a tuple apart (`{ (name, n) -> ... }`), a function's name alone is a function value (`prices.map(double)`, `names.forEach(print)`, `counts.map(f64)`), and a `fun` declared inside a body is a local function that sees the bindings around it.

```kotlin dovy
fun main() {
    let prices = [12, 5, 30, 8]
    let cheap = prices.filter { it < 10 }
    let doubled = prices.map { p -> p * 2 }
    print("$cheap $doubled ${prices.fold(0) { a, b -> a + b }}")
    let stock = ["apples": 3, "pears": 0]
    for (fruit, n) in stock {
        print("$fruit: $n")
    }
    print(stock["kiwis"] ?? 0)
    var seen = Set<String>()
    seen.add("a")
    seen.add("a")
    print(seen.count)
    print("${8 in prices} ${"kiwis" in stock} ${"b" not in seen} ${"pp" in "apples"}")
    print(prices.map(double))
    print([("tea", 2), ("cake", 3)].map { (item, n) -> "$n $item" })
    let rate = 3
    fun scaled(p: Int): Int = p * rate
    print(prices.map(scaled))
}

fun double(x: Int): Int = x * 2
```

```text
[5, 8] [24, 10, 60, 16] 55
apples: 3
pears: 0
0
1
true false true true
[24, 10, 60, 16]
[2 tea, 3 cake]
[36, 15, 90, 24]
```

`x in c` asks a list, set, map (by key), string or range whether it holds `x`. `List`, `Map` (in insertion order) and `Set` are values: copying one is cheap, and a change makes a private copy only when it is shared. The [collections guide](04-collections.md) lists the others.

`seq { ... }` builds a lazy sequence: each `yield(x)` hands one element to the reader and waits until the next is asked for. The elements have the type of the values yielded, and a `?` inside makes it a sequence that can fail with that error, ending at the first one:

```kotlin dovy
fun evens(limit: Int) = seq {
    var n = 0
    while n <= limit {
        yield(n)
        n += 2
    }
}

fun parsed(texts: List<String>) = seq {
    for t in texts {
        yield(t.toInt() ?? 0)
    }
}

fun main() {
    print(evens(6).toList())
    print(evens(1000).take(3).toList())
    print(parsed(["1", "x"]).toList())
}
```

```text
[0, 2, 4, 6]
[0, 2, 4]
[1, 0]
```

## Tuples, extensions and operators

```kotlin dovy
value V(a: f64, b: f64) : Add {
    pub fun add(other: V): V = V(a + other.a, b + other.b)
}

fun divmod(a: Int, b: Int): (Int, Int) = (a / b, a % b)

fun String.shout(): String = self + "!"

fun main() {
    let (q, r) = divmod(17, 5)
    print("$q $r")
    print("hi".shout())
    print(V(1.0, 2.0) + V(3.0, 4.0))
}
```

```text
3 2
hi!
V(a=4, b=6)
```

- **Extensions** add functions and properties to any type, including built-in ones; `extend T : Trait { }` implements a trait for a type you did not write.

A trait of your own can be implemented for a built-in type too, and then works everywhere the trait does: on a value, through a bound, and as `any Trait`.

```kotlin dovy
trait Describe {
    fun describe(): String
    fun loud(): String = describe() + "!"
}

extend Int : Describe {
    fun describe(): String = "the number ${self}"
}

fun both<T: Describe>(a: T, b: T): String = a.describe() + ", " + b.describe()

fun main() {
    print(7.loud())
    print(both(1, 2))
    let things: List<any Describe> = [3, 4]
    print(things[1].describe())
}
```

```text
the number 7!
the number 1, the number 2
the number 4
```

- **Operators** come from traits: `Add`, `Mul` and the others, and one type can implement `Mul<f64, V>` beside `Mul` to take another right operand; called by name, the right operand's type picks it: `v.mul<f64>(2.0)` or `Mul<f64>.mul(v, 2.0)`.

## Compile-time code

`const` values and `comptime` blocks run in the compiler, and generic functions can look at their types' fields with `comptime for`. That is how JSON, validation and the database mapping are generated, with no run-time reflection.

```kotlin dovy
value Customer(pub id: Int, pub name: String)

fun fieldNames<T>(): String {
    var out = "${T.name}:"
    comptime for f in T.fields {
        out = out + " " + f.name
    }
    out
}

fun fib(n: Int): Int = if n < 2 { n } else { fib(n - 1) + fib(n - 2) }

const FIB = fib(20)

fun main() {
    print(fieldNames<Customer>())
    print(FIB)
}
```

```text
Customer: id name
6765
```

Besides `T.fields`, a generic function can list `T.methods`, `T.constructor`, `T.traits` and `T.supertype`, set a field with `x.set(field, value)` and call a method it found with `x.call(method, args...)`, each checked at the call as if written by hand.

Annotations such as `@Data`, `@Builder` and your own `annotation` declarations attach information that compile-time code reads.

Your own annotations can act, with the same power as the standard library's `@Timed`, `@Repository` or `@Builder`: an annotation's `apply` runs in the compiler on the declaration it is written on, checks it, wraps functions, and generates methods, nested types, declarations or resource files beside it. Nothing is registered: users import the annotation like any declaration. `apply(target: TypeDecl)` reads the type through reflection and reports with `target.error(...)` or `field.warning(...)` at the declaration; `target.addMethod(quote { ... })` generates a method, and `addNestedType` and `addDeclaration` a type or a function. `dovy expand file.dovy` prints what was generated ([spec 13.9](../spec/13-annotations-and-comptime.md#139-writing-your-own-annotations)).

```kotlin
annotation Entity(table: String) on Type {
    comptime fun apply(target: TypeDecl) {
        comptime for f in target.fields {
            if f.annotation<Id>() != null and f.type.isNullable { f.error("an @Id field cannot be nullable") }
        }
        target.addStaticMethod(quote { pub fun tableName(): String = $table })
    }
}
```

An annotation on a function reads what the function does. `target.body.calls` lists its calls, each with the function it calls, and `target.body.nodes` everything it holds, in the order written:

```kotlin
annotation Slow on Function

annotation Quick on Function {
    comptime fun apply(target: FunctionDecl) {
        for c in target.body.calls {
            if c.hasFunction {
                if c.function.annotation<Slow>() != null { c.error("`${c.function.name}` is not quick") }
            }
        }
        for n in target.body.nodes {
            if n.kind == Loop and n.inLoop { n.warning("a loop inside a loop") }
        }
    }
}
```

`target.package.types` and `target.package.functions` list what the package declares, for a rule about a whole package ([spec 13.9](../spec/13-annotations-and-comptime.md#reading-bodies-and-packages)).

On a trait, `target.implement` writes the class that implements it: the block gives the code of each method that has no body, from its name, its parameters, its result and its annotations. This is how a package turns an interface into HTTP calls, queries or messages:

```kotlin
annotation Rpc(service: String) on Trait {
    comptime fun apply(target: TraitDecl) = target.implement(fields = quote { line: Line }, component = true) { method ->
        if not method.returnType.isResult { method.error("a remote method must return a `Result`") }
        quote { return line.call($service, "${method.name}", [$(method.params.map { p -> quote { ${p.name}.show() } })]) }
    }
}

@Rpc("billing")
trait Billing {
    fun invoice(id: Int, currency: String): Result<String>
}
```

A component that asks for an `any Billing` receives the class ([spec 13.6](../spec/13-annotations-and-comptime.md#136-annotations-that-act)).

`finish` sees every use of the annotation at once, after the whole program was read. It is the place for a rule between declarations, or for a file that lists them:

```kotlin
annotation Page(path: String) on Function {
    comptime fun finish(uses: List<Use<Page, FunctionDecl>>) {
        for (a, b) in uses.pairs() {
            if a.args.path == b.args.path { b.target.error("this page has the path of ${a.target.name}") }
        }
        emitResource("pages.txt", uses.map { u -> u.args.path }.join("\n"))
    }
}
```

The file is written beside the program, in `<program>.resources/<package>/pages.txt`, and `dovy build` lists it with what it built.

A wrapping annotation written on a class wraps each of its `pub` methods, the way an aspect does, but visible on the class: `@Timed(only = ["find*"]) class OrderService(...)`. `except` leaves methods out, and `@Unwrapped(Timed)` opts one method out. It may also be written on an `extend` block, and one annotation may bundle several: `annotation Service(name: String) = [Component, Transactional, Timed]`. The editor shows the wrappers around a function when you hover it, and `dovy explain wrappers file.dovy` lists them for every function ([spec 13.6](../spec/13-annotations-and-comptime.md#aspects-wrapping-a-whole-type-and-composed-annotations)).

## Memory

There is no garbage collector to pause the program, and no borrow checker. Values are reference counted, the compiler removes most of the counting, and a cycle collector reclaims cycles. `weak var` breaks a cycle by design. The [memory model](02-memory-model.md) explains the details.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
