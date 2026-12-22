# 7. Expressions and operators

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 7.1 Everything useful is an expression

Blocks, `if` and `match` produce values. Assignment, loops and declarations are statements and produce nothing.

```kotlin dovy
let fee = if premium then 0 else 5

let size = {
    let base = width * height
    base + margin * 2            // the value of the block
}
```

## 7.2 Precedence

From tightest to loosest. Operators on one level associate left to right unless noted.

| Level | Operators | Notes |
|---|---|---|
| 1 | `.` `?.` `()` `[]` `?[]` postfix `?` | Access, call, index, propagation |
| 2 | `??` | Right-associative. **Locked: binds tighter than every other binary operator** |
| 3 | `**` | Right-associative. Its right operand may start with a unary `-` |
| 4 | unary `-` `~` | |
| 5 | `as` `as?` | |
| 6 | `*` `/` `%` `@` `<<` `>>` `&` | |
| 7 | `+` `-` `\|` `^` | |
| 8 | `..` `..<` | Not associative |
| 9 | `<` `<=` `>` `>=` `in` `not in` `is` `is not` | Not associative |
| 10 | `==` `!=` `===` `!==` | Not associative |
| 11 | `not` | |
| 12 | `and` | |
| 13 | `or` | |

- `??` is evaluated before every other binary operator, arithmetic and comparison included. Only access, call, index and postfix `?` bind tighter, so `a.b? ?? c` means `(a.b?) ?? c`.
- The level of `??` is the deliberate difference from C#, Swift and Kotlin. There, `a ?? "x" + m` silently drops `m` when `a` is not null. In Dovy it means `(a ?? "x") + m`, and `a ?? 1 + 2` means `(a ?? 1) + 2`. It also binds tighter than unary minus, so `-a ?? 0` means `-(a ?? 0)`.
- A default can be compared directly. `varx ?? 5 > 3` means `(varx ?? 5) > 3`:

```kotlin dovy
if varx ?? 5 > 3 {
    print("big enough")
}
```
- `-x ** 2` means `-(x ** 2)`, as in mathematics.
- Bitwise operators bind tighter than comparison, so `flags & MASK == 0` means `(flags & MASK) == 0`. C gets this wrong.
- `a < b < c` and `a == b == c` are compile errors; write `a < b and b < c`.

## 7.3 Arithmetic

`+ - * / %` work on numbers of the same type. Mixed types need a conversion: `f64(count) * rate`. Overflow, division and remainder are specified in [chapter 2](02-types.md#22-primitive-types). `+` also concatenates strings and lists. `**` is power and `@` is the matrix product. On integers, `**` multiplies exactly and a negative exponent fails; on `f64` and `f32` it is the C library's `pow` (`x.pow(y)`), so `2.0 ** 0.5` is √2 and `x **= y` works on a variable, a field and an element; the float types implement the `Pow` trait, so a generic `a ** b` with `T: Pow` works on them too. All of them can be given to user types through operator traits ([chapter 2](02-types.md#operator-traits)).

## 7.4 Comparison, equality and identity

| Operator | Meaning | Requires |
|---|---|---|
| `==` `!=` | Structural equality | `Eq` |
| `===` `!==` | Same object | A class type |
| `<` `<=` `>` `>=` | Ordering | `Ord` |

`==` between unrelated types is a compile error. A `T?` compares with a `T`: the `T` is taken as a `T?`, so null is unequal to every value and `name == "Ada"` needs no null check first (`run/nullable_equality.dovy`). Numeric array types may define these operators element-wise instead, through `Equal` and `Compare` ([chapter 14](14-numerics-and-ai.md)).

## 7.5 Logic

`and`, `or` and `not` work on `Bool` only and short-circuit. There is no truthiness: `if list` is an error; write `if not list.isEmpty`.

## 7.6 Bitwise

`&`, `|`, `^`, `~`, `<<`, `>>` work on integers. `>>` is arithmetic on signed types and logical on unsigned types. A shift by a negative amount, or by the width of the type or more, fails; bits shifted out are not checked.

## 7.7 Null and error operators *(Locked)*

| Form | Meaning |
|---|---|
| `a ?? b` | `a` if it is not null, otherwise `b`. `a` must be a `T?`: on a `Result`, the error is dropped only on purpose, with `r.ok() ?? b` ([9.3](09-errors.md#handling-a-result)) |
| `a?.m()` | Call `m` if `a` is not null, otherwise null |
| `a?[i]` | Element `i`, or null if `a` is null, the index is out of range or the key is absent |
| `a?` | The value of `a`, or leave the function with the null or the `Err` |
| `a ??= b` | Assign `b` to `a` if `a` is null |

Details are in [chapter 9](09-errors.md).

## 7.8 Ranges

```kotlin dovy
1..10          // 1 to 10 inclusive
0..<n          // 0 to n-1
(0..<100).step(10)
'a'..'z'
x in 1..10
2..            // from 2, no upper bound
..<5           // up to 4, no lower bound
..             // everything; used as an index
```

A range is a value of type `Range<T>`. It is iterable when `T` is an integer or a `Char` and it has a lower bound. Open-ended ranges are used for slicing and in patterns, where the arms `..<0`, `0` and `1..` cover every `Int`. In a pattern, each bound is a literal or the name of a `const` ([8.2](08-control-flow.md#82-match)).

`Range<T>` is a prelude `value` with `lower: T?`, `upper: T?` and `inclusive: Bool`, a bound left out being null; it shows as written (`1..5`, `0..<n`, `2..`, `..`). On integers and characters it has `contains`, `iterator()` (so `for x in r` works on a range held in a variable) and `toList()`; on integers also `step(n)`, which iterates every `n`-th value from the lower bound, `size()` and `isEmpty()`. Iterating a range without a lower bound fails. `..` alone has no type of its own, so it needs one written where it is used as a value: `let all: Range<Int> = ..`. In `for`, `in`, slicing and patterns, a range written out is compiled to comparisons and a counting loop, with no `Range` made. Status: implemented (`run/range_values.dovy`, `errors/range_values.dovy`).

## 7.9 Membership

`x in c` and `x not in c` work on ranges, lists, sets, map keys, strings (`"at" in "cat"`) and any type with a `contains(x): Bool` method: `x in c` is `c.contains(x)`, and `c.containsKey(x)` on a map, with `x` evaluated first. On a range, closed or open (`x in 1..`, `x in ..<0`), it is one or two comparisons. A type without `contains`, or whose `contains` gives something other than a `Bool`, is a compile error. Status: implemented (`run/membership.dovy`).

## 7.10 Indexing and slicing

```kotlin dovy
list[0]                // fails if out of range
list?[0]               // T?, null if out of range
map["key"]             // V?, null if absent
list[2..5]             // elements 2 to 5, as a list of their own
list[2..<5]            // elements 2 to 4
list[2..]              // from index 2 to the end
list[..<3]             // the first three
matrix[i, j]           // several indices form a tuple
tensor[0..<3, .., 2]   // `..` alone is the whole axis
```

A range as the index is a call of the type's `slice(from, until)`: a missing start is 0, a missing end is `null` (to the end), and `a..b` is `a..<b + 1`. `List`, `Bytes` and `String` have it (a string's positions are `StrIndex` values, so its slice names its start and uses `..<`); a slice outside the collection fails like an index out of range. A type of the program is sliced the same way once it declares `slice` with two parameters.

`a?[i]` reads one element that may be missing: it calls the type's `getOrNull(i)` where there is one (every `Indexed` collection has it, giving `null` out of range), and otherwise its `get(i)` when that already gives a `T?` (`Keyed` collections, so `map?[k]` is `map[k]`). On an `a` that may be null it reads the value inside, like `?.`, and gives `null` when `a` is null. It cannot be assigned to (`a?[i] = v` is an error: there may be no element to change), nor take a range. Status: implemented.

On `List`, negative indices do not count from the end; `first`, `last`, `dropFirst(n)` and `dropLast(n)` say it in words. A numeric library is free to give negative indices that meaning in its own `Index` implementation.

## 7.11 Calls and member access

```kotlin dovy
connect("db", timeout = 2s)       // positional, then named
Point(1, 2)                       // construction is a call
list.map { it * 2 }               // trailing lambda
Color.BLACK                       // static member
user?.address?.city               // safe chain
```

Arguments are evaluated left to right, in the order written.

## 7.12 Type tests and casts

`x is T`, `x is not T`, `x as T`, `x as? T`; see [chapter 2](02-types.md#216-type-tests-and-casts). `is` also takes a pattern: `if result is Ok(v) { use(v) }`.

## 7.13 Assignment

Assignment is a statement. `a = b = c` and `if (x = y)` do not compile.

```kotlin dovy
x = 1
x += 1                      // and -= *= /= %= **= @= &= |= ^= <<= >>=
name ??= "anonymous"
(a, b) = (b, a)             // destructuring assignment
list[i] = v
list[i] += v                // list[i] = list[i] + v, the index computed once
point.x = 3
points[i].x = 3             // the element is taken out, changed and stored again
```

`c[i] op= v` reads the element with `get` and stores the result with `set`, so it works on any type that has both; on a `Map`, whose `get` gives `V?`, there is nothing to add to when the key is absent, so `counts[word] += 1` is refused with that advice: the program says what an absent key counts as, `counts[word] = (counts[word] ?? 0) + 1`, which finds the entry once ([27.4](27-performance.md)). An index that is more than names, literals and operators is computed once, before the element is read. A field of an element that is a value (`points[i].x = 3`, `lines[i].to.y += 1`) is changed through a copy of the element that is then stored at the same index; for an element that is a class instance, it is the instance that changes.

`a ??= v` assigns `v` when `a` is null: a `T?` variable, field or element, `v` being a `T`. `v` is evaluated only then. On a map, `cache[key] ??= compute(key)` adds an absent key and leaves a present one, the key computed once; a target that is never null is a compile error. Status: implemented (`run/null_assign.dovy`, `errors/null_assign.dovy`).

On a type with an operator trait, and for `**=` on floats, `a.b op= v` is `a.b = a.b.op(v)`: the field is read again, which has no effect since the left side is a variable and its fields. Status: implemented (`run/compound_fields.dovy`).

The left side must be a `var`, a mutable field, an index expression or a property with a setter. There is no `++` or `--`.

## 7.14 String interpolation

`"$name"` and `"${expr}"` call `show()` on the value. `"${x:spec}"` passes a format specification:

| Spec | Example | Result |
|---|---|---|
| `.N` | `"${3.14159:.2}"` | `3.14` |
| `0N` | `"${7:03}"` | `007` |
| `>N` `<N` `^N` | `"${name:>10}"` | Right, left, centre aligned in 10 columns |
| `x` `b` `o` | `"${255:x}"` | `ff` |
| `,` | `"${1234567:,}"` | `1,234,567` |

A specification is `[[fill]align][0][width][,][.decimals][x|X|b|o]`, its parts in that order, each optional:

- **Width and alignment.** The text is padded to `width` characters with `fill` (a space unless given before the alignment), on the left for `>`, the right for `<`, both sides for `^` (the extra one on the right); without an alignment, numbers go right and everything else left. Text longer than the width is kept whole. A width is at most 10,000.
- **`0`** pads a number with zeros after its sign (`"${-7:05}"` is `-0007`); it needs a width and takes no alignment, since `0>5` already says "zeros on the left".
- **`,`** puts a comma between each three digits of a number's integer part, for integers and floats.
- **`.N`** gives a float `N` decimals (0 to 100), rounded from its exact binary value with ties to even, so `"${2.675:.2}"` is `2.67` and `"${0.125:.2}"` is `0.12`, on every platform; NaN and the infinities are written as `show()` writes them. An `f32` is formatted from its own value (`"${f32(0.1):.10}"` is `0.1000000015`).
- **`x`, `X`, `b`, `o`** write an integer in base 16 (lowercase or uppercase), 2 or 8, with a `-` before a negative one; a `u64` keeps its full range.

Everything else is a compile error that names the part: `.N` on an integer (convert it first: `${f64(n):.2}`), a base on a float, `0` or `,` on text, `,` with a base, or a text that is not a specification. The value is formatted by functions of the prelude the compiler calls, so the result is the same compiled, interpreted and at compile time. Status: implemented.

## 7.15 Evaluation order

Operands, arguments and initializers are evaluated left to right. `and`, `or`, `??` and `?.` evaluate their right side only when needed. There is no undefined order of evaluation.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
