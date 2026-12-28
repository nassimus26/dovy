# Your own types

**Level 5 · Intermediate.** Values, classes and enums: the three ways to define a type, and when to use each.

```kotlin dovy
value Point(x: f64, y: f64) {
    pub fun plus(other: Point): Point = Point(x + other.x, y + other.y)
    pub get length: f64 = (x * x + y * y).sqrt()
}

class Account(pub let owner: String) {
    pub var balance: Int = 0

    pub fun deposit(amount: Int) {
        balance += amount
    }
}

enum Shape {
    Circle(radius: f64)
    Rect(width: f64, height: f64)
    Dot
}

fun area(shape: Shape): f64 = match shape {
    Circle(r) -> 3.14159 * r * r
    Rect(w, h) -> w * h
    Dot -> 0.0
}

enum Level {
    Low
    Medium
    High
}

fun main() {
    var p = Point(3.0, 4.0)
    var q = p
    q.x = 10.0
    print("p = $p, q = $q, |p| = ${p.length}")
    print(p.plus(Point(1.0, 1.0)))
    print(p == Point(3.0, 4.0))

    let a = Account("Ada")
    let b = a
    b.deposit(50)
    a.deposit(25)
    print("${a.owner} has ${a.balance}")

    let shapes = [Shape.Circle(1.0), Shape.Rect(2.0, 3.0), Shape.Dot]
    for s in shapes {
        print("$s has area ${area(s)}")
    }
    let level = Level.Medium
    print(match level {
        Low -> "relax"
        Medium -> "watch"
        High -> "act"
    })
}
```

```text
p = Point(x=3, y=4), q = Point(x=10, y=4), |p| = 5
Point(x=4, y=5)
true
Ada has 75
Circle(radius=1) has area 3.14159
Rect(width=2, height=3) has area 6
Dot has area 0
watch
```

## `value`: data without identity

`value Point(x: f64, y: f64)` declares a type whose header is its constructor: `Point(3.0, 4.0)`. A value is copied when it is assigned, so changing `q` leaves `p` alone. Two values are equal when their fields are (`==` is generated), and `print` shows their fields. Use a value for anything that is just data: a point, a price, a date, a row.

## `class`: objects with identity

A `class` is shared by reference: `a` and `b` above are the same account, so both deposits land in it. Use a class for something that lives and changes over time: a connection, a cache, a game character.

## Members

- Members are private to the type unless marked `pub`. `pub let owner` can be read from outside; `pub var balance` can be read and changed.
- `pub fun` declares a method; inside it, fields are used by their names.
- `pub get length: f64 = ...` is a computed property, read like a field: `p.length`.

## Enums with data

An `enum` lists the forms a value can take, and each form may carry its own fields. `match` takes it apart: `Circle(r)` binds the radius to `r`. The compiler checks that every form is handled, so adding `Triangle` later makes every `match` that forgets it an error, instead of a bug found in production.

An enum without fields, such as `Level`, is a simple list of choices.

## A type with a condition

Some numbers are wrong even when their type is right: a port is never 0, a percentage never 250. Give the type a name and a condition, where `it` is the value:

```kotlin dovy
type Percent = Int where it in 0..100

fun bar(done: Percent): String = "#".repeat(done / 10) + ".".repeat(10 - done / 10)

fun main() {
    print(bar(70))
    for n in [40, 250] {
        if n is Percent {
            print(bar(n))
        } else {
            print("$n is not a percentage")
        }
    }
}
```

```text
#######...
####......
250 is not a percentage
```

- `Percent` is still an `Int`, so `done / 10` works as usual.
- `bar(70)` is checked while the program is built. `bar(250)` does not compile.
- `n is Percent` tests a value you do not know yet. Inside the `if`, `n` is accepted as a `Percent`.
- Without a test, the check is made when the program runs, and the program stops there if it is false.

`bar` never has to ask whether `done` makes sense: its type says so. More conditions, on text, lists and whole functions, are in the [language guide](../docs/08-language-guide.md#conditions-the-compiler-checks).

Previous: [Collections](04-collections.md) · Next: [Traits and generics](06-traits-and-generics.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
