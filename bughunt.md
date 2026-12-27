# Bugs found in the features that are new in 0.6

Written by the bug hunt lane, on the branch `bughunt/0.6`. The compiler is not
changed here. Each program is in the directory `bughunt/`, was made as small as
it could be, and was run with both compilers (`dovy`, and `dovyc`, the one
written in Dovy), in dev and release builds. The most serious bug comes first.

To run a program again: `cargo build --release -p dovy_cli --bin dovy`, then
`target/release/dovy run bughunt/NAME.dovy` and the same with `--release`. For
`dovyc`: `dovy build compiler --release -o dovyc`, then
`dovyc build bughunt/NAME.dovy -o out` with `DOVY_STD`, `DOVY_PRELUDE` and
`DOVY_RUNTIME_DIR` set as `compiler/README.md` says.

| # | Bug | How serious | Area |
|---|---|---|---|
| 1 | An object lock is held while `show()`, a `lazy let` or `close()` parks | High | effects and locks (11.6, 34) |
| 2 | `@NoSuspend` accepts a function whose `show()` parks | High | effects (11.6, 34) |
| 3 | `@NoSuspend` accepts reading a `lazy let` whose initializer parks | High | effects (11.6, 34) |
| 4 | `@NoSuspend` accepts letting go of an object whose `close()` parks | High | effects (11.6, 34) |
| 5 | `@NoAlloc` accepts letting go of an object whose `close()` allocates | High | effects (11.6, 34) |
| 6 | A program with a `compare` or a `hash` that parks does not compile | Medium | effects and locks (11.6) |
| 7 | `f(a < b)` does not parse when the next statement has a `>` before a `(` | Medium | grammar (22.8) |
| 8 | A condition in code that cannot run is refused as "never", with an empty reason | Low | facts (32.8) |
| 9 | `@NoCount` refuses `xs[i] = v` of an object made there | Low | `@NoCount` (10.15) |
| 10 | `@NoCount` refuses `?` on a `Result` that a call gave | Low | `@NoCount` (10.15) |
| 11 | `@NoCount` refuses to read through an element of a map | Low | `@NoCount` (10.15) |

## 1. An object lock is held while `show()`, a `lazy let` or `close()` parks

**How serious:** High. The proof that rules out this kind of deadlock at compile time has three holes. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/lock_hidden_calls.dovy](bughunt/lock_hidden_calls.dovy):

```kotlin
// The first proof of 11.6: no call that may park under an object lock.
// Three hidden calls park while the lock of `Store` is held.
class Slow(pub let n: Int) : Show, Closeable {
    override fun show(): String {
        sleep(1ms)
        return "slow $n"
    }
    pub fun close() {
        sleep(1ms)
    }
}

lazy let LIMIT: Int = load()

fun load(): Int {
    sleep(1ms)
    return 3
}

shared class Store(var n: Int = 0) {
    pub fun byText(): String = "${Slow(n)}"
    pub fun byLazy(): Int {
        n += LIMIT
        return n
    }
    pub fun byClose(): Int {
        let s = Slow(n)
        return s.n
    }
}

fun main() {
    let s = Store()
    print(s.byText())
    print(s.byLazy())
    print(s.byClose())
}
```

**Command:** `dovy run bughunt/lock_hidden_calls.dovy`

**Expected:** three errors, one for each method of `Store`: a call that may park under an object lock is refused (11.6, first proof), and 11.6 says "Hidden calls count": releasing the last reference runs `close()`, and reading a `lazy let` may run its initializer. An interpolation calls `show()`.

**Real:** no error. The program runs and prints `slow 0`, `3`, `3`, parking three times with the lock of `Store` held.

**Where:** the parking analysis (`crates/dovy_hir/src/effects.rs`, `compiler/src/check/effects.dovy`) walks the checked program, where these three calls are not written. `@NoAlloc` and `@NoFail` read the lowered program and do see `show()` and the `lazy let`.

## 2. `@NoSuspend` accepts a function whose `show()` parks

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/effects_show.dovy](bughunt/effects_show.dovy):

```kotlin
// `@NoSuspend` (11.6, 34.1): a `show()` that parks, called by an
// interpolation, by `print` or by `join`, is not counted.
class Slow : Show {
    override fun show(): String {
        sleep(1ms)
        return "slow"
    }
}

@NoSuspend
fun text(q: Slow): String = "$q"

fun main() {
    print(text(Slow()))
}
```

**Command:** `dovy run bughunt/effects_show.dovy`

**Expected:** an error like ``` `text` is `@NoSuspend`, but may park: text → Slow.show → `sleep` ```, as `q.show()` written out gives (34.1: "A marked function or value cannot have the effect").

**Real:** accepted; it prints `slow` after parking. `dovy check --effects text` says `never parks`, and two lines below `may fail: text → Slow.show → sleep → ...`. The same with `print(q)`, `xs.join(",")`, `xs.show()` on a `List<Slow>`, a `value` with a `Slow` field, `any Show`, and a lambda given to a `@NoSuspend () -> String`.

## 3. `@NoSuspend` accepts reading a `lazy let` whose initializer parks

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/effects_lazy_let.dovy](bughunt/effects_lazy_let.dovy):

```kotlin
// `@NoSuspend` (11.6, 34.1): reading a `lazy let` runs its initializer,
// which parks here.
lazy let LIMIT: Int = load()

fun load(): Int {
    sleep(1ms)
    return 3
}

@NoSuspend
fun limit(): Int = LIMIT

fun main() {
    print(limit())
}
```

**Command:** `dovy run bughunt/effects_lazy_let.dovy`

**Expected:** an error: 11.6 says "reading a `lazy let` may run its initializer or wait for another fiber running it".

**Real:** accepted; it prints `3` after parking. `dovy check --effects limit` says `never parks`.

## 4. `@NoSuspend` accepts letting go of an object whose `close()` parks

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/effects_close.dovy](bughunt/effects_close.dovy):

```kotlin
// `@NoSuspend` (11.6, 34.1): letting the last reference go runs `close()`,
// which parks here.
class Slow(pub let n: Int) : Closeable {
    pub fun close() {
        sleep(1ms)
        print("closed $n")
    }
}

@NoSuspend
fun drop(xs: inout List<Slow>) {
    xs.clear()
}

@NoSuspend
fun local(): Int {
    let s = Slow(2)
    return s.n
}

fun main() {
    var xs = [Slow(1)]
    drop(&xs)
    print(local())
}
```

**Command:** `dovy run bughunt/effects_close.dovy`

**Expected:** an error for `drop` and one for `local`: 11.6 says that "assigning a field, ending a scope or a last use" is a call to the `close()` of what is released. With `use s = Slow(2)` the error is given.

**Real:** accepted; both functions park in `close()`.

## 5. `@NoAlloc` accepts letting go of an object whose `close()` allocates

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/no_alloc_close.dovy](bughunt/no_alloc_close.dovy):

```kotlin
// `@NoAlloc` (11.6): letting the last reference go runs `close()`, which
// allocates here. `allocated` is the number of blocks made by `drop`.
import runtime

class Slot(pub let n: Int) : Closeable {
    pub fun close() {
        let all = List.generate(400) { it }
        print("closed $n ${all.count}")
    }
}

@NoAlloc
fun drop(xs: inout List<Slot>) {
    xs.clear()
}

fun blocks(): Int = runtime.stats().memory.allocatedBlocks

fun main() {
    var xs = [Slot(1)]
    let first = blocks()
    let own = blocks() - first
    let before = blocks()
    drop(&xs)
    print("allocated ${blocks() - before - own > 0}")
}
```

**Command:** `dovy run bughunt/no_alloc_close.dovy`

**Expected:** an error for `drop`: "a function must not allocate on Dovy's heap, through any call it may make" (11.6), and the release is such a call.

**Real:** accepted. The program prints `closed 1 400` and `allocated true`: the runtime counted new blocks during `drop`. `dovy check --effects drop` says `never allocates`.

## 6. A program with a `compare` or a `hash` that parks does not compile

**How serious:** Medium. A valid program is refused, with an error in a file the user does not have. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/parking_compare.dovy](bughunt/parking_compare.dovy):

```kotlin
// A `compare` that parks is ordinary code; nothing here holds a lock.
value Key(n: Int) : Ord {
    override fun compare(other: Key): Int {
        sleep(1ms)
        return n - other.n
    }
}

fun main() {
    print(Key(1) < Key(2))
}
```

[bughunt/parking_hash.dovy](bughunt/parking_hash.dovy):

```kotlin
// A `hash` that parks is ordinary code; nothing here holds a lock.
class Key(pub let n: Int) : Hash {
    override fun hash(): Int {
        sleep(1ms)
        return n
    }
}

fun main() {
    var m: Map<Key, Int> = [:]
    m[Key(1)] = 2
    print(m.count)
}
```

**Command:** `dovy run bughunt/parking_compare.dovy`

**Expected:** `true`, and `1` for the second program. Nothing in them holds a lock.

**Real:** ``` `BudgetPlans.learn` holds the lock of `BudgetPlans` and `List.sortedBy` may park (List.sortedBy → __orderOf → Key.compare → `sleep`) ```, at `<prelude>:2126`. The second gives such errors for `BudgetPlans` and `ContextValues`, and a lock-order cycle. `BudgetPlans` sorts by `f64` keys and never calls `Key.compare`.

**Where:** a call of a bound's method counts every implementation in the program, also in the prelude's own shared classes, whose type arguments are known.

## 7. `f(a < b)` does not parse when the next statement has a `>` before a `(`

**How serious:** Medium. Found while testing facts; not new in 0.6. A valid program is refused, with a message that names something else. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/less_than_then_greater.dovy](bughunt/less_than_then_greater.dovy):

```kotlin
// 22.8: `<` is a comparison here. The `>` of the next statement is taken for
// the end of a list of type arguments.
fun main() {
    let x = 5
    let y = 1
    require(y < x)
    print(x > (y))
}
```

**Command:** `dovy run bughunt/less_than_then_greater.dovy`

**Expected:** `true`. By 22.8 `<` starts type arguments only "if the matching `>` is followed by `(`...", and the `)` that closes `require(` comes first, so there is no matching `>`.

**Real:** `type arguments is not compiled yet` at `y < x`, and `` expected `>` ``. With `print(x > y)` as the last line it runs.

**Where:** the search for the matching `>` goes past the closing `)` and the end of the statement.

## 8. A condition in code that cannot run is refused as "never", with an empty reason

**How serious:** Low. A valid program is refused; the code can be removed. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/facts_dead_arm.dovy](bughunt/facts_dead_arm.dovy):

```kotlin
// 32.8: in code whose facts contradict each other a condition is proved,
// not disproved.
type Two = Int where it == 2 or it in 7..8

fun two(n: Two): Int = n

fun pick(x: Int): Int {
    if x == 4 {
        return match x {
            3 | 5 | 7..9 -> two(x)
            else         -> 0
        }
    }
    return 1
}

fun main() {
    print(pick(4))
}
```

**Command:** `dovy run bughunt/facts_dead_arm.dovy`

**Expected:** `0`. 32.8: "in code whose facts contradict each other, which cannot run, a condition is proved, not disproved".

**Real:** ``this is never a `Two`: it is `` and nothing after `it is`. With `3 -> two(x)` as the arm, it is proved and the program runs.

**Where:** the goal has 4 cases and the pattern 3, which passes the limit of 8 cases, so the goal is "not proved"; then its contrary, asked in two parts, is proved from the same contradiction. The contradiction should be looked for before a value is called impossible.

## 9. `@NoCount` refuses `xs[i] = v` of an object made there

**How serious:** Low. A function the chapter says every compiler must accept is refused. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/no_count_set.dovy](bughunt/no_count_set.dovy):

```kotlin
// `@NoCount` (10.15): keeping what is owned moves it. `xs[0] = Node(9)`
// keeps an object made here, and is refused; `xs.add(Node(9))` is accepted.
class Node(pub let v: Int)

@NoCopy
@NoCount
fun put(xs: inout List<Node>) {
    xs[0] = Node(9)
}

fun main() {
    var xs = [Node(1)]
    put(&xs)
    print(xs[0].v)
}
```

**Command:** `dovy run bughunt/no_count_set.dovy`

**Expected:** `9`. "Keeping what is owned moves it", to keep includes to store in an element, and for an `inout` list 10.15 asks for `@NoCopy` beside, which is there. `xs.add(Node(9))` is accepted.

**Real:** ``` `put` is `@NoCount`, but must count a reference: put → List.set<Node> → it keeps a reference that something else still holds (<prelude>:170) ```. `dovy check --costs put --counts` lists no count for `put`.

## 10. `@NoCount` refuses `?` on a `Result` that a call gave

**How serious:** Low. A function the chapter says every compiler must accept is refused. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/no_count_try.dovy](bughunt/no_count_try.dovy):

```kotlin
// `@NoCount` (10.15): the result of a call is owned, so `make(n)?` moves
// the object out of the `Result`. It is refused.
class Node(pub let v: Int)

@NoCount
fun make(n: Int): Result<Node, String> {
    if n == 0 {
        return Err("no")
    }
    return Ok(Node(n))
}

@NoCount
fun read(n: Int): Result<Int, String> {
    let x = make(n)?
    return Ok(x.v)
}

fun main() {
    print(read(1))
}
```

**Command:** `dovy run bughunt/no_count_try.dovy`

**Expected:** `Ok(1)`. "The result of a constructor, of a call..." is owned, so taking the object out of it moves it.

**Real:** ``` `read` is `@NoCount`, but must count a reference: it keeps `this value`, which something else still holds ```. Nothing else holds it, and the name is not one of the program.

## 11. `@NoCount` refuses to read through an element of a map

**How serious:** Low. Refused although only a list's element would be accepted, and not among the cases the chapter lists as refused. **Commit:** `973dfb7e6`. **Compilers:** both, dev and release.

[bughunt/no_count_map_read.dovy](bughunt/no_count_map_read.dovy):

```kotlin
// `@NoCount` (10.15): "Reading needs none". Reading through an index is
// accepted for a list and refused for a map.
class Node(pub let v: Int)

@NoCount
fun ofList(xs: List<Node>): Int = xs[0].v

@NoCount
fun ofMap(m: Map<Int, Node>): Int = m[1]?.v ?? 0

fun main() {
    print(ofList([Node(1)]))
    print(ofMap([1: Node(2)]))
}
```

**Command:** `dovy run bughunt/no_count_map_read.dovy`

**Expected:** `1` and `2`. What is read from an element is lent, and "Reading needs none". The chapter's list of what is counted although nothing requires it names putting into a `Map`, not reading from one.

**Real:** ``` `ofMap` is `@NoCount`, but must count a reference: ofMap → Map.get<Int, Node> → it keeps `this value`, which something else still holds (<prelude>:2573) ```. `ofList` is accepted.
