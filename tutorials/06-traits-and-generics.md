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

## Try it

Write a trait `Priced` with `get cents: Int`, implement it for two values, and write `fun total(items: List<any Priced>): Int`.

Previous: [Your own types](05-your-own-types.md) · Next: [Errors and resources](07-errors-and-resources.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
