# Functions and control flow

**Level 3 · Beginner.** Functions with default and named arguments, `if` as a value, loops, and `match`.

```kotlin dovy
fun area(width: f64, height: f64): f64 = width * height

fun greet(name: String, greeting: String = "Hello"): String = "$greeting, $name!"

fun grade(score: Int): String {
    if score >= 90 {
        return "A"
    } else if score >= 70 {
        return "B"
    }
    return "C"
}

fun sign(n: Int): String = if n > 0 { "positive" } else if n < 0 { "negative" } else { "zero" }

fun main() {
    print(area(3.0, 4.5))
    print(greet("Ada"))
    print(greet("Linus", greeting = "Welcome"))
    print("${grade(95)} ${grade(72)} ${grade(10)}")
    print(sign(-4))

    var total = 0
    for i in 1..5 {
        total += i
    }
    print("1 + 2 + 3 + 4 + 5 = $total")

    for i in 0..<3 {
        print("round $i")
    }

    var n = 27
    var steps = 0
    while n != 1 {
        n = if n % 2 == 0 { n / 2 } else { 3 * n + 1 }
        steps += 1
    }
    print("27 reaches 1 in $steps steps")

    let label = match steps % 3 {
        0 -> "fizz"
        1 -> "buzz"
        _ -> "fizzbuzz"
    }
    print(label)
}
```

```text
13.5
Hello, Ada!
Welcome, Linus!
A B C
negative
1 + 2 + 3 + 4 + 5 = 15
round 0
round 1
round 2
27 reaches 1 in 111 steps
fizz
```

## Functions

- `fun area(width: f64, height: f64): f64 = width * height` has an expression body: the value after `=` is the result.
- A body in braces returns with `return`.
- Parameters always have types; the result type may be left out on short private functions, but write it on anything others call.
- `greeting: String = "Hello"` gives a default value, and a call can name an argument: `greet("Linus", greeting = "Welcome")`. Named arguments make calls with several values of the same type readable.

## `if` is an expression

`if` gives a value, so `sign` needs no temporary variable. The condition is always a `Bool`: there is no truthiness, and `if count` does not compile when `count` is an `Int`. Combine conditions with `and`, `or` and `not`.

## Loops

- `for i in 1..5` runs with 1, 2, 3, 4 and 5: `..` includes its end.
- `for i in 0..<3` runs with 0, 1 and 2: `..<` stops before it.
- `for x in list` goes through a list (level 4).
- `while condition { }` repeats while the condition holds; `break` leaves a loop and `continue` skips to the next turn.

## `match`

`match` compares a value with patterns, in order, and gives the value of the first arm that fits. `_` fits anything. The compiler checks that the arms cover every case, which matters most with enums (level 5).

## Try it

Write `fun fizzBuzz(n: Int): String` that gives `"Fizz"` for multiples of 3, `"Buzz"` for multiples of 5, `"FizzBuzz"` for both and the number otherwise, and print it for 1 to 15.

Previous: [Values and types](02-values-and-types.md) · Next: [Collections](04-collections.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
