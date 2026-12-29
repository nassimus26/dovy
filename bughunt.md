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

Last run of the open bugs: 2026-12-29, 09:55 Paris time, on `41acd8e08` (main at `6424a0956`, version 0.5.4), with both compilers; of the fixed ones: the same, with `dovy`. The commits named are those on which each bug was seen.

The random programs are made by `fuzz.py`, `effects.py`, `parks.py`, `copies.py`, `live.py`, `stops.py`, `objects.py`, `handoffs.py`, `inside.py`, `strings.py`, `consumes.py`, `integers.py`, `transactions.py`, `predicates.py`, `rebuilds.py`, `constants.py`, `floats.py`, `replays.py` and `edits.py` in `bughunt/tools/`, and the renames and the completion of an editor are asked by `bughunt/tools/rename.py` and `bughunt/tools/complete.py`; each says at its top how to run it.

# Still there

| # | Bug | How serious | Area |
|---|---|---|---|
| 1 | A function that parks runs under an object lock when it is handed on | High | effects and locks (11.6, 34.9) |
| 2 | A cycle that is closed by the last use of an object is never collected, and its `close()` never runs | High | memory (10.5, 10.12, 10.15) |
| 3 | `dovy check --compatibility` does not see the members that a public type has from one that is not public | High | compatibility (33.5) |
| 4 | `dovy check --compatibility` says nothing of a trait method that is given a default body | High | compatibility (33.5, 2.14) |
| 5 | A cancellation cuts the `close()` of a `use` block in the middle, when the block ends normally | Medium | cleanup and cancellation (10.12, 11.4) |
| 6 | A kept `() -> Unit` can never be called under an object lock, because of a lambda of the prelude | Medium | effects and locks (11.6) |
| 7 | `dovy check --compatibility` misses what a public type does through a private one: `close`, `show`, `compare`, an iterator | Medium | compatibility and effects (33.5, 11.6) |
| 8 | A `lazy let`, a field or a function without a written type forgets the condition inside its type, and is refused | Medium | types with a condition (32.2) |
| 9 | A `send` that is stopped on a channel without a capacity is delivered all the same | Medium | channels and cancellation (11.4, 11.7) |
| 10 | A `Bulkhead` counts for ever a call that is stopped while it waits, and then lets no call wait | Medium | cancellation in the library (11.4, 24.7) |
| 11 | `@MustConsume` does not look inside a lambda, nor at what a pattern or the second turn of a loop holds | Medium | types that must be consumed (10.14) |
| 12 | The compiler crashes on a class with `@Derive(Eq)` that implements `Hash` | Medium | compiler crash (2.14, 4.7) |
| 13 | A `@Hidden` setting written without its quotes in a TOML file is printed by the error | Medium | hidden values (24.3) |
| 14 | Now and then, a recording cannot be replayed when tasks still run as `main` returns | Medium | recorded runs (33.4, 11.2) |
| 15 | With replicas, a `readOnly` method that runs outside a `readOnly` transaction uses the connection of that transaction | Medium | transactions (24.6) |
| 16 | `@NoCopy` refuses the use of what `List.generate`, `sorted`, `sortedBy` or `toList` give | Medium | `@NoCopy` and costs (33.1) |
| 17 | A generic function called under a lock counts for every type, so a lock-order cycle that cannot be is an error | Medium | effects and locks (11.6) |
| 18 | Rename in an editor breaks a program where a condition uses the name | Medium | facts in the editor (18.5, 32.2, 32.6) |
| 19 | Rename in an editor leaves the declaration of a parameter and named arguments as they were | Medium | editors (18.5) |
| 20 | `x is pkg.Type` is refused: "cannot find the type `pkg`" | Medium | tests of a type and of a condition (22.6, 22.7, 32.2) |
| 21 | The old key of a `@Renamed` setting is not read from the environment or from `.env` | Medium | configuration (24.3) |
| 22 | A method with a transaction of its own may not write when a `readOnly` method without a transaction calls it | Low | transactions (24.6) |
| 23 | A `let` that says `(Int) -> Int` accepts a lambda that takes a `Port`, and has the type of the lambda | Low | types with a condition (32.6) |
| 24 | `load(x, path)` and `query().load(path)` do not know a relation three levels down, which `@Load` does | Low | loaded relations (24.6) |
| 25 | The default value of a parameter, `{ it + 1 }`, is read as a block | Low | lambdas (3.6) |
| 26 | What a `close()` adds to a list is lost when `removeWhere` runs it | Low | collections and destruction (10.12, 17.4) |
| 27 | In code that cannot run, a condition on another variable is refused as "never" | Low | facts (32.8) |
| 28 | The two compilers do not agree on whether a division is proved, in code that cannot run | Low | facts (32.9, 32.12) |
| 29 | An editor completes neither `it.`, nor `result`, nor the name of a type with a condition | Low | facts in the editor (18.5, 32.2, 32.6) |
| 30 | `dovyc check --costs` gives wrong lines for what an annotation does | Low | costs (33.1) |
| 31 | `dovyc check --json` ends some problems too early | Low | effects, locks and constants (11.6, 18.2) |

# Fixed on main since they were found

| # | Bug | How serious | Area | Fixed by, or gone on |
|---|---|---|---|---|
| 32 | In a loop, a call with a `requires` and an `ensures` proves a false fact | Critical | facts (32.6, 32.9) | `c90ee5071` |
| 33 | An `ensures` of a function that gives no value is never checked, and callers believe it | Critical | facts (32.6) | `0ab53530e` |
| 34 | An `ensures` is not checked where `?` leaves the function, and callers believe it | Critical | facts (32.6) | `0ab53530e` |
| 35 | `dovy fix --compiles` breaks the file when a test it adds is inside a test it removes | High | the fixes for conditions (18.2, 32.13) | `1ae73baee` |
| 36 | A `@Hidden` value that breaks a condition is printed in clear | High | facts and hidden values (32.13, 24.3) | `1d5d42fcf` |
| 37 | A type with a condition is refused in a value that has both `@Builder` and `@Derive(Reflect)` | Medium | facts (32.2) | `b5094d3d6` |
| 38 | A recorded run holds a `@Hidden` setting that is given as an option of the command line | High | recorded runs (33.4, 24.3) | `d60bfeeab` |
| 39 | `dovy fix --compiles` gives two values the same name in one block | Medium | the fixes for conditions (18.2, 32.13) | `1ae73baee` |
| 40 | The warning on `require(not ...)` says the contrary of what is true | Medium | tests whose answer is known (32.13) | `cb9fbde8a` |
| 41 | A guard on a field of type `List<Port>` cannot store the value it is given | Medium | facts and guards (4.4, 32.2) | `b5094d3d6` |
| 42 | A `@Transactional` method cannot have a type written with its package, `sql.DbErrorKind`, in its signature | Medium | transactions (24.6) | `a84ba769d` |
| 43 | `dovy check --costs` does not report the copy that a guarded list makes at each change | Medium | costs (4.4, 33.1) | `43e16b3d4` |
| 44 | In a lambda, the check of a `requires` on an `inout` parameter reads 0 in place of the variable | Critical | facts (32.6) | `2ed0fec9f` |
| 45 | An arm that names a condition misses large numbers that meet it | High | facts (32.2, 32.16) | `2ed0fec9f` |
| 46 | A recorded run holds the hidden settings of the `.env` file in clear | High | recorded runs (33.4) | `ae8c63e75` |
| 47 | `@Hidden` on a group of settings hides nothing in `config.explain` or in a recording | High | recorded runs and configuration (33.4, 24.3) | `ae8c63e75` |
| 48 | A recorded run holds a `${env:...}` in an entry of a `@Hidden` map | High | recorded runs (33.4) | `ae8c63e75` |
| 49 | An object lock is held while `show()`, a `lazy let` or `close()` parks | High | effects and locks (11.6, 34) | `2ed0fec9f` |
| 50 | `@NoSuspend` accepts a function whose `show()` parks | High | effects (11.6, 34) | `2ed0fec9f` |
| 51 | `@NoSuspend` accepts reading a `lazy let` whose initializer parks | High | effects (11.6, 34) | `2ed0fec9f` |
| 52 | `@NoSuspend` accepts letting go of an object whose `close()` parks | High | effects (11.6, 34) | `2ed0fec9f` |
| 53 | `@NoAlloc` accepts letting go of an object whose `close()` allocates | High | effects (11.6, 34) | `2ed0fec9f` |
| 54 | `dovy check --compatibility` accepts a trait method that lost its default body | High | compatibility (33.5) | `2ed0fec9f` |
| 55 | The error of a hidden setting shows its value | Medium | configuration (24.3) | `ae8c63e75` |
| 56 | The lint `unresponsive-cancellation` is silent when one implementation of a trait meets no cancellation point | Medium | cancellation (11.4) | `2ed0fec9f` |
| 57 | `@NoAlloc` refuses a function that must check a condition | Medium | facts and effects (32.1, 11.6) | `2ed0fec9f` |
| 58 | `x is NonEmpty<Int>` does not parse | Medium | facts (32.2) | `2ed0fec9f` |
| 59 | A mark before the function type that a function gives does not parse | Medium | effects in function types (34.2) | `2ed0fec9f` |
| 60 | A program with a `compare` or a `hash` that parks does not compile | Medium | effects and locks (11.6) | `2ed0fec9f` |
| 61 | `f(a < b)` does not parse when the next statement has a `>` before a `(` | Medium | grammar (22.8) | `2ed0fec9f` |
| 62 | A condition in code that cannot run is refused as "never", with an empty reason | Low | facts (32.8) | `2ed0fec9f` |
| 63 | `@NoCount` refuses `xs[i] = v` of an object made there | Low | `@NoCount` (10.15) | `2ed0fec9f` |
| 64 | `@NoCount` refuses `?` on a `Result` that a call gave | Low | `@NoCount` (10.15) | `2ed0fec9f` |
| 65 | `@NoCount` refuses to read through an element of a map | Low | `@NoCount` (10.15) | `2ed0fec9f` |
| 66 | The two compilers print different `--costs` for a value that is shown | Low | costs (33.1) | `2ed0fec9f` |
| 67 | `dovyc` marks too much code in the error of a call that parks under a lock | Low | effects and locks (11.6) | `2ed0fec9f` |

Also fixed: `@NoCount` refused a function that makes a map and returns it, `[:]` and `Map()` alike, on `566bebc37` ([bughunt/no_count_map_made.dovy](bughunt/no_count_map_made.dovy)); it runs on `eeb364108`.

## 1. A function that parks runs under an object lock when it is handed on

**How serious:** High. The proof that rules out this kind of deadlock at compile time has a hole. **Commit:** `2ed0fec9f`, `12e2526d6` and `a14047768`. **Compilers:** both, dev and release.

[bughunt/lock_given_through.dovy](bughunt/lock_given_through.dovy):

```kotlin
// 11.6, 34.9: a call that may park under an object lock is refused. `nap`
// reaches the locked method through `hand`, and nothing is said.
shared class Store(var n: Int = 0) {
    pub fun change(f: () -> Unit) {
        f()
        n += 1
    }
}

fun nap() {
    sleep(1ms)
    print("slept under the lock")
}

fun hand(s: Store, f: () -> Unit) {
    s.change(f)
}

fun main() {
    hand(Store(), nap)
}
```

**Command:** `dovy run bughunt/lock_given_through.dovy`

**Expected:** the error that `Store().change(nap)` gives when it is written directly: ``` `Store.change` holds the lock of `Store` while it runs this lambda, and `nap` may park (nap → `sleep`) ```.

**Real:** accepted; it prints `slept under the lock`. The same with a lambda, through a method, a generic function or two functions, with a nullable function (`let g = f ?? return`), and with `locked(s, s) { f() }`. The lock-order proof (`handA(a) { -> b.up() }` in one fiber, the reverse in another) and `@NoSuspend` do follow a function that is handed on.

## 2. A cycle that is closed by the last use of an object is never collected, and its `close()` never runs

**How serious:** High. Found with the moves that `@NoCount` rests on; already there on 27 December. The memory is never given back: 6.4 MB for 100,000 calls of `open` in a release build, 0 for `kept`. A program that runs for long grows until it ends. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/cycle_never_closed.dovy](bughunt/cycle_never_closed.dovy):

```kotlin
// 10.5, 10.12, 10.15: `s` is last used where it is given to its own handler,
// which moves it there. Nothing lets go of it after that, so the collector
// never looks at the two objects: they stay, and `close()` never runs.
class Session(pub let id: Int, pub var handler: Handler? = null) : Closeable {
    pub fun close() {
        print("close $id")
    }
}

class Handler(pub let session: Session)

fun open(id: Int) {
    let s = Session(id)
    s.handler = Handler(s)
}

fun kept(id: Int) {
    let s = Session(id)
    s.handler = Handler(s)
    print("opened ${s.id}")
}

fun main() {
    open(1)
    open(2)
    kept(3)
    print("end")
}
```

**Command:** `DOVY_CHECK_LEAKS=1 dovy run bughunt/cycle_never_closed.dovy`

**Expected:** `close 1`, `close 2` and `close 3`, and nothing left. 10.12: the collector runs "when the program ends", and "Garbage cycles close first, then free".

**Real:** only `close 3`, then `leak check: 4 block(s) not freed`. `open` and `kept` differ by one line that reads `s` after the cycle is made. The same with `v.next = v`, `v.all = [v]` and `v.byId[1] = v` as the last use of `v`; not with a method, `v.link(v)`.

**Where:** the last use of `s` moves it into `Handler(s)`, so no count goes down after the cycle is closed, and only a release that leaves a count makes an object a candidate for the collector.

## 3. `dovy check --compatibility` does not see the members that a public type has from one that is not public

**How serious:** High. A breaking change is said to be none, so `dovy release` would give it a minor version, and callers stop compiling. **Commit:** `63beba8c1`. **Compilers:** both.

[bughunt/compatibility_inherited/old.dovy](bughunt/compatibility_inherited/old.dovy):

```kotlin
// 33.5: a client uses `Circle.sides`, declared by a class that is not `pub`.
open class Shape {
    pub fun sides(): Int = 0
}

pub class Circle : Shape() {}
```

[bughunt/compatibility_inherited/new.dovy](bughunt/compatibility_inherited/new.dovy):

```kotlin
open class Shape {
}

pub class Circle : Shape() {}
```

[bughunt/compatibility_inherited/client.dovy](bughunt/compatibility_inherited/client.dovy):

```kotlin
import lib

fun main() {
    print(lib.Circle().sides())
}
```

**Command:** `bughunt/tools/compatibility.sh bughunt/compatibility_inherited dovy`

**Expected:** `breaking`, `Circle.sides` removed. 33.5: "Every `pub` and `protected` declaration under `src/`" is compared, "types and their members", and "A declaration removed or with another signature is breaking".

**Real:** "no breaking change since v1.0.0"; the client then has ``error: `Circle` has no member `sides` ``. The same for the members of a private type that a public function gives or a public field holds (`lib.f().k()`), when a public value can no longer be a key of a map or cross to a task because of a private type inside it, when the inherited method may now park, and when a `pub trait` has a parent trait that is not `pub` whose method loses its default body: every implementation stops compiling.

## 4. `dovy check --compatibility` says nothing of a trait method that is given a default body

**How serious:** High. A breaking change is said to be none, as above. The contrary, a default body that is lost, is reported since `2ed0fec9f`. **Commit:** `63beba8c1`. **Compilers:** both.

[bughunt/compatibility_default_added/old.dovy](bughunt/compatibility_default_added/old.dovy):

```kotlin
// 33.5, 2.14: a trait's method is given a default body.
pub trait Shape {
    fun sides(): Int
}
```

[bughunt/compatibility_default_added/new.dovy](bughunt/compatibility_default_added/new.dovy):

```kotlin
pub trait Shape {
    fun sides(): Int = 0
}
```

[bughunt/compatibility_default_added/client.dovy](bughunt/compatibility_default_added/client.dovy):

```kotlin
import lib

class Square : lib.Shape {
    pub fun sides(): Int = 4
}

fun main() {
    print(Square().sides())
}
```

**Command:** `bughunt/tools/compatibility.sh bughunt/compatibility_default_added dovy`

**Expected:** `breaking`: every implementation that writes the method without `override` stops compiling.

**Real:** "no breaking change since v1.0.0"; the client then has ``error: `sides` replaces the default method from `Shape` ``.

## 5. A cancellation cuts the `close()` of a `use` block in the middle, when the block ends normally

**How serious:** Medium. What `close()` had left to do is never done, and the caller sees a success. It was high until `bfa357ad9`: a `timeout` at the end of a `RequiresNew` method left the outer transaction open in the database and kept half of it (`bughunt/timeout_requires_new`). That commit repairs the transactions; the cause is still there for every other `close()` that waits. Older than 0.6. **Commit:** `63beba8c1, 41acd8e08`. **Compilers:** both, dev and release.

[bughunt/use_close_cut.dovy](bughunt/use_close_cut.dovy):

```kotlin
// 10.12, 11.4: "Cancellation does not interrupt" a `close()` that waits. It
// holds for the last use of an object, and while a block fails; at the normal
// end of a `use` block, a cancellation cuts `close()` in the middle. It never
// runs again, and the block still gives its value.
class Line(pub let name: String) : Closeable {
    pub fun close() {
        print("$name: goodbye")
        sleep(30ms)
        print("$name: closed")
    }
}
fun withUse(): Int {
    use a = Line("use")
    return a.name.byteCount
}
fun withLet(): Int {
    let a = Line("let")
    return a.name.byteCount
}
fun main() {
    print(timeout(10ms) { withLet() })
    print(timeout(10ms) { withUse() })
}
```

[bughunt/use_close_cut_parmap.dovy](bughunt/use_close_cut_parmap.dovy):

```kotlin
// The same bug, met without a `use` or a `close()` in the program: `parMap`
// holds its tasks with `use`, so stopping a task that runs it reports, now
// and then, a `close()` that failed.
fun work(): Int {
    let xs = [1, 2, 3].parMap { x -> x * 2 }
    return xs.sum()
}
fun main() {
    var gave = 0
    for i in 0..<20000 {
        let t = async { work() }
        t.cancel()
        let r = catchFailure { await t }
        match r {
            Ok(n) -> {
                gave += 1
            }
            Err(f) -> {
            }
        }
    }
    print("done ${gave >= 0}")
}
```

**Command:** `dovy run bughunt/use_close_cut.dovy`

**Expected:** `use: closed` after `use: goodbye`, as for `let`. 10.12: "A `close()` that parks parks its fiber like any other code. Cancellation does not interrupt it."

**Real:** `use: goodbye`, then `3`; `use: closed` is never printed, and the standard error has `failure in close(), and the cleanup goes on: timed out`. The same at the end of the block, on `return` and on `break`, with `timeout` and with `task.cancel()`. With `let` in place of `use`, or when the block fails, `close()` finishes. `parMap` holds its tasks with `use`: cancelling 20,000 tasks that call it (the second program) prints that line 30 to 400 times.

**Where:** the cancellation is held back around `close()` only when the block is failing (`close_use` of `crates/dovy_mir/src/lower/close.rs`); 11.4 has only that case ("while its fiber unwinds"), 10.12 has them all.

## 6. A kept `() -> Unit` can never be called under an object lock, because of a lambda of the prelude

**How serious:** Medium. A valid program is refused, whatever its functions do: listeners kept in a `shared class`, a function in a field, a list, a map or an enum, and an `any Job` of a trait whose only method is `fun go()`, since a lambda can stand for one. `@ParksLocked` gets around it, and turns the proof off. **Commit:** `a14047768`. **Compilers:** both, dev and release.

[bughunt/lock_callback_refused.dovy](bughunt/lock_callback_refused.dovy):

```kotlin
// 11.6: nothing here parks, and the call of a kept function under the object
// lock is refused, because of a lambda of the prelude that never runs.
shared class Bus(var fired: Int = 0) {
    var kept: List<shared () -> Unit> = []

    pub fun on(f: shared () -> Unit) {
        kept.add(f)
    }

    pub fun fire() {
        fired += 1
        for f in kept {
            f()
        }
    }
}

fun main() {
    let bus = Bus()
    bus.on { print("fired") }
    bus.fire()
}
```

**Command:** `dovy run bughunt/lock_callback_refused.dovy`

**Expected:** `fired`. 11.6: a call through a function value may park "if a lambda of a type it may hold may, where a type parameter of a generic body stands for each type the program gives it". The program has one lambda of that type, which only prints, and never uses `race` or `raceAll`.

**Real:** ``` `Bus.fire` holds the lock of `Bus` and a function value may park (a lambda in raceAll → Channel.send → `waitUntil`) ```. With `(Int) -> Unit` in place of `() -> Unit`, it prints `fired`.

**Where:** the lambdas of functions that the program cannot reach are counted; `raceAll` of the prelude has one of type `() -> Unit` that sends on a channel.

## 7. `dovy check --compatibility` misses what a public type does through a private one: `close`, `show`, `compare`, an iterator

**How serious:** Medium. A breaking change is said to be none. **Commit:** `63beba8c1`. **Compilers:** both.

[bughunt/compatibility_hidden_calls/old.dovy](bughunt/compatibility_hidden_calls/old.dovy):

```kotlin
// 33.5, 11.6: letting go of a `Session` runs the `close()` of its private
// `Socket`, which may now wait.
class Socket : Closeable {
    pub fun close() {}
}

pub class Session(pub let user: Int) {
    let socket: Socket = Socket()
}
```

[bughunt/compatibility_hidden_calls/new.dovy](bughunt/compatibility_hidden_calls/new.dovy):

```kotlin
class Socket : Closeable {
    pub fun close() {
        sleep(1ms)
    }
}

pub class Session(pub let user: Int) {
    let socket: Socket = Socket()
}
```

[bughunt/compatibility_hidden_calls/client.dovy](bughunt/compatibility_hidden_calls/client.dovy):

```kotlin
import lib

shared class Users(var last: Int = 0) {
    pub fun visit(n: Int): Int {
        last = lib.Session(n).user
        return last
    }
}

fun main() {
    print(Users().visit(4))
}
```

**Command:** `bughunt/tools/compatibility.sh bughunt/compatibility_hidden_calls dovy`

**Expected:** `breaking`: letting go of a `Session` may now park, so "a caller that holds a lock, or is marked `@NoSuspend`, stops compiling". 11.6 counts the calls that the language makes.

**Real:** "no breaking change since v1.0.0"; the client then has ``error: `Users.visit` holds the lock of `Users` and `Socket.close` [...] may park``. The same for the `show()` that the compiler writes for a public value with a private field, for the `compare` of `@Derive(Ord)`, for a `List<any Closeable>` that a function gives, and for a public `iterator()` that gives a private type.

## 8. A `lazy let`, a field or a function without a written type forgets the condition inside its type, and is refused

**How serious:** Medium. A valid program is refused, and the error speaks of a type that nobody wrote. Writing the type gets around it. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/facts_inferred_type.dovy](bughunt/facts_inferred_type.dovy):

```kotlin
// 32.2: "A `let` without a type keeps the type of its value, condition
// included". It does in a function; for a `lazy let`, a field and the result of
// a function, the condition is forgotten, and the value is refused. In a
// function too, when the value stands in the literal of a map.
type Port = Int where it in 1..65535

lazy let ports = Channel<Port>(1)

class Server {
    let waiting = Channel<Port>(1)
}

fun queue() = Channel<Port>(1)

fun main() {
    let local = Channel<Port>(1)
    local.send(80)
    ports.send(80)
    queue().send(80)
    let named = ["web": local]
    print(named.count)
}
```

**Command:** `dovy run bughunt/facts_inferred_type.dovy`

**Expected:** `1`. 32.2: "A `let` without a type keeps the type of its value, condition included".

**Real:** four errors like ``expected `Channel<Int>`, found `Channel<Port>` ``, one for each of `ports`, `waiting`, `queue` and `named`, with the advice to "write `Channel<Port>` here too", where it is written already. `local` is accepted, and so is `[local]`. The same with `ContextKey<Port>` and with a class of the program, `Box<Port>`; a list is accepted there and refused where it is used: after `lazy let ps = List<Port>()`, `let b: List<Port> = ps` is ``expected `List<Port>`, found `List<Int>` ``. The error of a field is placed on the line of its class.

**Where:** the type found for what has no written one is the base type, taken inside the arguments of a class too, and the value is then checked against it.

## 9. A `send` that is stopped on a channel without a capacity is delivered all the same

**How serious:** Medium. The sender is told that nothing was sent, and the value comes later, twice when it tries again. Older than 0.6; met while testing how tasks end. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/send_stopped_still_sent.dovy](bughunt/send_stopped_still_sent.dovy):

```kotlin
// 11.7: without a capacity, "each `send` waits for a `receive`". One that a
// `timeout` or a cancellation stops leaves its value in the channel: the sender
// was told that nothing was sent, sends again, and the value comes twice.
fun main() {
    let jobs = Channel<String>()
    let sent = timeout(5ms) {
        jobs.send("pay")
        true
    }
    print("sent: ${sent ?? false}")
    let again = async { jobs.send("pay") }
    print(jobs.receive())
    print(timeout(50ms) { jobs.receive() })
    jobs.close()
    await again
}
```

**Command:** `dovy run bughunt/send_stopped_still_sent.dovy`

**Expected:** `sent: false`, `pay`, `null`. 11.7: "each `send` waits for a `receive`"; `docs/21-producer-consumer.md` gives `timeout(t) { ch.send(x) }` for `offer(e, t, unit)`, and `Channel<T>()` for a `SynchronousQueue`, where an offer that ran out of time has given nothing.

**Real:** `sent: false`, `pay`, `pay`. The same with `task.cancel()`. With a capacity, a `send` that waits for room and is stopped leaves nothing.

**Where:** `Channel.send` (`crates/dovy_hir/src/prelude.dovy`) puts the value in `items`, then waits until it is received; nothing takes it out when that wait is stopped. For the same reason `trySend` on such a channel always gives `false`, even when a fiber waits in `receive`.

## 10. A `Bulkhead` counts for ever a call that is stopped while it waits, and then lets no call wait

**How serious:** Medium. A `timeout` around a `Bulkhead` is an ordinary use; after `maxWaiting` calls stopped so, every call that finds no free place is refused until the program ends. Older than 0.6. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/bulkhead_stopped_waiting.dovy](bughunt/bulkhead_stopped_waiting.dovy):

```kotlin
// 24.7: a `Bulkhead` lets `maxWaiting` calls wait for a place. One that a
// `timeout` stops while it waits is counted for ever: after as many of them as
// may wait, no call waits any more, though nobody is waiting.
import resilience.{Bulkhead}

fun main() {
    let two = Bulkhead(maxConcurrent = 1, maxWaiting = 1)
    let busy = async { two.call {
        sleep(40ms)
        Ok(1)
    } }
    sleep(5ms)
    print(timeout(5ms) { two.call { Ok(2) } })
    print("waiting ${two.waiting}")
    print(two.call { Ok(3) })
    print(await busy)
}
```

**Command:** `dovy run bughunt/bulkhead_stopped_waiting.dovy`

**Expected:** `null`, `waiting 0`, `Ok(3)` and `Ok(1)`: nobody waits when the third call comes, and one may.

**Real:** `null`, `waiting 1`, `Err(bulkhead full: 1 running)` and `Ok(1)`.

**Where:** `Places.enter` of `std/resilience/resilience.dovy` does `waiting += 1`, then `waitUntil`, which is a cancellation point, then `waiting -= 1`.

## 11. `@MustConsume` does not look inside a lambda, nor at what a pattern or the second turn of a loop holds

**How serious:** Medium. A missing error: the forgotten transaction that the mark is there to find is not found inside `async`, `forEach`, `catchFailure`, `timeout`, a handler or a function written in another. `@Live` (33.2), the same analysis read the other way, sees into lambdas and patterns. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/must_consume_missed.dovy](bughunt/must_consume_missed.dovy):

```kotlin
// 10.14: "each instance must reach one of the type's methods marked `@Consumes`
// on every path that leaves the local holding it normally". Each function here
// forgets one, and none is an error.
@MustConsume
class Tx(pub let name: String) {
    pub fun put(x: Int) {
        print("$name $x")
    }

    @Consumes
    pub fun commit() {
        print("$name committed")
    }
}

fun inLambda() {
    [1, 2].forEach { i ->
        let t = Tx("lambda")
        t.put(i)
    }
}

fun inTask() {
    let task = async {
        let t = Tx("task")
        t.put(1)
        2
    }
    print(await task)
}

fun inPattern(made: Result<Tx>) {
    match made {
        Ok(t) -> t.put(1)
        Err(e) -> print(e.message)
    }
}

fun inLoop() {
    var t = Tx("first")
    t.commit()
    for i in 0..<3 {
        t = Tx("turn $i")
    }
    t.commit()
}

fun inOneStatement() {
    Tx("statement").put(1)
}

fun main() {
    inLambda()
    inTask()
    inPattern(Ok(Tx("pattern")))
    inLoop()
    inOneStatement()
}
```

**Command:** `dovy check bughunt/must_consume_missed.dovy`

**Expected:** five errors, one in each function but `main`. 10.14: "each instance must reach one of the type's methods marked `@Consumes` on every path that leaves the local holding it normally"; an error too "when it is assigned another instance", and for "an instance made and dropped in one statement".

**Real:** no error. In a lambda even `begin()` alone on a line is accepted. A function, a method, a property, an extension and an `init` that hold one are checked. A name given by `let (a, b) = ...` is checked, and one given by `Ok(t) ->` or by `for t in ...` is not.

**Where:** `check` of `crates/dovy_hir/src/consume.rs` walks the bodies of the functions, takes a lambda for a use of what it captures, and goes over the body of a loop once.

## 12. The compiler crashes on a class with `@Derive(Eq)` that implements `Hash`

**How serious:** Medium. Not in the 0.6 features; met while testing them. `@Derive(Eq, Hash)` in place of `: Hash` works, but then `hash` cannot be written by hand. **Commit:** `41acd8e08`. **Compilers:** both, dev and release.

[bughunt/derive_eq_own_hash.dovy](bughunt/derive_eq_own_hash.dovy):

```kotlin
// 2.14, 4.7: a class with a generated `==` and a `hash` of its own.
@Derive(Eq)
class Key(pub let k: Int, pub let note: String) : Hash {
    pub override fun hash(): Int = k
}

fun main() {
    let m = [Key(1, "a"): 2]
    print(m[Key(1, "a")])
}
```

**Command:** `dovy run bughunt/derive_eq_own_hash.dovy`

**Expected:** `2`.

**Real:** the Rust compiler stops, on `dovy check` too: `thread 'dovy' panicked at crates/dovy_mir/src/lower/list.rs:427:41: list intrinsics are members of `List``. The one in Dovy: `error: the program cannot be compiled: Key.__eq: the intrinsic `Key.__eq``. The same with an empty body and one `Int` field.

## 13. A `@Hidden` setting written without its quotes in a TOML file is printed by the error

**How serious:** Medium. Forgetting the quotes around a password is a common slip, and the message is what a program prints or logs when it does not start. YAML, JSON and the other errors of TOML say nothing of the text; `e06d6c8ee` of 0.5.4 takes it out of the errors about a value of another type. **Commit:** `41acd8e08`. **Compilers:** both, dev and release.

[bughunt/hidden_setting_unquoted/t.dovy](bughunt/hidden_setting_unquoted/t.dovy):

```kotlin
// 24.3: a `@Hidden` setting is "never written to logs". Here its quotes were
// forgotten in the settings file, and the error at the start prints it.
import config

@Derive(Config)
@ConfigRoot("login")
value Login(@Hidden password: String)

fun main() {
    match config.load<Login>() {
        Ok(_) -> print("read")
        Err(e) -> print(e.message)
    }
}
```

[bughunt/hidden_setting_unquoted/config/app.toml](bughunt/hidden_setting_unquoted/config/app.toml):

```toml
[login]
password = hunter2
```

**Command:** `cd bughunt/hidden_setting_unquoted && dovy run t.dovy`

**Expected:** the file and the line without the text: "`@Hidden` marks a setting as a secret: masked as `****` [...] and never written to logs".

**Real:** ``config/app.toml: line 2: expected a value, found `hunter2` ``. `toml.decode` into a type with a `@Hidden` field gives the same.

## 14. Now and then, a recording cannot be replayed when tasks still run as `main` returns

**How serious:** Medium. The recording is of no use, and nothing says so before the replay. `ee8a888b1` of 0.5.4 repairs other ends of this kind; this one is left. **Commit:** `41acd8e08`. **Compilers:** `dovy`, dev and release (`dovyc` makes the same calls of the runtime, and was not tried).

[bughunt/recorded_end_of_main/t.dovy](bughunt/recorded_end_of_main/t.dovy):

```kotlin
// 33.4: a replay gives again what was recorded. Here two tasks of the root scope
// still run when `main` returns, and one of them has just started another.
fun main() {
    TaskScope.root.spawn {
        TaskScope.root.spawn {
        }
    }
    TaskScope.root.spawn {
        while true {
            checkCancelled()
        }
    }
}
```

[bughunt/recorded_end_of_main/run.sh](bughunt/recorded_end_of_main/run.sh):

```sh
#!/bin/sh
# run.sh COMPILER [--release]: records the program 100 times, replays each, and
# says how many replays do not reach the end.
cd "$(dirname "$0")" || exit 2
bad=0
for i in $(seq 100); do
    "$1" run $2 --record t.dovytrace t.dovy >/dev/null 2>&1
    "$1" replay $2 t.dovytrace >/dev/null 2>t.err || { bad=$((bad + 1)); grep diverged t.err; }
done
echo "$bad of 100 replays diverged"
rm -f t.dovytrace t.dovytrace.key t.err
```

**Command:** `bughunt/recorded_end_of_main/run.sh dovy`

**Expected:** `0 of 100 replays diverged`. 33.4: a replay gives the run again, whatever the order in which its fibers ran.

**Real:** 2 to 6 of 100, each with `dovy replay: diverged at operation 32: the recording holds a reference to a shared object given up, the program made it with another result`. With one task that starts another, and nothing that waits, it is about 1 of 40.

## 15. With replicas, a `readOnly` method that runs outside a `readOnly` transaction uses the connection of that transaction

**How serious:** Medium. A valid program fails as soon as `sql.routed` gives it a replica, and works without one. It never goes on in silence. Older than 0.6. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/replica_read_only_apart.dovy](bughunt/replica_read_only_apart.dovy):

```kotlin
// 24.6: a `readOnly` transaction runs on a replica, and `RequiresNew` runs in
// a transaction of its own. When both methods are `readOnly`, the second one
// begins on the connection of the first.
import sql
import sql.{Database, DbError, MemoryDriver}

class Reports(db: Database) {
    @Transactional(propagation = Propagation.RequiresNew, readOnly = true)
    pub fun apart(): Result<Int> {
        let got = db.query("select v from t", [])?
        return Ok(got.rows.count)
    }

    @Transactional(readOnly = true)
    pub fun report(): Result<Int> = Ok(apart()? + 1)
}

fun ready(d: MemoryDriver): MemoryDriver {
    _ = d.execute("create table t (v text)", [])
    return d
}

fun main() {
    print(Reports(Database(ready(MemoryDriver()))).report())
    print(Reports(sql.routed(ready(MemoryDriver()), [ready(MemoryDriver())])).report())
}
```

**Command:** `dovy run bughunt/replica_read_only_apart.dovy`

**Expected:** `Ok(1)` twice. 24.6: "`RequiresNew` and `NotSupported` called inside a transaction leave it open on its connection and run on another".

**Real:** `Ok(1)`, then ``Err(`begin` inside a transaction)``. On PostgreSQL 16 and MariaDB 10.11, with two connections to one server, the caller fails: "the transaction cannot go on: `select n from t` ended it"; PostgreSQL logs "there is already a transaction in progress", and the `commit` of the inner method has ended the transaction of the outer one. A `NotSupported` method that reads is given the same connection too, and reads inside the transaction it should be outside of.

**Where:** `current()` of `std/sql/sql.dovy` looks at the replica (`onReplica`) before the second connection (`second`), and `begun` and `reader()` take a replica, always the same when there is one, without asking whether a transaction is open on it.

## 16. `@NoCopy` refuses the use of what `List.generate`, `sorted`, `sortedBy` or `toList` give

**How serious:** Medium. A function that the chapter says copies nothing is refused, and `--costs` names a copy that is never made. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/no_copy_generate.dovy](bughunt/no_copy_generate.dovy):

```kotlin
// 33.1: `List.generate` returns a fresh buffer, so `squares` is held once and
// writing in it copies nothing.
@NoCopy
fun squares(n: Int): List<Int> {
    var out = List.generate(n, { i -> i * i })
    out[0] = 1
    return out
}

fun main() {
    print(squares(4))
}
```

**Command:** `dovy run bughunt/no_copy_generate.dovy`

**Expected:** `[1, 1, 4, 9]`. 33.1, of what returns a fresh buffer: "`map`, `filter` and `List.generate` do".

**Real:** ``it may copy the buffer of `out` (line 6): `List.generate` returned it, and may hold it``. `@NoCopy` on a function that only calls `List.generate` is refused too, for the `out` of the prelude. With `map` it is accepted.

**Where:** `List<T>()`, the constructor, is not taken as an empty list that is held once: `var x = List<Int>()` then `x.add(1)` is refused, where `[]`, `Map<Int, Int>()` and `Set<Int>()` are accepted. The prelude makes the results of these functions with it.

## 17. A generic function called under a lock counts for every type, so a lock-order cycle that cannot be is an error

**How serious:** Medium. A valid program is refused. It is the same through a generic class. The proof that nothing parks under a lock does keep the types apart. **Commit:** `3fedd94b4`. **Compilers:** both, dev and release.

[bughunt/lock_order_generic.dovy](bughunt/lock_order_generic.dovy):

```kotlin
// 11.6: a generic function counts apart for each type. `High.over` holds its
// lock and calls `go` with a `Low`; `go` with a `High` runs with no lock held.
trait Hit {
    fun strike()
}

shared class Low(var n: Int = 0) : Hit {
    pub fun strike() {
        n += 1
    }
}

shared class High(var n: Int = 0) : Hit {
    pub fun strike() {
        n += 1
    }

    pub fun over(low: Low) {
        n += 1
        go(low)
    }
}

fun go<T: Hit>(x: T) {
    x.strike()
}

fun main() {
    let high = High()
    high.over(Low())
    go(high)
    print("done")
}
```

**Command:** `dovy run bughunt/lock_order_generic.dovy`

**Expected:** `done`. 11.6: "A generic function or class counts apart for each set of type arguments: what `seeG(low)` does says nothing of `seeG(high)`". `High.over` only calls `go` with a `Low`, which never takes the lock of a `High`.

**Real:** ``lock-order cycle: `High` → `High` ``, "High.over holds High and calls go → High.strike". It is refused also without `go(high)`, when no `go` is ever called with a `High`.

## 18. Rename in an editor breaks a program where a condition uses the name

**How serious:** Medium. A command of the editors writes a program that does not compile. A type with a condition cannot be renamed at all, and nothing is shown when the pointer is on it. **Commit:** `3fedd94b4`. **Compilers:** the language servers of both.

[bughunt/rename_clause.dovy](bughunt/rename_clause.dovy):

```kotlin
// 18.5, 32.2, 32.6: the rename of an editor, at each mark
// (bughunt/tools/rename.py), of names that a condition uses.
value Span(pub /*@*/lo: Int, pub hi: Int)
type Ordered = Span where it.lo <= it.hi

fun /*@*/even(n: Int): Bool = n % 2 == 0

type /*@*/Half = Int where it in 0..50

fun half(n: Int): /*@*/Half requires even(n) and n in 0..100 = n / 2

fun main() {
    let s: Ordered = Span(2, 4)
    let n = s.lo + s.hi
    if even(n) {
        print(half(n))
    }
}
```

**Command:** `python3 bughunt/tools/rename.py bughunt/rename_clause.dovy`

**Expected:** after each rename, the program that prints `3`: `lo` renamed in `where it.lo <= it.hi` too, `even` in `requires even(n)` too, and `Half` at its declaration and where it is used. 18.5 lists rename and "types on hover".

**Real:** `lo` and `even` are renamed everywhere but in the conditions: ``error: `it.lo` does not exist`` and ``cannot find the function `even` ``. For `Half`: "there is no name here to rename", and an empty hover.

## 19. Rename in an editor leaves the declaration of a parameter and named arguments as they were

**How serious:** Medium. Found while testing conditions in the editor; not new in 0.6. A command of the editors writes a program that does not compile. **Commit:** `3fedd94b4`. **Compilers:** the language servers of both.

[bughunt/rename_parameter.dovy](bughunt/rename_parameter.dovy):

```kotlin
// 18.5: the rename of an editor, at each mark (bughunt/tools/rename.py).
value Span(pub /*@*/lo: Int, pub hi: Int)

fun half(/*@*/a: Int): Int {
    return /*@*/a / 2
}

fun main() {
    let s = Span(lo = 1, hi = 9)
    print(s.lo + half(a = s.hi))
}
```

**Command:** `python3 bughunt/tools/rename.py bughunt/rename_parameter.dovy`

**Expected:** after each rename, the program that prints `5`.

**Real:** a parameter renamed where it is read is changed in the body only, and not where it is declared: ``error: cannot find `zza` ``. At its declaration: "there is no name here to rename". A field is not renamed in `Span(lo = 1, hi = 9)`: ``error: `Span` has no parameter named `lo` ``.

## 20. `x is pkg.Type` is refused: "cannot find the type `pkg`"

**How serious:** Medium. A valid program is refused. It is the same for a condition of another package, `n is ports.Port`, `require(n is ports.Port)`, and for the arm `ports.Port ->`; the arm `is ports.Port ->`, `n as? ports.Port` and `ports.Port(n)` are accepted. **Commit:** `a14047768`. **Compilers:** both, dev and release.

[bughunt/is_package_type.dovy](bughunt/is_package_type.dovy):

```kotlin
// 22.6, 22.7: a test of a type written with the name of its package.
import sql

fun name(e: any Error): String {
    if e is sql.DbError {
        return "a database error"
    }
    return "another error"
}

fun main() {
    print(name(sql.DbError(sql.DbErrorKind.Conflict, "taken")))
}
```

**Command:** `dovy run bughunt/is_package_type.dovy`

**Expected:** `a database error`. By 22.6 `is` takes a pattern, and by 22.7 a pattern may be a path: "Shape.Circle, pkg.Type.Variant".

**Real:** ``cannot find the type `sql` `` at `sql.DbError`. With `import sql.{DbError}` and `e is DbError`, it runs.

## 21. The old key of a `@Renamed` setting is not read from the environment or from `.env`

**How serious:** Medium. Found while testing recordings; not new in 0.6. The program starts with the default value and says nothing, so a setting is lost at an upgrade. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/renamed_setting_env/t.dovy](bughunt/renamed_setting_env/t.dovy):

```kotlin
// 24.3: the old key of a renamed setting, given by an environment variable.
import config

@Derive(Config)
@ConfigRoot("pool")
value Pool(@Renamed("pool.max-idle") minIdle: Int = 2)

fun main() {
    print(config.load<Pool>())
}
```

[bughunt/renamed_setting_env/run.sh](bughunt/renamed_setting_env/run.sh):

```sh
#!/bin/sh
# run.sh COMPILER: gives the old key as an option, then as a variable.
cd "$(dirname "$0")" || exit 2
"$1" build t.dovy -o t.out || exit 1
./t.out --pool.max-idle=7
APP_POOL_MAX_IDLE=7 ./t.out
APP_POOL_MIN_IDLE=7 ./t.out
rm -f t.out
```

**Command:** `bughunt/renamed_setting_env/run.sh dovy`

**Expected:** `Ok(Pool(minIdle=7))` three times, with the warning that names the new key. 24.3: "`@Renamed("pool.max-idle")` keeps reading an old key: the value is used", and an environment variable "is the key in screaming snake case after the prefix".

**Real:** `Ok(Pool(minIdle=2))` for `APP_POOL_MAX_IDLE=7`, and nothing else. The old key is read from a file and from an option.

## 22. A method with a transaction of its own may not write when a `readOnly` method without a transaction calls it

**How serious:** Low. A valid program is refused, with an error that names a read-only transaction that does not exist. Older than 0.6. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/read_only_without_transaction.dovy](bughunt/read_only_without_transaction.dovy):

```kotlin
// 24.6: `RequiresNew` runs in a new transaction, and `audit` does not say
// `readOnly`. It may write when its caller has a transaction, and not when its
// caller has none.
import sql
import sql.{Database, DbError, MemoryDriver}

class Reports(db: Database) {
    @Transactional(propagation = Propagation.RequiresNew)
    pub fun audit(): Result<Unit> {
        db.execute("insert into t (v) values ('x')")?
        return Ok(())
    }

    @Transactional(readOnly = true)
    pub fun inside(): Result<Unit> = audit()

    @Transactional(propagation = Propagation.Supports, readOnly = true)
    pub fun outside(): Result<Unit> = audit()
}

fun main() {
    let db = Database(MemoryDriver())
    _ = db.execute("create table t (v text)")
    print(Reports(db).inside())
    print(Reports(db).outside())
}
```

**Command:** `dovy run bughunt/read_only_without_transaction.dovy`

**Expected:** `Ok(())` twice. 24.6: `RequiresNew` runs "in a new one, committed or rolled back on its own", and `readOnly` is `false` when it is not written.

**Real:** `Ok(())`, then `Err(a write in a read-only transaction: insert into t (v) values ('x'))`. The same when the caller is `NotSupported`, and for a `Required` method, which starts its transaction there too.

**Where:** `run` of `std/sql/sql.dovy` forgets that writes are refused (`reading`) only in `outside`, which it calls when a transaction is open.

## 23. A `let` that says `(Int) -> Int` accepts a lambda that takes a `Port`, and has the type of the lambda

**How serious:** Low. The error is on another line than the mistake, or does not come. No wrong number gets in: a call of `f` is checked as one of a `(Port) -> Int`. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/facts_let_function_type.dovy](bughunt/facts_let_function_type.dovy):

```kotlin
// 32.6: a `(Port) -> Int` "is not accepted where an `(Int) -> Int` is expected".
// It is, by a `let` with that type: the `let` then has another type than the one
// written, and the error comes at `call`, which is right.
type Port = Int where it in 1..65535

fun call(f: (Int) -> Int): Int = f(3)

fun main() {
    let f: (Int) -> Int = { p: Port -> 100 / p }
    print(call(f))
}
```

**Command:** `dovy run bughunt/facts_let_function_type.dovy`

**Expected:** an error at the lambda. 32.6, of function values: a `(Port) -> Int` "is not accepted where an `(Int) -> Int` is expected".

**Real:** the error is at `call(f)`: ``expected `(Int) -> Int`, found `(Port) -> Int` ``. Without that line the program compiles, and `f(0)` is refused as "never a `Port`". An argument, a field, a list, a result and a `var` given such a lambda are refused where it stands.

## 24. `load(x, path)` and `query().load(path)` do not know a relation three levels down, which `@Load` does

**How serious:** Low. The program compiles, the type says that the path is loaded, and the call gives an error that is not true. Older than 0.6; met while testing named facts. **Commit:** `63beba8c1`. **Compilers:** both, dev and release.

[bughunt/load_three_levels.dovy](bughunt/load_three_levels.dovy):

```kotlin
// 24.6: a relation is loaded by `@Load`, by `load` and by a query, with the same
// paths, and "each level of a path is one query". `@Load` takes three levels;
// the two others stop at two, and say that there is no such relation.
import sql
import sql.{Crud, Rel}

@Table("countries")
value Country(@Id id: Int, @HasMany(by = "countryId") towns: Rel<List<Town>> = Rel())

@Table("towns")
value Town(@Id id: Int, countryId: Int, @HasMany(by = "townId") streets: Rel<List<Street>> = Rel())

@Table("streets")
value Street(@Id id: Int, townId: Int, @HasMany(by = "streetId") houses: Rel<List<House>> = Rel())

@Table("houses")
value House(@Id id: Int, streetId: Int)

@Repository
trait Countries : Crud<Country, Int> {
    @Load("towns.streets.houses")
    fun findById(id: Int): Result<Country?>
}

fun main(): Result<Unit> {
    let db = sql.memory()
    for table in ["countries (id integer)", "towns (id integer, countryId integer)", "streets (id integer, townId integer)", "houses (id integer, streetId integer)"] {
        db.execute("create table $table")?
    }
    let countries: any Countries = CountriesImpl(db)
    let c = countries.insert(Country(1))?
    print(countries.findById(1).isOk())
    print(countries.query().load("towns.streets.houses").list().err()?.message ?? "true")
    print(countries.load(c, "towns.streets.houses").err()?.message ?? "true")
    return Ok(())
}
```

**Command:** `dovy run bughunt/load_three_levels.dovy`

**Expected:** `true` three times. 24.6 gives the three ways to load the same paths: "each level of a path is one query with `where key in (...)`".

**Real:** `true`, then twice "`Country` has no relation `towns.streets.houses`".

**Where:** the generated `load` and `__loadAll` list the relations and those one level below, and no more (`crates/dovy_hir/src/repo.rs`, "each relation, and each of theirs"; the same in `compiler/src/hir/repos.dovy`).

## 25. The default value of a parameter, `{ it + 1 }`, is read as a block

**How serious:** Low. A valid program is refused; `{ x -> x + 1 }` works. Not in the 0.6 features; met while testing the marks of chapter 34 across packages. **Commit:** `41acd8e08`. **Compilers:** both, dev and release.

[bughunt/default_lambda_it.dovy](bughunt/default_lambda_it.dovy):

```kotlin
// 3.6: "`{ ... }` without `->` is a lambda where a function type is expected". It is
// for the default value of a field, and not for that of a function's parameter.
class Step(pub let f: (Int) -> Int = { it + 1 })

fun apply(n: Int, f: (Int) -> Int = { it + 1 }): Int = f(n)

fun main() {
    print(Step().f(3))
    print(apply(3))
}
```

**Command:** `dovy run bughunt/default_lambda_it.dovy`

**Expected:** `4` twice. 3.6: "`{ ... }` without `->` is a lambda where a function type is expected".

**Real:** ``error: cannot find `it` `` at the default value of `apply`; that of the field of `Step` is accepted.

## 26. What a `close()` adds to a list is lost when `removeWhere` runs it

**How serious:** Low. An element is lost with no error; it takes a `close()` that adds to the list its object is removed from. `aa82483a3` and `91ba50f6d` of 0.5.4 repair the same for `Map` and `LinkedList`. **Commit:** `41acd8e08`. **Compilers:** both, dev and release.

[bughunt/remove_where_loses.dovy](bughunt/remove_where_loses.dovy):

```kotlin
// 10.12, 17.4: a `close()` may use the list that lets its object go. What it adds
// to the list is lost when `removeWhere` runs it; `removeAt`, `clear` and an
// assignment keep it.
class Team {
    pub var all: List<Member> = []

    pub fun show(): String = all.map { it.name }.join(", ")
}

class Member(pub let name: String, pub let team: Team, pub let heir: String? = null) : Closeable {
    pub fun close() {
        let next = heir
        if next != null {
            team.all.add(Member(next, team))
        }
    }
}

fun main() {
    let a = Team()
    a.all = [Member("Ada", a), Member("Bob", a, "Cleo")]
    _ = a.all.removeAt(1)
    print("removeAt: ${a.show()}")

    let b = Team()
    b.all = [Member("Ada", b), Member("Bob", b, "Cleo")]
    b.all.removeWhere { it.name == "Bob" }
    print("removeWhere: ${b.show()}")
}
```

[bughunt/remove_where_loses_multimap.dovy](bughunt/remove_where_loses_multimap.dovy):

```kotlin
// The same in a `MultiMap`, whose `count` is then wrong too: `[Ada, Cleo]` and 2.
import collections.{MultiMap}
class Team {
    pub var all: MultiMap<Int, Member> = MultiMap()
}
class Member(pub let name: String, pub let team: Team, pub let heir: String?) : Closeable {
    pub fun close() {
        let h = heir
        if h != null {
            team.all.put(1, Member(h, team, null))
        }
    }
}
fun main() {
    let a = Team()
    a.all.put(1, Member("Ada", a, null))
    a.all.put(1, Member("Bob", a, "Cleo"))
    _ = a.all.removeWhere(1) { it.name == "Bob" }
    print(a.all[1].map { it.name })
    print(a.all.count)
}
```

**Command:** `dovy run bughunt/remove_where_loses.dovy`

**Expected:** `Ada, Cleo` twice. `removeAt`, `removeLast`, `clear`, `filter`, `take` and an assignment keep what is added so.

**Real:** `removeAt: Ada, Cleo`, then `removeWhere: Ada`. The `MultiMap` gives `[Ada]` and a `count` of 2.

**Where:** `List.removeWhere` (`crates/dovy_hir/src/prelude.dovy`) moves the elements it keeps to the front, then calls `removeLast` until `count` is their number. The `close()` run there adds an element at the end, which the next `removeLast` takes for one to remove. The list also shows an element twice to a `close()` run in the middle.

## 27. In code that cannot run, a condition on another variable is refused as "never"

**How serious:** Low. A valid program is refused; the code can be removed. **Commit:** `3fedd94b4`. **Compilers:** both, dev and release.

[bughunt/facts_dead_code_other.dovy](bughunt/facts_dead_code_other.dovy):

```kotlin
// 32.8: `x > 3 and x < 2` never holds, so `big(y)` cannot run: its condition
// is proved, not disproved. What is known of `x` contradicts itself, and not
// what is known of `y`.
type Big = Int where it >= 5

fun big(n: Big): Int = n

fun pick(x: Int, y: Int): Int {
    if y == 0 {
        if x > 3 and x < 2 {
            return big(y)
        }
    }
    return 1
}

fun main() {
    print(pick(4, 0))
}
```

**Command:** `dovy run bughunt/facts_dead_code_other.dovy`

**Expected:** `1`, with the warning that `x < 2` is always false. 32.8: "in code whose facts contradict each other, which cannot run, a condition is proved, not disproved".

**Real:** ``this is never a `Big`: it is 0``. With `big(x)` in place of `big(y)` it is proved. The same with a constant, `big(0)`, and after `if x > 3 { return }` in `if x > 5 { ... }`. `dovy fix --compiles` can make such a program out of one that compiled (seen once in 19 random programs).

**Where:** only what is known of the places in the condition seems to be asked for a contradiction.

## 28. The two compilers do not agree on whether a division is proved, in code that cannot run

**How serious:** Low. The program does the same. A function marked `@NoFail`, or a project that denies `unproved-condition`, could be accepted by one compiler and refused by the other. **Commit:** `63beba8c1`. **Compilers:** they differ.

[bughunt/facts_outcome_differs.dovy](bughunt/facts_outcome_differs.dovy):

```kotlin
// 32.9, 32.12: the listing of the facts of this program must be the same from
// both compilers. Made smaller from a random program: the division cannot run.
type Dig = Int where it in 0..9
fun low(n: Int): Dig = clamp(n, 0, 9)
fun c2(a: Int, b: Int, at: Int): Int
    requires a in 0..b
    ensures result * 2 <= b and result >= 0
{
    return if a < b / 2 then a else b / 2
}
value Raw(lo: Int, hi: Int, xs: List<Int>) {
    pub mut fun grow(by: Int, at: Int): Int
    {
        return hi - lo
    }
    pub mut fun flip()
    {
    }
    pub mut fun push(n: Int)
    {
    }
}
fun t7(x: Int, y: Int, xs: List<Int>) {
    var v1 = ((y * 2) * 7)
    w4: for j3 in (2 - y)..9 {
    }
    var z7 = Raw(c2(x, y, 4), (x % 2), [v1, x])
    if (x * -3) >= c2(1, v1, 5) {
    }
    z7.xs = xs
    match (v1 - v1) {
        1..7 if xs.count != (x - v1) -> {
        }
        -7 if low(-3) <= (y + -1) -> {
            match xs.count {
                k17 if ((5 + k17) in -5..-1) -> {
                    if (x != v1 and x > 5) {
                    }
                    let qq19 = (v1 % 3)
                    let qq19z = y / qq19
                }
                else -> {
                }
            }
        }
        else -> {
        }
    }
}
fun main() {
    t7("1".toInt() ?? 0, "2".toInt() ?? 0, [1])
}
```

**Command:** `dovy check bughunt/facts_outcome_differs.dovy --facts` and `dovyc check bughunt/facts_outcome_differs.dovy --facts`

**Expected:** the same line for `y / qq19` from both. 32.9: "the outcome, the evidence and the limit that `--facts --json` reports must be the same".

**Real:** `dovy`: `checked`, "needs qq19 != 0". `dovyc`: `proved`, from `x != v1` and `v1 == x`, which contradict each other: the arm is not reached. Seen in 1 of 60 random programs; in another one, both prove the same and `dovyc` names one fact more.

**Where:** `dovyc` keeps two facts of line 37, `x != v1` and `v1 == x`, that `dovy` does not list.

## 29. An editor completes neither `it.`, nor `result`, nor the name of a type with a condition

**How serious:** Low. A help that is missing; no program is changed. **Commit:** `7cd51e166`. **Compilers:** both, dev and release.

[bughunt/completion_conditions.dovy](bughunt/completion_conditions.dovy):

```kotlin
// 18.5: what an editor offers where a condition is written, at each mark
// (bughunt/tools/complete.py takes the marks out).
type Port = Int where it in 1..65535

value Span(pub low: Int, pub high: Int)
type Up = Span where it./*@*/

fun wide(s: Span): Int ensures res/*@*/ {
    return 1
}

fun open(n: Int): Bool {
    return n is Po/*@*/
}
```

**Command:** `python3 bughunt/tools/complete.py bughunt/completion_conditions.dovy`

**Expected:** `low` and `high` after `where it.`, `result` in an `ensures`, and `Port` after `n is`, as `Span` is offered there. 18.5 lists members first among what is completed.

**Real:** no name at all after `it.`; 216 names in the `ensures`, without `result`; 216 names after `is`, with `Span` and without `Port`. After `requires s.` the fields of `s` are offered.

## 30. `dovyc check --costs` gives wrong lines for what an annotation does

**How serious:** Low. A report of a tool; no program is accepted or refused on it. The lines shown are comments or other code, so the report misleads. **Commit:** `a14047768`. **Compilers:** `dovyc` only.

[bughunt/costs_wrapped.dovy](bughunt/costs_wrapped.dovy):

```kotlin
// 33.1: the costs of a function that an annotation of the program wraps, and
// of what an annotation writes.

annotation Logged on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call ->
        print("> ${target.name}")
        call.proceed()
    }
}

@Logged
fun twice(n: Int): Int = n * 2

@Data
class Person(pub let id: Int, pub let name: String)

fun main() {
    print(twice(2))
    print(Person(1, "Ada"))
}
```

**Command:** `dovy check bughunt/costs_wrapped.dovy --costs main --deep` and `dovyc check bughunt/costs_wrapped.dovy --costs main --deep`

**Expected:** the same report from both: the block of `@Logged` at line 5, its costs on lines 6 and 7, and `Person.show` at line 14, `@Data`. 33.1: "two compilers print the same ones".

**Real:** the block at line 1, its costs on lines 2 and 3, which are comments (the lines are counted from the start of the block), and `Person.show` at line 15. `@Cached` of the standard library is placed on line 1 too. The functions under `--deep` also come in another order in `run/binary_unknown_fields.dovy`, `run/cluster_shard_moves.dovy` and `run/raft_replicated_moves.dovy`.

## 31. `dovyc check --json` ends some problems too early

**How serious:** Low. The text of the errors is the same; an editor or a tool that reads the JSON marks less than the call. **Commit:** `a14047768`. **Compilers:** `dovyc` only.

[bughunt/lock_order_place.dovy](bughunt/lock_order_place.dovy):

```kotlin
// 11.6: the place of a lock-order cycle, as `dovy check --json` gives it.
shared class Desk(var n: Int = 0) {
    pub fun put() {
        n += 1
    }
    pub fun lend(shelf: Shelf) {
        n += 1
        shelf.put()
    }
}

shared class Shelf(var n: Int = 0) {
    pub fun put() {
        n += 1
    }
    pub fun back(desk: Desk) {
        n += 1
        desk.put()
    }
}

fun main() {
    Desk().lend(Shelf())
    Shelf().back(Desk())
}
```

**Command:** `dovy check bughunt/lock_order_place.dovy --json` and `dovyc check bughunt/lock_order_place.dovy --json`

**Expected:** the end at line 8, column 20, the whole of `shelf.put()`, as `dovy` gives it.

**Real:** column 14, the end of `shelf`. The same in `errors/locks.dovy`, `errors/locks_subclass.dovy`, `errors/build_facts.dovy` and `errors/type_condition_computed_constant.dovy`; the other 119 programs compared give the same JSON.

## 32. In a loop, a call with a `requires` and an `ensures` proves a false fact

**How serious:** Critical. A condition is reported as proved, its check is gone, and a value that breaks it runs through the program. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, fixed by `c90ee5071`. **Compilers:** both, dev and release.

[bughunt/requires_in_loop.dovy](bughunt/requires_in_loop.dovy):

```kotlin
// 32.6: in a loop, the argument of a call with a `requires` is taken for
// another value of the body, and a false fact is proved from it.
type Positive = Int where it > 0

fun positive(n: Positive): Int = n

fun number(text: String): Int = text.toInt() ?? 0

fun difference(a: Int, b: Int): Int
    requires a != b
    ensures a + result == b
{
    return b - a
}

fun main() {
    var i = 0
    while i < 1 {
        i += 1
        let d = difference(number("7"), 6)
        print("a Positive: ${positive(d)}")
    }
}
```

**Command:** `dovy run bughunt/requires_in_loop.dovy` and `dovy check bughunt/requires_in_loop.dovy --facts`

**Expected:** the failure ``` this is not a `Positive`, which meets `it > 0`: it is -1 ```, which the same program gives with `if i < 1` in place of `while i < 1`. 32.9: "The procedure never proves a condition that can fail."

**Real:** it prints `a Positive: -1`. The listing says `proved   d: Positive`, from facts such as `3 <= difference(number("7"), 6)`: it took `a + result == 6` for `result + result == 6`.

**Where:** `crates/dovy_hir/src/check/flow.rs`, `pledged`. The body of a loop is read more than once, and the numbers of its places are given again each time. The argument `number("7")` is no sum of places, so the first reading gives its temporary a place in `temps`; the last reading finds the temporary there (`if !self.temps.contains_key(&l)`) and keeps the old number, which is now the number of the result.

## 33. An `ensures` of a function that gives no value is never checked, and callers believe it

**How serious:** Critical. A condition is reported as proved, and is false when the program runs. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, fixed by `0ab53530e`. **Compilers:** both, dev and release.

[bughunt/ensures_unit.dovy](bughunt/ensures_unit.dovy):

```kotlin
// 32.6: an `ensures` "is proved at each `return`, or checked there". In a
// function without a result it is neither, and the caller takes it as a fact.
type Positive = Int where it > 0

fun positive(n: Positive): Int = n

fun check(n: Int)
    ensures n > 0
{
    print("checking $n")
}

fun main() {
    let n = "0".toInt() ?? 1
    check(n)
    print("a Positive: ${positive(n)}")
}
```

**Command:** `dovy run bughunt/ensures_unit.dovy` and `dovy check bughunt/ensures_unit.dovy --facts`

**Expected:** a failure in `check`: 32.6 says that an `ensures` "is proved at each `return`, or checked there, in every build mode".

**Real:** it prints `checking 0` and `a Positive: 0`. The listing has one line, `proved   n: Positive  1 <= n (line 15)`, and none for the `ensures`. The same with `: Unit` written and with a `return` in the body.

**Where:** `hold_result` (`check/known.rs`) notes the check on the value of the body or of a `return`, and there is none here.

## 34. An `ensures` is not checked where `?` leaves the function, and callers believe it

**How serious:** Critical. A condition is reported as proved, and is false when the program runs. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, fixed by `0ab53530e`. **Compilers:** both, dev and release.

[bughunt/ensures_try.dovy](bughunt/ensures_try.dovy):

```kotlin
// 32.6: `?` returns from the function, and the `ensures` is not checked
// there, but the caller takes it as a fact.
type Positive = Int where it > 0

fun positive(n: Positive): Int = n

fun read(text: String): Result<Int, String> = Err("no number in $text")

fun check(n: Int): Result<Int, String>
    ensures n > 0
{
    let x = read("a")?
    return Ok(x)
}

fun main() {
    let n = "0".toInt() ?? 1
    print(check(n))
    print("a Positive: ${positive(n)}")
}
```

**Command:** `dovy run bughunt/ensures_try.dovy`

**Expected:** a failure in `check`, at the `?` that returns the `Err`.

**Real:** it prints `Err(no number in a)` and `a Positive: 0`.

## 35. `dovy fix --compiles` breaks the file when a test it adds is inside a test it removes

**How serious:** High. The command rewrites the source into something that does not compile, says it fixed it, and exits with 0. Without version control the function is lost. **Commit:** `a14047768`, fixed by `1ae73baee`. **Compilers:** both, dev and release.

[bughunt/fix_inside_removed/main.dovy](bughunt/fix_inside_removed/main.dovy):

```kotlin
// 18.2, 32.13: `dovy fix --compiles` removes the test that is always true and
// writes `require(port is Port)` inside it, in one round: the file is broken.
type Port = Int where it in 1..65535

fun listen(p: Port) {
    print("listening on $p")
}

pub fun start(n: Int, port: Int) {
    if n < 0 {
        return
    }
    if n >= 0 {
        print("starting $n")
        listen(port)
    }
}

fun main() {
    start(2, 8080)
}
```

[bughunt/fix_inside_removed/dovy.toml](bughunt/fix_inside_removed/dovy.toml):

```toml
[package]
name = "fix_inside_removed"
version = "0.1.0"

[lints]
unproved-condition = "warn"
```

[bughunt/fix_inside_removed/run.sh](bughunt/fix_inside_removed/run.sh):

```sh
#!/bin/sh
# run.sh COMPILER: fixes a copy of the program, prints it and runs it
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
mkdir "$work/src"
cp "$here/dovy.toml" "$work/"
cp "$here/main.dovy" "$work/src/main.dovy"
cd "$work" || exit 1
"${1:-dovy}" fix --compiles
sed -n '/^pub fun start/,$p' src/main.dovy
"${1:-dovy}" run
```

**Command:** `bughunt/fix_inside_removed/run.sh target/release/dovy`

**Expected:** the test `n >= 0` removed, `require(port is Port)` written before `listen(port)`, in one round or two, and `starting 2`, `listening on 8080`. 32.13: "`dovy fix --compiles` applies the second".

**Real:** the body of `start` ends with `listen(port)rt)`, a second `listen(port)` and a `}` too many; "fixed 2 problems in 1 file", then two syntax errors. The 4 random programs tried with the lint `unproved-condition` were all broken so.

**Where:** `crates/dovy_cli/src/fix.rs` looks for clashes with `r.intersect(s)` that is not empty. An insertion is an empty range, so one that is inside a range another fix replaces is not seen as a clash.

## 36. A `@Hidden` value that breaks a condition is printed in clear

**How serious:** High. A PIN, a password's length or a key goes to the log or to the caller of a service with the message of the failure. **Commit:** `7cd51e166`, fixed by `1d5d42fcf`. **Compilers:** both, dev and release.

[bughunt/hidden_field_condition.dovy](bughunt/hidden_field_condition.dovy):

```kotlin
// 32.13: the value of a `@Hidden` field is never printed when it breaks a
// condition. Here it is, in a program's own message and in its log.
type Pin = Int where it in 1000..9999

class Account(pub let name: String, @Hidden pub var pin: Pin)

value Limits(pub low: Int, @Hidden pub high: Int)
type Ordered = Limits where it.low <= it.high

fun read(text: String): Int = text.toInt() ?? 0

fun attempt(f: () -> Unit) {
    let e = catchFailure(f).err()
    print(e?.message ?? "accepted")
}

fun main() {
    let account = Account("Ada", 1234)
    print(account.name)
    attempt { account.pin = read("77001") }
    attempt { print(Account("Bob", read("77002")).name) }
    attempt {
        let l: Ordered = Limits(90000, read("77003"))
        print(l.low)
    }
}
```

**Command:** `dovy run bughunt/hidden_field_condition.dovy`

**Expected:** the condition and the name of the field, without the value. 32.13: "The value of a `@Hidden` field is never printed: the message gives the condition and the field's name."

**Real:** ``this is not a `Pin`, which meets `it in 1000..9999`: it is 77001`` for an assignment, 77002 for the constructor, and ``it.high is 77003`` for a condition over two fields. The same for a `Pin?` field, for a `Pin` added to a `List<Pin>`, for a `@Hidden` parameter, in a `requires` and an `ensures` over one, and by name, with `reflect(x).set`, `invoke` and `dyn`. A field with `@Range(1..77)` does not print it.

## 37. A type with a condition is refused in a value that has both `@Builder` and `@Derive(Reflect)`

**How serious:** Medium. A valid program is refused, and the error is placed on the first line of the file. **Commit:** `2ed0fec9f`, `12e2526d6` and `a14047768`, fixed by `b5094d3d6`. **Compilers:** both, dev and release.

[bughunt/builder_reflect_condition.dovy](bughunt/builder_reflect_condition.dovy):

```kotlin
// 32.2, 13.5: a type with a condition in a value that has a builder and can be
// reflected. The error is given at a place that has nothing to do with it.
type Port = Int where it in 1..65535

@Derive(Reflect)
@Builder
value Server(port: Port, name: String = "a")

fun main() {
    print(Server(80))
}
```

**Command:** `dovy run bughunt/builder_reflect_condition.dovy`

**Expected:** `Server(port=80, name=a)`, as with either annotation alone, or with `port: Int`.

**Real:** ``this change of a `Port` is not checked yet``, at `1:7`, which is a comment. Nothing in the program changes a `Port`.

## 38. A recorded run holds a `@Hidden` setting that is given as an option of the command line

**How serious:** High. A password or a key is in clear in a file that is made to be sent to somebody else. **Commit:** `63beba8c1`, fixed by `d60bfeeab`. **Compilers:** both, dev and release.

[bughunt/recorded_hidden_option/t.dovy](bughunt/recorded_hidden_option/t.dovy):

```kotlin
// 33.4, 24.3: a `@Hidden` setting given as an option of the command line.
import config

@Derive(Config)
@ConfigRoot("login")
value Login(user: String = "ada", @Hidden password: String)

fun main() {
    print(config.explain<Login>().ok() ?? "refused")
}
```

[bughunt/recorded_hidden_option/run.sh](bughunt/recorded_hidden_option/run.sh):

```sh
#!/bin/sh
# run.sh COMPILER: records the program, then looks for the password.
cd "$(dirname "$0")" || exit 2
"$1" run --record t.dovytrace t.dovy -- --login.password=hunter-two
if grep -a -q hunter-two t.dovytrace; then echo "the recording holds the password"; else echo "clean"; fi
rm -f t.dovytrace t.dovytrace.key
```

**Command:** `bughunt/recorded_hidden_option/run.sh dovy`

**Expected:** `clean`. 33.4: "The settings of a configuration type marked `@Hidden` are not in the recording, which holds a keyed digest of each." Options are the sixth source that 24.3 lists. The sentence that follows in 33.4 names the other sources and not this one.

**Real:** `the recording holds the password`, while `config.explain` masks it in the same run. The same with `--login.password hunter-two`. A hidden setting written in plain text in a configuration file is in the recording too; there the build warns that it is written so.

**Where:** the recording keeps the arguments of the program whole.

## 39. `dovy fix --compiles` gives two values the same name in one block

**How serious:** Medium. The command writes a program that does not compile, says it fixed it, and exits with 0. The compiler names the second `let`, so it can be repaired by hand. **Commit:** `a14047768`, fixed by `1ae73baee`. **Compilers:** both, dev and release.

[bughunt/fix_same_name/main.dovy](bughunt/fix_same_name/main.dovy):

```kotlin
// 32.13: `dovy fix --compiles` puts each computed value in a `let` before it
// tests it, and gives both the name `port`: the program does not compile.
type Port = Int where it in 1..65535

fun listen(p: Port) {
    print("listening on $p")
}

pub fun both(base: Int) {
    listen(base + 1)
    listen(base + 2)
}

fun main() {
    both(8080)
}
```

[bughunt/fix_same_name/dovy.toml](bughunt/fix_same_name/dovy.toml):

```toml
[package]
name = "fix_same_name"
version = "0.1.0"

[lints]
unproved-condition = "warn"
```

[bughunt/fix_same_name/run.sh](bughunt/fix_same_name/run.sh):

```sh
#!/bin/sh
# run.sh COMPILER: fixes a copy of the program, prints it and runs it
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
mkdir "$work/src"
cp "$here/dovy.toml" "$work/"
cp "$here/main.dovy" "$work/src/main.dovy"
cd "$work" || exit 1
"${1:-dovy}" fix --compiles
sed -n '/^pub fun both/,$p' src/main.dovy
"${1:-dovy}" run
```

**Command:** `bughunt/fix_same_name/run.sh target/release/dovy`

**Expected:** the second value in `let port2`, as when the block has a `port` before the command, then `listening on 8081` and `listening on 8082`.

**Real:** `let port = base + 1` and `let port = base + 2` in one block, "fixed 2 problems in 1 file", then ``error: `port` is already declared in this block``. Seen in 2 of 5 random programs.

**Where:** both fixes are made from the text before the round, so neither knows the name that the other takes.

## 40. The warning on `require(not ...)` says the contrary of what is true

**How serious:** Medium. The advice is wrong: for a `require` that always fails it is "remove the test". What the compiler builds, and what `dovy fix` writes, is right. **Commit:** `7cd51e166`, fixed by `cb9fbde8a`. **Compilers:** both, dev and release.

[bughunt/require_not_message.dovy](bughunt/require_not_message.dovy):

```kotlin
// 32.13: what is said of `require(not ...)` when the answer is known.
fun first(xs: List<Int>): Int {
    require(xs.count >= 1)
    require(not xs.isEmpty)     // always holds
    return xs[0]
}

fun small(n: Int): Int {
    if n < 2 {
        return 0
    }
    require(not (n > 1))        // always fails
    return 1
}

fun main() {
    print(first([4]))
    print(catchFailure<Int> { small(5) }.isOk())
}
```

**Command:** `dovy run bughunt/require_not_message.dovy`

**Expected:** ``this `require` always holds`` at line 4, and ``this `require` always fails`` at line 12.

**Real:** ``this `require` always fails: `1 <= xs.count` is known from line 3``, "remove the code it guards", at line 4, and ``this `require` always holds``, "remove the test", at line 12. The same for `require(b and not (n < 2))`.

**Where:** the answer is that of the test inside `not`, which is what is underlined, and the message speaks of the whole `require`.

## 41. A guard on a field of type `List<Port>` cannot store the value it is given

**How serious:** Medium. A valid program is refused: no guard and no setter can be written for a field whose type holds a type with a condition, `List<Port>`, `Map<String, Port>` or `(Port, Int)`. For a list, `field = x.map({ Port(it) })` gets around it, with a new list at each write. **Commit:** `a14047768`, fixed by `b5094d3d6`. **Compilers:** both, dev and release.

[bughunt/guard_list_of_conditions.dovy](bughunt/guard_list_of_conditions.dovy):

```kotlin
// 4.4, 32.2: a guard stores the value it is given in a field whose type holds
// a type with a condition.
type Port = Int where it in 1..65535

class Server(pub var ports: List<Port> = []) {
    set ports(x) {
        require(x.count < 4, "too many ports")
        field = x
    }
}

fun main() {
    let server = Server()
    server.ports = [80, 443]
    print(server.ports)
}
```

**Command:** `dovy run bughunt/guard_list_of_conditions.dovy`

**Expected:** `[80, 443]`. 4.4: "a guard can be added later without changing" the callers, and the value written is already a `List<Port>`. A guard on a `Port`, a `Port?` or a value with a condition on its fields stores it.

**Real:** ``expected `List<Port>`, found `List<Int>` `` at `field = x`. The type of `x` cannot be written either: `set ports(x: List<Port>)` does not parse.

**Where:** the value that a guard gets has the type of the field without its conditions, also inside another type, where nothing tests them again.

## 42. A `@Transactional` method cannot have a type written with its package, `sql.DbErrorKind`, in its signature

**How serious:** Medium. A valid program is refused, and the error is placed at the top of the file, on a line that has nothing to do with it. It is the same for a parameter, `other: sql.Database`. An import of the name, `import sql.{DbErrorKind}`, gets around it. **Commit:** `a14047768`, fixed by `a84ba769d`. **Compilers:** both, dev and release.

[bughunt/transactional_package_type.dovy](bughunt/transactional_package_type.dovy):

```kotlin
// 24.6: a type written with the name of its package, `sql.DbErrorKind`, in the
// signature of a `@Transactional` method.
import sql

class Orders(db: sql.Database) {
    @Transactional
    pub fun kind(): Result<sql.DbErrorKind> = Ok(sql.DbErrorKind.Conflict)
}

fun main() {
    print("fine")
}
```

**Command:** `dovy run bughunt/transactional_package_type.dovy`

**Expected:** `fine`, as without `@Transactional`, and as with `Result<DbErrorKind>` and the import. `@Timed` on such a function is accepted.

**Real:** ``unknown type `DbErrorKind` ``, at `1:20`, which is a comment, then ``expected `Result<{error}, any Error>` ``.

**Where:** the private `__tx_kind` that the annotation writes seems to take the type's name without its package.

## 43. `dovy check --costs` does not report the copy that a guarded list makes at each change

**How serious:** Medium. The report leaves out a cost that grows with the list. No program is accepted or refused on it. **Commit:** `a14047768`, fixed by `43e16b3d4`. **Compilers:** both, dev and release.

[bughunt/costs_guarded_list.dovy](bughunt/costs_guarded_list.dovy):

```kotlin
// 4.4, 33.1: a change of a guarded list copies the whole list. The report of
// the costs of `join` does not say it.
class Team(pub var names: List<String> = []) {
    set names(x) {
        field = x
    }
}

fun join(team: Team, name: String) {
    team.names.add(name)
}

fun main() {
    let team = Team()
    for i in 0..<3 {
        join(team, "n$i")
    }
    print(team.names)
}
```

**Command:** `dovy check bughunt/costs_guarded_list.dovy --costs join`

**Expected:** on line 10, a copy of the buffer that grows with `team.names.count`. 4.4: "each change of a guarded `List`, `Map` or `Set` copies it"; 33.1 lists "a change to a collection or a string whose buffer something else holds".

**Real:** `allocation always: a list`, and nothing of a copy or of what it grows with. `@NoCopy` on `join` does see it, and refuses it with a name that is not in the program: ``it may copy the buffer of `<temp>` (line 10): where it came from may hold it``. Without the guard the report says `copy of the buffer if shared [...] grows with team.names.count`.

## 44. In a lambda, the check of a `requires` on an `inout` parameter reads 0 in place of the variable

**How serious:** Critical. A right call fails, and a call that breaks the `requires` runs. New with the clauses about `inout` parameters. **Commit:** `841a63d1c`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/requires_inout_in_lambda.dovy](bughunt/requires_inout_in_lambda.dovy):

```kotlin
// 32.6: in a lambda, the check of a `requires` that names an `inout`
// parameter reads 0 in place of the variable.
fun lower(n: inout Int, by: Int)
    requires n >= by
{
    print("  lower: n is $n, by is $by")
    n -= by
}

fun differ(n: inout Int, from: Int)
    requires n != from
{
    print("  differ: n is $n, from is $from")
}

fun attempt(f: () -> Int) {
    match catchFailure(f) {
        Ok(n) -> print("Ok($n)")
        Err(e) -> print(e.message)
    }
}

fun main() {
    attempt {
        var n = "5".toInt() ?? 0
        lower(&n, 2)
        n
    }
    attempt {
        var n = "5".toInt() ?? 0
        differ(&n, 5)
        n
    }
}
```

**Command:** `dovy run bughunt/requires_inout_in_lambda.dovy`

**Expected:** `  lower: n is 5, by is 2` and `Ok(3)`, then the failure ``` `differ` requires `n != from`: n is 5, from is 5 ```. The same calls outside a lambda give this.

**Real:** the failure ``` `lower` requires `n >= by`: n is 0, by is 2 ```, then `  differ: n is 5, from is 5` and `Ok(5)`. `dovy check --facts` lists both as checked. With an `inout` list, `xs.count` reads 0 as well.

**Where:** `check_pledge` (`crates/dovy_hir/src/check/contract.rs`) makes the temporary that holds the variable once the whole body is read, so its number is outside those of the lambda (`locals` of `ExprKind::Lambda`). `Ask.tmp` in `check/known.rs` is made with the locals of the lambda for this reason.

## 45. An arm that names a condition misses large numbers that meet it

**How serious:** High. A wrong result, with no error, for an `Int` below -2^62 or a `u64` above 2^62, such as a hash. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/condition_arm_ends.dovy](bughunt/condition_arm_ends.dovy):

```kotlin
// 32.2: an arm `Low ->` tests the condition of `Low`, as `n is Low` does. It
// misses the numbers below -2^62, and those of a `u64` from 2^62 + 1.
type Low = Int where it <= 5
type Large = u64 where it >= 10

fun main() {
    let n = "-9000000000000000000".toInt() ?? 0
    print(n is Low)
    match n {
        Low -> print("Low")
        else -> print("not Low")
    }
    let m: u64 = 9000000000000000000
    print(m is Large)
    match m {
        Large -> print("Large")
        else -> print("not Large")
    }
}
```

[bughunt/condition_arms_whole.dovy](bughunt/condition_arms_whole.dovy):

```kotlin
// 32.2: the two conditions cover every `Int`, and the `match` is refused.
type Low = Int where it <= 5
type High = Int where it > 5

fun name(n: Int): String = match n {
    Low -> "low"
    High -> "high"
}

fun main() {
    print(name(3))
}
```

**Command:** `dovy run bughunt/condition_arm_ends.dovy` and `dovy run bughunt/condition_arms_whole.dovy`

**Expected:** `true`, `Low`, `true`, `Large`: 32.2 gives `x is Port` and the arm `Port ->` the same condition. The second program prints `low`.

**Real:** `true`, `not Low`, `true`, `not Large`. The second is refused: ``` `match` does not handle every case: `-4611686018427387905` is missing ```. For a `u64` the two compilers name different numbers there, `4611686018427387905` and `9223372036854775808`.

**Where:** an open end of a condition is held as -2^62 or 2^62 (`LEAST` and `MOST` in `crates/dovy_hir/src/conds.rs`). `is` leaves an open end out of its test (`test_of`); the arm is made a range with these two numbers as its ends.

## 46. A recorded run holds the hidden settings of the `.env` file in clear

**How serious:** High. A secret that the chapter promises to leave out is in the recording, in a program as the guide writes them, with one configuration type for each part. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, fixed by `ae8c63e75`. **Compilers:** both, dev and release.

[bughunt/recorded_dotenv/t.dovy](bughunt/recorded_dotenv/t.dovy):

```kotlin
// 33.4: the `.env` file is not in the recording, as a whole, when it can hold
// hidden settings. `Server` has none, so its load records the file as it is.
import config

@Derive(Config)
@ConfigRoot("server")
value Server(port: Int = 80)

@Derive(Config)
@ConfigRoot("db")
value Database(@Hidden password: String)

fun main(): Result<Unit> {
    let server = config.load<Server>()?
    let database = config.load<Database>()?
    print("${server.port} ${database.password.byteCount}")
    return Ok(())
}
```

[bughunt/recorded_dotenv/run.sh](bughunt/recorded_dotenv/run.sh):

```sh
#!/bin/sh
# run.sh DOVY: records the program, then looks for the password.
cd "$(dirname "$0")" || exit 2
echo 'APP_DB_PASSWORD=hunter-two' > .env
DOVY_PROFILE=dev "$1" run --record t.dovytrace t.dovy
if grep -a -q hunter-two t.dovytrace; then echo "the recording holds the password"; else echo "clean"; fi
rm -f .env t.dovytrace t.dovytrace.key
```

**Command:** `sh bughunt/recorded_dotenv/run.sh dovy`

**Expected:** `clean`. 33.4: the settings marked `@Hidden` "are not in the recording", which "covers each place the configuration reads them from", among them "the `.env` file, as a whole".

**Real:** `the recording holds the password`.

**Where:** `gatherKeys` in `std/config/config.dovy` reads `.env` as a secret only when the type being loaded has a hidden setting itself. The load of `Server` has none.

## 47. `@Hidden` on a group of settings hides nothing in `config.explain` or in a recording

**How serious:** High. A password is printed by `--config-explain`, which programs run in production. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, fixed by `ae8c63e75`. **Compilers:** both, dev and release.

[bughunt/hidden_group/t.dovy](bughunt/hidden_group/t.dovy):

```kotlin
// 24.3: `@Hidden` marks a setting as a secret: `config.explain` masks it. On a
// group of settings it does not, and a recorded run (33.4) holds the secrets
// that the group takes from the environment.
import config

@Derive(Config)
value Login(user: String, password: String)

@Derive(Config)
value Settings(port: Int, @Hidden login: Login)

fun main(): Result<Unit> {
    let s = config.load<Settings>()?
    print(s)
    print(config.explain<Settings>()?)
    return Ok(())
}
```

[bughunt/hidden_group/config/app.toml](bughunt/hidden_group/config/app.toml):

```toml
port = 80

[login]
user = "ana"
password = "${env:LOGIN_PASSWORD}"
```

[bughunt/hidden_group/run.sh](bughunt/hidden_group/run.sh):

```sh
#!/bin/sh
# run.sh DOVY: records the program, then looks for the password.
cd "$(dirname "$0")" || exit 2
LOGIN_PASSWORD=hunter-two "$1" run --record t.dovytrace t.dovy
if grep -a -q hunter-two t.dovytrace; then echo "the recording holds the password"; else echo "clean"; fi
rm -f t.dovytrace t.dovytrace.key
```

**Command:** `sh bughunt/hidden_group/run.sh dovy`

**Expected:** `login.user = ****`, `login.password = ****`, and `clean`.

**Real:** `login.password = "hunter-two"  (config/app.toml)`, and `the recording holds the password`. `print(s)` does leave the group out.

**Where:** `keys` in `std/config/config.dovy` does not hand `hidden` on to the settings inside.

## 48. A recorded run holds a `${env:...}` in an entry of a `@Hidden` map

**How serious:** High. A secret that the chapter promises to leave out is in the recording. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, fixed by `ae8c63e75`. **Compilers:** both, dev and release.

[bughunt/recorded_hidden_map/t.dovy](bughunt/recorded_hidden_map/t.dovy):

```kotlin
// 33.4: a `${env:...}` in a hidden setting is not in the recording. In an
// entry of a hidden map, and in an item of a hidden list, it is.
import config

@Derive(Config)
value Settings(
    @Hidden token: String,
    @Hidden keys: Map<String, String>,
    @Hidden words: List<String>,
)

fun main(): Result<Unit> {
    let s = config.load<Settings>()?
    print("${s.token.byteCount} ${s.keys.count} ${s.words.count}")
    return Ok(())
}
```

[bughunt/recorded_hidden_map/config/app.toml](bughunt/recorded_hidden_map/config/app.toml):

```toml
token = "${env:ONE}"
words = ["${env:THREE}"]

[keys]
a = "${env:TWO}"
```

[bughunt/recorded_hidden_map/run.sh](bughunt/recorded_hidden_map/run.sh):

```sh
#!/bin/sh
# run.sh DOVY: records the program, then looks for the three secrets.
cd "$(dirname "$0")" || exit 2
ONE=secret-one TWO=secret-two THREE=secret-three "$1" run --record t.dovytrace t.dovy
for s in secret-one secret-two secret-three; do
    if grep -a -q "$s" t.dovytrace; then echo "the recording holds $s"; else echo "$s: clean"; fi
done
rm -f t.dovytrace t.dovytrace.key
```

**Command:** `sh bughunt/recorded_hidden_map/run.sh dovy`

**Expected:** `clean` three times: 33.4 names "a `${env:...}` or `${file:...}` in a hidden setting".

**Real:** `the recording holds secret-two`, the one in the map. The hidden text and the hidden list are clean.

**Where:** `hides` in `std/config/config.dovy` looks for the exact path, `keys.a`, among the hidden ones, where only `keys` is.

## 49. An object lock is held while `show()`, a `lazy let` or `close()` parks

**How serious:** High. The proof that rules out this kind of deadlock at compile time has three holes. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 50. `@NoSuspend` accepts a function whose `show()` parks

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 51. `@NoSuspend` accepts reading a `lazy let` whose initializer parks

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 52. `@NoSuspend` accepts letting go of an object whose `close()` parks

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 53. `@NoAlloc` accepts letting go of an object whose `close()` allocates

**How serious:** High. A proof that is false. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 54. `dovy check --compatibility` accepts a trait method that lost its default body

**How serious:** High. A breaking change is reported as none, so `dovy release` lets it out in a minor version. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/compatibility_default/run.sh](bughunt/compatibility_default/run.sh):

```sh
#!/bin/sh
# run.sh DOVY: a package whose trait method loses its default body.
set -e
D=$(mktemp -d)
cd "$D"
mkdir src
printf '[package]\nname = "shapes"\nversion = "1.0.0"\n' > dovy.toml
cat > src/lib.dovy <<'END'
pub trait Shape {
    fun sides(): Int = 4
}
END
git init -q
git add .
git -c user.name=a -c user.email=a@b commit -qm 1.0.0
git tag v1.0.0
sed -i.old 's/ = 4//' src/lib.dovy
rm src/lib.dovy.old
cat src/lib.dovy
"$1" check --compatibility 1.0.0
```

**Command:** `sh bughunt/compatibility_default/run.sh dovy`

**Expected:** `breaking     Shape.sides`: a type of another package that relies on the default stops compiling, as with "a method added to a `pub` trait with no default body".

**Real:** `no breaking change since v1.0.0`.

## 55. The error of a hidden setting shows its value

**How serious:** Medium. Found while testing recordings. The value goes to the log of any program that prints the error. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, fixed by `ae8c63e75`. **Compilers:** both, dev and release.

[bughunt/hidden_error.dovy](bughunt/hidden_error.dovy):

```kotlin
// 24.3: a `@Hidden` setting is "never written to logs". The error of a value
// that cannot be read shows it. Run with APP_PIN=hunter-two.
import config

@Derive(Config)
value Settings(@Hidden pin: Int)

fun main() {
    print(config.load<Settings>())
}
```

**Command:** `APP_PIN=hunter-two dovy run bughunt/hidden_error.dovy`

**Expected:** the name of the setting without its value: a `@Hidden` setting is "never written to logs", and "`rejected` is left out for `@Hidden` fields".

**Real:** ``` Err(env APP_PIN: `hunter-two` is not a whole number) ```

## 56. The lint `unresponsive-cancellation` is silent when one implementation of a trait meets no cancellation point

**How serious:** Medium. The warning is missing in the case the chapter names. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/unresponsive_trait.dovy](bughunt/unresponsive_trait.dovy):

```kotlin
// The lint `unresponsive-cancellation` (11.4): "A call through a trait
// meets one unless some implementation may not." `Quick.step` meets none.
trait Stepper {
    fun step(): Int
}

class Quick(var n: Int) : Stepper {
    fun step(): Int {
        n += 1
        return n
    }
}

class Slow : Stepper {
    fun step(): Int {
        checkCancelled()
        return 100
    }
}

fun run(s: any Stepper): Int? = timeout(1s) {
    while true {
        if s.step() > 9 then break
    }
    1
}

fun main() {
    print(run(Slow()))
    print(run(Quick(1)))
}
```

**Command:** `dovy check bughunt/unresponsive_trait.dovy`

**Expected:** the warning at `while true`: "A call through a trait meets one unless some implementation may not", and `Quick.step` does not.

**Real:** no warning. When `Slow.step` does not call `checkCancelled()` either, the warning is given.

**Where:** `crates/dovy_hir/src/lints.rs`, in the calls of `Meets::ways`: `to.iter().all(...)`, where one implementation is enough.

## 57. `@NoAlloc` refuses a function that must check a condition

**How serious:** Medium. `@NoAlloc` code cannot call a function with a condition or a `requires` unless the condition is proved. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/no_alloc_condition.dovy](bughunt/no_alloc_condition.dovy):

```kotlin
// 32.1: "a check allocates nothing". The check of a condition that is not
// proved makes its message, and `@NoAlloc` refuses the function.
type Port = Int where 1 <= it and it <= 65535

fun wire(port: Port): Int = port

@NoAlloc
fun send(n: Int): Int = wire(n)

fun main() {
    print(send(80))
}
```

**Command:** `dovy run bughunt/no_alloc_condition.dovy`

**Expected:** `80`. 32.1: "a check allocates nothing and can fail only because the condition is false". The check of an index, `xs[i]`, is accepted in the same place.

**Real:** ``` `send` is `@NoAlloc`, but may allocate: send → a new string ```: the text of the failure. The same for a call of a function with `requires n > 0`.

## 58. `x is NonEmpty<Int>` does not parse

**How serious:** Medium. The type of the chapter's own examples cannot be tested. `x is Box<Int>`, without a condition, does not parse either. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/is_generic_type.dovy](bughunt/is_generic_type.dovy):

```kotlin
// 32.2: `x is Port` tests a condition. For an alias with a type parameter,
// such as the `NonEmpty<T>` of the chapter, it does not parse; `as?` does.
type NonEmpty<T> = List<T> where it.count > 0

fun main() {
    let xs: List<Int> = []
    print(xs as? NonEmpty<Int>)
    let some = xs is NonEmpty<Int>
    print(some)
}
```

**Command:** `dovy run bughunt/is_generic_type.dovy`

**Expected:** `null` and `false`. 32.2: "`x is Port` tests the condition and gives the fact in the branch where it holds", and "An alias with a condition may take type parameters (`NonEmpty<T>`)" (32.11).

**Real:** `comparisons do not chain; combine them with `and``. `xs as? NonEmpty<Int>` works, and so does `is` with an alias that has no parameter.

## 59. A mark before the function type that a function gives does not parse

**How serious:** Medium. A valid program is refused, with five messages that name something else. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/mark_on_result.dovy](bughunt/mark_on_result.dovy):

```kotlin
// 34.2: a mark stands before a function type. Before the function type a
// function gives, it does not parse. With `(@NoFail (Int) -> Int)` it does.
fun double(x: Int): Int = x.wrappingAdd(x)

fun pick(): @NoFail (Int) -> Int = double

fun main() {
    print(pick()(2))
}
```

**Command:** `dovy run bughunt/mark_on_result.dovy`

**Expected:** `4`. 34.2: "One or more marks stand before a function type". It is accepted for a parameter, a field, a `let`, a type argument, an alias and a property.

**Real:** ``the function `pick` has no body``, ``` `@NoFail` is not used on a field ```, `expected a type`, and two more. With the type in parentheses, `(@NoFail (Int) -> Int)`, or through an alias, it runs.

**Where:** an annotation after the `:` of a result is read as a constraint of the result (24.1).

## 60. A program with a `compare` or a `hash` that parks does not compile

**How serious:** Medium. A valid program is refused, with an error in a file the user does not have. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 61. `f(a < b)` does not parse when the next statement has a `>` before a `(`

**How serious:** Medium. Found while testing facts; not new in 0.6. A valid program is refused, with a message that names something else. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 62. A condition in code that cannot run is refused as "never", with an empty reason

**How serious:** Low. A valid program is refused; the code can be removed. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 63. `@NoCount` refuses `xs[i] = v` of an object made there

**How serious:** Low. A function the chapter says every compiler must accept is refused. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 64. `@NoCount` refuses `?` on a `Result` that a call gave

**How serious:** Low. A function the chapter says every compiler must accept is refused. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 65. `@NoCount` refuses to read through an element of a map

**How serious:** Low. Refused although only a list's element would be accepted, and not among the cases the chapter lists as refused. **Commit:** `973dfb7e6`, `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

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

## 66. The two compilers print different `--costs` for a value that is shown

**How serious:** Low. A report of a tool; no program is accepted or refused on it. **Commit:** `5daf64ca2`, `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** both, dev and release.

[bughunt/costs_show.dovy](bughunt/costs_show.dovy):

```kotlin
// 33.1: the lines of the report are "decided by rules this section fixes, so
// that two compilers print the same ones".
value Point(x: Int, y: Int)

class Named(pub let name: String) : Show {
    override fun show(): String = "<$name>"
}

fun main() {
    let p = Point(1, 2)
    let n = Named("a")
    print(p)
    print("p is $p")
    print(p.show())
    print(n)
    print("n is $n")
    print([p])
}
```

**Command:** `dovy check bughunt/costs_show.dovy --costs main`

**Expected:** the same report from both, with `see Point.show` on lines 12, 13, 14 and 17: "a line that calls a function says `see NAME`, when something it does [...] is a cost", and the text of a `Point` is a new string.

**Real:** `dovyc` prints these four; `dovy` prints none of them, and leaves lines 12 and 14 out. For a class with its own `show`, lines 15 and 16, both say `see Named.show`.

## 67. `dovyc` marks too much code in the error of a call that parks under a lock

**How serious:** Low. The message and the line are right; an editor underlines more than the call. **Commit:** `566bebc37`, `eeb364108`, no longer there on `2ed0fec9f`. **Compilers:** `dovyc` only.

[bughunt/park_error_place.dovy](bughunt/park_error_place.dovy):

```kotlin
// 11.6: the place of the error is the call `slow(n)`. `dovyc` takes the
// whole of `slow(n) ?? 0`.
fun slow(n: Int): Int? {
    sleep(1ms)
    return n
}

shared class Store(var n: Int = 0) {
    pub fun read(): Int = slow(n) ?? 0
}

fun main() {
    print(Store().read())
}
```

**Command:** `dovyc check bughunt/park_error_place.dovy`

**Expected:** `slow(n)` marked, as `dovy` marks it.

**Real:** `slow(n) ?? 0` marked.

## Seen on the way, outside the 0.6 features

- `debugAssert`, in the tables of 9.6 and 12 and in 32.3, does not exist in either compiler: "cannot find `debugAssert`".
- A parameter `f: ((Int) -> Int)?` that `if f == null { return 0 }` has narrowed cannot be called: `` `f` is not a function ``. `let g = f ?? return 0` works.

- 32.6 says that `a % b` requires that `a` is not the least value when `b` is -1. The program gives 0, as decided on 6 December (`x % -1` is 0 for every `x`), so the chapter is what is wrong.

- `assert(login.word == "x")` prints the value of a `@Hidden` field, as `assert` prints both sides. 19.3 says that `assertThat` never does; nothing is said of `assert`.
- An annotation of a program that prints `call.args` prints a `@Hidden` argument too. `@Traced` leaves it out.
- With an effect error in the file, `dovyc` leaves out the warning on an unused import that `dovy` gives beside it.
- 32.2 says that a place of type `Port` is never handed out as an `inout Int`. For an element, `zero(&ports[0])` is accepted and checked when the call returns, as the test `run/type_condition_elements.dovy` asks: the sentence is what is too wide.
- Read, not run: `moveOut` of `std/cluster/consensus/shards.dovy` holds the calls of an object (`gate.freeze()`), then calls its `snapshot()`. If that fails, nothing lets them go on.
- 11.3 warns of a task started as a statement of a loop's body. `_ = async { work(i) }` runs one turn after the other just the same, with no warning.

## Tried, with no bug found

- Facts: about 1,400 programs of 14 random functions each (loops, labels, `match`, divisions, `inout`, lambdas, lists, on `Int` and on `i8`), about 250 of them with `requires`, `ensures` and `old(...)` in loops too, where each value of a type with a condition and each `requires` was tested again at run time. No false proof besides the ones above; on about 60 of them `dovy` and `dovyc` were compared, and gave the same listing and the same output.
- Checks and tests that a proof removes (32.10), on `2ed0fec9f`: about 650 random programs, on `Int` and on `i8`, where each index, division, sum and test was compared with one the compiler cannot reason about; and 45 programs by hand that lose what was known (a list cleared by an argument, a trait, a lambda, another name of an object, a swap). No check was removed that was needed.
- The same on `12e2526d6`, with values and objects whose methods have contracts, maps and strings, changed and asked again: about 250 programs, and about 130 on `i8`. Ten of them in the four builds, with the same output.
- `@NoCopy` and `--costs` of lists, maps, sets and strings (18 cases), a `close()` that changes the object it is read from (18, with the leak check), contracts of static functions, operators, extensions and traits (16).
- `@Live`, named facts, predicates, and conditions inside generic classes, traits, channels, tasks, JSON and builders: about 85 cases by hand, each accepted, refused or warned of as the chapters say.
- Contracts over the fields of a value or an object, enums, maps, strings, floats and `Bool` results: 20 cases by hand. Tests that `known-condition` removes: 15 cases. `RequiresNew` on Dovy-DB: what it sees, keeps and gives up, and a row the caller holds.
- The same on `a14047768`: 60 programs on `i8` and about 50 on `Int` with objects, in dev and release builds of `dovy` and, for `i8`, a release build of `dovyc`. A guard that stores another value than it was given, on nine kinds of write: nothing was taken as known of the field after it.
- `dovy fix` without `--compiles`, on 40 random programs: each changed, each printed the same after it, and both compilers wrote the same text. `--facts --json` and `--json` of these 40, of 91 conformance programs on conditions and contracts and of 123 programs with errors and quick fixes: the same from both, but for bug "ends some problems too early".
- Guards on every kind of write (16 kinds, with a subclass), arms that name a condition (15), clauses that name a predicate (8), wrapped functions with conditions and contracts (6), a `lazy let` in the order of the locks (4), functions kept in a field, a list, a map, a tuple or an enum and called under a lock (14), marks on a function that writes a guarded field (8), a field that moves out of its object (20, with the leak check).
- Transactions on PostgreSQL 16, with `dovy`: the four levels, a method that joins a stronger or a weaker one, `RequiresNew`, `NotSupported` and `Nested`, a joined method that fails, timeouts in each of them, a write skew with `@Retry`. All as 24.6 says.
- `@NoFail`: about 45 functions that can fail, each in another way. All refused, but for a stack overflow, which 11.6 does not count.
- Marks on function types: every way to store, pass or give back a function that breaks the mark was refused.
- Recordings: programs with eight fibers over the thread-safe collections, `select`, timeouts, `race`, file and process operations, in dev and release builds. Each replay gave the same lines and the same status.
- Transactions: a timeout with a swallowed cancellation, in a joined call, inside another timeout, around a task; and 1,200 transactions of 8 fibers on an embedded Dovy-DB, with phantoms, write skews and lost updates. No level was weaker than asked.
- 25 random programs with objects on `3fedd94b4`, in the four builds: the same output, and no check removed that was needed.
- Transactions on MariaDB 10.11, with `dovy` on `3fedd94b4`: the same program as on PostgreSQL, and a change of the schema inside a transaction, a `commit` given as text, a deadlock whose error is dropped. All as 24.6 says.
- `dovy fix --compiles` on 25 random programs with `unproved-condition` on `3fedd94b4`: 22 compile and do the same after it. In the 3 others the tests it adds make a later call one that never holds, twice because it never does, and once by bug "In code that cannot run".
- The quick fixes and refactorings of the editor on a program with 8 unproved conditions: each keeps what it prints, but for one, by the same bug.
- An arm that names what it tests (`ys is Full ->`) with a guard that changes the value, the parking proof and `@NoSuspend` through generic functions, and `@Transactional` methods of a generic class, with a function parameter, and through a trait.
- On `7cd51e166`: a guard that only tests a count, which now changes the collection in place, against the same guard with one statement more, which does not: about 45 changes of lists, maps and sets (refused ones, arguments that change the field, a second name of the list, `inout`, elements with a `close()`), with the leak check: the same output in the four builds. Ten fibers on such a guard in a `shared class`.
- Facts on the elements of a list of a type with a predicate: about 40 places that keep or lose it. `@Transactional` through a trait, three classes deep, `super`, a delegate and a default method: 18 calls.
- Recorded runs of 8 fibers over guards and locks, 6 times: each replay the same. 25 random programs on `i8`, in dev and release builds of `dovy`, and 6 on `Int` with objects in the four builds.
- On `d0bb533d8`, three new generators:
  - `bughunt/tools/edits.py`: the problems that the language server reports after small edits, against a check of the same text from nothing. 75 programs with 12 edits each, 15 of them with the server of `dovyc`: the same each time.
  - `bughunt/tools/effects.py`: functions that `--effects` says never fail or never allocate, run on 140 sets of arguments. About 55 programs of 16 functions, in dev and release builds; on 15 of them both compilers said the same. No wrong claim.
  - `bughunt/tools/replays.py`: programs of 3 to 7 fibers, recorded and replayed. 28 programs, 112 recordings, in dev and release builds of `dovy`: each replay the same.
- What is known of the parameters of a private function from its callers, with 17 ways to call it with another value: a function value, a default argument, recursion, a lambda, an annotation, `lazy let`, a type parameter. No false proof.
- `@Hidden` in `show()`, `log`, a wrapped call and the errors of `json` and `config`.
- On `63beba8c1`, `bughunt/tools/parks.py`: functions that reach a wait through `show`, `close`, `compare`, a getter, a guard, a default argument, an iterator, a `lazy let`, a trait, a lambda or an annotation. 28 programs of 18 functions; none that `--effects` says never parks did, in dev and release builds; on 3 of them both compilers said the same.
- `@Hidden` after its repair: 32 ways for a secret to reach a condition, through loops, tuples, lambdas, generic functions, traits and `match`. It was printed in the two that 32.13 allows, a field and a parameter that are not `@Hidden`.
- `--compatibility` against a client compiled with both versions: about 95 changes of a package. It missed only the three kinds of break above, and names that clash with one of the client.
- Still on `63beba8c1`, `main` having not changed, four generators more:
  - `bughunt/tools/live.py`: the errors and the warnings on an object used after its end (33.2), against the paths of the program: 65 programs, 826 errors and warnings, each where the chapter asks for it, 59 of them the same from both compilers.
  - `bughunt/tools/copies.py`: 39 programs of 24 functions on lists held under several names: none that keeps its `@NoCopy` mark, 438 of them in the last 36, copied a list; both compilers kept the same marks.
  - `bughunt/tools/transactions.py`: random methods with every propagation, on an embedded Dovy-DB, against a model of 24.6. 34 programs of 9 methods: the rows, the results and the `afterCommit` that the model gives.
  - Facts over eight types of integers, mixed: `bughunt/tools/integers.py`, about 110 programs of 4 to 7 functions, against the same programs with little known: the same output, in dev and release builds of `dovy`.
- 60 random programs on `Int` with objects, in the four builds: the same output, and one difference in a listing, above.
- At 21:35, on `63beba8c1` again, with four generators more:
  - `transactions.py` on PostgreSQL 16 and MariaDB 10.11: 42 and 40 programs of 9 methods, each as the model of 24.6 says.
  - `bughunt/tools/predicates.py`: conditions that call a predicate, on lists, values and numbers that are changed, copied and joined. 84 programs, about 1,300 uses that the compiler accepts, tested again when they run: none was false. On 80 of them both compilers refused the same places.
  - `bughunt/tools/rebuilds.py`: a program built again in the same directory after each small edit, against one built from nothing. About 20 programs with 25 edits each, 4 of them in release builds: the same each time. By hand, the same over two packages, where a clause or the condition of a type changes in the other one.
  - `bughunt/tools/constants.py`: functions with contracts, as constants and at run time: about 1,900 values, all the same.
- 38 ways for a function to call a function it is given, under each of the three marks of chapter 34: each is refused, but for a failure inside a `close()`, which does not leave it.
- 30 programs on `i8` in three builds: the same output. Conditions inside enums, maps, generic values and nullable values that `json` decodes: 11 cases.
- At 22:35, on `63beba8c1` again:
  - `bughunt/tools/floats.py`: conditions, contracts and tests on `f64` and `f32`, with NaN, the infinities, -0.0 and numbers that round. 74 programs of 12 functions, about 790 proofs, none false; on 70 of them both compilers gave the same listing.
  - The hidden settings of a recorded run by eleven ways (a chain of placeholders, an imported file, another setting, a list given element by element, another name): only the options of the command line were in clear, above.
  - 199 damaged recordings given to `dovy replay` (bytes changed, added, taken out, the end cut): each refused or stopped with a message, or replayed the same. No crash.
  - `check-then-act`: 27 functions, each warned of, or not, as the five rules of 33.3 say.
  - New seeds: 30 programs of `fuzz.py` in the four builds, 30 of `copies.py` (351 marks), 30 of `replays.py` (120 recordings).
- At 23:35, on `63beba8c1` again:
  - `transactions.py` with isolation levels and timeouts (`LEVELS=1`): 49 programs on PostgreSQL 16 and 8 on Dovy-DB, each as the model of 24.6 says.
  - `bughunt/tools/stops.py`: the lint `unresponsive-cancellation` against the paths of random loops (11.4). 68 programs, 823 warnings asked, each where it must be and none elsewhere; on 60 of them both compilers said the same.
  - Recorded runs of a database: two programs that talk to PostgreSQL and two on a Dovy-DB in files, 80,000 to 280,000 operations each: each replay the same.
  - A type with a condition through 23 generic, `inout`, channel, task and collection operations; private functions that a test calls with values that the program never gives; `@Transactional` beside `@Retry`, `@Timeout`, `@Cached` and `@Timed`.
  - New seeds: 39 programs of `live.py`, 40 of `predicates.py`, 30 of `edits.py`.
- On 29 December at 00:42, on `63beba8c1` again:
  - `bughunt/tools/objects.py`: objects with a `close()` kept in fields, lists, maps, values, variants and lambdas, taken out and given back, run with the leak check. 68 programs without cycles, about 27,000 objects, each closed once, the same output from the four builds; with cycles, 12 programs from `dovy` and 100 from the four builds, where only the bug "A cycle that is closed by the last use" was found.
  - What comes from outside: a C program that calls `@Export` functions with values the program never gives, the routes of a controller, the rows of a repository, the arguments of GraphQL. Each condition is tested, or refused as not built.
- On 29 December at 01:45, on `63beba8c1` again:
  - `bughunt/tools/handoffs.py`: tasks that give back objects with a `close()`, and share others through shared classes, channels, maps and atomics, while some are cancelled, run out of time or fail. The last 25 programs, about 7,200 objects, in the four builds and with the leak check: each closed once, nothing left. The programs before them led to the cut `close()` above. 18 programs recorded and replayed, 6 times each: each replay the same.
  - A tree built by nested tasks, with weak links, changed through a copy, awaited twice and raced; the end of an object by the last use, a list and a shared field while its task is cancelled.
  - New seeds: 20 programs each of `effects.py`, `copies.py` and `fuzz.py`.
  - Shared objects in a cycle are never freed: 10.5 and 25.10 say that the error for them is not built yet.
- On 29 December at 02:40, on `63beba8c1` again:
  - A transaction, alone and with a `Nested` one inside, stopped by a `timeout` at 220 moments on a PostgreSQL whose messages come 3 ms late, `commit` and `release savepoint` included: all of its rows or none, nothing left open, and the connection went on.
  - `TaskScope`, `tryParMap`, `raceOk`, `race` and `async` stopped while they wait for their tasks: no task ran past the call.
  - 10 ways for an object to end while its fiber is stopped (a loop, a `match`, an assignment, a value without a name, a map): each `close()` finished. Four of these programs replayed the same from a recording.
  - New seeds: 12 programs of `transactions.py` with levels and timeouts on PostgreSQL, 12 of `handoffs.py`, 15 of `live.py`, 15 of `predicates.py`, 12 of `stops.py`.
- On 29 December at 03:39, on `63beba8c1` again:
  - The same transactions stopped at 220 moments on MariaDB 10.11: all of the rows or none, nothing left open.
  - Fields and elements with a condition whose change stops halfway, by a failure or a `timeout` (`inout`, a list, the `init` of a value): each kept a valid value.
  - `sql.routed` with every way for a `readOnly` method to call another; the bug found is above.
  - New seeds: 10 programs of `transactions.py` on PostgreSQL, 12 of `handoffs.py`, 12 of `objects.py`, 15 of `effects.py`, 12 of `parks.py`, 15 of `integers.py`.
- On 29 December at 04:45, on `63beba8c1` again:
  - `transactions.py` with `readOnly` methods (`READS=1`), with and without a replica (`ROUTED=1`), and with levels and timeouts: 36 programs on Dovy-DB, each as the model says, apart from the ways that lead to the two bugs above.
  - Limits of time inside one another, a `Nested` method that catches its own end, `@Retry` on a time limit: as 24.6 says.
  - What is known of a value across `use`, a lambda, `catchFailure` and `timeout`: no false proof.
  - New seeds: 12 programs of `floats.py`, 8 of `constants.py`, 10 of `replays.py`, 12 of `copies.py`, 10 of `edits.py`, 10 of `live.py`.
- On 29 December at 05:38, on `63beba8c1` again:
  - 16 ways for tasks to fail, to be stopped and to be left (11.3), each as the rules of the chapter say; context values with tasks, `parMap`, limits of time and failures; channels and `select` that are full, closed or stopped.
  - The library's other waits, stopped: a load of a cache, a rate limiter, a breaker, the stages of a concurrent sequence. Each goes on well after it.
  - New seeds: 10 programs of `handoffs.py`, 15 of `fuzz.py`, 12 of `predicates.py`, 10 of `parks.py`, 10 of `stops.py`, 6 of `rebuilds.py`.
- On 29 December at 06:42, on `63beba8c1` again:
  - `bughunt/tools/inside.py`: random types that hold a `Port`, or a list that is never empty (`FULL=1`), inside lists, maps, tuples, classes and values, and random ways to put any value there. 136 programs, about 3,690 statements accepted: no value out of its condition was ever read, in the four builds that ran, and in the 125 programs given to both compilers they refused the same statements.
  - 18 ways to give a lambda or a function that takes a `Port` where one that takes an `Int` is asked for: no wrong number got in; one missing error, above.
  - New seeds: 8 programs of `handoffs.py`, 12 of `effects.py`.
- On 29 December at 07:43, on `63beba8c1` again, no new bug:
  - `bughunt/tools/strings.py`: what is known of the size of a string after it is joined, cut, trimmed, put in capitals, replaced or built, with letters that take 1 to 4 bytes or change size in capitals. 100 programs of 6 functions, each called with 80 pairs of strings, against the same programs with the strings hidden from the compiler: the same output in the four builds.
  - Named facts (13.6, 32.7): 64 ways to give a fact to a value that has none, through copies, lists, maps, channels, tasks, lambdas, generic functions, `inout`, variants and traits. None was accepted, and what must be accepted was.
  - Types with a condition that come from another package; and conditions deep inside a class that is read from JSON, YAML, TOML, XML, CSV and binary data, whose every byte was changed.
  - New seeds: 35 programs of `inside.py`, 10 of `predicates.py`.
- On 29 December at 08:37, on `63beba8c1` again:
  - Loaded relations (24.6): 51 programs that read a relation after `load`, `copy`, `save`, `insert`, a query, another repository or a row made by hand. None that compiles read one that was not loaded; the bug found is in what `load` knows, above.
  - `bughunt/tools/consumes.py`: `@MustConsume` against the paths of random functions (10.14). 158 programs of 20 functions, about 1,160 of these refused: each error where the paths ask for it and none elsewhere, but for the loop above, and the same from both compilers.
  - The other checks made body by body (`@MustUse`, a `Result` not used, `check-then-act`, `known-condition`, `unresponsive-cancellation`, `@Live`): the same in a lambda as in a function.
  - New seeds: 8 programs of `handoffs.py`, 10 of `copies.py`.
- On 29 December at 09:55, on `41acd8e08`, with `main` at `6424a0956` (0.5.4):
  - The open bugs again with both compilers, and 29 of those fixed, with `dovy`: none came back.
  - `aa82483a3`, a value that other code changes while its method runs: 26 ways to change it meanwhile (a getter, `show`, `hash`, `compare`, an iterator, a `close()`, a trait, a lambda, a sort). Each index and condition is checked again.
  - `bfa357ad9`: 150 calls stopped at different times on a PostgreSQL behind a slow connection, 5 times: no transaction left open, none kept in part.
  - `e06d6c8ee`: a `@Hidden` field given a text of another type, in 45 inputs of JSON, YAML, TOML, XML and CSV: the bug above, and the key of a `@Hidden` map, which stands in the path (`$.m.KEY`).
  - The marks of chapter 34 on the functions, traits, classes and default values of another package: 32 programs.
  - Lists, maps and values that a `close()` changes while they let go of its object: 17 operations with 7 kinds of change; the bug found is above.
  - New seeds, on the new build: 15 of `handoffs.py`, 22 of `objects.py`, 30 of `fuzz.py`, 12 of `inside.py`, 25 of `consumes.py`, 10 of `live.py`, 10 of `predicates.py`, 10 of `effects.py`, 8 of `parks.py`, 10 of `replays.py`.

## Next

- `--compatibility`, rename and completion again, once their bugs are gone.
- The lock proof across fibers, once the open bug is gone.
- `transactions.py` with methods stopped from outside, which `bfa357ad9` makes possible.
- What else is new in 0.5.4: the end of `main` with tasks still running, and its recordings.
