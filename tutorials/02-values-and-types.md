# Values and types

**Level 2 · Beginner.** Numbers, text, truth values, conversions, and values that may be missing.

Every value in Dovy has a type, known when the program is compiled. You rarely write it, because the compiler infers it from the value; you write it when you want a different one, or to make the code clearer.

```kotlin dovy
fun main() {
    let count: Int = 42
    let price = 19.99
    let ratio: f32 = 0.5
    let ready = true
    let letter = "Dovy"
    print("$count ${price * 2.0} $ratio $ready ${letter.byteCount}")

    let total = count + 8
    let average = f64(count) / 8.0
    print("$total $average")

    let nickname: String? = null
    print(nickname ?? "no nickname")
    let size = nickname?.byteCount ?? 0
    print(size)

    let parsed = "123".toInt()
    print(parsed ?? -1)
    print(7 / 2)
    print(7 % 2)
    print(2 ** 10)
}
```

```text
42 39.98 0.5 true 4
50 5.25
no nickname
0
123
3
1
1024
```

## The basic types

| Type | Holds | Examples |
|---|---|---|
| `Int` | a 64-bit integer | `42`, `-7`, `1_000_000` |
| `f64`, `f32` | floating-point numbers | `19.99`, `0.5` |
| `i8` to `i64`, `u8` to `u64` | integers of a chosen width | `u8(255)` |
| `Bool` | `true` or `false` | `ready` |
| `String` | text, in UTF-8 | `"Dovy"` |
| `Char` | one character | `'d'` |

An integer that overflows does not wrap around silently: the program stops and says where. When wrapping is what you want, as in a hash, write it: `h.wrappingMul(31)`; `a.checkedAdd(b)` gives null instead of failing and `a.saturatingAdd(b)` stops at the largest value. Integer division rounds toward zero (`7 / 2` is `3`), `%` is the remainder and `**` raises to a power.

## Conversions are written

Dovy never converts a number to another type behind your back. `count + 8` is an `Int`; to divide it as a float, write `f64(count)`. A conversion that would lose the value, such as `u8(300)`, fails instead of truncating. To keep the low bits on purpose write `u8.wrapping(300)`, which is 44, and to hold the value at the type's end `u8.saturating(300)`, which is 255.

## Values that may be missing

A type followed by `?` may also hold `null`, and only such a type may. The compiler makes you handle the missing case before you use the value:

- `a ?? b` gives `a`, or `b` when `a` is `null`.
- `a?.member` gives `null` when `a` is `null`, and the member otherwise.
- `"123".toInt()` returns an `Int?`, because the text may not be a number.

So a `String` is never `null`, and there is no null-pointer error to chase at run time.

Previous: [Hello, Dovy](01-hello-dovy.md) · Next: [Functions and control flow](03-functions-and-control-flow.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
