# Closures and pipelines

**Level 8 · Intermediate.** Functions as values, closures that remember their variables, and data processed in readable chains.

```kotlin dovy
value Order(customer: String, item: String, price: Int, quantity: Int)

fun twice(f: (Int) -> Int): (Int) -> Int = { x -> f(f(x)) }

fun counter(): () -> Int {
    var count = 0
    return {
        count += 1
        count
    }
}

fun main() {
    let addTen = { x: Int -> x + 10 }
    print(twice(addTen)(1))

    let next = counter()
    next()
    next()
    print("counted ${next()}")

    let orders = [
        Order("ada", "book", 12, 2),
        Order("linus", "pen", 2, 10),
        Order("ada", "lamp", 30, 1),
        Order("grace", "book", 12, 1),
    ]
    let revenue = orders.sumOf { it.price * it.quantity }
    print("revenue $revenue")

    var byCustomer = Map<String, List<String>>()
    for o in orders {
        var items = byCustomer[o.customer] ?? []
        items.add(o.item)
        byCustomer[o.customer] = items
    }
    for (name, items) in byCustomer {
        print("$name bought $items")
    }

    let top = orders
        .filter { it.price >= 10 }
        .sortedBy { -it.price * it.quantity }
        .map { "${it.customer}:${it.item}" }
        .take(2)
    print(top)

    let words = "the quick brown fox jumps over the lazy dog".split(" ")
    let longest = words.maxBy { it.byteCount } ?? ""
    var distinct = Set<String>()
    words.forEach { distinct.add(it) }
    print("$longest, ${distinct.count} distinct words")
}
```

```text
21
counted 3
revenue 86
ada bought [book, lamp]
linus bought [pen]
grace bought [book]
[ada:lamp, ada:book]
quick, 8 distinct words
```

## Functions are values

- `{ x: Int -> x + 10 }` is a function written in place, a lambda. Its type is `(Int) -> Int`.
- `twice` takes a function and returns a new one: functions are passed and returned like any other value.
- When a lambda has one parameter and its type is known, `it` names it: `orders.sumOf { it.price * it.quantity }`.
- When the last argument is a function, it goes after the parentheses, which can then be left out: `numbers.filter { it > 2 }`.

## Closures

The lambda `counter` returns keeps using `count` after `counter` has returned: it captures the variable, and each call changes it. Each call of `counter()` makes a new, independent count.

## Pipelines

A chain such as `filter`, `sortedBy`, `map`, `take` reads top to bottom, in the order the data flows. Each step gives a new list, and the compiler fuses chains where it can, so writing it this way costs little against a hand-written loop.

| Operation | Gives |
|---|---|
| `sumOf { ... }` | the sum of what the function gives for each element |
| `sortedBy { key }` | a copy sorted by a key (`-key` for the largest first) |
| `maxBy { key }` | the element with the largest key, or `null` for an empty list |
| `take(n)` | the first `n` elements |
| `split(" ")` | the parts of a string |
| `forEach { ... }` | runs the function for each element |

## Try it

From the orders, print each customer with the total they spent, the biggest spender first.

Previous: [Errors and resources](07-errors-and-resources.md) · Next: [Projects, packages and tests](09-projects-packages-and-tests.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
