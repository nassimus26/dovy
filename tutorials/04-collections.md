# Collections

**Level 4 · Beginner.** Lists, maps and sets, and the operations that make loops shorter.

```kotlin dovy
fun main() {
    var fruits = ["apple", "banana", "cherry"]
    fruits.add("date")
    print("${fruits.count} fruits, the first is ${fruits[0]}")
    for (i, fruit) in fruits.indexed() {
        print("$i: $fruit")
    }

    let numbers = [5, 3, 8, 1, 9, 2]
    let evens = numbers.filter { it % 2 == 0 }
    let squares = numbers.map { it * it }
    let total = numbers.fold(0) { acc, n -> acc + n }
    print("$evens $squares $total")
    print(numbers.sorted())
    print("${numbers.any { it > 8 }} ${numbers.all { it > 0 }}")

    var stock = Map<String, Int>()
    stock["apple"] = 3
    stock["pear"] = 0
    stock["apple"] = (stock["apple"] ?? 0) + 2
    print(stock["apple"] ?? 0)
    print(stock["kiwi"] ?? 0)
    for (name, n) in stock {
        print("$name -> $n")
    }

    var seen = Set<String>()
    for word in ["to", "be", "or", "not", "to", "be"] {
        seen.add(word)
    }
    print("${seen.count} distinct words, has 'or': ${seen.contains("or")}")
}
```

```text
4 fruits, the first is apple
0: apple
1: banana
2: cherry
3: date
[8, 2] [25, 9, 64, 1, 81, 4] 28
[1, 2, 3, 5, 8, 9]
true true
5
0
apple -> 5
pear -> 0
4 distinct words, has 'or': true
```

## Lists

`[1, 2, 3]` is a `List<Int>`. `list[i]` reads an element (an index outside the list stops the program with a clear message), `count` is the number of elements and `add` appends one. `for (i, x) in list.indexed()` gives each element with its position.

Collections are values: assigning a list to another variable gives an independent copy as far as your code can tell. Dovy shares the memory until one of them changes, so the copy costs nothing until then.

## Maps

`Map<String, Int>()` is an empty map from names to numbers. `map[key]` gives a `Value?`, `null` when the key is absent, so `?? 0` supplies a default. `map[key] = value` adds or replaces. A map remembers the order its keys were added, and `for (key, value) in map` follows it.

## Sets

A `Set` holds each value once: adding a word twice keeps one. `contains` tells whether a value is in it.

## Operations that take a function

The block in braces after `filter`, `map`, `any` or `all` is a function, called for each element; inside it, `it` is the element.

| Operation | Gives |
|---|---|
| `filter { it > 2 }` | the elements that pass |
| `map { it * it }` | each element transformed |
| `fold(0) { acc, n -> acc + n }` | one value built from all of them |
| `any { ... }`, `all { ... }` | whether one, or every, element passes |
| `sorted()` | a sorted copy |
| `sumOf { ... }`, `maxBy { ... }`, `take(n)` | more in level 8 |

## Try it

Count how many times each word appears in a sentence with a `Map<String, Int>`, then print the words that appear more than once.

Previous: [Functions and control flow](03-functions-and-control-flow.md) · Next: [Your own types](05-your-own-types.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
