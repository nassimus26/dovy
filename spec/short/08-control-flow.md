# 8. Short versions

## Intro

`if`, `match` with patterns, loops, cleanup with `use`, and sequences made one element at a time.

## 8.2

```kotlin dovy
enum Shape {
    Circle(radius: Int)
    Rect(width: Int, height: Int)
    Empty
}

fun describe(shape: Shape): String = match shape {
    Circle(r) if r > 100 -> "huge circle"
    Circle(r)            -> "circle of radius $r"
    Rect(w, h)           -> "rectangle $w by $h"
    Empty                -> "nothing"
}

fun main() {
    print(describe(Circle(5)))
    print(describe(Circle(500)))
    print(describe(Rect(2, 3)))
}
```

```text
circle of radius 5
huge circle
rectangle 2 by 3
```

- The arms are tried from top to bottom, and the first that matches is taken.
- **Every case must be covered.** Add a variant to an enum, and the compiler shows each `match` to update.
- For types with too many values, such as text, end with `else ->`.

## Patterns

```kotlin dovy
fun describe(n: Int): String = match n {
    0          -> "zero"
    1..9       -> "one digit"
    10 | 20    -> "ten or twenty"
    x if x < 0 -> "negative"
    else       -> "something else"
}

fun main() {
    for n in [0, 7, 20, -3, 99] {
        print("$n: ${describe(n)}")
    }
}
```

```text
0: zero
7: one digit
20: ten or twenty
-3: negative
99: something else
```

- A lowercase name takes the value; an uppercase one names a type, a variant or a constant.
- Patterns nest: `Ok(Point(x, 0))`, `[first, ...rest]`.
- `a | b` matches either, and `1..9` a range.

## 8.6

```kotlin dovy
fun fibonacci(): Seq<Int> = seq {
    var (a, b) = (0, 1)
    while true {
        yield(a)
        (a, b) = (b, a + b)
    }
}

fun main() {
    print(fibonacci().take(10).toList())
}
```

```text
[0, 1, 1, 2, 3, 5, 8, 13, 21, 34]
```

`seq { ... }` makes elements one at a time: each `yield(x)` gives one, then waits until the next is asked for. The block can read a file or a database, so pages of results become an ordinary loop:

{example}
