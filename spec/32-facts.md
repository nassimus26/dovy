# 32. Facts about values

[Back to the index](../SPEC.md)

A fact is something the compiler knows to hold for a value at a point of the program: that a name is not null, that it is a `Circle`, that an index is below a count, that a port lies between 1 and 65535. Dovy has always had the first two, as narrowing ([2.9](02-types.md#29-nullable-types-locked), [2.16](02-types.md#216-type-tests-and-casts)). This chapter makes every such piece of knowledge one system with one set of rules: where a fact comes from, how far it is carried, when it is lost, and what it is used for.

**One rule decides every case: a fact holds only while the compiler can show that the value in use is the value that was checked.** A test of one read says nothing about another read, of a field another method can assign, of a collection another fiber can change, or of an object a reference reaches. Where the compiler cannot show it is the same value, the fact is gone and the check stays.

The design follows the seven principles of the [design rules](../SPEC.md#design-rules):

| Principle | What it decides here |
|---|---|
| Readability | A condition is an ordinary Dovy expression. There is no second language for specifications, no proof script and no ghost code |
| Writability | Facts are inferred from the `if`, `match`, loops, `require` and `assert` a program already has. `requires` and `ensures` are needed only where inference stops: on `pub` and `internal` functions, and on the methods of traits and `open` methods |
| Understandability | What is proved is defined by a procedure with stated limits (32.9), not by a solver's best effort or a time limit, so the same program is proved the same way by every compiler and on every machine |
| Safety | A condition is proved, or checked at run time and listed, in every build mode alike. None is assumed by the compiler, and none is checked in one build and trusted in another. The one stated exception is a named fact a package gives, which is listed as given and never removes a check (32.7). A value whose type has a condition meets it at every moment, whatever is done to it (32.2) |
| Performance | A proved condition removes its bounds, conversion, division or overflow check in every build mode. A check the compiler inserts is a bounded test (32.8): a comparison of numbers, or a null, type, enum-case or flag test; a check that walks a collection or calls a function runs only where the program names it (32.7) |
| Consistency | Null checks, type tests, validation constraints, contracts, bounds checks and conversions are the same thing: a condition that must hold at a place, established by the same means |
| Verifiability | `dovy check --facts` lists every condition, proved or checked, with the reason. A project can make an unproved condition an error |

Most of this chapter is a design and is not built. Section [32.16](#3216-what-is-built) says exactly what each compiler does today; code blocks marked as designs do not compile yet.

## 32.1 Conditions

A **condition** is a `Bool` expression written in a small part of Dovy that the compiler can decide. It is built from **places**, constants and a fixed set of operations.

A **place** names a value that only the code in sight can change:

- a parameter, a `let`, `self`, a `var` local that no lambda changes (32.5), `it` in a type's condition (32.2), `result` in `ensures` (32.6);
- a place followed by a field: any field when the place holds a value type, a `let` field when it holds a class;
- a place followed by `count` when it holds a plain collection, which is a value ([28.1](28-collections-and-streams.md)), by `byteCount` (`String`, `Bytes`), or by `lower` and `upper` of a range, each once it is known not to be null.

What makes a place is a stable observation: two reads of it give the same answer unless the function being read changed it in between. A number, a string, a plain collection and a value type are such, and so is a `let` field of a class, which is read through a reference that cannot be re-pointed. That is not so for a collection that drops entries by itself: a `WeakMap` loses an entry when its key is freed ([28.3](28-collections-and-streams.md)), with no assignment and no other fiber, so its `count` is not a place, and the same holds for any collection that evicts. Nor for the thread-safe collections ([28.4](28-collections-and-streams.md#284-thread-safe-collections)), which are shared objects: another fiber can remove the last element between `xs.count > 0` and `xs[0]`, so their `count` is not a place and gives no fact. Nor is the `count` of a value whose type is a type parameter, since the bound `Collection` does not say which kind it is. A program takes a snapshot into a `let` (`let now = queue.toList()`) and reasons about that.

| Allowed | Written |
|---|---|
| Integer comparisons | `==`, `!=`, `<`, `<=`, `>`, `>=`, `x in a..b`, `x in a..<b`, between sums of places and integer constants |
| Integer arithmetic | `+`, `-`, unary `-`, `*` by an integer constant, `/` and `%` by a positive integer constant |
| Length of a string | `s.byteCount`, an integer like a `count`: the bytes of its UTF-8, not its characters |
| Emptiness | `xs.isEmpty` and `xs.isNotEmpty`, read as `xs.count == 0` and `xs.count > 0`, or `byteCount` for a `String` |
| Float bounds | A float place compared with a float constant: `0.0 <= it and it <= 1.0`. No arithmetic on floats |
| Null and type | `x == null`, `x != null`, `x is T`, `x is not T` |
| Enum cases | `x == Color.Red`, `x is Shape.Circle`, and their negations |
| Flags | A `Bool` place, alone or negated |
| Logic | `and`, `or`, `not`, parentheses |
| Opaque conditions | A call of a predicate function on places (32.7), or a named fact of [13.6](13-annotations-and-comptime.md#136-annotations-that-act) |

An integer constant is a literal or a `const`.

**Two readings, never mixed.** The same spelling can stand in a clause that only states a condition, or in ordinary code that runs:

- **A stated condition** (`where`, `requires`, `ensures`) is read in exact integers: `it + 1 > it` holds for every `Int`. Where it is checked at run time it is computed as written, in 128-bit integers, and the compiler shows at the declaration that this is enough: it bounds every intermediate value, each product, sum, quotient and remainder, and refuses the condition, whoever calls it, when one could reach 2^127 in size. The bounding is fixed, so that every compiler refuses the same conditions: the expression is taken as written, with no simplification, from its leaves up; each occurrence of a place has the full range of its base type, its condition and the other occurrences left aside (so `x - x` has the range of a difference, not zero); a constant has itself; `[a, b] + [c, d]` is `[a + c, b + d]`, `[a, b] - [c, d]` is `[a - d, b - c]`, a product by a constant `k` is `[k*a, k*b]` or the reverse for a negative `k`, unary `-` is a product by -1, a quotient by `k > 0` is `[a / k, b / k]` rounded toward zero, and a remainder by `k` is `[1 - k, k - 1]` cut to the sign the dividend can have. `requires x * 1073741824 * 1073741824 * 1073741824 >= 0` is an error that names the product, and so is a chain of products and divisions that grows past the bound, since a quotient is an intermediate like any other. For the proof procedure to use it, a condition is also refused when a coefficient of a place is 2^31 or more in size, in any inequality or division equation it gives, with each quotient and remainder a place of its own; the size of a place's coefficient is the sum of the sizes of its coefficients over all its occurrences, on both sides, after products are distributed over sums and before any division by a common factor, when a constant is 2^64 or more, when it divides by a constant of 2^31 or more, or when it names more than 12 places. So a check allocates nothing and can fail only because the condition is false. The bounds are on built-in integers; `BigInt` and `Decimal` are not places.
- **Ordinary code** (`if`, `while`, `match`, `require`, `assert`) keeps the meaning it has everywhere in Dovy ([2.2](02-types.md#22-primitive-types)): in an `if`, `x + 1 > x` adds with the overflow check and fails at the greatest `Int`. Each operation there has a condition of its own (the sum fits, the divisor is not zero), proved or checked before the comparison is made. The fact the comparison gives is about the values those operations produced, which are then the exact ones. A proof about a result never removes the checks needed to compute its operands.
- **Division and remainder** are those of the language: `/` rounds toward zero and `%` has the sign of its left operand, in a condition as in code. `-7 / 2` is -3 and `-7 % 2` is -1.
- **Floats.** A float condition is made of `<`, `<=`, `>` and `>=` against constants, joined by `and` and `or`; `==`, `!=` and `not` over a float comparison are not conditions, so `where not (it > 1.0)`, which NaN would meet, is refused. Each of the four is false for NaN, so NaN meets no bound and is never a `Probability`. From a float comparison that is false nothing is concluded: `not (x <= 1.0)` is not `x > 1.0`. Infinity is compared like any number.

Everything else is refused in a condition, with an error at the condition that names the part and the reason:

| Refused | Why |
|---|---|
| A product, quotient or remainder of two places (`i * n`, `a % b`) | Arithmetic with products of unknowns is undecidable. A program that needs it states the product as a `let` and reasons about that name |
| A call of an ordinary function | Its result can change between the check and the use, and the reader would have to open it to know what the condition says. A predicate function (32.7) is allowed, as an opaque condition |
| Quantifiers: "every element", "some element" | They need a solver that searches, whose answers vary with its heuristics. A property of every element is a fact of the element type (`List<Port>`, 32.11) or an opaque condition |
| Float arithmetic | Rounding and NaN make its laws differ from those a reader expects |
| The contents of a string | Patterns, e-mail addresses and the like are validation ([24.1](24-conveniences.md#241-validation)): checked where the value is made. They give no fact (32.2) |
| A `var` field of a class, a `var` a lambda changes, anything of a `shared class` but its `let` fields | Code out of sight can change it between the check and the use (32.5) |

## 32.2 Types with a condition

```kotlin dovy unbuilt
type Port = Int where 1 <= it and it <= 65535
type Percent = Int where it in 0..100
type Probability = f64 where 0.0 <= it and it <= 1.0
type NonEmpty<T> = List<T> where it.count > 0
type Name = String where it.byteCount in 1..200
```

`where` follows the type of a `type` declaration ([2.12](02-types.md#212-type-aliases)); `it` names the value. The type it follows is a value's: a number, a string, a plain collection, a value type. A class, a `shared class` and a thread-safe collection take no condition, since what they hold can change while a name still points at them. `where` is written nowhere else: a parameter or a field that needs a condition names such a type, so every condition on a type has a name and one place where it is read.

- **Still an alias.** `Port` is an `Int`: the same representation, the same operators, the same methods, accepted wherever an `Int` is read. In the relation of [25.3](25-semantics.md#253-types-and-subtyping), `A where c` is a subtype of `A`, and the type that joins a `Port` and an `Int`, as in `if c then port else 0`, is `Int`. A `let` without a type keeps the type of its value, condition included; a `var` without a type takes the base type, so `var p = cfg.port; p = 0` compiles and `var p: Port = cfg.port` is how a `var` keeps the condition. The conditions inside the type of a field, a `lazy let` or a function whose type is not written are those of its value too: `lazy let ports = Channel<Port>(1)` is a `Channel<Port>`. A function that takes the place of another, or whose place another takes, gives what that one says. What the name adds is a fact: a value of type `Port` satisfies the condition, for as long as it has that type. For a type that must not mix with `Int` at all, a one-field `value` is still the tool.
- **From `Int` to `Port`.** An `Int` is accepted where a `Port` is expected when the condition is a fact at that point. Otherwise the compiler checks it there (32.8). An `Int?` given where a `Port?` is expected, `let p: Port? = text.toInt()`, is checked when it is not null. A constant is checked while compiling: `let p: Port = 0` is an error. Code after a call that never returns, such as `fail("no")`, is not reached, so no condition is refused there.
- **Tests.** `x is Port` tests the condition and gives the fact in the branch where it holds, as `x is Circle` does; `x as? Port` is a `Port?`, `x as Port` fails with the condition and the value. `Port(x)` converts like `Int(x)` and then checks the condition, as `u16(x)` checks its range.
- **Arithmetic gives the base type.** `port + 1` is an `Int`, known to lie in 2..65536. It is a `Port` again only where that is asked and proved or checked.
- **A `var` of a type with a condition meets it at every moment.** A **change** to a place is an assignment to it, to a part of it (a field, an element) or to what contains it, passing any of these `inout`, or a `mut fun` called on any of these. The rule is the same for all of them, and for locals, parameters and fields alike:
  - *An assignment*, to the place or to a part of it, is proved, or checked on the new value before the write, so the old value stays when the check fails. With `type Ordered = Span where it.lo <= it.hi`, `s.lo = 9` on a `var s: Ordered` is checked as `9 <= s.hi` first.
  - *A change in place*, by `inout` or a `mut fun`, on the place or a part of it (`zero(&s.hi)`), is accepted in two cases. The `inout` parameter is declared with the same type, so every write inside the callee is checked; this covers only the condition of the place that is passed, and the condition of every value that contains it (an `Ordered` whose `hi` is passed as an `inout Percent`) needs the second case. Or the callee is a built-in operation of a plain collection or a string whose `ensures` proves the condition and which calls no function of the program, so no function argument and no `==`, `hash` or `compare` of the program's: `add`, `removeLast`, `xs[i] = v`, and not `sortBy { ... }`, which a failing lambda could stop half way. Such an operation does its long work first, the allocation and the copy that a shared or full buffer needs, on storage the variable does not yet use, where a cancellation or a failure leaves the old value in place; it then commits in a fixed number of instructions, and only that commit is not interrupted ([11.4](11-concurrency.md)). No function of the program gets this treatment, private or not: none receives a region that is not interrupted, and its own cancellation points stay as they are. A function of the program, of any visibility, changes a caller's conditioned value by taking an `inout` of that type (the first case), so nothing about its body decides whether a caller compiles. An `ensures` speaks of a return only: a callee that empties a list, parks, and refills it keeps `count > 0` on every return and still leaves an empty list behind when it is cancelled in between, so it is not accepted.
  - *Every other change in place is a compile error*, never a check made after the damage, and never a hidden copy (below).
- **Fields.** A field of type `Port` holds a `Port` for the value's whole life, so each read gives the condition, even on a class shared between fibers. It changes by the rule above, with nothing added: an assignment proved or checked before the write, a change in place proved or refused. The copy-in and checked copy-out of [24.1](24-conveniences.md#241-validation) stays what the annotations of that chapter do, and is not used for a type's condition: a copy of a list on every call is a cost this chapter does not hide.
- **A field of a `@Soa` type** does not name a type with a condition. Its columns ([4.8](04-type-members.md#48-generated-members)) are public lists of plain elements, `ps.port[0] = 0`, so nothing would check an element, and reading one could not give the condition. The error is on the field.
- **A type with a condition implements no trait; its base type does.** So the argument of a bounded type parameter is the base type: with `fun wipe<C: MutableCollection<Int>>(c: inout C)`, `wipe(&names)` passes a `NonEmpty` as an `inout List`, and is refused like any writable widening; with `fun reset<T: Zero>(x: inout T)`, `reset(&port)` is refused too, and `reset<Port>` is an error. An unbounded `T` may be `Port`, since a body that knows nothing of `T` only moves and copies its values. Reflection on `T` ([13.5](13-annotations-and-comptime.md)) obeys the condition of the type it is given: `T.construct` tests it as `T(x)` does, `x.set` checks it before the write, and `x.call` of a `mut fun` follows the rule for a change in place; for a condition with a predicate, `T.construct` runs it in a decoder and is an error elsewhere. What is refused is binding a bounded type parameter of a function to the type with the condition. Where a trait is asked of the type of a field, an element or a key (`Eq` and `Hash` of a `value Server(port: Port)`, `Map<Port, Server>`, `@Derive(Json)`), or a member is called on a value, the base type's implementation is used: `port.clamp(...)` reads the base value, and `names.add(...)` is a change in place judged by the member's `ensures`. A generic type whose members can make a `T` through its bound (`T.zero()`) refuses `Port` as that argument. Inference follows the same line: `Box(port)` and `[port]` are a `Box<Port>` and a `List<Port>`.
- **Reading widens, writing does not.** A `Port` is read as an `Int` anywhere, since the reader has its own copy. A place of type `Port` is never handed out as a writable `Int`: not as an `inout Int`, and not through a type argument of a class (`Box<Port>` is not a `Box<Int>`).
- **A condition with a predicate** (32.7) is never checked by the compiler on its own: where any part of a type's condition is opaque, a value enters the type only by a test the program writes, and an assignment or a change in place that is not proved is an error, for fields too. Decoders and `checked` do run the predicate, since validating is what they are called for, and the listing shows it.
- **One condition per name, combined by naming.** `type Even = Int where it % 2 == 0` and `type EvenPort = Port where it % 2 == 0` are both fine; `EvenPort` has both conditions.
- **Validation and conditions meet at the type, and only there.** A field of type `Port` is validated by decoders and `checked` ([24.1](24-conveniences.md#241-validation)) like a field with `@Range(1..65535)`, with the message `must be between 1 and 65535`. Two rules keep a fact from resting on a validation that has not succeeded:
  - *A broken condition of a type is never noted and passed over.* Inside `validation.collecting`, where a broken constraint is noted so that every violation is reported, a value with a field whose type's condition is broken is not built. Every violation of its fields is noted and the constructor call does not return: it ends as a failure does, which the decoder or `T.checked` around it catches. No value is made, and `T.checked` and a decoder give their `Err`; JSON, TOML, YAML and configuration then read the rest of the document to report what it breaks too. `validation.decode` does the same for a decoder of the program's own. `validation.collecting` and `validation.decoded`, which promise a value, fail. No `Port` holding 0 exists, even for a moment.
  - *The annotations of 24.1 give no fact.* `@Range`, `@NotEmpty` and the others stay checks made where a value is built or changed. A value they reject can still exist as an ordinary value of its type, inside `validation.collecting`, returned by `validation.decoded`, in a field whose type names a type parameter, or in a group that was not run, and a function that takes that type cannot know how its argument was made. So reading a field with `@NotEmpty` says nothing about its count; a field of type `NonEmpty<Int>` does. A rule a program relies on is a type.

```kotlin dovy unbuilt
var port: Port = 8080
port = next                      // proved, or checked before the write
reset(&port)                     // error when `reset` takes an `inout Int`: it could store 0

var names: NonEmpty<String> = ["Ada"]
names.add("Grace")               // proved: `add` ensures count == old(count) + 1, so count is 2
names.removeLast()               // proved: count is 2, and `removeLast` takes one from a count above 0

var solo: NonEmpty<String> = ["Ada"]
solo.removeLast()                // error: the count of `solo` is 1, and is 0 after it

fun trim(names: inout NonEmpty<String>) {
    names.removeLast()           // error: nothing here says the count is above 1
    if names.count > 1 {
        names.removeLast()       // proved
    }
}

var rest: List<String> = solo    // a copy, of the base type
rest.removeLast()
if rest.count > 0 { solo = rest }
```

- What an operation says of the count after it is all that is asked: `names.sort()` keeps the count, `ages["Ana"] = 30` adds one entry or none, and `removeWhere` leaves no more than there were. A lambda given to it, as to `sortBy`, that changes the same collection is judged by its own changes. The error says what is known and what is missing, and what to do: test first, or change a copy of the base type and assign it back, where the assignment is proved or checked. A copy isolates the change because a type with a condition is a value's. Nothing runs between a change and its check, so there is no moment, and no failure or cancellation, that leaves an invalid value behind.

## 32.3 Where facts come from

A fact is in force from the point that establishes it to the end of the scope of the places it names, or of the lambda that established it, unless it is lost first (32.5). Each part of a condition is a fact from where it is evaluated: in `if xs.count > 0 and drain(&xs) { ... }` the first part is lost when the second changes `xs`.

| Source | Facts |
|---|---|
| A type | A value's declared type gives the type's condition, the range of its integer type, and `count >= 0` |
| A constant | Its value. A list literal has its count: `["Ada"]` has `count == 1`. A string literal has its bytes: `"é"` has `byteCount == 2`. An `Array<T, N>` has `count == N`. A `const` is its value wherever it is read, and one that is a list has its count: `2 * WIDTH` is a multiple of a constant |
| `if c then a else b`, `match`, `a ?? b`, as a value | Between the least and the greatest that the branches reached give, each with what is known where it ends; the condition of a type that all of them have |
| `let y = e`, with `e` built from the arithmetic of 32.1 | `y == e`, for as long as the places of `e` are unchanged. `let b = a` gives `b` every fact of `a` |
| `a + b` of two strings | `byteCount == a.byteCount + b.byteCount` |
| `x = e` on a `var` | `x == e`, when `e` does not name `x` |
| `a * b`, `a / b`, `a % b`, `a & b`, `a \| b`, `a ^ b`, `a << k`, `a >> k` | What the ranges of `a` and `b` say of the result (32.9, 12) |
| `if c { A } else { B }`, `if c then a else b` | `c` in `A`, `not c` in `B`. After an `if` whose branch never completes (`return`, `break`, `continue`, `fail`), the other branch's fact |
| `a and b`, `a or b` | `b` is checked knowing `a`, or knowing `not a` |
| `while c { }` | `c` in the body; `not c` after a loop that has no `break` |
| `for i in a..<b`, `for i in a..b` | `a <= i and i < b`, or `i <= b`, where the ends are two new places that hold the values of `a` and `b` on entry: a body that changes `b` does not change them |
| `for i in xs.indices` | `0 <= i and i < xs.count`, while `xs` is unchanged |
| `match` | In each arm, what its pattern says: a literal, a range (`1..9`), an enum case, a type, `null`, and its guard. A later arm also knows that the earlier arms without a guard did not match |
| `require(c)`, `assert c` | `c`, from the next statement on. `check(c, ...)` of 24.1 gives none: where violations are collected it notes the failure and goes on |
| A conversion | After `u16(x)`, `x in 0..65535`, and the result equals `x` |
| A call | The callee's `ensures` (32.6), and its result type's condition. The count of what it gives, and of a `Bytes`, is at least 0 |

`debugAssert(c)` gives no fact: it is not checked in release builds, and a fact is the same in every build.

```kotlin dovy
fun average(xs: NonEmpty<f64>): f64 = xs.sum() / f64(xs.count)

fun report(xs: List<f64>) {
    if xs.count > 0 {
        print(average(xs))                 // proved: `xs.count > 0` is a fact here
    }
}
```

No wrapper is built and nothing is converted: the `if` the program needed anyway is the proof.

## 32.4 Loops

A loop's body is read in the order of its text. At its head the compiler keeps the facts that hold on entry and that the body cannot break:

- a fact that names no `var` the body assigns is kept;
- a fact recorded on entry (not one that could be derived) that names such a `var` is a candidate, each inequality on its own, the first 32 in the order they were established: from `lo == 0` on entry, `lo >= 0` and `lo <= 0` are two candidates. A candidate is kept when it is proved at the end of the body and at each `continue`, taking as given the candidates still standing. One that fails is struck, and the body is read again without it, until a round strikes none. So a fact is never kept on the strength of one that was dropped: with `x = y` and then `y = -1` in the body, `y >= 0` is struck first, and `x >= 0`, which leaned on it, in the next round. After four rounds that each struck one, every candidate left is dropped, and a loop inside three others has none;
- an assignment `x = e` in the body keeps a candidate that names `x` when the candidate is proved of `e` just before it, so `lo = mid + 1` keeps `lo >= 0` because `mid + 1 >= 0`;
- a fact that is not an inequality (`x != null`, a type, `a or b`, a predicate) and names a `var` the body assigns is dropped at the head;
- "assigns" means any change of 32.2: an assignment to the `var`, to a part of it (`p.x += 1`) or to an `inout` parameter, passing it `inout`, a `mut fun` on it, with what the callee ensures. The ends of a `for` range are computed once, before the loop (32.3);
- every other fact is dropped at the head, and found again from the loop's condition.

After the loop, the facts of its head hold with the contrary of its condition; where it has a `break`, only what that and the facts at each `break` have in common (32.5).

There are no loop invariants to write. Where the body needs a fact the head does not have, `assert c` states it: it is proved or checked there like any condition, and is a fact after it.

The example proves that every index is in range, and nothing more: for the answer to be right the list must be ordered, which is the `requires` of `search` in 32.14.

```kotlin dovy
fun indexOf(xs: List<Int>, target: Int): Int? {
    var lo = 0
    var hi = xs.count
    while lo < hi {
        let mid = lo + (hi - lo) / 2       // lo <= mid and mid < hi
        let x = xs[mid]                    // proved: no bounds check
        if x == target then return mid
        if x < target { lo = mid + 1 } else { hi = mid }
    }
    return null
}
```

`hi <= xs.count` holds on entry and survives `hi = mid`, since `mid < hi`; `lo >= 0` survives `lo = mid + 1`. With the loop's condition `lo < hi`, that gives `0 <= mid and mid < xs.count`. Step by step, with `d = hi - lo` and `q = d / 2`:

| Known | From |
|---|---|
| `d >= 1` | `lo < hi` |
| `2*q <= d` and `d <= 2*q + 1` | The division, with `d >= 0` (32.9) |
| `q >= 0` | `2*q >= d - 1 >= 0` |
| `q <= d - 1` | `2*q <= d` and `1 <= d` add to `2*q <= 2*d - 1`; halved and rounded down, `q <= d - 1` |
| `lo <= mid` and `mid <= hi - 1` | `mid == lo + q` |
| `0 <= mid` and `mid < xs.count` | `lo >= 0` and `hi <= xs.count` |

`hi - lo` and `lo + q` each have their overflow condition. `hi - lo` fits because `0 <= lo`, `lo < hi` and `hi <= xs.count` put it between 1 and the greatest `Int`; `lo + q` fits because it is at most `hi - 1`. The bounds of `Int` are facts of the type, with constants the procedure holds (32.9).

## 32.5 When a fact is lost

A fact is lost when a place it names may have changed. Because a place is something only the code in sight can change (32.1), the list is short and every item is visible in the function being read:

| Event | Effect |
|---|---|
| Assignment to a `var` | Numeric facts naming it are rewritten when the new value is the old one plus or minus a constant (`i += 1` turns `i < n` into `i <= n`); every other fact naming it is dropped, but for the candidates of a loop (32.4). Then `x == e` applies, when `e` does not name `x` (32.3) |
| Any other change (32.2): to a part of a place, by `inout`, by a `mut fun` | Facts naming the place, a part of it, or a value that contains it are dropped: after `f(&p.x)`, those about `p.x` and those about `p`, such as `isValid(p)`. What was known of the place passes to a new place that stands for its value before the call, one for each call, and `old(e)` in the callee's `ensures` is read on it: with `count > 1` known, `removeLast` gives `old > 1` and so `count == old - 1`, which is above 0. The condition of a containing place's type is not such a fact: it is kept by the rule of 32.2 |
| A lambda, or a `lazy` argument | Its body runs later, perhaps never, perhaps after the function went on. It starts with the facts that name only `let`s, parameters that cannot change and the quotients and `for` ends made from them, and the conditions of types; a fact about a `var` does not enter it. A fact established inside it ends with it: `catchFailure { require(i < n) }` proves nothing after the block. A `var` that a lambda changes is not a place anywhere in the function; if its type has a condition it still gives that, at each read |
| A call | Nothing else. A call cannot change a caller's locals, values are copied, and class `var` fields carry no facts to lose |
| Another fiber, parking, `await` | Nothing. Places are confined to the fiber: what fibers share is a `shared class`, whose `var` fields are not places, or a thread-safe collection, whose `count` is not one (32.1) |

A `var` field of a class is read into a `let` to learn something about it, as for a null check today. A field whose type has a condition gives that condition at each read, and nothing else: two reads of a shared `port: Port` are both in 1..65535 and need not be equal, so `if server.port == 80` says nothing about the next read.

A `let` does not freeze what a reference in it reaches. So a fact is about values: a condition that calls a predicate (32.7) is carried only for arguments whose type is made, at every depth, of numbers, strings, enums, plain collections that do not drop entries by themselves (32.1), value types and classes that are not `open` and have only `let` fields. A function type, an `open` class, `any Trait`, `dyn`, a thread-safe type and a type parameter do not qualify. On other arguments the predicate is true when it is tested and is not kept, and a `where` or a `requires` that calls a predicate on such a type is refused at its declaration, since no caller could ever meet it. A type parameter never qualifies, so a function with a predicate `requires` over `List<T>` is refused: it is written for the element types it is used with, or takes a type whose condition is the predicate.

Where two branches meet, a fact of one branch is kept when 32.9 proves it from the facts of the other, taken in the order the first branch and then the second established them: after `if c { x = 1 } else { x = 2 }`, `1 <= x` and `x <= 2`. The `ensures` inferred for a private function (32.6) is found the same way over its `return`s. A fact given as `a or b` is kept as written and used by trying each side.

## 32.6 Across functions: `requires` and `ensures`

A parameter type with a condition is the first tool, and usually enough. A condition that relates several parameters, or the result to them, is written after the signature:

```kotlin dovy
pub fun slice<T>(xs: List<T>, from: Int, to: Int): List<T>
    requires 0 <= from and from <= to and to <= xs.count
    ensures result.count == to - from
{
    ...
}
```

Each clause starts with its word, on the line of the signature or on a line of its own, and ends with that line under the rules of [1.7](01-lexical.md#17-statement-termination). The body follows the last clause: a `{` there, on the same line or the next, starts the body and is never a trailing lambda. `requires` and `ensures` are keywords only there. In a function with an `ensures`, no parameter is named `result` or `old`.

- **`requires`** is the caller's duty. It is proved or checked at each call, so a failure names the call that broke it, and it is a fact in the body. A parameter stands for the value its argument had when it was evaluated: in `bump(i, &i)`, with `ensures b == a + 1`, `a` is the old `i`, a place of its own, and no fact says `i == i + 1`; in `at(i, zero(&i))`, `k` is the `i` read first, not the `i` that `zero` left. The operands of an operator and of an index follow the same rule. No clause, `requires`, `ensures` or `old(...)`, names a `lazy` parameter: checking it would evaluate an argument the body may never read.
- **`ensures`** is the function's duty. It is proved where the function ends, or checked there, in every build mode: at each `return`, at a `?` that gives back an `Err` or null, and at the end of a body that gives nothing. It is a fact for the caller after the call. `result` names the result, and `old(e)` the value of `e` on entry, for an `inout` parameter or the receiver of a `mut fun`: `ensures count == old(count) + 1`. `e` is a number, a `Bool` or an enum case, so `old` copies a scalar and never a collection.
- **Several clauses** are allowed and read as `and`. They name parameters, `self`, `result` and `old(...)` only, and their fields: `requires s.lo <= s.hi`, `ensures result.lo >= 0`. A field is named where a read of it is a place (32.1): any field of a value, a `let` field of a class. A clause says nothing of a property that is computed, nor of a field the function itself could not read. A method names the fields of its object as its body does, `count` or `self.count`; a parameter of the same name hides the first.
- **`pub` and `internal` functions state their contract.** It is part of the signature: a change to it re-checks callers, as a change of type does, and a body that changes does not ([2.17](02-types.md#217-type-inference)).
- **Private functions need none, and no check is moved.** A check in a private function's body stays where it is written, after the work written before it: a function that logs and then indexes still logs before it fails. For a private function the compiler uses what it can see, since every caller is in the same file or type:
  - its `ensures`, when it is not recursive, is what is a fact about the result at every `return`;
  - a condition in its body that names only parameters, unchanged since entry, is proved when it is a fact at every call. When one call cannot prove it, the check stays in the body. A private function that is used as a value has callers the compiler cannot see, and keeps every check of its body. So does one that implements a member of a trait. A recursive function's calls of itself are calls like the others.

  A private function may still write either clause, and then nothing is inferred for that clause. This is the one inference that crosses a function, and it cannot change what a program does, only which checks remain.
- **Traits and `open` methods.** A trait's method, and an `open` method of a class, state the contract. Every implementation and override is held to it: it has the same `requires` and cannot write one, its body is proved or checked against the stated `ensures`, and it may add `ensures`. Nothing is inferred for an `open` method, whatever its visibility. A call through the trait or the parent proves or checks the stated `requires` at the call.
- **`show()` has no `requires`.** `print`, `"${x}"`, a list that is shown and the formats call the `show(): String` of a type where the program names nothing, so no test could stand before that call: a `requires` on it is an error. The other members that an operator, a `for` or an index calls without their name are checked there like a call.
- **Conditions of types follow the same direction.** A parameter of an implementation or an override may drop the condition the trait or the parent states, or take a weaker one, and never asks for more; an `inout` parameter keeps the same type. The result gives the condition stated, or a stronger one, and a result type that is not written is the one stated. So a call through the trait, which checks what the trait says, is right for whatever it reaches.
- **Function values.** A function type keeps the conditions of its parameter and result types: a `(Port) -> Int` is called with a `Port`, proved or checked at the call, and is not accepted where an `(Int) -> Int` is expected; an `(Int) -> Int` is accepted as a `(Port) -> Int`. A `requires` clause is not part of a function type. What a function with `requires` clauses becomes as a value depends on the work a clause needs. A clause the compiler decides (numbers, null, enum cases, flags, and types whose own conditions are decided) is a bounded test: the function is used as its **checked entry**, where such clauses are tested on entry, in every build, and a failure names the function and where it became a value; a call of such a value can fail, and `@NoFail` counts it ([11.6](11-concurrency.md#116-shared-class)). A function with an opaque `requires` (32.7) cannot be used as a value: a predicate would run at every call through it, and a named fact has nothing to run. The program writes the lambda, where the fact about a captured `let` is still in force: `let lookup = { t -> search(table, t) }`.

```kotlin dovy
fun half(x: Int): Int
    requires x > 0
{
    return x / 2
}

half(n)                          // `n > 0` proved or checked here, at the call
let operation = half             // (Int) -> Int: the checked entry of `half`
operation(0)                     // fails in `half`: requires `x > 0`, x is 0
```

- **Foreign and `unsafe` code.** The `ensures` of a `@Foreign` function is checked by the caller after the call, since there is no Dovy body to prove it in.
- **The built-in operations are stated the same way**, which is what makes this one system: indexing requires `0 <= i and i < count`, `u16(x)` requires `x in 0..65535`, `a + b` requires that the sum fits, `a / b` and `a % b` require `b != 0` and, for signed types, that `a` is not the least value when `b` is -1. The standard library's `ensures` say the rest: `min(a, b)` ensures `result <= a and result <= b` and that it is one of them, `x.clamp(lo, hi)` ensures `lo <= result and result <= hi`.
- **A contract belongs to the operation the call resolves to, on the receiver's type, never to a name or an operator.** `xs[i] = v` keeps the count of a list and can add an entry to a map:

| Operation | Ensures |
|---|---|
| `List.add(x)`, `List.insert(i, x)` | `count == old(count) + 1` |
| `List.addAll(ys)` | `count == old(count) + ys.count` |
| `List.removeAt(i)`, which fails when there is no such element | `count == old(count) - 1` |
| `List.removeLast()`, which gives null and changes nothing on an empty list | `(old(count) > 0 and count == old(count) - 1) or (old(count) == 0 and count == 0)` |
| `List.removeWhere(f)` | `count <= old(count)` |
| `List[i] = v`, `Array[i] = v`, and `swap` and the sorts of a list | `count == old(count)` |
| `Map[k] = v`, `Map.update(k, f)`, `Set.add(x)` | `old(count) <= count and count <= old(count) + 1` |
| `Map.remove(k)`, `Set.remove(x)` | `old(count) - 1 <= count and count <= old(count)` |
| `clear()` of a list, a map or a set | `count == 0` |

  A built-in operation that may change the collection and has no row gives no new fact about the count: after it, only the type's condition and `count >= 0` are known. A read changes nothing and keeps every fact. A change to an element of a list or an array, or to a part of one (`xs[i].x = 1`, `inc(&xs[i])`), keeps the collection's `count`, and a decided condition that names nothing but that count needs no new proof after it. An element that is replaced is released after the commit.
- **What the collections already return stays.** `first` and `last` are nullable ([28.1](28-collections-and-streams.md)) and stay so: a count that is known to be positive does not change their type, since the first element of a `List<Int?>` can be null. `xs[0]` is the read that a proved count makes free.

`@Requires(key)` on a function ([11.9](11-concurrency.md)) says something else, that a context key is bound where the function is called. It is not a fact about a value and keeps its own rules. Where 13.6 writes the need for a named fact as `@Requires(Loaded("orders"))`, that one is a `requires` of this chapter.

## 32.7 Opaque conditions

Some properties are outside the language of 32.1: that a list is ordered, that one list holds the same elements as another, that a relation of a row was loaded. They are **opaque conditions**: the compiler carries them, but never reasons about what they mean.

- A **predicate function** is a function returning `Bool` that is pure by the rule of [24.1](24-conveniences.md#241-validation): no I/O, clock, task, C code or shared state, itself or through what it calls. A call of one on places is a condition: `isOrdered(result)`.
- A **named fact** ([13.6](13-annotations-and-comptime.md#136-annotations-that-act)) is an opaque condition with no body, given by the package that declares it: `Customer[Loaded("orders")]`.

Both follow every rule of this chapter: carried through `let`, `if`, `match` and calls, joined where branches meet, lost when a place they name may have changed. Two opaque conditions are the same when they call the same function on the same places.

What differs is how they are established, since the compiler cannot prove them. It never runs a predicate the program did not name at that place:

| Where | What the compiler does |
|---|---|
| `if isOrdered(xs)`, `require(isOrdered(xs))`, `assert` | The program runs the predicate. It is a fact where it held |
| `ensures isOrdered(result)` | Runs the predicate at each `return`, in every build mode. The clause names the function it runs, in the signature; the listing gives it with the function's name. A function that does not want the pass does not make the promise |
| `type Sorted = List<Int> where isOrdered(it)` | Entered only by a test the program writes: `xs is Sorted`, `xs as? Sorted`, `Sorted(xs)`. A `List<Int>` given where a `Sorted` is expected, assigned to a `Sorted` field or left by a change in place is an error, not a run of the predicate; with `where isOrdered(it) and it.count > 0` the whole condition follows this rule (32.2). The type then carries the fact through fields, calls and function types at no cost |
| `requires isOrdered(xs)`, when it is not a fact at the call | A compile error. The caller writes the test, `if isOrdered(xs) { ... }` or `require(isOrdered(xs))`, so a pass over a list is in the code that pays for it, once, and a binary search stays logarithmic |
| A named fact | Given only by the package that declares it, which answers for it as for `unsafe` code. It is not a checked guarantee, and the listing never shows it as one: it is `given`, with the package, and `dovy audit` lists it |

- **A condition is opaque when establishing it needs a predicate, however it is spelled.** `xs is Sorted` in a `requires`, an `ensures` or a `where`, with `Sorted` or an alias it is built on holding a predicate, is the opaque condition `isOrdered(xs)` and follows every rule of this section: never run by the compiler at a call, refused for a function value. In ordinary code, `if xs is Sorted` is a test the program wrote, and runs the predicate there.
- **A predicate call is a call.** It counts for `@NoAlloc`, `@NoFail` and `@NoSuspend` like any other, where it is written and at the `return` of a function that ensures it.
- **Its arguments cannot change behind it.** A predicate's fact is kept only for arguments made of values and of classes that are not `open` and have only `let` fields (32.5). A predicate calls no function through a trait object or a function value, where the purity rule of 24.1 could not follow.
- **Nothing rests on a claim nobody ran.** An opaque condition never removes a check: bounds, conversions, division and overflow are stated in the language of 32.1, and are proved only from facts in that language. A `given` fact proves one thing, a `requires` that names the same fact of the same package. Opaque conditions take no part in the arithmetic of 32.9: a fact with an opaque part, such as `not P or i < xs.count`, is not used to prove a comparison of numbers, and no branch is judged unreachable because of one. An `ensures` that is wrong fails where it is checked, in release builds as in tests: a `sorted` that returns its input fails at its `return`, and never hands an unordered list to a search.

## 32.8 When a condition is not proved

Every condition is of one of two kinds, and the whole chapter uses this one division. A **decided** condition is built from the comparisons of numbers and the null, type, enum-case and flag tests of 32.1, over types whose own conditions are decided; checking it is a **bounded test**, a fixed number of comparisons that calls nothing. An **opaque** condition needs a predicate or a package's word, and follows 32.7. Only a bounded test is ever inserted by the compiler. A test of a type whose condition sits inside a type argument (`xs is List<Port>`) needs a pass over the collection: it is not a bounded test, and is refused in a clause.

Each place where a decided condition must hold has one of four outcomes, the same in every build mode, and none is silent. "Proved" is tried first: in code whose facts contradict each other, which cannot run, no condition is disproved. It is proved when its proof (32.9) meets the contradiction, and checked when the facts that contradict each other say nothing of what it names.

1. **Proved.** The check is gone, in every build mode.
2. **Disproved.** The facts show that it cannot hold: a compile error.
3. **Checked.** The compiler inserts the check there. It fails like `require`, with the condition and the values involved, and it is listed by `dovy check --facts`. This is the default, and it is what Dovy already does for an index or a conversion it cannot prove.
4. **Refused.** A compile error, where a check cannot be inserted or was ruled out:
   - the lint `unproved-condition` is `"deny"` under `[lints]` in the `dovy.toml` of the project; `"warn"` makes it a warning, and `"allow"` is the default. It is about the project's own code: a dependency's setting counts when that package is checked by itself. `@Suppress("unproved-condition")` on a function or a type accepts the checks inside it;
   - the function is `@NoFail` ([11.6](11-concurrency.md#116-shared-class)): an inserted check could fail;
   - the check would not be a bounded test: a `List<Int>` given where a `List<Port>` is expected would need a pass over the list, and an opaque `requires` would need a call (32.7). The program writes that pass, `xs.map { Port(it) }`, or that test;
   - a change in place could break the condition of the place's type (32.2), on a local, a parameter or a field.

An inserted check is made once, where the condition is first needed, and is a fact after it on the paths that pass through it: a check in code that may not run (the right side of `or` or `and`, a lambda, a `lazy` argument) is a fact inside that code only.

Beside its outcome each condition has its **evidence**, which the listing gives: proved from facts the compiler decided, checked at run time, or resting on a fact a package gave (32.7). The third never removes a check.

## 32.9 What is proved

Whether a condition is proved does not depend on the compiler, the machine or the time allowed. It is defined by this procedure, which both compilers implement step for step and the conformance suite fixes:

1. **Places are numbered** in the order they first appear in the function's text; a `let` is numbered after its value, where its scope begins, and a field or a count of a place is numbered where that expression first appears. The two ends of a `for` are numbered at the `for`, the lower first. The quotient and the remainder of a division are places numbered where the division is written, the quotient first; the same dividend and divisor share them for as long as no place of the dividend has changed, and after a change the division has new places. A loop head counts as a change of every `var` its body changes, and a join as a change of every `var` a branch changed. A division inside a type's condition or a callee's contract is numbered where that condition is used, in the order of the condition's text. In the function's own body, `old(e)` is numbered at the signature; for a caller it is the place of 32.5, one for each call. Where a callee's contract is used, its parameters stand for the values the arguments had when they were evaluated; an argument that is not a place, or whose place a later argument or the call itself changes, is a new place numbered at the call.
2. **Facts are kept in a normal form.** Each integer condition is a set of inequalities `c1*p1 + ... + cn*pn <= k` over places, with integer coefficients, terms in the order of their places, divided by the greatest common divisor of the coefficients with `k` rounded down. `x == y` is two inequalities; `x != y` is the two cases `x < y or x > y`. Two inequalities with the same left side are one, with the smaller `k`. A choice (`or`) that is already recorded is not recorded again. A choice is recorded without the cases that never hold, such as the `n != 0` of a call given 0, and not at all when one of its cases always holds. An inequality with no place left is `0 <= k`: a contradiction when `k` is negative, and dropped otherwise.
3. **Numbers.** Coefficients are below 2^31 in size and constants below 2^100, held exactly, both tested on the normal form. That holds the bounds of every built-in integer type, which are facts of the type: `-2^63 <= x and x <= 2^63 - 1` for an `Int`. An inequality that passes either bound is dropped, which can only lose a proof; in a fact with `or`, the case stays and loses only that inequality. A division by a constant of 2^31 or more gives no fact.
4. **Division.** `q = a / k` and `r = a % k`, for a constant `k > 0`, give `a == k*q + r` and two cases: `a >= 0 and 0 <= r and r <= k - 1`, or `a <= -1 and 1 - k <= r and r <= 0`. The equation keeps the remainder tied to what was divided. When the division is established, one case alone is recorded if the sign of `a` is settled by lookup: `a` is a place of an unsigned type, or an expression of ordinary code whose type is unsigned (its own operations were checked), or `a >= 0` or `a <= -1` is a recorded fact in normal form. Otherwise both are, as one fact with `or`. In a stated condition, which is read in exact integers, `x - y` of two `u32` can be negative and has both cases. A division's facts are established again wherever the division is written.
5. **Lookup first.** A goal is taken one `and` part at a time, each a query of its own. A part whose inequalities, in normal form, are all recorded facts is proved without a query, and so is a part with `or` or `!=` when the same disjunction is recorded: a condition identical to a test the program made is always proved.
6. **The facts of a query** are collected from the goal outward, after the negation of the goal, whose places, inequalities and cases are counted first: the facts that name a place of the goal, in the order they were established, then those that name a place of these, and so on. A fact that would bring a thirteenth place, a sixty-fifth inequality or a ninth case is left out, with every fact after it, and the query goes on with those held; a fact with `or` counts all its inequalities. Fewer facts can only lose a proof. The order is fixed: the facts of a place's type, and the equation of a division, are established where the place is numbered; a fact rewritten by an assignment keeps its position; `==` records `<=` and then `>=`. Several branches or `return`s are joined two at a time, in the order of the text.
7. **A goal is proved by contradiction.** The negation of the goal is added to the facts collected. A contradiction is looked for, and proves the goal. Then the places are eliminated one at a time, the highest number first (Fourier and Motzkin's method): two inequalities with coefficients `a` and `-b` of the place are multiplied by `b/g` and `a/g`, `g` their greatest common divisor, and added. After each elimination the inequalities are put in normal form again; a contradiction is looked for, and proves the goal even when the step passed a limit; then the limits are tested.
8. **Cases.** `or` is split left to right, depth first, in the facts and in the negated goal alike; every case must be proved. The cases counted are the leaves of that split, those closed by an immediate contradiction included.
9. **Limits.** A query uses at most 12 places and 8 cases, and holds at most 64 inequalities at any step, counted in normal form. More than 8 cases in the negated goal alone, or more than 64 inequalities after an elimination, is "not proved", and the listing names the limit. The limits are tested at the points named here and nowhere else, so both compilers stop at the same step.
10. **Other conditions** are proved by lookup: a null, type, enum-case, flag or opaque condition is proved when it is a fact, or follows from one fact of the same place (a `Circle` is a `Shape`).
11. **Float bounds** are proved as integers. The values of a float type have an order: minus infinity, the negative numbers, zero (`-0.0` and `0.0` are one value), the positive numbers, infinity. The *rank* of a value is its position, counted from zero, so `x < c` says exactly `rank(x) <= rank(c) - 1`, and nothing is rounded but the constant, to the type of `x`. A float is two places, numbered one after the other: its rank from above, which `<` and `<=` are about, and its rank from below, which `>` and `>=` are about. The one fact of the type is that the second is at most the first. For a number the two are equal; NaN, which meets no bound, is above every rank in the first and below every rank in the second. So a test that is false for NaN never proves anything of it, `x < 0.0 or x >= 0.0` is not certain, and `x > 0.0 and x < 0.0` cannot be. A float counts as two of the 12 places.
12. **An operation on two values that are no constants** (`y * width`, `i % n`, `n & 255`) is not a sum of places. What it gives is a place of its own, numbered where the operation is written, that lies between the least and the greatest that the ranges of its operands allow.
    - *The range of a sum* is asked of the facts: a place that stands for it is numbered after all others and collects facts as a goal does (6), then every other place is eliminated, the highest number first (7), in each case (8). What is left bounds it, and the widest of the cases counts. Past a limit, nothing is known. The range is cut to the type of the value, and a value that is no sum of places has the range of its type; an end that is not an `Int` is not used.
    - `*`: the least and the greatest of the four products of the ends. `/` and `%` by a divisor that is at least 1: the quotients of the ends, and a remainder below the greatest divisor, from 0 when the dividend cannot be negative. `&`: from 0 to the smaller end of an operand that cannot be negative. `|` and `^` of two such operands: from 0 to all the bits up to the highest of either. `<<` of one, and `>>`, by a constant: the ends, shifted.
    - The place is made only when this range fits the type of the result, so the operation is then proved not to overflow. A remainder is recorded below its divisor, and a quotient or a remainder of what cannot be negative at most what is divided: that proves `xs[i % xs.count]` of a list that is not empty.

In short, for one `and` part `g` of a goal:

```text
prove(g):
    put g in normal form; if an inequality of g passes the number bounds: return not proved   (3)
    if every inequality of g, or g as a recorded disjunction, is a recorded fact: return proved   (5)
    cases = leaves of not g                                               (8)
    if more than 8 leaves, 12 places or 64 inequalities: return not proved, with the limit
    held = inequalities of not g; places = places of g
    for each fact f, outward from g, in the order established:            (6)
        if adding f passes 12 places, 64 inequalities or 8 leaves: stop collecting
        add f, in normal form, without the inequalities that pass the number bounds   (3)
    for each leaf, left to right, depth first:
        put in normal form; if a contradiction: next leaf                 (2, 7)
        for each place, highest number first:
            eliminate it; put in normal form; drop what passes the number bounds   (3)
            if a contradiction: next leaf
            if more than 64 inequalities: return not proved, "inequalities"
        return not proved
    return proved, with the facts used
```

The procedure never proves a condition that can fail. Within its limits it is complete for comparisons between places and constants and for chains of them (`i < n` and `n <= xs.count` give `i < xs.count`), which is what indices, counts, ranges and conversions need; a chain over more than 12 places is not proved. It can also fail to prove a true condition whose proof needs a case analysis over integers. The program then states the missing step with `assert`, or accepts the check.

Both compilers are held to this by the same queries (`tests/facts/prove.txt`), and by programs on each side of every limit (12 and 13 places, 64 inequalities and more, 8 cases and more, a division by 2^31), with nested `or`, loops whose bounds change in the body, the loop of 32.4 where one fact leans on another, early exits and the midpoint of 32.4 (`src/compiler-rs/dovy_cli/tests/facts/limits.dovy`): the outcome, the evidence and the limit that `--facts --json` reports must be the same.

A compiler must not prove more. The optimizer may still remove more checks in a release build ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)), by testing once before a loop or by what LLVM finds; that changes speed, never which programs compile, and such a check is listed as checked.

## 32.10 Using proofs

- **Bounds.** `xs[i]` with `0 <= i and i < xs.count` proved has no check, in dev builds too. So has the index of an `Array<T, N>`, whose element is then read or written where the array is, without a copy of the array. So have `Simd.load(xs, i)` and `xs.store(i, v)` with `N` lanes, for `0 <= i and i + N <= xs.count`.
- **Conversions.** `u16(port)` on a `Port` has no check. `u8(port)` keeps its check, and the listing says why: a port can be up to 65535.
- **Division and remainder.** No zero test where `b != 0` is a fact.
- **Overflow.** `a + b` has no check where the facts bound the sum inside the type.
- **`match`.** A `match` over an integer is exhaustive without `else` when 32.9 proves that its arms cover what the facts allow: `match percent { 0..49 -> ..., 50..100 -> ... }`.
- **Tests.** A test whose answer is known is not in the program, in dev builds too, and neither is the code that never runs because of it: the body of an `if` that is always false, the `else` of one that is always true, a `match` arm that is never taken, a `require` that always holds. A function called in the test is still called. An `assert` is always made.
- **`@NoFail`.** A proved condition cannot fail, so it does not count against `@NoFail`. This replaces the present rule, where what counts depends on what lowering happened to remove.
- **Null and type.** `x.name` after `x != null`, and a member of `Circle` after `x is Circle`, as today.

```kotlin dovy
fun listen(port: Port) {
    let wire = u16(port)         // proved: 1..65535 fits a u16
    let low = u8(port)           // checked at run time: a port can be up to 65535
    ...
}
```

## 32.11 Generics, `inout`, shared classes, kernels

- **Generics.** A condition is checked once in a generic body, whatever the type arguments, because a condition cannot ask what `T` is. A type argument keeps its facts: in `List<Port>` every element is a `Port`, reading one gives the fact and adding one needs it. `List<Port>` is accepted as a `List<Int>` where it is read or copied, as every value is; given `inout`, or as the type argument of a class, it is refused, since an `Int` could be written through it (32.2). The other direction is refused (32.8). An alias with a condition may take type parameters (`NonEmpty<T>`). It is not a bound: a function that needs a non-empty list takes a `NonEmpty<T>`.
- **`inout`.** After `f(&x)` the facts about `x` are those `f` ensures. An `inout` parameter whose type has a condition is a `var` of that type (32.2): it meets the condition at every moment, so a callee that fails or is cancelled half way leaves the caller a valid value.
- **Classes.** `let` fields are places. A `var` field is never one; when its type has a condition, each read gives that condition and nothing more (32.5).
- **`shared class`.** The same rule, for the same reason, with nothing added: no fact depends on which fiber runs.
- **`@Kernel`.** A kernel's conditions are proved or checked like any function's. Proofs matter more there, since a check inside a kernel is a branch on every thread ([27.7](27-performance.md#277-gpu-programming)); `@Hot` and the lint `unproved-condition` make the remaining ones visible.
- **`dyn`.** A `dyn` value has no facts until a test gives it some.
- **Names found while the program runs.** What `invoke`, `set` and a method of a `dyn` are given meets the conditions of the parameter or of the field, and so does each value inside it: `[80, 0]` given for a `List<Port>` fails there. What is inside a value that a decoder cannot test, such as a `Result<Port, E>`, fails too, and the program calls that method as usual (`run/type_condition_by_name.dovy`).
- **Compile-time code.** A `const` and a `comptime` function are evaluated, so their conditions are simply computed.

## 32.12 The listing

```text
$ dovy check --facts
src/net.dovy
  listen
    12  proved   u16(port)            port: Port gives 1 <= port and port <= 65535
    13  checked  u8(port)             needs port <= 255; known: port <= 65535
  serve
    31  proved   average(xs)          xs.count > 0, from the `if` at line 30
    40  checked  slice(xs, a, b)      needs 0 <= a and a <= b and b <= xs.count
                                      known: 0 <= a (line 36), b <= xs.count (line 37); missing: a <= b
                                      nearest: a `require(a <= b)` at line 38, or a `requires` on serve
    44  checked  ensures isOrdered(result)    calls isOrdered at each return
    52  proved   requires Loaded("orders")    given by package std.sql (line 50)
3 files: 212 conditions, 197 proved (1 on a given fact), 15 checked
```

- Each line has the place, the outcome, the value with the type it must be, and why: the facts of the proof with the lines that gave them, or what is needed and what is known of the value. A value known while compiling needs no fact.
- `dovy check --facts NAME` lists the functions called `NAME`; `--facts --json` gives the same as data, with each condition's place, kind (`index`, `conversion`, `division`, `overflow`, `requires`, `ensures`, `type`), outcome, evidence (`proved`, `checked` or `given`, with the `package`, empty for the root package), the facts the proof used with their lines, and the limit reached when there is one (`places`, `inequalities`, `cases` or `numbers`):

  ```json
  {"file": "src/main.dovy", "function": "half", "start": {"line": 7, "column": 20}, "end": {"line": 7, "column": 33},
   "kind": "division", "text": "1000 / a.port", "type": null, "needs": "a.port != 0", "outcome": "proved",
   "evidence": "proved", "facts": [{"fact": "a.port == 81", "line": 6}], "limit": null}
  ```

  The conditions are under `conditions`, in the order of the program, and `proved` and `checked` count them.
- The editor shows the facts in force at the cursor, and marks each checked condition.
- `dovy build --release --explain` (27.4) stays the report of what the optimizer did with the checks that remain.

## 32.13 Messages

A message about a condition says what was needed, what is known, and the test to write, ready to copy:

```text
error: unproved-condition: this needs a `Port`, which meets `it in 1..65535`, and that is only checked when it runs
  --> src/main.dovy:18:12
   |
18 |     listen(port)
   |            ^^^^
   |
help: nothing is known of it here; it gets its value on line 16: test it after that, as `if port is Port { ... }`, or write `@Suppress("unproved-condition")` on the function to accept its checks
```

- "Known" lists the facts about the places of the condition, each with the line that gave it.
- What to write depends on the value. A parameter can take the type itself: ``take it as `port: Port` ``. A `let` is tested after the line that gives it its value. A field that other code can change, an element of a list or a computed value is first put in a `let`, since a test says nothing of it later.
- The editors offer the same as quick fixes: *Declare it `port: Port`*, and *Test it first with `require`*, which writes `require(port is Port)` before the statement, and the `let` where one is needed. `dovy fix --compiles` applies the second. `dovy check --json` gives the warning the code `unproved-condition`.
- On hover, the editors show what is known of a variable or a field where it is read, with the lines: ``Known here: `1 <= port` (line 12), `port <= 65535` (line 12)``.
- The value of a `@Hidden` field ([24.3](24-conveniences.md)) or parameter is never printed: the message gives the condition and the field's name, ``this is not a `Pin`, which meets `it in 1000..9999`: `pin` is `@Hidden` ``. That holds for a value given to it, first through a variable too, for one read from it, and for what a clause names: `` `half` requires `n >= by`: n is `@Hidden`, by is 9 ``. Where a function does not show whether a value is a secret, but a `@Hidden` field has the same type, the value is left out too, unless it is being given to a field that is not `@Hidden`. A plain `Int` given to a function whose parameter is not `@Hidden` is an `Int` like another there: write `@Hidden` on that parameter.
- A check that fails at run time prints the condition, the values and the call: `` `slice` requires `to <= xs.count`: to is 12, xs.count is 9 (main.dovy:40) ``.

### A test whose answer is known

The same facts show when a test is of no use. The compiler and the editors warn about it with the lint `known-condition`:

```kotlin dovy
type Port = Int where it in 1..65535

fun listen(port: Port, names: List<String>) {
    if port > 0 {                       // always true: `port` is a Port
        print("listening on $port")
    }
    if names.isEmpty then return
    if names.count > 0 {                // always true: line 7 returned otherwise
        print(names[0])
    }
}
```

```text
warning: known-condition: this test is always true: `1 <= port` is known from line 3
```

- It covers the conditions of `if`, `while`, `and`, `or` and `not`, a `require`, and an arm of a `match` that is never taken when a later arm takes the rest. An `assert` is never reported: it states a step on purpose.
- Every fact of this chapter counts: the condition of a type, an earlier test, an assignment, a loop, and the `requires` and `ensures` of functions. So do two facts used for this only: whether a local is null, and what a `Bool` local holds.
- What a text or an enum was found to be is remembered too: after `if s == "a"`, both `s == "a"` and `s == "b"` are of no use, and so is `t == s` after `s == t`, until one of them changes. A list that is not empty is still not empty after `sorted`, `reversed`, `map` or `indexed`. An enum with an `==` of its own is left alone.
- A test that hides an error is kept: where the compiler refuses the program once the test is gone, because the code after it always breaks a condition, no fix is offered and `dovy fix` says so.
- Tests that can each go alone may not go together: in `f() or (a and b)`, `f()` has to run, so one test stays; in `if a and b { return x }`, removing the last one leaves the code after it unreached, so that one is a choice.
- Each warning has a quick fix, *Remove this test*: the code that always runs stays and the code that never runs goes. *Remove Useless Tests* does it for the whole file, at each save too if the editor is set so (`source.fixAll.dovy`), and `dovy fix` for a project. A test that calls a function is left as it is, since the call may do something.
- Nothing is said when the answer rests on a `const`, which another build may change; when code made for several types gets different answers; when the test is what lets the code after it read a `T?` as a `T`; or inside code that an earlier warning already calls unreachable.
- When the answer comes from a value written in a `let`, such as `let debug = false`, only the editor shows it, as information.
- `@Suppress("known-condition")` on the function keeps the test without a warning.

## 32.14 A sort, stated completely

A contract that says only "the result is ordered and as long as the input" is met by a function that returns a list of zeros. The contract of a sort has three parts, and the third is the one that is easy to forget:

```kotlin dovy
fun isOrdered(xs: List<Int>): Bool {
    for i in 1..<xs.count {
        if xs[i - 1] > xs[i] then return false
    }
    return true
}

/// Whether `a` and `b` hold the same elements, each as many times.
fun isPermutation(a: List<Int>, b: List<Int>): Bool {
    if a.count != b.count then return false
    var seen = Map<Int, Int>()
    for x in a { seen[x] = (seen[x] ?? 0) + 1 }
    for x in b {
        let left = seen[x] ?? 0
        if left == 0 then return false
        seen[x] = left - 1
    }
    return true
}

pub fun sorted(xs: List<Int>): List<Int>
    ensures result.count == xs.count          // decided: proved in the body, or checked
    ensures isOrdered(result)                 // opaque: run at each return, in every build
    ensures isPermutation(result, xs)         // opaque: the part that rules out the list of zeros
{
    ...
}

pub fun search(xs: List<Int>, target: Int): Int?
    requires isOrdered(xs)
{
    ...
}

fun find(raw: List<Int>, target: Int): Int? {
    let xs = sorted(raw)
    return search(xs, target)                 // `isOrdered(xs)` is a fact: no ordering test runs
}

fun lookups(table: List<Int>, targets: List<Int>) {
    require(isOrdered(table))                 // one pass, written where it is paid
    for t in targets {
        print(search(table, t))               // a fact: each search stays logarithmic
    }
    let lookup = { t: Int -> search(table, t) }   // the same fact, inside the lambda
    let direct = search                       // error: `search` has an opaque `requires`
}

fun grow(raw: List<Int>, target: Int): Int? {
    var xs = sorted(raw)
    xs.add(target)                            // `isOrdered(xs)` is lost: `xs` changed
    return search(xs, target)                 // error: `isOrdered(xs)` is not known here
}
```

- `result.count == xs.count` follows from `isPermutation(result, xs)` for a reader, but not for the compiler, which does not look inside a predicate. It is stated because it is the part callers' proofs can use.
- In `isOrdered`, `xs[i - 1]` and `xs[i]` are proved from `for i in 1..<xs.count`.
- `search(raw, target)` is an error: nothing says `raw` is ordered, and the compiler does not add a pass over the list to a search. The message says to sort first, or to test `if isOrdered(raw)`.
- A `sorted` that returns its input unsorted, or a list of zeros, fails at its `return` in every build, with the clause it broke. A caller is never handed a fact that was not run.
- The two predicates cost a pass over the result, a pass over both lists, and a map with one entry for each distinct element. That price is in the signature of `sorted`, and a function that cannot pay it states only what it can: `ensures result.count == xs.count`.

## 32.15 What was left out on purpose

| Left out | Why |
|---|---|
| A general solver (SMT) | Whether a program is proved would depend on heuristics, versions and time limits (understandability), and two compilers could not agree |
| Quantifiers and ghost code | They make a second language to learn and to keep in step with the first (readability, consistency). Predicate functions are ordinary code that tests can call |
| Loop invariants and termination measures as syntax | `assert` in the body says the same and can be run. Termination is not proved |
| Proving opaque conditions | That is full functional verification. The machine-checked core planned after 0.6 is where a stated subset gets it |
| `where` on a parameter, a field or a local | One place to read a type's condition; a single-use condition is a `requires` |
| Facts learned from a read of a `var` field of a class | Another fiber or another method can change it between the check and the use. A field whose type has a condition gives that condition at each read, and nothing more |
| Inferring contracts of `pub` functions | An API would change because a body did ([2.17](02-types.md#217-type-inference)) |
| Checks that walk a collection or call a function, inserted by the compiler | A hidden pass over a list is a cost the code does not show (performance). The program writes the test, once, and the fact is reused |
| Switching checks off in release builds, and conditions trusted without being run | A fact is the same in every build, and a promise a build cannot substantiate is a check or an error (safety). The one exception is stated: a named fact given by a package, listed as given, which proves only a `requires` for itself |
| Moving a check from a function to its callers | It would run before work the function does first, a log line or a write, and change what the program does |
| The annotations of 24.1 as facts | A value they reject can exist as an ordinary value of its type, so a reader could not trust the fact. A type with a condition cannot be built broken |
| Facts about the `count` of thread-safe collections, and conditions on classes | Another fiber or another holder can change them between the test and the use: it would not be the value that was checked |
| Facts from the `require`s of a constructor | A body would become part of a type's public contract, which 2.17 rules out for functions. The field says it: `let raw: Percent` |
| An alias with a condition as a bound (`C: NonEmpty<Int>`) | The count of a type parameter's value is not a place, so it would give nothing, and it would be a second way to write a parameter type |
| A copy made to check a change in place | Chapter 24's annotations do it; for a type's condition it would be a copy of a list the code does not show. The change is proved or refused |
| A check after a change in place | The value would be invalid between the change and the check, and after a failure. The change is proved, or the program makes it on a copy it writes and assigns back |
| `requires` clauses in function types | A function value checks its decided clauses on entry and cannot have opaque ones (32.6); a type that carried them would need conditions over names that a type does not have |
| Dependent types, facts that carry values (`Vector<n>`) | Tensor shapes in types stay research ([14.8](14-numerics-and-ai.md#148-shapes-in-types-research)) |

## 32.16 What is built

Read from the code of both compilers on 2026-12-27 (Rust: `src/compiler-rs/`; Dovy: `src/compiler/src/`).

| Piece | Specified | Rust compiler | Compiler written in Dovy |
|---|---|---|---|
| Null narrowing ([2.9](02-types.md#29-nullable-types-locked), [25.3](25-semantics.md#253-types-and-subtyping)) | `let`, parameters, `if`, early exit, `and`, `or`, `not`, `match` | Built: `BodyCk::facts` and `branch` (`dovy_hir/src/check.rs`), a stack of (local, type) pairs. A `requires` gives them too. Not built: `var` locals, fields, `while` conditions, `require` and `assert` | The same, ported (`check/checker.dovy`, `facts`) |
| Type narrowing ([2.16](02-types.md#216-type-tests-and-casts)) | `is` in conditions and `match` arms | Built for `let` and parameters (`check/typetest.rs`, `check/pattern.rs`) | The same (`check/pattern.dovy`) |
| Definite assignment ([3.1](03-bindings-and-functions.md)) | `let x: T` assigned once on every path | Built (`check/assigned.rs`) | Built (`check/assigned.dovy`) |
| `@NoSuspend`, `@NoAlloc`, `@NoFail` ([11.6](11-concurrency.md#116-shared-class)) | Proved through every call | Built: parking over the call graph (`dovy_hir/src/effects.rs`); allocation and failure on the lowered program (`dovy_mir/src/effects.rs`) | Built (`check/effects.dovy`, `mir/effects.dovy`) |
| `dovy check --effects` ([18.1](18-tooling.md)) | Parking and locks, with the path | Built; allocation and failure are not listed | The same |
| Validation constraints ([24.1](24-conveniences.md#241-validation)) | Checked where a value is made or changed; constants at compile time | Built (`check/enforce.rs`, `constraints.rs`). They give the checker no fact | The same (`check/enforce.dovy`, `check/evaluated.dovy`) |
| `@Requires(key)` ([11.9](11-concurrency.md)) | A context key is bound at the call | Built (`dovy_hir/src/requires.rs`) | Built (`check/requires.dovy`) |
| Named facts, `T[f]`, `@Gives` ([13.6](13-annotations-and-comptime.md#136-annotations-that-act)) | Declared by a package, carried with the value | Built (`named.rs`, `check/named.rs`), for the receivers, parameters, results and bounds of functions, inside other types too, and for the members marked `@Requires(fact)`; loaded relations ([24.6](24-conveniences.md)) are the fact `Loaded` of `sql`. What a lambda gives has the facts of its last value, and what `await` gives those of the task; a lambda with a `return` gives none. A `var` has none. `dovy check --facts` lists those a call asks for with the package that gives them, the editor shows them on hover, and `dovy audit` lists every one trusted with the functions that give it | The same (`hir/named.dovy`, `check/named.dovy`) |
| Integer ranges | Literals that do not fit are errors; conversions and arithmetic are checked at run time | Built. No range is known to the type checker | The same |
| Checks removed in loops ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) | One test before the loop, then a copy without checks; element ranges of local lists; counters | Built in lowering (`dovy_mir/src/lower/affine.rs`, `small.rs`, `counter.rs`, `range.rs`), for release speed. Nothing is proved for the language: a dev build keeps the checks | The same (`lower/affine.dovy`, `small.dovy`, `range.dovy`) |
| `--explain` ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) | Checks left in loops after optimization | Built (`dovy_codegen_llvm/src/residue.rs`) | Built (`codegen/residue.dovy`) |
| Conditions on a type alias, first stage (32.2, 32.3, 32.8) | `where` on an alias of a number type, of a `String` or of a `List`, a `Map` or a `Set`, comparing `it`, `it.byteCount` or `it.count` with constants; proved, refused or checked | Built (`dovy_hir/src/conds.rs`, `check/known.rs`) for the parameters and results of functions, methods, static functions, properties, extensions and the members of traits, their default values, a `let` or a `var` given its value, a `const` and a `lazy let` wherever they are written, and every field: of a value, of a class (`lazy let` too), of a variant of an enum, whose patterns give the condition back, and of a trait, known wherever the trait is. What an annotation builds or changes obeys it: the methods of a `@Builder`, a constraint of 24.1 on the same field, rows, mappers and what an annotation of the program writes. A field of a `@Soa` type does not take such a type, since its columns are public lists. A `var`, an `inout` parameter or a field meets the condition at every moment: an assignment is proved or checked before the write, a call that takes it `inout` must ask for the same type, a constructor, `copy` and `T.construct` check what they are given, and an operation of a list, a map or a set that says what the count is after it, as adding, removing, sorting and `clear` do, is proved to keep it or refused, and the others are refused. A decoder and `T.checked` give their `Err` for a field whose value the condition does not allow, with the other violations (`check/unmet.rs`, `src/std/json/broken.dovy`); a form (`ui`) shows it under its field and has no value until it holds (`validation.attempted`). A condition on an `f16` or a `bf16` is checked and never proved. A function used as a value where the type does not say the condition checks what it is given. What an extension of such a type is called on is held to it as an argument is. A type that implements `Source<Port>` gives ports: its members that give the type argument say so, and those that take it take any value of the type, as through `Source<Int>`. So does one that implements a trait declared `trait Ports : Source<Port>`, and an `any Ports` is given where an `any Source<Port>` is asked. A trait is implemented for every `Int`, not for `Port` alone. Not built: such a type as a type argument of a trait delegated with `by`, or of a call whose function makes such a value itself, `json.decode<Port>(text)`, where a function that only takes them, `json.encode<Port>(n)`, is held to the condition, and in a function that is called from outside, such as a test (one marked `@Deprecated`, `@Suppress`, `@NoFail`, `@NoAlloc`, `@Inline`, `@When` or the like is called as any other). The parameters of a controller's route may have one: what the request gives is tested first, and a 400 tells everything that is broken ([24.5](24-conveniences.md)). What the function of an `@HttpClient` gives may have one: an answer that breaks it is an `Err` that says where. In a function that an annotation wraps (13.6), a plain parameter and the result may have one that compares with constants: what the wrap passes on with `proceedWith` and what it gives back are tested. Inside another type there, as `List<Port>`, on a `lazy`, an `inout` or a variadic parameter, or with a condition that calls a function, it is an error. Where it is not built, such a type is an error, "has a condition, which is not checked here yet" | The same (`hir/conds.dovy`, `check/known.dovy`, `check/unmet.dovy`) |
| Conditions with sums, products, `%` and fields (32.1, 32.2) | `type Even = Int where it % 2 == 0`, `type Ordered = Span where it.lo <= it.hi` | Built (`collect.rs`, `contracts/fields.rs`, `check/flow.rs`): on an integer, on a count and on the `byteCount` of a string, `where` reads what a clause reads (the row on `requires` below), and on a value it reads its fields, those of the values in them, whether a `Bool` field is true, whether a field is null, and which variant or type it is. An assignment to a field, `s.lo = 9`, or `box.value.lo = 9` on a `Box<Ordered>`, is proved or checked on the whole new value before the write, after the constraints of the field ([24.1](24-conveniences.md#241-validation)) where it has any, and is refused, as on any value, where a rule of its `init` reads that field ([24.1](24-conveniences.md#241-validation)). A field given `inout`, or changed by a `mut fun`, may break the condition of the value it is in and is an error. Such a type is no arm of a `match`. A class takes no condition on its fields, by design (32.2). A remainder is followed through a product, `n * 2` is an `Even`, and not from one sum to another: `n + 2` of an `Even` is checked, since the procedure of 32.9 makes no case analysis over integers | The same (`hir/resolve.dovy`, `hir/contracts.dovy`, `check/known.dovy`, `check/flow.dovy`) |
| Conditions inside a type (32.2, 32.11) | `List<Port>`, `Port?`, `Result<Port, E>`, `(Port, Int)`, `Map<String, Port>`, `Box<Port>`, `(Port) -> Int`, wherever a type is written | Built (`within.rs`, `check/inside.rs`): what is taken out of such a value has the condition, and what goes into it is proved, refused or checked; the elements of a literal, what a lambda gives, what a `seq` yields and the arguments of `add`, or of the `send` of a channel, are such places. What is only looked for, `ports.contains(n)` or `names.remove(n)`, may be any value. An element is changed in its place, `boxes[0].v = 90` or `next(&ports[0])` with an `inout Port`. An operation on an element that has a condition of its own, `rows[0].add(2)` on a `List<Few>`, is proved or refused as one on a variable is: the count of `rows[0]`, or of `rows[i]` where `i` never changes, is a place (`check/flow/elements.rs`), so `if rows[0].count < 3` before it proves it. What is known of an element is forgotten when the list changes, or another element that may be the same one. `Ptr<Port>.read()`, in `unsafe`, checks nothing. A whole `List<Int>` is not accepted as a `List<Port>`, nor a `Box<Port>` as a `Box<Int>`, and a `(Port) -> Int` is not accepted as an `(Int) -> Int`. A type parameter with a bound other than `Eq`, `Hash`, `Ord`, `Compare` and `Show` stands for the base type. A decoder and `T.checked` test every value inside a list, a map, a tuple, a value, a nullable type or a class that is not `open` and whose fields of such a type are `let`, and say which one is wrong, `$.ports[1]`, `$.hosts[1].ports[0]` (`/Net/hosts/Host[1]/ports/Int[0]` in XML) (`check/each.rs`). A `var` field could be given another value after the test, through a variable of the type `Box<Int>` that holds the same object, so it is an error there, as a type that holds others like it is. | The same (`hir/within.dovy`, `check/inside.dovy`, `check/each.dovy`, `check/elementplaces.dovy`) |
| Facts along a body (32.3 to 32.5, 32.9) | Facts about integers, floats, the bytes of strings and counts from conditions, arithmetic, the ranges of products, remainders and masks (`check/flow/ranges.rs`), assignments, `match`, loops, `require` and `assert`; the fixed proof procedure and its limits | Built, for the conditions of the row above (`check/flow.rs`, `check/prove.rs`): variables that change, the fields of a value and the `let` fields of a class, sums, quotients and remainders by a constant, and facts that relate several names. The condition of a `var` field, of an element or of a call is known in the middle of a sum. A `const` is its value in the code of a function (`check/flow/inferred.rs`); in a stated condition only a literal is read | The same (`check/flow.dovy`, `check/ranges.dovy`, `hir/prove.dovy`, `hir/linear.dovy`). `tests/facts/prove.txt` holds queries that both answer alike |
| Tests of a type with a condition (32.2) | `x is Port`, `x as Port`, `x as? Port`, `Port(x)`, and `Port ->`, `is Full<Int> ->` or `text is Name ->` as an arm | Built (`check/typetest.rs`, `check/pattern.rs`, `check/arms.rs`). An arm that names a condition on an integer is the ranges it allows, so that arms can cover every number. One that names another condition is taken where the test holds, as an arm with a guard: a `match` ends with an arm for the rest, and no such arm stands beside `\|`. `x as? Port` gives an `Int?` with no fact | The same (`check/pattern.dovy`, `check/arms.dovy`, `check/known.dovy`) |
| `dovy check --facts` (32.12) | Every condition of a program | Built for the conditions of types, the clauses of functions, the indexes of lists, conversions, divisions and overflows (`check/flow.rs`, `facts_report.rs`), also as data with `--json` (`facts_json.rs`) | The same (`check/flow.dovy`, `check/factsreport.dovy`, `factsjson.dovy`) |
| Tests whose answer is known (32.13) | The lint `known-condition`, in builds and in editors | Built (`tested.rs`, `check/flow/tested.rs`) for facts about integers, counts, the `byteCount` of strings and fields, null and `Bool` locals, the predicates that a condition calls, and the clauses of functions. Floats count in a program that states a condition on one | The same (`check/tested.dovy`) |
| Tests a proof removes (32.10) | `if`, `while`, `and`, `or`, `require` and the arms of a `match`, in every build mode | Built (`lower/settled.rs`), for the tests that `known-condition` reads: those of the project, not of its packages | The same (`lower/settled.dovy`) |
| Checks a proof removes (32.10) | Bounds, conversions, division, overflow, in every build mode | Bounds: `xs[i]` and `xs[i] = v` on a list or an `Array` whose index is proved have no check, in dev builds too. A list on the way to an element that a call changes, as in `rows[i].add(x)`, keeps its check. Integer conversions, `/`, `%`, `+`, `-`, `*` and `-x` that are proved have none either. A kernel keeps the checks of its own code | The same (`lower/lists.dovy`, `lower/arrays.dovy`, `lower/function.dovy`) |
| `requires` and `ensures` (32.6) | Clauses after a signature, proved or checked at each call and wherever the function ends, and facts on the other side | Built (`contracts.rs`, `check/contract.rs`, `check/flow.rs`) for functions, methods, static functions, extensions and the members of traits, alone or beside the annotations that leave the calls as they are (`@Inline`, `@NoInline`, `@Cold`, `@Hot`, `@NoAlloc`, `@NoCopy`, `@NoCount`, `@NoFail`, `@NoSuspend`, `@MustUse`, `@AsWritten`, `@Deprecated`, `@Experimental`, `@Requires`, `@Unwrapped`, `@Gives`, `@Binds`, `@Live`, `@Consumes`, `@ParksLocked`, `@Optimize`, `@Suppress`) and those that wrap the function, `@Timed`, `@Cached`, `@Retry` or one of the program, where a call checks the clauses, and the body checks them again, since what is around it may give it other arguments or give back another result; an implementation and an override take the clauses stated above them, and may add an `ensures`. A function with a `requires` that is used as a value checks it on entry. The operations of lists, maps and sets say what the count is after them, and `min`, `max` and `clamp` what an integer result is (`check/flow/stated.rs`). The `ensures` of a private function with no annotation, which gives an integer or a list, a map or a set, is inferred over the parameters it never changes (`check/flow/inferred.rs`); through a chain of more than 128 such calls it may not be. A clause compares an `f64` or an `f32` with constants, or sums of the integer parameters, of the counts of lists, maps and sets, of the `byteCount` of strings, and of `result`, or of the object of a method or of a trait's member, or of the fields of these, with `old(...)` around an `inout` parameter or the object of a `mut fun`, its count or a field of it, with `+`, `-` and a constant factor, and with `/` and `%` of a name or of a sum by a positive constant (`(a + b) % 2 == 0`), where the quotient fits an `Int`, joined by `and`, `or`, `not` and `in`. It asks too whether a `Bool` is true, whether two conditions are both true or both false (`ensures result == (n > 5)`), whether a name is null, which variant of an enum a value is (`c is Red`, and `c == Color.Red` for a variant without fields of an enum without an `==` of its own), and whether an object is of a type (`check/flow/kinds.rs`); a parameter that a `requires` says is not null, or is a `T`, is read as a `T` in the body. The enum is not nullable. A `Bool` is known by the comparisons that gave it, in a program with such a clause. What a constructor is given is known of the fields of the value it makes, unless an `init` may change them (`check/flow/parts.rs`). A call of a function whose `ensures` says `result != null` still gives a `T?`: the function that never gives null returns a `T`. A type parameter, `Self` and an `any` value have the fields in the header of their trait that are not `var` (`contracts/state.rs`). A `@Foreign` function has clauses too: its `requires` as any other, and its `ensures` checked by the caller after the call. It asks whether a value meets the condition of a type, `n is Port`, `xs is Full<T>`, `xs is Sorted` or, over the fields of a value, `r is Span`: each says what the condition says, a comparison or a predicate, and one that calls a predicate is asked of a parameter, of the object or of `result`. A route of a controller has clauses too ([24.5](24-conveniences.md#245-http-endpoints-and-clients)): a request that breaks a `requires` is answered with a 400 that says it, and the route is not called. Clauses are written on functions: a `get` has none, and its type says what it promises (`get size: Count`). A `@Transactional` method has clauses: a broken `requires` is found before the transaction begins, and a broken `ensures` undoes it. An `@Export` function has clauses ([15.2](15-interop.md)): C calls a function that the compiler writes, which checks the `requires` and then calls it, and a failure there ends the program, as any failure that would return into C. An `@On` handler has clauses: an event that breaks a `requires` fails that handler, as a `require` in its body would. Not built: a function with another annotation that has the compiler call it or write it, such as `@Init`, `@Interrupt`, `@Kernel` or `@Query`, and a generic function or a clause that calls a predicate beside an annotation that wraps. A check of a private function with no annotation is left out where every call proves it, for the first 16 checks of a body that name only parameters (`check/flow/callers.rs`): in a build, in `--facts` and for `@NoFail`. What is known at a call is what its own body says: a function that passes its parameter on proves nothing by what its callers know | The same (`hir/contracts.dovy`, `check/contract.dovy`, `check/flow.dovy`, `check/stated.dovy`, `check/inferred.dovy`, `check/callers.dovy`, `check/parts.dovy`, `check/kinds.dovy`) |
| Opaque conditions (32.7) | Predicates in `requires`, `ensures` and `where` | Built (`check/opaque.rs`): a function that returns a `Bool`, called on parameters, `inout` ones too, on the object of a method, on `result`, on integers or, in a `where`, on `it`, alone or beside comparisons of numbers, floats and counts. What it said is carried through `let`, fields, `if`, `match`, loops, lambdas and calls; it runs only where the program or an `ensures` names it. A type whose condition calls one stands for a parameter, a result, a `let`, a `var` or a field, as any type with a condition; a change in place of such a `var` or field is an error. In a `requires` an `inout` parameter, or the object of a `mut fun`, is what it holds on entry, and in an `ensures` what it holds at the end. `xs is Sorted` in a clause calls the predicate of `Sorted`, and an arm `Sorted ->` runs it. Not built: `it is Sorted` in the `where` of another type, which writes `type Ranked = Sorted where ...` | The same (`check/opaque.dovy`, `hir/opaque.dovy`) |
| `unproved-condition` (32.8) | `[lints]` in `dovy.toml` | Built (`facts_report.rs`), for programs without other errors, with the test to write and its quick fixes (32.13) | The same (`check/factsreport.dovy`, `lsp_actions.dovy`) |
| The rest of this chapter: the other conditions of 32.1 | This chapter | Not built | Not built |

**Status:** conditions on a type alias and their tests, the `requires` and `ensures` of functions and methods, the facts that prove them, their listing and the removal of proved checks are built, the rest is a design. The order of work is in the [roadmap](roadmap.md#in-06-the-design-of-the-language).

## 32.17 What it costs to compile

- Facts are kept per function body and computed with its type check, in the same query ([21.3](21-implementation.md)): a body edit re-checks that body, and the callers of a private function whose inferred contract changed.
- A proof query is bounded by the limits of 32.9, which also bound the facts it reads while collecting, since facts are kept by the places they name and collecting stops at the limits, so the cost of a function is meant to be its number of conditions times a constant, with facts of the same left side merged when they are recorded, and for a loop, at most 32 candidates, each proved again in at most 32 rounds, for each loop it is nested in. Most queries name one or two places and are answered from their bounds without elimination.
- That cost is a target, and the budget is what holds a compiler to it: 10% of the time of type checking, against the release before the stage, measured for a build from nothing and for a rebuild after one body changed, on the compiler written in Dovy, on the benchmark programs and on programs written to reach each limit of 32.9. It is reported with the build times of [chapter 27](27-performance.md). A stage that exceeds it does not ship. The budget is for the proofs of conditions; the lint of 32.13 is counted apart, below.
- When a function has no condition to prove, the tests of 32.13 are all that is left to look for. Only the names that a test could be settled by are followed then, and most functions have none, so they are not read at all. Measured on a check of the compiler written in Dovy from nothing, the proofs of conditions add about 5% to the time of type checking in the Rust compiler and 4% in the compiler written in Dovy, and this lint adds about 13% and 18%. After one body changed, neither adds a time that can be measured. Which operations cannot fail (32.10) is not looked for either when nothing is built, by `dovy check`, `dovy check --watch` and the editor, unless a file writes `@NoFail`.
- The cost at run time is measured apart: the checks that remain in the benchmark programs, by kind, with the time they take.

## 32.18 Compared with other languages

| | Conditions are | Proved by | When not proved | Annotation needed | Run-time cost |
|---|---|---|---|---|---|
| **Dovy** | Ordinary expressions in a decidable part of the language, plus opaque predicates | A fixed procedure with stated limits, the same in every compiler | A run-time check that is listed, or an error by setting | Types with a condition; contracts on `pub` and `internal` functions and on the methods of traits and `open` methods | None when proved; a bounded test when not. A predicate runs only where the program names it |
| **Dafny** | A specification language with quantifiers, ghost code, lemmas | An SMT solver (Z3) | The program is rejected | Preconditions, postconditions, loop invariants, termination measures, often lemmas | None: specifications are erased |
| **SPARK** (Ada) | Ada expressions: `Pre`, `Post`, range subtypes, type predicates | GNATprove, over several SMT solvers, by levels from data flow to full correctness | The condition stays a run-time check, as in Ada, unless the level asked for forbids it | Contracts on subprograms; loop invariants for most loops | None when proved and checks are off; otherwise the check |
| **Liquid Haskell** | Refinements `{v:Int | 0 < v}` in a decidable logic, written in comments | An SMT solver, with inference of refinements from a set of templates | A type error | Refined signatures on top-level functions; "reflection" and proof terms for deeper properties | None |
| **Rust** | Not in the type system. Invariants live in types built by hand (`NonZeroU32`, a `NonEmpty` wrapper) with checked constructors | The type checker, for the wrapper only; the optimizer may drop bounds checks, without saying so | A panic, or `get_unchecked` in `unsafe` | A wrapper type and its conversions at every boundary. Contracts and refinement types exist as experiments and outside tools (Kani, Prusti, Creusot, Flux) | The checks the optimizer kept |

What Dovy takes from each:

- **From SPARK and Ada**, the most: a range on a type, contracts that are ordinary executable expressions, and proof as a way to remove a check that otherwise stays. Ada has had the checks since 1983 and SPARK proves them away one level at a time; a team starts with checks and moves to proofs without rewriting anything. Dovy's default and its `unproved-condition` setting are that path.
- **From Dafny**, that a contract must be complete to be worth stating (32.14), and a warning: its proofs depend on solver heuristics, and a program that verified yesterday can time out after an unrelated edit. Dovy gives up the properties that need such a solver in exchange for an answer that never changes.
- **Beside Rattle** (a research preview, stated not to be for production): a Rust-like language with dependent types whose contracts are written in its own proof system and proved, with the aim of verifying a program down to the bytes of the x86 executable. It sits where Dafny does on the table above, further along: every contract is a proof obligation, and the proof reaches the machine code, which no row above does. Dovy takes the opposite trade on purpose: no proof language and no proof to write, a fixed procedure that proves what ordinary conditions allow, and a listed run-time check for the rest. What Rattle shows is where the [machine-checked core](roadmap.md#in-06-the-design-of-the-language) of the roadmap points: the soundness of 32.9 and of the compiler's removal of checks is the part of Dovy that deserves a proof of that kind.
- **From Liquid Haskell**, conditions as part of types and their inference from the flow of the program. Dovy keeps the conditions in the language itself and not in comments, and does not ask for proof terms.
- **From Rust**, the lesson of the wrapper: "parse, don't validate" is right, but writing a type, a constructor and conversions for every range costs enough that most ranges go unwritten. A condition on an alias is one line, and an `if` is its constructor.
- **From Kotlin and TypeScript**, where Dovy's narrowing came from: the test the program already makes is the proof. This chapter extends that from null and types to numbers and counts.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
