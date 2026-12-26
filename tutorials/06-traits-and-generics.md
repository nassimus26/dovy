# Traits and generics

**Level 6 · Intermediate.** Sharing behaviour between types with traits, writing code once for many types with generics, operators, and extensions.

```kotlin dovy
trait Animal {
    get name: String
    fun sound(): String
    fun introduce(): String = "$name says ${sound()}"
}

value Dog(name: String) : Animal {
    fun sound(): String = "woof"
}

value Cat(name: String, lives: Int = 9) : Animal {
    fun sound(): String = "meow"
    override fun introduce(): String = "$name ($lives lives) says ${sound()}"
}

fun loudest(animals: List<any Animal>): String = animals.map { it.sound().upper() }.join(" ")

value Box<T>(item: T) {
    pub fun map<U>(f: (T) -> U): Box<U> = Box(f(item))
}

fun largest<T: Ord>(items: List<T>): T? {
    if items.count == 0 {
        return null
    }
    var best = items[0]
    for x in items {
        if x > best {
            best = x
        }
    }
    return best
}

value Money(cents: Int) : Add {
    fun add(other: Money): Money = Money(cents + other.cents)
}

fun String.shout(): String = upper() + "!"

fun main() {
    let pets: List<any Animal> = [Dog("Rex"), Cat("Tom")]
    for p in pets {
        print(p.introduce())
    }
    print(loudest(pets))
    print(Box(21).map { it * 2 })
    print("${largest([3, 9, 4]) ?? 0} ${largest(["pear", "fig"]) ?? ""}")
    print(Money(250) + Money(199))
    print("hello".shout())
}
```

```text
Rex says woof
Tom (9 lives) says meow
WOOF MEOW
Box(item=42)
9 pear
Money(cents=449)
HELLO!
```

## Traits

A `trait` declares what a type can do. `Animal` asks for a `name` and a `sound()`, and gives `introduce()` for free; a type that implements it can still replace a default with `override`. A type lists the traits it implements after `:`.

`any Animal` is a value of any type that implements `Animal`: a list of `any Animal` holds dogs and cats together, and each call goes to the right implementation.

## Generics

`Box<T>` holds an item of any type, and `map<U>` turns a `Box<T>` into a `Box<U>`. `largest<T: Ord>` works for every type that can be ordered: `Int`, `String`, your own values. The bound `T: Ord` is what allows `x > best` inside it. Generic code is compiled once per type it is used with, so it is as fast as code written for that type.

## Operators

`+` is the trait `Add`: implementing `fun add(other: Money): Money` lets you write `Money(250) + Money(199)`. The other operators work the same way (`Sub`, `Mul`, `Div`, `Neg`, and `Ord` for comparisons).

## Extensions

`fun String.shout()` adds a function to an existing type, called like a method. Inside it, the members of the string are used directly, as in `upper()`.

## The type inside generic code

Generic code is compiled once for each type it is used with, so inside it `T` is a real type, known when the program is compiled. Read it directly: `T.name` is its name, and `comptime for f in T.fields` goes through its fields. `Dao<Customer>` knows it works on `Customer` with nothing stored and nothing passed in.

```kotlin dovy
value Customer(id: Int, name: String)
value Invoice(id: Int, total: Int)

class Dao<T>() {
    pub fun table(): String = T.name.lower() + "s"
}

fun columns<T>(): List<String> {
    var names: List<String> = []
    comptime for f in T.fields {
        names.add(f.name)
    }
    return names
}

fun typeName<T>(x: T): String = T.name

trait Shape {
    fun area(): f64
}

value Circle(r: f64) : Shape {
    fun area(): f64 = 3.0 * r * r
}

value Square(side: f64) : Shape {
    fun area(): f64 = side * side
}

fun describe(s: any Shape): String {
    if s is Circle {
        return "a circle of radius ${s.r}"
    }
    return "another shape of area ${s.area()}"
}

fun main() {
    print(Dao<Customer>().table())
    print(Dao<Invoice>().table())
    print(columns<Customer>())
    print("${typeName(42)} ${typeName("hi")} ${typeName(Invoice(1, 90))}")
    let shapes: List<any Shape> = [Circle(2.0), Square(3.0)]
    for s in shapes {
        print(describe(s))
    }
}
```

```text
customers
invoices
[id, name]
Int String Invoice
a circle of radius 2
another shape of area 9
```

Coming from Java: generics there are erased when the program runs, which is why a generic DAO recovers its entity class with `(Class<T>) ((ParameterizedType) getClass().getGenericSuperclass()).getActualTypeArguments()[0]`. Dovy needs no equivalent: there is no cast, no `Class<T>` field to keep, and a wrong type is a compile error.

The other question is the type of a value only known when the program runs, such as an `any Shape` taken from a list. Test it with `is`: inside the `if`, `s` is a `Circle` and its own members can be read.

Previous: [Your own types](05-your-own-types.md) · Next: [Errors and resources](07-errors-and-resources.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
