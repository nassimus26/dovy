# 32. Facts about values

[Back to the index](../SPEC.md)

A fact is something the compiler knows to hold for a value at a point of the program: that a name is not null, that it is a `Circle`, that an index is below a count, that a port lies between 1 and 65535. Dovy has always had the first two, as narrowing ([2.9](02-types.md#29-nullable-types-locked), [2.16](02-types.md#216-type-tests-and-casts)). This chapter makes every such piece of knowledge one system with one set of rules: where a fact comes from, how far it is carried, when it is lost, and what it is used for.

The design follows the seven principles of the [design rules](../SPEC.md#design-rules):

| Principle | What it decides here |
|---|---|
| Readability | A condition is an ordinary Dovy expression. There is no second language for specifications, no proof script and no ghost code |
| Writability | Facts are inferred from the `if`, `match`, loops, `require` and `assert` a program already has. `requires` and `ensures` are written only on `pub` and `internal` functions, where inference stops |
| Understandability | What is proved is defined by a procedure with stated limits (32.9), not by a solver's best effort or a time limit, so the same program is proved the same way by every compiler and on every machine |
| Safety | A condition is proved, or checked at run time and listed. It is never assumed. Only conditions the compiler decides can remove a check |
| Performance | A proved condition removes its bounds, conversion, division or overflow check in every build mode. A fact costs nothing at run time |
| Consistency | Null checks, type tests, validation constraints, contracts, bounds checks and conversions are the same thing: a condition that must hold at a place, established by the same means |
| Verifiability | `dovy check --facts` lists every condition, proved or checked, with the reason. A project can make an unproved condition an error |

Most of this chapter is a design and is not built. Section [32.16](#3216-what-is-built) says exactly what each compiler does today; code blocks marked as designs do not compile yet.

## 32.1 Conditions

A **condition** is a `Bool` expression written in a small part of Dovy that the compiler can decide. It is built from **places**, constants and a fixed set of operations.

A **place** names a value that only the code in sight can change:

- a parameter, a `let`, `self`, a `var` local that no lambda assigns, `it` in a type's condition (32.2), `result` in `ensures` (32.6);
- a place followed by a field: any field when the place holds a value type, a `let` field when it holds a class;
- a place followed by `count` (every `Collection`, [28.1](28-collections-and-streams.md)), `byteCount` (`String`, `Bytes`), or `start` and `end` of a range.

| Allowed | Written |
|---|---|
| Integer comparisons | `==`, `!=`, `<`, `<=`, `>`, `>=`, `x in a..b`, `x in a..<b`, between sums of places and integer constants |
| Integer arithmetic | `+`, `-`, unary `-`, `*` by an integer constant, `/` and `%` by a positive integer constant |
| Emptiness | `xs.isEmpty` and `xs.isNotEmpty`, read as `xs.count == 0` and `xs.count > 0` |
| Float bounds | A float place compared with a float constant: `0.0 <= it and it <= 1.0`. No arithmetic on floats |
| Null and type | `x == null`, `x != null`, `x is T`, `x is not T` |
| Enum cases | `x == Color.red`, `x is Shape.circle`, and their negations |
| Flags | A `Bool` place, alone or negated |
| Logic | `and`, `or`, `not`, parentheses |
| Opaque conditions | A call of a predicate function on places (32.7), or a named fact of [13.6](13-annotations-and-comptime.md#136-annotations-that-act) |

An integer constant is a literal or a `const`. Arithmetic in a condition is exact: `it + 1 > it` holds for every `Int`, and a check made at run time computes it without overflow.

Everything else is refused in a condition, with an error at the condition that names the part and the reason:

| Refused | Why |
|---|---|
| A product, quotient or remainder of two places (`i * n`, `a % b`) | Arithmetic with products of unknowns is undecidable. A program that needs it states the product as a `let` and reasons about that name |
| A call of an ordinary function | Its result can change between the check and the use, and the reader would have to open it to know what the condition says. A predicate function (32.7) is allowed, as an opaque condition |
| Quantifiers: "every element", "some element" | They need a solver that searches, whose answers vary with its heuristics. A property of every element is a fact of the element type (`List<Port>`, 32.11) or an opaque condition |
| Float arithmetic | Rounding and NaN make its laws differ from those a reader expects |
| The contents of a string | Patterns, e-mail addresses and the like are validation ([24.1](24-conveniences.md#241-validation)): checked where the value is made, and then true of its type |
| A `var` field of a class, a `var` a lambda assigns, anything of a `shared class` but its `let` fields | Code out of sight can change it between the check and the use (32.5) |

## 32.2 Types with a condition

```kotlin dovy design
type Port = Int where 1 <= it and it <= 65535
type Percent = Int where it in 0..100
type Probability = f64 where 0.0 <= it and it <= 1.0
type NonEmpty<T> = List<T> where it.count > 0
type Name = String where it.byteCount in 1..200
```

`where` follows the type of a `type` declaration ([2.12](02-types.md#212-type-aliases)); `it` names the value. It is written nowhere else: a parameter or a field that needs a condition names such a type, so every condition on a type has a name and one place where it is read.

- **Still an alias.** `Port` is an `Int`: the same representation, the same operators, the same methods, accepted wherever an `Int` is. What the name adds is a fact: a value of type `Port` satisfies the condition, for as long as it has that type. For a type that must not mix with `Int` at all, a one-field `value` is still the tool.
- **From `Int` to `Port`.** An `Int` is accepted where a `Port` is expected when the condition is a fact at that point. Otherwise the compiler checks it there (32.8). A constant is checked while compiling: `let p: Port = 0` is an error.
- **Tests.** `x is Port` tests the condition and gives the fact in the branch where it holds, as `x is Circle` does; `x as? Port` is a `Port?`, `x as Port` fails with the condition and the value. `Port(x)` converts like `Int(x)` and then checks the condition, as `u16(x)` checks its range.
- **Arithmetic gives the base type.** `port + 1` is an `Int`, known to lie in 2..65536. It is a `Port` again only where that is asked and proved or checked.
- **A `var` of a type with a condition** keeps the condition through every assignment: each one is proved or checked.
- **Fields.** A field of type `Port` holds a `Port` for the value's whole life, so reading it gives the fact, even on a class shared between fibers: every write was proved or checked.
- **One condition per name, combined by naming.** `type Even = Int where it % 2 == 0` and `type EvenPort = Port where it % 2 == 0` are both fine; `EvenPort` has both conditions.
- **Validation is the same thing.** `@Range(a..b)`, `@Positive`, `@NonNegative`, `@Negative`, `@Length(a..b)` and `@NotEmpty` on a field ([24.1](24-conveniences.md#241-validation)) are conditions of this chapter: the field's type carries them as facts, and a field of type `Port` is validated by decoders and `checked` like a field with `@Range(1..65535)`, with the message `must be between 1 and 65535`. Constraints outside the language of conditions (`@Pattern`, `@Email`) stay checks made where the value is built.

## 32.3 Where facts come from

A fact is in force from the point that establishes it to the end of the scope of the places it names, unless it is lost first (32.5).

| Source | Facts |
|---|---|
| A type | A value's declared type gives the type's condition, the range of its integer type, and `count >= 0` |
| A constant | Its value |
| `let y = e`, with `e` built from the arithmetic of 32.1 | `y == e`, for as long as the places of `e` are unchanged |
| `if c { A } else { B }`, `c ? a : b`, `if c then` | `c` in `A`, `not c` in `B`. After an `if` whose branch never completes (`return`, `break`, `continue`, `fail`), the other branch's fact |
| `a and b`, `a or b` | `b` is checked knowing `a`, or knowing `not a` |
| `while c { }` | `c` in the body; `not c` after a loop that has no `break` |
| `for i in a..<b`, `for i in a..b` | `a <= i and i < b`, or `i <= b` |
| `for i in xs.indices` | `0 <= i and i < xs.count`, while `xs` is unchanged |
| `match` | In each arm, what its pattern says: a literal, a range (`in 1..9`), an enum case, a type, `null`, and its guard. A later arm also knows that the earlier arms without a guard did not match |
| `require(c)`, `assert c`, `check(c, ...)` | `c`, from the next statement on |
| A conversion | After `u16(x)`, `x in 0..65535` |
| A call | The callee's `ensures` (32.6), and its result type's condition |
| A constructor | Each `require(c)` of the type's `init` over its `let` fields is a fact of every value of the type: after `let p = Percent(raw)`, `p.raw in 0..100` |

`debugAssert(c)` gives no fact: it is not checked in release builds, and a fact is the same in every build.

```kotlin dovy design
fun average(xs: NonEmpty<f64>): f64 = xs.sum() / f64(xs.count)

fun report(xs: List<f64>) {
    if xs.count > 0 {
        print(average(xs))                 // proved: `xs.count > 0` is a fact here
    }
}
```

No wrapper is built and nothing is converted: the `if` the program needed anyway is the proof.

## 32.4 Loops

A loop's body is checked once. At its head the compiler keeps the facts that hold on entry and that the body cannot break:

- a fact that names no `var` the body assigns is kept;
- a fact that names such a `var` is kept when every assignment to it in the body is proved to keep the fact, taking the fact as given at the head. That is one proof per assignment and no search. Each inequality is tried on its own: from `lo == 0` on entry, `lo >= 0` survives `lo = mid + 1` and `lo <= 0` does not;
- every other fact is dropped at the head, and found again from the loop's condition.

There are no loop invariants to write. Where the body needs a fact the head does not have, `assert c` states it: it is proved or checked there like any condition, and is a fact after it.

```kotlin dovy design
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

`hi <= xs.count` holds on entry and survives `hi = mid`, since `mid < hi`; `lo >= 0` survives `lo = mid + 1`. With the loop's condition `lo < hi`, that gives `0 <= mid and mid < xs.count`.

## 32.5 When a fact is lost

A fact is lost when a place it names may have changed. Because a place is something only the code in sight can change (32.1), the list is short and every item is visible in the function being read:

| Event | Effect |
|---|---|
| Assignment to a `var` | Facts naming it are rewritten when the new value is the old one plus or minus a constant (`i += 1` turns `i < n` into `i <= n`), and dropped otherwise. The assignment's own facts then apply |
| Assignment to a field of a place | Facts naming that field, or the place as a whole, are dropped |
| A place passed `inout` (`f(&x)`), or the receiver of a `mut fun` | Facts naming it are dropped, then the callee's `ensures` applies |
| A lambda that assigns a `var` | The `var` is not a place: it carries no fact anywhere in the function |
| A call | Nothing else. A call cannot change a caller's locals, values are copied, and class `var` fields carry no facts to lose |
| Another fiber, parking, `await` | Nothing. Places are confined to the fiber: what fibers share is a `shared class`, whose `var` fields are not places |

A `var` field of a class is read into a `let` to learn something about it, as for a null check today. A field whose type has a condition needs no such copy (32.2).

Where two branches meet, the facts both have are kept. A fact given as `a or b` is kept as written and used by trying each side.

## 32.6 Across functions: `requires` and `ensures`

A parameter type with a condition is the first tool, and usually enough. A condition that relates several parameters, or the result to them, is written after the signature:

```kotlin dovy design
pub fun slice<T>(xs: List<T>, from: Int, to: Int): List<T>
    requires 0 <= from and from <= to and to <= xs.count
    ensures result.count == to - from
{
    ...
}
```

- **`requires`** is the caller's duty. It is proved or checked at each call, so a failure names the call that broke it, and it is a fact in the body. On a function called through its type or a trait, it is checked where the call is made, in the same way.
- **`ensures`** is the function's duty. It is proved at each `return`, or checked there, and is a fact for the caller after the call. `result` names the result, and `old(e)` the value of `e` on entry, for an `inout` parameter or the receiver of a `mut fun`: `ensures count == old(count) + 1`.
- **Several clauses** are allowed and read as `and`. They name parameters, `self`, `result` and `old(...)` only.
- **`pub` and `internal` functions state their contract.** It is part of the signature: a change to it re-checks callers, as a change of type does, and a body that changes does not ([2.17](02-types.md#217-type-inference)).
- **Private functions need none.** For a private function that is not recursive the compiler infers both. Its `ensures` is what is a fact about the result at every `return`. Its `requires` is each condition the body would have to check that names only parameters and that every call reaches (it is under no branch and in no loop): the check moves to the callers, where it is usually proved. A private function may still write either clause, and then nothing is inferred for that clause.
- **Traits.** A trait's method states the contract. An implementation has the same `requires` and cannot write one; it may add `ensures`.
- **Function values.** A function type carries no contract. `(Int) -> Port` still gives a `Port`.
- **Foreign and `unsafe` code.** The `ensures` of a `@Foreign` function is checked by the caller after the call, since there is no Dovy body to prove it in.
- **The built-in operations are stated the same way**, which is what makes this one system: indexing requires `0 <= i and i < count`, `u16(x)` requires `x in 0..65535`, `a / b` requires `b != 0`, `a + b` requires that the sum fits, `list.first` requires `count > 0`. The standard library's `ensures` say the rest: `xs.add(x)` ensures `count == old(count) + 1`, `min(a, b)` ensures `result <= a and result <= b`, `x.clamp(lo, hi)` ensures `lo <= result and result <= hi`.

`@Requires(key)` on a function ([11.9](11-concurrency.md)) says something else, that a context key is bound where the function is called. It is not a fact about a value and keeps its own rules.

## 32.7 Opaque conditions

Some properties are outside the language of 32.1: that a list is ordered, that one list holds the same elements as another, that a relation of a row was loaded. They are **opaque conditions**: the compiler carries them, but never reasons about what they mean.

- A **predicate function** is a function returning `Bool` that is pure by the rule of [24.1](24-conveniences.md#241-validation): no I/O, clock, task, C code or shared state, itself or through what it calls. A call of one on places is a condition: `isOrdered(result)`.
- A **named fact** ([13.6](13-annotations-and-comptime.md#136-annotations-that-act)) is an opaque condition with no body, given by the package that declares it: `Customer[Loaded("orders")]`.

Both follow every rule of this chapter: carried through `let`, `if`, `match` and calls, joined where branches meet, lost when a place they name may have changed. Two opaque conditions are the same when they call the same function on the same places.

What differs is how they are established, since the compiler cannot prove them:

| Where | What the compiler does |
|---|---|
| `ensures isOrdered(result)` | Runs the predicate at each `return` in dev and test builds. In release builds it is trusted, and listed as trusted |
| `requires isOrdered(xs)`, when it is not a fact at the call | Runs the predicate at the call, in every build, and lists the call with its cost |
| A named fact | Given only by its package, which is trusted for it as for `unsafe` code; `dovy audit` lists it |

An opaque condition never removes a check: bounds, conversions, division and overflow are stated in the language of 32.1, and only a proof in that language removes them. So memory safety never rests on a predicate nobody ran.

## 32.8 When a condition is not proved

Each place where a condition must hold has one of four outcomes, and none is silent:

1. **Proved.** The check is gone, in every build mode.
2. **Disproved.** The facts show that it cannot hold: a compile error.
3. **Checked.** The compiler inserts the check there. It fails like `require`, with the condition and the values involved, and it is listed by `dovy check --facts`. This is the default, and it is what Dovy already does for an index or a conversion it cannot prove.
4. **Refused.** A compile error, where a check cannot be inserted or was ruled out:
   - the lint `unproved-condition` is set to `deny` in `dovy.toml`, for the project or a package. It is off by default and can be `warn`. `@Suppress("unproved-condition")` on a declaration accepts the checks inside it;
   - the function is `@NoFail` ([11.6](11-concurrency.md#116-shared-class)): an inserted check could fail;
   - the check would not be one test: a `List<Int>` given where a `List<Port>` is expected would need a pass over the list. The program writes that pass, `xs.map { Port(it) }`, or tests one element at a time.

An inserted check is made once, where the condition is first needed, and is a fact after it.

## 32.9 What is proved

Whether a condition is proved does not depend on the compiler, the machine or the time allowed. It is defined by this procedure, which both compilers implement and the conformance suite fixes:

1. **Facts are kept in a normal form.** Each integer condition is a set of inequalities `c1*p1 + ... + cn*pn <= k` over places, with constant coefficients. `x == y` is two inequalities, `x != y` is `x < y or x > y`, `q = a / k` with `a >= 0` is `k*q <= a and a <= k*q + k - 1`, and `r = a % k` with `a >= 0` is `0 <= r and r <= k - 1`.
2. **A goal is proved by contradiction.** The compiler adds the goal's negation to the facts that share a place with it, directly or through other facts, and eliminates the places one at a time (Fourier and Motzkin's method), dividing each inequality by the greatest common divisor of its coefficients and rounding its constant down. The goal is proved when `0 <= k` appears with a negative `k`.
3. **Limits.** A query uses at most 12 places and 64 inequalities, and splits `or` into at most 8 cases. Past a limit the answer is "not proved", and the listing says which limit was reached.
4. **Other conditions** are proved by lookup: a null, type, enum-case, flag, float-bound or opaque condition is proved when it is a fact, or follows from one fact of the same place (a `Circle` is a `Shape`, `x <= 0.5` gives `x <= 1.0`).

The procedure never proves a condition that can fail. It is complete for comparisons between places and constants and for chains of them (`i < n` and `n <= xs.count` give `i < xs.count`), which is what indices, counts, ranges and conversions need. It can fail to prove a true condition whose proof needs a case analysis over integers; the program then states the missing step with `assert`, or accepts the check.

A compiler must not prove more. The optimizer may still remove more checks in a release build ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)), by testing once before a loop or by what LLVM finds; that changes speed, never which programs compile, and such a check is listed as checked.

## 32.10 Using proofs

- **Bounds.** `xs[i]` with `0 <= i and i < xs.count` proved has no check, in dev builds too.
- **Conversions.** `u16(port)` on a `Port` has no check. `u8(port)` keeps its check, and the listing says why: a port can be up to 65535.
- **Division and remainder.** No zero test where `b != 0` is a fact.
- **Overflow.** `a + b` has no check where the facts bound the sum inside the type.
- **`match`.** A `match` over an integer is exhaustive without `else` when its arms cover what the facts allow: `match percent { in 0..49 -> ..., in 50..100 -> ... }`.
- **`@NoFail`.** A proved condition cannot fail, so it does not count against `@NoFail`. This replaces the present rule, where what counts depends on what lowering happened to remove.
- **Null and type.** `x.name` after `x != null`, and a member of `Circle` after `x is Circle`, as today.

```kotlin dovy design
fun listen(port: Port) {
    let wire = u16(port)         // proved: 1..65535 fits a u16
    let low = u8(port)           // checked at run time: a port can be up to 65535
    ...
}
```

## 32.11 Generics, `inout`, shared classes, kernels

- **Generics.** A condition is checked once in a generic body, whatever the type arguments, because a condition cannot ask what `T` is. A type argument keeps its facts: in `List<Port>` every element is a `Port`, reading one gives the fact and adding one needs it. `List<Port>` is accepted as a `List<Int>`; the other direction is refused (32.8). An alias with a condition may take type parameters (`NonEmpty<T>`), and a bound may name one: `fun head<C: NonEmpty<Int>>(xs: C)`.
- **`inout`.** After `f(&x)` the facts about `x` are those `f` ensures. An `inout` parameter whose type has a condition holds it on entry and at each `return`; in between it is a `var` like any other.
- **Classes.** `let` fields are places. A `var` field is not, unless its type has a condition, which then holds at every read.
- **`shared class`.** The same rule, for the same reason, with nothing added: no fact depends on which fiber runs.
- **`@Kernel`.** A kernel's conditions are proved or checked like any function's. Proofs matter more there, since a check inside a kernel is a branch on every thread ([27.7](27-performance.md#277-gpu-programming)); `@Hot` and the lint `unproved-condition` make the remaining ones visible.
- **`dyn`.** A `dyn` value has no facts until a test gives it some.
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
    40  checked  slice(xs, a, b)      needs a <= b; nothing is known about a and b together
                                      nearest: a `require(a <= b)` at line 38, or a `requires` on serve
    44  trusted  ensures isOrdered(result)    run in dev and test builds
3 files: 212 conditions, 197 proved, 14 checked, 1 trusted
```

- `dovy check --facts NAME` lists the functions called `NAME`; `--facts --json` gives the same as data, with each condition's place, kind (`index`, `conversion`, `division`, `overflow`, `requires`, `ensures`, `type`), outcome and reason.
- The editor shows the facts in force at the cursor, and marks each checked condition.
- `dovy build --release --explain` (27.4) stays the report of what the optimizer did with the checks that remain.

## 32.13 Messages

A message about a condition says what was needed, what is known, and the nearest place to establish the difference:

```text
error: `port` may be 0, and `listen` needs a Port (1 <= it and it <= 65535)
  --> src/main.dovy:18:12
   |
16 |     let port = args.int("port") ?? 0
   |                                    - `port` can be 0 from here
17 |
18 |     listen(port)
   |            ^^^^ known: nothing about `port`
   |
help: test it where it is read: `if port is Port { listen(port) }`
note: this is an error because `unproved-condition` is denied in dovy.toml
```

- "Known" lists the facts about the places of the condition, each with the line that gave it.
- "Nearest" is the innermost point that every path to the condition passes through and where its places already have their values: the statement before it, the head of the enclosing `if`, or the function's signature.
- A check that fails at run time prints the condition, the values and the call: `` `slice` requires `to <= xs.count`: to is 12, xs.count is 9 (main.dovy:40) ``.

## 32.14 A sort, stated completely

A contract that says only "the result is ordered and as long as the input" is met by a function that returns a list of zeros. The contract of a sort has three parts, and the third is the one that is easy to forget:

```kotlin dovy design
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
    ensures isOrdered(result)                 // opaque: run in dev and test builds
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
    return search(xs, target)                 // `isOrdered(xs)` is a fact: nothing runs
}
```

- `result.count == xs.count` follows from `isPermutation(result, xs)` for a reader, but not for the compiler, which does not look inside a predicate. It is stated because it is the part callers' proofs can use.
- In `isOrdered`, `xs[i - 1]` and `xs[i]` are proved from `for i in 1..<xs.count`.
- `search(raw, target)` would compile too, with `isOrdered(raw)` run at the call and the call listed. With `unproved-condition` denied, it is an error that says to sort first or to test `if isOrdered(raw)`.

## 32.15 What was left out on purpose

| Left out | Why |
|---|---|
| A general solver (SMT) | Whether a program is proved would depend on heuristics, versions and time limits (understandability), and two compilers could not agree |
| Quantifiers and ghost code | They make a second language to learn and to keep in step with the first (readability, consistency). Predicate functions are ordinary code that tests can call |
| Loop invariants and termination measures as syntax | `assert` in the body says the same and can be run. Termination is not proved |
| Proving opaque conditions | That is full functional verification. The machine-checked core planned after 0.6 is where a stated subset gets it |
| `where` on a parameter, a field or a local | One place to read a type's condition; a single-use condition is a `requires` |
| Conditions on `var` fields of classes | Another fiber or another method can change them between the check and the use |
| Inferring contracts of `pub` functions | An API would change because a body did ([2.17](02-types.md#217-type-inference)) |
| Checks that walk a collection, inserted silently | A hidden pass over a list is a cost the code does not show (performance) |
| Switching checks off in release builds | A fact is the same in every build (safety). Opaque `ensures` are the one stated exception, and nothing safe depends on them |
| Dependent types, facts that carry values (`Vector<n>`) | Tensor shapes in types stay research ([14.8](14-numerics-and-ai.md#148-shapes-in-types-research)) |

## 32.16 What is built

Read from the code of both compilers on 2026-12-27 (Rust: `crates/`; Dovy: `compiler/src/`).

| Piece | Specified | Rust compiler | Compiler written in Dovy |
|---|---|---|---|
| Null narrowing ([2.9](02-types.md#29-nullable-types-locked), [25.3](25-semantics.md#253-types-and-subtyping)) | `let`, parameters, `if`, early exit, `and`, `or`, `not`, `match` | Built: `BodyCk::facts` and `branch` (`dovy_hir/src/check.rs`), a stack of (local, type) pairs. Not built: `var` locals, fields, `while` conditions, `require` and `assert` | The same, ported (`check/checker.dovy`, `facts`) |
| Type narrowing ([2.16](02-types.md#216-type-tests-and-casts)) | `is` in conditions and `match` arms | Built for `let` and parameters (`check/typetest.rs`, `check/pattern.rs`) | The same (`check/pattern.dovy`) |
| Definite assignment ([3.1](03-bindings-and-functions.md)) | `let x: T` assigned once on every path | Built (`check/assigned.rs`) | Built (`check/assigned.dovy`) |
| `@NoSuspend`, `@NoAlloc`, `@NoFail` ([11.6](11-concurrency.md#116-shared-class)) | Proved through every call | Built: parking over the call graph (`dovy_hir/src/effects.rs`); allocation and failure on the lowered program (`dovy_mir/src/effects.rs`) | Built (`check/effects.dovy`, `mir/effects.dovy`) |
| `dovy check --effects` ([18.1](18-tooling.md)) | Parking and locks, with the path | Built; allocation and failure are not listed | The same |
| Validation constraints ([24.1](24-conveniences.md#241-validation)) | Checked where a value is made or changed; constants at compile time | Built (`check/enforce.rs`, `constraints.rs`). They give the checker no fact | The same (`check/enforce.dovy`, `check/evaluated.dovy`) |
| `@Requires(key)` ([11.9](11-concurrency.md)) | A context key is bound at the call | Built (`dovy_hir/src/requires.rs`) | Built (`check/requires.dovy`) |
| Named facts, `T[f]`, `gives` ([13.6](13-annotations-and-comptime.md#136-annotations-that-act)) | Declared by a library, carried with the value | Not built: no `fact` declaration, no `T[f]` type. Loaded relations ([24.6](24-conveniences.md)) are followed by a checker of their own (`check/loaded.rs`), by local and by expression | The same (`check/loaded.dovy`) |
| Integer ranges | Literals that do not fit are errors; conversions and arithmetic are checked at run time | Built. No range is known to the type checker | The same |
| Checks removed in loops ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) | One test before the loop, then a copy without checks; element ranges of local lists; counters | Built in lowering (`dovy_mir/src/lower/affine.rs`, `small.rs`, `counter.rs`, `range.rs`), for release speed. Nothing is proved for the language: a dev build keeps the checks | The same (`lower/affine.dovy`, `small.dovy`, `range.dovy`) |
| `--explain` ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) | Checks left in loops after optimization | Built (`dovy_codegen_llvm/src/residue.rs`) | Built (`codegen/residue.dovy`) |
| Conditions, `where`, facts from integer comparisons, `requires`, `ensures`, opaque conditions, `dovy check --facts`, `unproved-condition` | This chapter | Not built | Not built |

**Status:** a design. The order of work is in the [roadmap](roadmap.md#after-06-the-design-of-the-language).

## 32.17 What it costs to compile

- Facts are kept per function body and computed with its type check, in the same query ([21.3](21-implementation.md)): a body edit re-checks that body, and the callers of a private function whose inferred contract changed.
- A proof query is bounded by the limits of 32.9, so the cost of a function is its number of conditions times a constant. Most queries name one or two places and are answered from their bounds without elimination.
- The budget is 10% of the time of type checking, measured on the compiler written in Dovy and on the benchmark programs, and reported with the build times of [chapter 27](27-performance.md). A stage that exceeds it does not ship.

## 32.18 Compared with other languages

| | Conditions are | Proved by | When not proved | Annotation needed | Run-time cost |
|---|---|---|---|---|---|
| **Dovy** | Ordinary expressions in a decidable part of the language, plus opaque predicates | A fixed procedure with stated limits, the same in every compiler | A run-time check that is listed, or an error by setting | Types with a condition; contracts on `pub` and `internal` functions only | None when proved; one test when not |
| **Dafny** | A specification language with quantifiers, ghost code, lemmas | An SMT solver (Z3) | The program is rejected | Preconditions, postconditions, loop invariants, termination measures, often lemmas | None: specifications are erased |
| **SPARK** (Ada) | Ada expressions: `Pre`, `Post`, range subtypes, type predicates | GNATprove, over several SMT solvers, by levels from data flow to full correctness | The condition stays a run-time check, as in Ada, unless the level asked for forbids it | Contracts on subprograms; loop invariants for most loops | None when proved and checks are off; otherwise the check |
| **Liquid Haskell** | Refinements `{v:Int | 0 < v}` in a decidable logic, written in comments | An SMT solver, with inference of refinements from a set of templates | A type error | Refined signatures on top-level functions; "reflection" and proof terms for deeper properties | None |
| **Rust** | Not in the type system. Invariants live in types built by hand (`NonZeroU32`, a `NonEmpty` wrapper) with checked constructors | The type checker, for the wrapper only; the optimizer may drop bounds checks, without saying so | A panic, or `get_unchecked` in `unsafe` | A wrapper type and its conversions at every boundary. Contracts and refinement types exist as experiments and outside tools (Kani, Prusti, Creusot, Flux) | The checks the optimizer kept |

What Dovy takes from each:

- **From SPARK and Ada**, the most: a range on a type, contracts that are ordinary executable expressions, and proof as a way to remove a check that otherwise stays. Ada has had the checks since 1983 and SPARK proves them away one level at a time; a team starts with checks and moves to proofs without rewriting anything. Dovy's default and its `unproved-condition` setting are that path.
- **From Dafny**, that a contract must be complete to be worth stating (32.14), and a warning: its proofs depend on solver heuristics, and a program that verified yesterday can time out after an unrelated edit. Dovy gives up the properties that need such a solver in exchange for an answer that never changes.
- **From Liquid Haskell**, conditions as part of types and their inference from the flow of the program. Dovy keeps the conditions in the language itself and not in comments, and does not ask for proof terms.
- **From Rust**, the lesson of the wrapper: "parse, don't validate" is right, but writing a type, a constructor and conversions for every range costs enough that most ranges go unwritten. A condition on an alias is one line, and an `if` is its constructor.
- **From Kotlin and TypeScript**, where Dovy's narrowing came from: the test the program already makes is the proof. This chapter extends that from null and types to numbers and counts.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
