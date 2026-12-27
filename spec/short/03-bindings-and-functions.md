# 3. Short versions

## Intro

Variables with `let` and `var`, constants, functions and their arguments, lambdas, and where a program starts.

## 3.2

```kotlin dovy
const MAX_RETRIES = 3
const PRIMES = [2, 3, 5, 7, 11]

lazy let greeting = makeGreeting()

fun makeGreeting(): String {
    print("computed once")
    return "hello"
}

fun main() {
    print(MAX_RETRIES)
    print(PRIMES.sum())
    print(greeting)
    print(greeting)
}
```

```text
3
28
computed once
hello
hello
```

- `const` is computed when the program is compiled.
- `lazy let` is computed once, the first time it is used, safely from any fiber.
- There is no global `var`. Put state that changes in a `shared class` or an `Atomic`.

## `inout` parameters

```kotlin dovy
fun addBonus(score: inout Int, bonus: Int) {
    score += bonus
}

fun main() {
    var score = 10
    addBonus(&score, 5)
    print(score)
}
```

```text
15
```

`inout` lets a function change the caller's variable. The call shows it with `&`, so you always see where a change can happen. While the function runs, nothing else can touch that variable: `swap(&a, &a)` is refused.

## Lazy parameters

```kotlin dovy
fun debug(on: Bool, message: lazy String) {
    if on then print(message)
}

fun slow(): String {
    print("building the message")
    return "details"
}

fun main() {
    debug(false, slow())      // slow() never runs
    debug(true, slow())
}
```

```text
building the message
details
```

A `lazy` argument is computed only if the function reads it, and at most once. Logging and `require` use it to avoid building a message nobody reads.

## 3.6

```kotlin dovy
fun main() {
    let double = { x: Int -> x * 2 }
    let add: (Int, Int) -> Int = { a, b -> a + b }
    print(double(21))
    print(add(1, 2))

    let numbers = [5, 2, 8, 1]
    print(numbers.filter { it > 2 })
    print(numbers.fold(0) { total, n -> total + n })
}
```

```text
42
3
[5, 8]
16
```

- `{ x -> x + 1 }` is a lambda. With one parameter, you may leave it out and use `it`.
- A parameter can be taken apart: `map.forEach { (key, value) -> ... }`.
- `{ -> ... }` is a lambda without parameters.

## 3.7

A lambda or a local function can use the variables around it.

```kotlin dovy
fun report(prices: List<Int>, tax: Int) {
    fun withTax(p: Int): Int = p + p * tax / 100      // sees `tax`

    print("first: ${withTax(prices[0])}")
    print(prices.map(withTax))
}

fun main() {
    report([100, 250], tax = 20)
}
```

```text
first: 120
[120, 300]
```

A local function is declared with `fun` inside another one. If it must call itself, declare it at the top level of the file.

## 3.8

An extension adds a method to a type you did not write.

```kotlin dovy
fun String.shout() = upper() + "!"
fun Int.isEven() = self % 2 == 0

fun main() {
    print("hello".shout())
    print(10.isEven())
}
```

```text
HELLO!
true
```

Inside, `self` is the value it is called on. It sees only the public members of the type, and it never replaces a method the type already has.

## 3.9

{example}

A program starts at `fun main` in `src/main.dovy`. It can take the command-line arguments as a `List<String>`, and return a `Result<Unit>` or an `Int`. An `Err` prints the error and exits with status 1.
