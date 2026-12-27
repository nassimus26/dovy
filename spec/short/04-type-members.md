# 4. Short versions

## Intro

What goes inside a type: fields, construction, methods, properties, static members and nested types.

## 4.3

```kotlin dovy
class Account(id: Int, pub var balance: Int) {
    pub fun deposit(amount: Int) {
        balance += amount
    }
}

value Vec(x: f64, y: f64) {
    pub fun dot(other: Vec): f64 = x * other.x + y * other.y
}

fun main() {
    let a = Account(1, 100)
    a.deposit(50)
    print(a.balance)
    print(Vec(1, 2).dot(Vec(3, 4)))
}
```

```text
150
11
```

- Use the members by name. `self.x` is needed only when a local has the same name.
- In a `value`, a method that changes it is written `mut fun`, and works only on a `var`.
- In a `class`, any method can change the `var` fields.

## No getters and setters

A field is read and written directly. Each need that a getter or a setter covers has a shorter form:

{table}

## 4.6

A type can be declared inside another: `Parser.Position`. Inside the outer type, use its short name. It is private unless marked `pub`, and holds no hidden link to an outer object.

```kotlin dovy
class Robot {
    pub enum Move { Left, Right, Forward(steps: Int) }

    var x = 0

    pub fun go(move: Move): Int {
        x += match move {
            Left       -> -1
            Right      -> 1
            Forward(n) -> n
        }
        return x
    }
}

fun main() {
    let robot = Robot()
    print(robot.go(Robot.Move.Right))
    print(robot.go(Robot.Move.Forward(5)))
}
```

```text
1
6
```

## 4.7

`extend` adds methods, properties or a trait to an existing type, even a built-in one. It cannot add fields or see private members.

```kotlin dovy
extend List<Int> {
    fun mean(): f64 = if isEmpty then 0.0 else f64(sum()) / f64(count)
}

fun main() {
    print([1, 2, 6].mean())
}
```

```text
3
```

You can implement a trait for a type only in the package of one of the two, so that two libraries never disagree.

## Data classes: `@Data`

`@Data` makes a class compare, hash and print by its content, and gives it `copy`:

```kotlin dovy
@Data
class Customer(id: Int, var name: String, @Hidden var password: String)

fun main() {
    let a = Customer(1, "Ada", "s3cret")
    let b = a.copy(name = "Grace")
    print(a)                                   // the password is not printed
    print(b)
    print(a == Customer(1, "Ada", "s3cret"))   // the same content
}
```

```text
Customer(id=1, name=Ada)
Customer(id=1, name=Grace)
true
```

- Only the fields of the header count.
- On a `value` it is not needed: values have all this already.
- If the objects can form a cycle, mark `@Key` fields so that a comparison ends.

## Equality and hashing for identity classes

A customer stays the same customer when their address changes. Mark with `@Key` the fields that say who it is:

```kotlin dovy
@Derive(Eq, Hash)
class Customer(@Key id: Int, pub var city: String)

fun main() {
    let before = Customer(7, "Paris")
    let after = Customer(7, "Rome")
    print(before == after)       // the same customer
    print(before === after)      // two objects
}
```

```text
true
false
```

`==` and `hash()` then use those fields only. A `@Key` field should not change. `===` still tells whether it is the same object.

## Controlling `show()`

`@Hidden` on a field keeps it out of the printed text, so that a password never reaches a log. To print another way, write `show()` yourself.

{example}

## Builders: `@Builder`

Most objects are built in one call, with named and default arguments. When you need several steps, `@Builder` writes a builder:

```kotlin dovy
@Builder
value Message(to: String, subject: String = "(none)", urgent: Bool = false)

fun main() {
    print(Message.builder().to("Ada").urgent(true).build())
    print(Message.builder().subject("Hi").build())      // `to` is missing
}
```

```text
Ok(Message(to=Ada, subject=(none), urgent=true))
Err(MissingField(name=to))
```

`build()` returns a `Result`: an error if a field with no default was never set. A partly filled builder can be kept and used again.

## Columns: `@Soa`

`@Soa` stores a list of values as one list per field. A loop that reads one field then runs faster, because it does not load the others.

```kotlin dovy
@Soa
value Particle(x: f64, speed: f64)

fun main() {
    var ps = ParticleSoa()
    ps.add(Particle(0, 2))
    ps.add(Particle(10, 3))
    for i in 0..<ps.count {
        ps.x[i] += ps.speed[i]
    }
    print(ps.x)
}
```

```text
[2, 13]
```

You use it like a normal list: `ps[i]`, `ps.add(p)`, `for p in ps`. Each column is also a list of its own, `ps.x`.

## Ordering: `@Derive(Ord)`

```kotlin dovy
@Derive(Ord)
value Version(major: Int, minor: Int)

fun main() {
    print(Version(1, 9) < Version(2, 0))
    print([Version(2, 1), Version(1, 9), Version(2, 0)].sorted())
}
```

```text
true
[Version(major=1, minor=9), Version(major=2, minor=0), Version(major=2, minor=1)]
```

`@Derive(Ord)` gives a type `<`, `>` and sorting. Fields are compared in the order they are declared, the first difference decides, and `null` comes first. An enum is ordered by its variants.
