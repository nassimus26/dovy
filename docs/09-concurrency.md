# Concurrency: fibers, threads and shared state

Dovy programs do many things at once with **fibers**: light tasks that cost a few kilobytes, so a program can run hundreds of thousands of them. Fibers run on a pool of operating-system threads, one per core by default, so concurrent code is also parallel code. Blocking calls (reading a file, waiting on a socket, sleeping) park only the fiber, never the thread. There is no `async` colouring of functions: any function can wait, and a library never comes in a blocking and a non-blocking version.

Dovy offers several concurrency models on top of fibers, and they mix freely in one program. This guide explains each of them, when to choose it, what the compiler checks, and how to test concurrent code. To see how this compares with Go, Java, Kotlin, Rust, Python, C# and JavaScript, read [How Dovy tasks compare with other languages](#how-dovy-tasks-compare-with-other-languages). Two companion guides go further: [Producers and consumers](21-producer-consumer.md) (queues, backpressure, worker pools, Java's `BlockingQueue` in Dovy) and [Thread-safe collections](22-thread-safe-collections.md) (the `sync` package). The [concurrency](../tutorials/11-concurrency.md) and [multithreading](../tutorials/12-multithreading.md) tutorials introduce the ideas step by step. Every program on this page is part of the compiler's test suite and prints what is shown under it.

## Choosing a model

| You want to | Model | Section |
|---|---|---|
| Do a few independent things at once and combine the results | `async` and `await` | [Tasks](#tasks-async-and-await) |
| Run long-lived background work with an owner that stops it | `TaskScope` | [Structured concurrency](#structured-concurrency-and-task-scopes) |
| Give up after a time, or take the fastest of several | `timeout`, `race` | [Cancellation](#cancellation-timeouts-and-races) |
| Use every core on a list of items | `parMap`, `parMap(limit = n)` | [Parallel work](#parallel-work-on-every-core) |
| Share mutable state between fibers | `shared class` | [Shared classes](#shared-state-shared-classes) |
| Pass items from producers to consumers | `Channel`, `select` | [Channels](#channels-and-select), [Producers and consumers](21-producer-consumer.md) |
| Keep state owned by one fiber and talk to it by messages | An actor: a fiber with a mailbox channel | [Actors](#actors-a-fiber-that-owns-its-state) |
| Let many fibers change one map, queue or counter | The `sync` collections and atomics | [Thread-safe collections](22-thread-safe-collections.md) |
| Carry a request id or a deadline to everything a request starts | `ContextKey` | [Context values](#context-values) |
| Process a stream in stages, some concurrent | `Seq` with `buffer`, `mapConcurrent`, `batch` | [Streams](#streams) |
| Spread work over machines | Remote tasks, remote objects, sharding | [Across machines](#across-machines) |

A good default: plain sequential code, `async` where two waits can overlap, `parMap` for data-parallel work, channels between stages, and a `shared class` for the little state that really is shared.

## Fibers and threads

A fiber is what runs your code. `main` runs on one; `async`, `spawn` and `parMap` start more.

- **Starting a fiber** costs about a microsecond and a stack of 8 MB of reserved address space (256 KB on Windows), of which only the pages it touches use memory: about 8 KB for a fiber that waits, so a million of them fit in a few gigabytes.
- **Carriers.** The runtime runs fibers on a pool of OS threads, one per core. `DOVY_THREADS=n` sets another number; `DOVY_THREADS=1` makes a program single-threaded without changing its code, which is handy to tell a concurrency bug from a logic bug.
- **Parking.** A fiber that waits (for a timer, a socket, a channel, a lock or a task) parks: its carrier picks up another fiber at once. A blocking system call the runtime knows (files, the console) runs on an I/O thread while the fiber parks.
- **Work stealing.** An idle carrier takes work from a busy one, so CPU-bound fibers spread over every core.
- **No function colouring.** A function's type never says whether it waits. A library function that reads a socket is called like any other.

Platform threads (`Thread.start`) are specified for the rare code that must own an OS thread, such as an audio loop; they are not compiled yet, and fibers cover everything else.

## Tasks: async and await

`async { }` starts a fiber and gives a `Task<T>`; `await` waits for its result. A task belongs to the block that started it, and the block waits for its tasks before it ends: no task outlives its scope by accident (structured concurrency).

```kotlin dovy
fun slowSquare(x: Int, delay: Duration): Int {
    sleep(delay)
    return x * x
}

fun main() {
    let a = async { slowSquare(3, 30ms) }
    let b = async { slowSquare(4, 10ms) }
    print("started")
    print(await a + await b)
    print("both squares ready")

    let name = "fiber"
    let greeting = async { "hello, " + name }
    print(await greeting)

    // Not awaited: the block still waits for it.
    async {
        sleep(50ms)
        print("background done")
    }
    print("end of main")
}
```

```text
started
25
both squares ready
hello, fiber
end of main
background done
```

Rules the compiler checks:

- An `async` block may capture only **shareable** values: numbers, strings, values, immutable collections of them, and `shared class` instances. A plain `class` instance belongs to the fiber that made it. This is how a data race becomes a compile error.
- A `Task` cannot be stored in a field, returned, or captured by another task, so it cannot outlive its block. A local `List<Task<T>>` is fine, as the examples below show.
- A failure inside a task reaches whoever awaits it, as if the call had failed there, and cancels the other tasks of the same call. A task that fails and is never awaited fails its block, so failures are never lost ([every way a task can end](#every-way-a-task-can-end)).

## Every way a task can end

Structured concurrency is only as good as its edge cases. Java's `StructuredTaskScope`, Python's `TaskGroup` and Dart's `Future.wait` each answer them differently; Dovy answers every one in the language, with no scope object to forget ([spec 11.3](../spec/11-concurrency.md#113-structured-concurrency)). Each example below is compiled and run by the documentation's tests.

### `await` in a loop, and running iterations at once

`await` inside a loop waits for each task before the next turn starts, exactly as a plain call does, and the code after the loop runs once every turn has finished. To run the turns at once, start every task first and await them afterwards:

```kotlin dovy
fun fetch(page: Int, ms: Int): String {
    sleep(ms * 1ms)
    print("  page $page arrived")
    return "page $page"
}

fun main() {
    // `await` in a loop: one at a time, and the line after waits for all.
    print("sequential")
    for i in 1..3 {
        let page = await async { fetch(i, 40 - 10 * i) }
        print("  got $page")
    }
    print("after the loop")

    // Start them all first, then await: they run at once, so the
    // quickest arrives first, and the results still come in order.
    print("concurrent")
    var tasks: List<Task<String>> = []
    for i in 1..3 {
        tasks.add(async { fetch(i, 40 - 10 * i) })
    }
    for t in tasks {
        print("  got ${await t}")
    }
}
```

```text
sequential
  page 1 arrived
  got page 1
  page 2 arrived
  got page 2
  page 3 arrived
  got page 3
after the loop
concurrent
  page 3 arrived
  page 2 arrived
  page 1 arrived
  got page 1
  got page 2
  got page 3
```

A task written as a statement of a loop's body, and not kept, is awaited at the end of that turn, so such a loop is sequential too; the compiler warns of it.

### Limits and backpressure

`parMap(limit = n)` runs at most `n` elements at once and keeps the results in order. Code that spawns one task per item uses a `TaskScope(limit = n)`: `spawn` parks until a task ends, so a fast producer is held back instead of piling up work.

```kotlin dovy
shared class Gauge {
    var now = 0
    var most = 0
    pub fun enter() {
        now += 1
        if now > most {
            most = now
        }
    }
    pub fun leave() {
        now -= 1
    }
    pub get highest: Int = most
}

fun main() {
    // parMap: one task per element, results in order, at most 3 at a time.
    let gauge = Gauge()
    let sizes = [1, 2, 3, 4, 5, 6, 7, 8].parMap(limit = 3) {
        gauge.enter()
        sleep(10ms)
        gauge.leave()
        it * 100
    }
    print("$sizes, at most ${gauge.highest} at once")

    // A producer that spawns per item is held back by the scope's limit.
    let busy = Gauge()
    let scope = TaskScope(limit = 2)
    for job in 1..6 {
        scope.spawn {
            busy.enter()
            sleep(10ms)
            busy.leave()
        }
    }
    scope.join()
    print("6 jobs, at most ${busy.highest} at once")
}
```

```text
[100, 200, 300, 400, 500, 600, 700, 800], at most 3 at once
6 jobs, at most 2 at once
```

### Leaving a block early, and cancelling one task

Every way out of a block that is not a failure (its end, `return`, `break`, `continue`, `?`) waits for the tasks it started, so a jump never leaves work running and never drops a failure. To stop a task early, cancel it: it fails with `cancelled` at its next wait, running its cleanups.

```kotlin dovy
fun work(label: String, ms: Int): String {
    sleep(ms * 1ms)
    print("$label finished")
    return label
}

fun firstOnly(stop: Bool): String {
    let audit = async { work("audit log", 30) }
    if stop {
        return "stopped early"      // still waits for `audit`
    }
    return "went on"
}

fun withCancel(): String {
    let slow = async { work("slow report", 500) }
    let quick = async { work("quick check", 10) }
    slow.cancel()                   // stop it now; its cleanups run
    return await quick
}

fun main() {
    print(firstOnly(true))
    print(withCancel())
}
```

```text
audit log finished
stopped early
quick check finished
quick check
```

### The first failure cancels the others

A failure is a bug. The first one among the tasks a call started cancels the others at once, and the call fails with it at its next wait. Awaiting a task that was cancelled because of a sibling gives that sibling's failure, the real cause, not `cancelled`. A second failure that happens before its cancellation arrives is attached to the first one's trace, never lost.

```kotlin dovy
fun fetchUser(): String {
    sleep(200ms)
    print("not printed: cancelled")
    return "ada"
}

fun fetchOrders(): Int {
    sleep(10ms)
    fail("orders service returned garbage")
}

fun dashboard(): String {
    let user = async { fetchUser() }
    let orders = async { fetchOrders() }
    // `orders` fails at 10 ms: `user` is cancelled at once, and awaiting
    // it gives the real cause, not "cancelled".
    return "${await user}: ${await orders} orders"
}

fun twoBugs(): Int {
    let a = async { fail("first bug") }
    let b = async { fail("second bug") }
    return 0
}

fun main() {
    match catchFailure({ dashboard() }) {
        Ok(text) -> print(text)
        Err(f) -> print("dashboard failed: ${f.message}")
    }
    // Two failures at once: one is raised, the other attached to it.
    match catchFailure({ twoBugs() }) {
        Ok(_) -> print("no failure")
        Err(f) -> print("also attached: ${f.trace.contains("also failed in a sibling task:")}")
    }
}
```

```text
dashboard failed: orders service returned garbage
also attached: true
```

### Expected errors are values

A task that returns a `Result` succeeded, whatever the `Result` holds: an `Err` cancels nothing, and `?` after `await` passes it on. `tryParMap` is the loop that stops the others on the first `Err` ([Errors from work run at once](../spec/11-concurrency.md#errors-from-work-run-at-once)).

```kotlin dovy
fun parse(text: String): Result<Int, String> {
    if text.byteCount > 3 {
        return Err("too long: $text")
    }
    return Ok(text.byteCount)
}

fun total(first: String, second: String): Result<Int, String> {
    let a = async { parse(first) }
    let b = async { parse(second) }
    // An `Err` is a value: it cancels nothing, and `?` returns it.
    return Ok((await a)? + (await b)?)
}

fun main() {
    print(total("ab", "abc"))
    print(total("abcdef", "abc"))
}
```

```text
Ok(5)
Err(too long: abcdef)
```

### Timeouts, cleanup, and catch boundaries

`timeout` cancels its block and every task in it, down the tree, and their `use` cleanups run to the end. A failure handled inside `catchFailure` stays there: it cancels the tasks started inside, and nothing outside.

```kotlin dovy
class Connection(name: String) : Closeable {
    pub fun close() {
        print("$name closed")
    }
}

fun query(name: String, ms: Int): String {
    use c = Connection(name)
    sleep(ms * 1ms)
    return "$name answered"
}

fun main() {
    // The timeout cancels the block and every task in it; their cleanups run.
    let r = timeout(30ms) {
        let a = async { query("primary", 500) }
        let b = async { query("replica", 500) }
        "${await a} / ${await b}"
    }
    print(r ?? "timed out")

    // A failure handled inside catchFailure cancels nothing outside it.
    let outside = async { query("outside", 50) }
    let caught = catchFailure({
        let inside = async { fail("inside only") }
        sleep(100ms)
    })
    match caught {
        Ok(_) -> print("nothing failed")
        Err(f) -> print("caught: ${f.message}")
    }
    print(await outside)
}
```

```text
replica closed
primary closed
timed out
caught: inside only
outside closed
outside answered
```

| Case | Java 28 | Python 3.15 | Dart 3 | Dovy |
|---|---|---|---|---|
| Forgetting to await | Error at `close()` | Waits | Runs on, unowned | Awaited at the block's end |
| Several failures | Which one is unspecified | `ExceptionGroup` | First only | First, others attached |
| Awaiting a cancelled sibling | `UNAVAILABLE` state | `CancelledError` | Not cancellable | The real cause |
| A child outliving its owner | Run-time exception | Prevented by `async with` | Allowed | Compile error |
| Bounded parallelism | `Semaphore` by hand | `Semaphore` by hand | Pool by hand | `parMap(limit)`, `TaskScope(limit)` |

## Structured concurrency and task scopes

Some work has no natural block to wait for it: a background flusher, a timer, a connection handler. A `TaskScope` owns such tasks. `spawn` starts one, `after` and `every` start delayed and periodic ones, `join` waits for all of them, and `close` cancels them and waits until they have stopped. A failing task in a scope is counted and reported on the standard error, and does not stop the others.

```kotlin dovy
shared class Log {
    var lines: List<String> = []

    pub fun add(line: String) {
        lines.add(line)
    }

    pub fun sorted(): List<String> = lines.sorted()
}

lazy let requestId = ContextKey<String>()

fun handle(log: Log, n: Int) {
    sleep(5ms)
    log.add("${requestId.get() ?? "?"} handled $n")
}

fun ask(name: String, delay: Duration): String {
    sleep(delay)
    return name
}

fun main() {
    let log = Log()
    let scope = TaskScope()
    for n in 1..3 {
        requestId.with("req-$n") {
            scope.spawn { handle(log, n) }
        }
    }
    scope.spawn { require(false, "disk full") }
    scope.join()
    print("active ${scope.active}, failed ${scope.failed}: ${scope.lastFailure}")
    for line in log.sorted() {
        print(line)
    }

    let ticks = Log()
    let timers = TaskScope()
    timers.every(10ms) { ticks.add("tick") }
    timers.after(5ms) { ticks.add("once") }
    sleep(200ms)
    timers.close()
    print("ticks >= 3: ${ticks.sorted().filter { it == "tick" }.count >= 3}, once: ${ticks.sorted().contains("once")}")

    let fastest = race({ ask("replica a", 30ms) }, { ask("replica b", 5ms) })
    print("fastest $fastest")
}
```

```text
active 0, failed 1: disk full
req-1 handled 1
req-2 handled 2
req-3 handled 3
ticks >= 3: true, once: true
fastest replica b
a task of a scope failed: disk full
```

The failure of the `disk full` task is printed on the standard error, which is why it comes last here. The three handlers each saw their own request id ([context values](#context-values)), even though they ran at the same time.

| `TaskScope` | Does |
|---|---|
| `spawn { }` | Starts a task owned by the scope; the context values around the call go with it |
| `after(d) { }`, `every(d) { }` | Runs once after `d`, or every `d` until the scope closes |
| `TaskScope(limit = n)` | At most `n` tasks at once: `spawn` parks until one ends |
| `join()` | Waits for every task started so far, cancelling none |
| `close()` | Cancels every task and waits for them; nothing can start in the scope afterwards |
| `active`, `failed`, `lastFailure` | How many run, how many failed, and the last failure's message |
| `within { }` | Runs a block with this scope as `TaskScope.current` |
| `TaskScope.root`, `TaskScope.current` | The program's scope, closed when `main` returns; the innermost `within` scope |

A service object that starts background work takes its scope as a constructor parameter, so whoever creates it decides when that work stops.

## Cancellation, timeouts and races

Cancellation is cooperative and automatic. A cancelled fiber stops at its next cancellation point: a `sleep`, an `await`, a channel operation, a `select`, a `waitUntil`, or `checkCancelled()` in a long computation. It unwinds like a failure, so `use` blocks close their resources. Cancelling a scope cancels its tasks, and theirs, down the tree, and waits for them.

A loop that meets none of these points cannot be cancelled. The compiler warns about one inside a `timeout`, a task or a test (`unresponsive-cancellation`), and `checkCancelled()` in the loop is the fix.

`timeout(limit) { }` runs a block and gives `null` if the time ran out:

```kotlin dovy
fun slow(label: String, steps: Int): String {
    for i in 1..steps {
        sleep(10ms)
    }
    return "$label finished"
}

fun main() {
    print(timeout(200ms) { slow("quick", 2) } ?? "quick timed out")
    print(timeout(30ms) { slow("long", 50) } ?? "long timed out")
    let r = timeout(20ms) {
        let t = async { slow("child", 100) }
        await t
    }
    print(r ?? "child cancelled")
}
```

```text
quick finished
long timed out
child cancelled
```

`race(a, b)` and `raceAll(list)` run their bodies at once and give the first result; the others are cancelled. A body that fails does not win, and the race fails only if every body fails. It is how to ask two replicas and take the faster answer, as in the scope example above.

Waiting for an object's lock is not a cancellation point: the wait is short, and the lock is always released by the method that holds it.

## Parallel work on every core

`parMap` maps a list on fibers and keeps the order of the results. Without a limit it starts one fiber per element; `parMap(limit = n)` runs at most `n` at once, which is a worker pool in one line.

```kotlin dovy
fun countPrimes(from: Int, to: Int): Int {
    var n = 0
    for k in from..<to {
        var prime = k > 1
        var d = 2
        while d * d <= k and prime {
            if k % d == 0 {
                prime = false
            }
            d += 1
        }
        if prime {
            n += 1
        }
    }
    return n
}

fun main() {
    let chunks = [0, 1, 2, 3, 4, 5, 6, 7]
    let counts = chunks.parMap { countPrimes(it * 10000, (it + 1) * 10000) }
    print(counts)
    print(counts.fold(0) { a, b -> a + b })
}
```

```text
[1229, 1033, 983, 958, 930, 924, 878, 902]
7837
```

The lambda given to `parMap` is a `shared` function: the compiler checks that it captures only what can safely cross threads, and no `var`. To accumulate across elements, return values and combine them afterwards (as `fold` does above), or use a `Counter` or a `shared class`.

CPU-bound work scales with cores: measure it in a release build (`dovy build --release`), and compare with `DOVY_THREADS=1`. I/O-bound work scales with the number of fibers, which is why `parMap(limit = n)` is the usual way to call a remote service with at most `n` requests in flight.

In a web page all fibers share one thread. The `workers` package runs a block on another one, so a long computation does not freeze the page:

```kotlin dovy
import workers

fun sumTo(n: Int): Int {
    var total = 0
    for k in 1..n {
        total += k
    }
    return total
}

fun main() {
    use pool = workers.Workers(4)
    print(pool.run { sumTo(1_000_000) })
    print(pool.parMap([10, 100, 1000]) { sumTo(it) })
}
```

```text
Ok(500000500000)
Ok([55, 5050, 500500])
```

The block works on copies of what it captures, so nothing is shared. A `timeout` around the call stops the computation. The same program runs on a computer too.

## Shared state: shared classes

A `shared class` is the one kind of mutable object that several fibers may use at once. It is a monitor: each method that reads or writes a `var` field holds the object's lock for the call, so its fields are never seen half-changed. Its fields must be shareable themselves.

```kotlin dovy
shared class Tally {
    var count = 0
    var longest = ""

    pub fun add(word: String) {
        count += 1
        if word.byteCount > longest.byteCount {
            longest = word
        }
    }

    pub get total: Int = count
    pub get best: String = longest
}

fun main() {
    let words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"]
    let tally = Tally()
    let out = Channel<String>(capacity = 16)
    var tasks = List<Task<Int>>()
    for t in 0..7 {
        tasks.add(async {
            var mine = 0
            for i in 0..1999 {
                let w = words[(i + t) % words.count]
                let copy = w + "!"
                tally.add(copy)
                mine += copy.byteCount
            }
            out.send("task done")
            mine
        })
    }
    var sum = 0
    for t in tasks {
        sum += await t
    }
    out.close()
    var done = 0
    for _ in out {
        done += 1
    }
    print(done)
    print(sum)
    print(tally.total)
    print(tally.best)
}
```

```text
8
95998
16000
epsilon!
```

How the lock behaves:

- **Each call is atomic, two calls are not.** In `if account.balance >= n { account.withdraw(n) }`, another fiber can withdraw between the test and the action. The compiler warns (`check-then-act`): write one method that tests and acts, such as `withdrawIfCovered(n): Bool`, or hold the lock over both with `locked(account, account) { ... }`.
- **Immutable fields need no lock.** A method that reads no `var` field takes none, and a `shared class` with no `var` field has no lock at all: the cheapest way to share read-only data.
- **The lock belongs to the fiber.** It is re-entrant for the fiber that holds it, a fiber waiting for it parks (it does not hold a thread), and a failure inside a method releases it.
- **Fields outside methods.** Reading or writing a `var` field from outside holds the lock for that one access, and `counter.n += 1` holds it for the whole read-modify-write.
- **Each call is atomic, a sequence of calls is not.** `if c.value < 10 { c.increment() }` can exceed 10 when two fibers run it. Write one method that checks and acts.

### What the compiler proves about locks

Monitors have two classic failures: waiting for something slow while holding the lock, which stalls every other caller, and taking two locks in opposite orders, which deadlocks. Dovy compiles the whole program, so it rejects both at compile time.

**No parking under a lock.** A method that holds its object's lock may not call anything that can park: I/O, `sleep`, `await`, a channel, a remote call. The compiler follows the calls, through closures and traits:

```kotlin dovy preview
shared class Cache {
    var entries: Map<String, String> = [:]

    pub fun get(key: String): String {
        let hit = entries[key]
        if hit != null {
            return hit
        }
        sleep(10ms)                 // stands for a slow fetch
        entries[key] = "v"
        return "v"
    }
}
```

```text
error: `Cache.get` holds the lock of `Cache` and `sleep` may park
 --> cache.dovy:9:9
  |
9 |         sleep(10ms)
  |         ^^^^^^^^^^^
  |
help: do the slow work outside the lock and call a short locked method to store the result; or mark the method `@ParksLocked` if waiting under the lock is intended
```

The fix is to do the slow work outside the lock and keep the locked part short. A shared class whose methods read no `var` of their own takes no lock, so it can wait freely and call a small locked object to store the result:

```kotlin dovy
// The slow work runs outside any lock; only the short reads and writes lock.
shared class Entries {
    var map: Map<String, String> = [:]

    pub fun find(key: String): String? = map[key]

    pub fun store(key: String, value: String) {
        map[key] = value
    }
}

shared class Cache {
    let entries = Entries()

    // Reads no `var` of Cache, so it takes no lock of its own.
    @Suppress("check-then-act")
    pub fun get(key: String): String {
        let hit = entries.find(key)
        if hit != null {
            return hit
        }
        let page = fetch(key)
        entries.store(key, page)
        return page
    }
}

fun fetch(key: String): String {
    sleep(10ms)
    return "page for $key"
}

fun main() {
    let cache = Cache()
    let pages = ["/a", "/b", "/a", "/a"].parMap { cache.get(it) }
    print(pages)
    print(cache.get("/b"))
}
```

```text
[page for /a, page for /b, page for /a, page for /a]
page for /b
```

Two fibers that ask for the same missing page can both fetch it, and the second one stores it again. Here that costs some time and changes no result, so `@Suppress("check-then-act")` says it is intended. Without it the compiler warns, because the page is looked up in one call and stored in another.

A method that must wait under its lock, for a reason the author has weighed, is marked `@ParksLocked`.

The same inference answers for any function. Mark one `@NoSuspend` and the compiler proves it never parks, through every call it makes; otherwise the error names the path:

```text
error: `bad` is `@NoSuspend`, but may park: bad → middle → slow → `sleep`
```

`dovy check --effects NAME` prints what the functions called `NAME` may do, each effect with the call that brings it: whether it parks, the lock it holds, and the locks of other classes it may take. Without a name, it prints a line for each function of your project that has such a mark or takes a function.

A function you store or take as a parameter can be held to the same promise: write the mark before its type. Every lambda or function given there is then checked, and the code that calls it can be marked too:

```kotlin dovy
class Player(let mix: @NoSuspend (f32) -> f32) {
    @NoSuspend
    pub fun next(x: f32): f32 = self.mix(x)
}

fun main() {
    let p = Player({ it * 0.5 })
    print(p.next(4.0))
}
```

Given a lambda that waits, the error is at the lambda:

```text
error: this function is given as `@NoSuspend (f32) -> f32`, but may park: `sleep`
```

You need no mark for a function that only calls what it is given, like `map` or your own `twice`: the compiler looks at the lambda of each call. On a trait's method, the mark binds every type that implements it.

`@NoAlloc` and `@NoFail` make the same promise for memory and failure: the function never allocates on Dovy's heap, or never fails, through every call it makes. They are for interrupt handlers, audio callbacks and real-time loops. The compiler proves them on the lowered program, so what it proved away does not count (a loop's counter, an index it proved in range), and the error names the path and the line. A lambda you pass to a function counts for what it does, and one that captures a variable allocates:

```text
error: `describe` is `@NoAlloc`, but may allocate: describe → label → a new string (main.dovy:22)
error: `mix` is `@NoFail`, but may fail: mix → an integer overflow (main.dovy:32)
```

Arithmetic that may overflow is a failure; `wrappingAdd`, `wrappingMul` and the like are not. Both marks can stand before a function type and on a trait's method, as `@NoSuspend` can: `f: @NoAlloc (f32) -> f32`. `dovy check --effects NAME` says what a function may do, and through which call.

**Calls you do not write count too.** Putting an object in a string calls its `show()`, the first read of a `lazy let` runs what computes it, and letting go of the last reference to an object runs its `close()`. If one of them may wait, it is refused under a lock, and in a `@NoSuspend` function, as a call you write is:

```text
error: `Pool.keep` holds the lock of `Pool` and `Line.close`, which letting go of an object runs, may park (Line.close → `sleep`)
```

The fix is to hand the old object back, so that the caller lets go of it after the lock is freed:

```kotlin dovy
shared class Pool {
    var last: Line? = null

    pub fun swap(line: Line): Line? {
        let old = last
        last = line
        return old
    }
}
```

**No lock-order cycles.** While one object's lock is held, calling a method that takes another object's lock adds an edge between their classes. A cycle in that graph is a compile error, with both call paths:

```text
error: lock-order cycle: `Account` → `Ledger` → `Account`
  --> ledger.dovy:30:9
   |
30 |         l.audit()
   |         ^^^^^^^^^
   |
help: Account.apply holds Account and calls Ledger.audit
Ledger.post holds Ledger and calls Account.apply
take the locks in one order everywhere, or together with `locked(a, b) { ... }`
```

Two objects of the **same** class are a cycle with themselves (`a.transferTo(b)` takes `a`, then `b`, while another fiber takes `b`, then `a`). `locked(a, b) { }` takes both locks together, in a fixed order by identity, so no two fibers can take them in opposite orders:

```kotlin dovy
shared class Account(var balance: Int) {
    pub get amount: Int = balance

    pub fun deposit(n: Int) {
        balance += n
    }

    pub fun withdraw(n: Int) {
        require(balance >= n, "not enough money")
        balance -= n
    }
}

// Both locks, taken in one fixed order: two opposite transfers never deadlock.
fun transfer(from: Account, to: Account, n: Int) {
    locked(from, to) {
        from.withdraw(n)
        to.deposit(n)
    }
}

fun main() {
    let a = Account(1000)
    let b = Account(1000)
    let t1 = async {
        for i in 0..<500 {
            transfer(a, b, 1)
        }
    }
    let t2 = async {
        for i in 0..<500 {
            transfer(b, a, 2)
        }
    }
    await t1
    await t2
    print("${a.amount} ${b.amount} ${a.amount + b.amount}")
    let r = catchFailure { transfer(a, b, 1_000_000) }
    match r {
        Ok(_) -> print("transferred")
        Err(f) -> print("failed: ${f.message}")
    }
}
```

```text
1500 500 2000
failed: not enough money
```

### Waiting for a condition

Inside a `shared class`, `waitUntil { condition }` releases the lock, parks, and returns with the lock held once the condition is true. The runtime re-checks waiting conditions whenever a method of the object returns, so there is no `notify` to forget and no lost wake-up. Fibers waiting at the same `waitUntil`, on a condition that reads only the object's fields, are woken one at a time, so a queue with many thousands of waiting consumers costs one wake-up for an item. A bounded blocking queue is a few lines; [Producers and consumers](21-producer-consumer.md#the-blocking-queue-written-by-hand) has the complete program.

```kotlin dovy preview
shared class Gate {
    var open = false

    pub fun pass() {
        waitUntil { open }      // parks until another fiber opens the gate
    }

    pub fun openUp() {
        open = true
    }
}
```

What remains possible at run time is waiting on your own logic: a channel nobody sends on, a task that awaits its own awaiter. When every fiber of the program waits, Dovy stops it with `failure: deadlock: every fiber is waiting, and nothing can wake one` and exit status 70, rather than hanging.

## Channels and select

A `Channel<T>` carries values between fibers. With a capacity it buffers and makes producers wait when full (backpressure); without one, a send waits until a receiver takes the value (a rendezvous). `close()` ends it, and `receive()` then gives `null` once the remaining items are taken.

```kotlin dovy
shared class Counter {
    var count = 0

    pub fun increment() {
        count += 1
    }

    pub get value: Int = count
}

fun main() {
    let hits = Counter()
    let jobs = Channel<Int>(capacity = 2)
    let results = Channel<String>(capacity = 10)
    let producer = async {
        for i in 1..5 {
            jobs.send(i)
        }
        jobs.close()
    }
    let worker = async {
        while true {
            let job = jobs.receive() ?? break
            hits.increment()
            results.send("job $job done")
        }
        results.close()
    }
    while true {
        let r = results.receive() ?? break
        print(r)
    }
    print(hits.value)

    let rendezvous = Channel<String>()
    let pinger = async {
        rendezvous.send("ping")
        "ping was received"
    }
    sleep(5ms)
    print(rendezvous.receive() ?? "none")
    print(await pinger)

    // The receiver parks first; the unbuffered send wakes it, then waits
    // for it to take the item.
    let gate = Channel<Int>()
    let taker = async { gate.receive() }
    sleep(5ms)
    gate.send(7)
    print("taken ${(await taker) ?? 0}")
}
```

```text
job 1 done
job 2 done
job 3 done
job 4 done
job 5 done
5
ping
ping was received
taken 7
```

A channel can also be read with `for item in channel { }`, which stops when the channel is closed and drained. `select` waits on several channels at once and takes the first arm that is ready (the first written, when several are, so the order is a priority). An `after` arm gives up after a time, and without `after`, a `select` whose channels are all closed gives `null`:

```kotlin dovy
fun main() {
    let words = Channel<String>(capacity = 10)
    let numbers = Channel<Int>(capacity = 10)
    let producer = async {
        words.send("one")
        numbers.send(2)
        words.send("three")
        words.close()
        numbers.close()
    }
    await producer

    var seen = 0
    while true {
        let got = select {
            w from words -> "word $w"
            n from numbers -> "number $n"
        } ?? break
        seen += 1
        if got == "number 2" {
            print(got)
        }
    }
    print("seen $seen")

    let quiet = Channel<Int>(capacity = 1)
    select {
        v from quiet -> print("got $v")
        after 20ms -> print("idle")
    }

    let late = Channel<Int>(capacity = 1)
    let sender = async {
        sleep(10ms)
        late.send(7)
    }
    let r = select {
        v from late -> v * 6
        after 5s -> 0
    }
    print("late $r")
    await sender
}
```

```text
number 2
seen 3
idle
late 42
```

Queues, worker pools, backpressure, the Java mapping and the pitfalls of channels have their own guide: [Producers and consumers](21-producer-consumer.md).

## Actors: a fiber that owns its state

An actor is a fiber that owns some state and changes it only in answer to messages. Nothing else can reach the state, so it needs no lock, and the messages are handled one at a time, in order. In Dovy an actor is a function looping over a mailbox channel, and its messages are an `enum`; a message that needs an answer carries a reply channel of capacity 1.

```kotlin dovy
enum Command {
    Deposit(amount: Int)
    Withdraw(amount: Int, reply: Channel<Bool>)
    Balance(reply: Channel<Int>)
}

// The actor: one fiber owns `balance`; others talk to it through its mailbox.
fun account(mailbox: Channel<Command>): Int {
    var balance = 0
    for cmd in mailbox {
        match cmd {
            Deposit(amount) -> {
                balance += amount
            }
            Withdraw(amount, reply) -> {
                let ok = balance >= amount
                if ok {
                    balance -= amount
                }
                reply.send(ok)
            }
            Balance(reply) -> reply.send(balance)
        }
    }
    return balance
}

fun main() {
    let mailbox = Channel<Command>(capacity = 64)
    let actor = async { account(mailbox) }
    let clients = [1, 2, 3, 4].parMap { c ->
        for i in 0..<25 {
            mailbox.send(Deposit(c))
        }
        let reply = Channel<Bool>(capacity = 1)
        mailbox.send(Withdraw(c * 10, reply))
        reply.receive() ?? false
    }
    let refused = Channel<Bool>(capacity = 1)
    mailbox.send(Withdraw(1000, refused))
    print("big withdrawal ${refused.receive() ?? false}")
    let ask = Channel<Int>(capacity = 1)
    mailbox.send(Balance(ask))
    print("withdrawals $clients balance ${ask.receive() ?? -1}")
    mailbox.close()
    print("final ${await actor}")
}
```

```text
big withdrawal false
withdrawals [true, true, true, true] balance 150
final 150
```

Choose an actor over a `shared class` when the state is changed by long sequences of steps that should not hold a lock, when the order of requests matters, or when the actor should do I/O between messages (a connection, a file it owns). Choose a `shared class` when callers need an answer at once and the operations are short: a method call is cheaper than two channel hops. Closing the mailbox stops the actor once it has handled what is queued.

## Context values

A `ContextKey<T>` carries a value to everything a block calls and to every task it starts, without passing it as a parameter: a request id, a user, a locale, a deadline. `key.with(value) { }` sets it for the block, and `key.get()` reads it (`null` outside any `with`). The scope example above gives each handler its own request id this way. A key is declared once, usually as a top-level `lazy let`.

What a task receives must be safe to share: a value or a `shared class`. A plain object bound with `with` stays with the fiber that bound it, and a task started in the block reads `null` for that key, so two fibers never hold one plain object. Bind a `shared class` when tasks have to update it together.

Several keys are bound for one block with `with`, a `DefaultKey` always has a value, and `require()` fails naming the key when nothing bound it. A function marked `@Requires(key)` is called only where the key is bound: the compiler refuses any other call, so forgetting the tenant is an error before the program runs.

```kotlin dovy
lazy let tenant = ContextKey<String>()
lazy let locale = DefaultKey("en")

@Requires(tenant)
fun invoices(): String = "invoices of ${tenant.require()} in ${locale.get()}"

fun main() {
    with(tenant.to("ana"), locale.to("fr")) {
        print(invoices())
        print(await async { invoices() })       // a task sees them too
        locale.with("de") { print(invoices()) } // hidden for an inner block
        clearingContext {
            print("${tenant.isBound()} ${locale.get()}")
        }
    }
    tenant.with("bob") { print(invoices()) }
}
```

```text
invoices of ana in fr
invoices of ana in fr
invoices of ana in de
false en
invoices of bob in en
```

`invoices()` written outside these blocks does not compile: the error says to call it inside `tenant.with(value) { ... }` or to mark the calling function `@Requires(tenant)`. A function of yours that binds a key around the block it is given is marked `@Binds(key)`, so its callers may call `invoices` in their block. A call through a function value is checked as it runs.

`clearingContext { }` is for work that must not inherit what the request had, and `testContext(...) { }` is `with` for tests. Two keys come with the standard library: `sql.openTransaction`, the database whose transaction is open around you, and `security.signedIn`, for a function that needs a caller who has signed in.

A read takes no lock. In a hot loop that runs on every core, read the key once into a local: the cores share the count of references to its value.

Context values are also how a request id travels with remote calls in a cluster.

## Streams

A `Seq<T>` is a pull stream: lines of a file, chunks of a socket, rows of a query, or values you produce. Its stages (`map`, `filter`, `batch`, `buffer`, `mapConcurrent`, `mapUnordered`, `merge`, `timeout`) are fused into one loop, and the concurrent ones run on fibers. Each stage is pulled by the next, so backpressure runs through the whole chain. [Producers and consumers](21-producer-consumer.md#pipelines-with-streams) has a complete pipeline.

`Broadcast` sends each value to every subscriber, and `Signal` holds a value whose changes can be read as a sequence.

## Resilience

The `resilience` package wraps calls to things that fail or slow down: `retry` with backoff, `withTimeout`, a circuit `Breaker`, a rate limiter, and a bulkhead that caps how many calls run at once. They are built on the same fibers and cancellation, so a timeout really stops the call it wraps. See [Application services](11-application-services.md).

## Testing concurrent code

- **Print totals, not interleavings.** A test that prints the order in which fibers ran is flaky by construction. Print sums, counts and sorted results, as every example on this page does.
- **Make the schedule reproducible.** `deterministic(seed) { }` runs a block and every task it starts on one simulated carrier with a virtual clock: fibers run in a fixed order, and the clock jumps to the next timer whenever no fiber can run, so `sleep(1h)` takes no real time. With `explore = true`, the seed picks which ready fiber runs next, so different seeds try different interleavings and one seed replays one exactly.
- **Search for races.** `dovy test --race` runs each test under many seeds; a failure prints the seed, and `dovy test --schedule <seed>` replays it.
- **Detect leaks of work.** A scope's `active` count and `failed` count make good assertions at the end of a test.

```kotlin dovy
shared class Order {
    var events: List<String> = []

    pub fun add(e: String) {
        events.add(e)
    }

    pub get all: List<String> = events
}

fun run(seed: Int): List<String> = deterministic(seed) {
    let log = Order()
    let a = async {
        for i in 0..<3 {
            log.add("a$i")
            sleep(1ms)
        }
    }
    let b = async {
        for i in 0..<3 {
            log.add("b$i")
            sleep(1ms)
        }
    }
    await a
    await b
    log.all
}

fun main() {
    print(run(7) == run(7))
    print(run(7))
}
```

```text
true
[a0, b0, a1, b1, a2, b2]
```

## Across machines

The same model reaches across a cluster: `on.run(node) { }` runs a task on another node, remote objects are `shared class` instances called over the network, channels cross nodes with credit-based backpressure, `Sharded<K, T>` spreads state by key, and a deterministic simulator tests it all, network failures included. See [Distributed systems](16-distributed-systems.md).

## Coming next

The specification also describes primitives that are not compiled yet: `Lock`, `Mutex<T>`, `RwLock<T>`, `Condition`, `Semaphore`, `Once`, `Latch`, `Barrier` and `Promise` in `sync`, platform threads (`Thread.start`), supervisors that restart failing tasks, `list.parallel()` for data-parallel pipelines, and `blocking { }` for calls that hold their thread. Until they land, a `shared class` with `waitUntil` covers locks, conditions, latches and semaphores, `parMap(limit = n)` covers bounded parallelism, and a `TaskScope` covers supervision by hand.

## How Dovy tasks compare with other languages

Every mainstream language now has lightweight tasks of some kind. What sets Dovy's apart is that they are **structured** (a task belongs to the call that started it), **uncoloured** (any function can wait, with no `async` in its type), and **checked by the compiler** (where a task can park, and which locks it holds). Here is how that plays out against each language you may come from. The [FAQ](../faq.html) compares the rest of the language the same way.

### Dovy fibers vs Go goroutines

Both are lightweight tasks that a runtime schedules onto a few OS threads, and neither colours functions. The big difference is that Dovy's are structured and Go's aren't:

- **Ownership:** a Dovy task belongs to the call that started it, and that call can't return until its tasks finish. A goroutine runs on its own, so it can outlive its caller or leak.
- **Failure:** in Dovy, the first task that fails cancels its siblings and passes the real error to the owner. In Go, you wire that up yourself with `errgroup` or channels, and a panic in a goroutine kills the whole program.
- **Cancellation:** it's built into Dovy (`task.cancel()`, timeouts, cancelling a scope). Go uses `context.Context`, which you have to pass by hand and check yourself.
- **Safety:** Dovy's compiler checks where a task can block (parking) and where locks are held. Go only finds data races and deadlocks at run time, with `-race`.
- **Backpressure:** `TaskScope(limit = n)` caps how many tasks run at once. In Go, you build that with a semaphore.

In short, Dovy works like Go with `errgroup` and `context` built in and checked by the compiler. Channels and `select` work as in Go ([Channels and select](#channels-and-select)).

### Dovy tasks vs Java virtual threads

Java's virtual threads (Java 21) are the closest runtime model: cheap threads parked by the JVM, with no function colouring. The differences are in structure and checking:

- **Ownership:** a virtual thread started with `Thread.startVirtualThread` or an executor is not owned by anyone. Java's `StructuredTaskScope` adds structure, but you open a scope object and the rules are checked at run time (`StructureViolationException`). In Dovy every task is structured, with no scope to open, and the compiler rejects a task that would escape its call.
- **Failure:** `StructuredTaskScope` cancels siblings on the first failure, like Dovy, but leaves unspecified which failure `join()` reports. Dovy raises the first and attaches the others to it.
- **Cancellation:** `Thread.interrupt()` is only a flag that blocking calls and your own code must check. A Dovy task is cancelled at its next cancellation point (a `sleep`, an `await`, a channel operation), and its `use` blocks still close their resources.
- **Safety:** Java finds races and deadlocks at run time, if ever. Dovy's `shared class` makes every method run under its lock, and the compiler proves there is no lock-order cycle ([What the compiler proves about locks](#what-the-compiler-proves-about-locks)).
- **Memory:** no JVM, no garbage-collector pauses and no warm-up; a fiber costs about 8 KB while it waits.

### Dovy tasks vs Kotlin coroutines

Kotlin's `coroutineScope` is structured concurrency too, and Dovy's rules are close to it: a scope waits for its children, and a failing child cancels its siblings. The differences:

- **Colouring:** a Kotlin function that waits must be `suspend`, and only `suspend` functions can call it. Dovy functions have no colour, so one library serves blocking and concurrent callers alike.
- **Escape hatches:** `GlobalScope.launch` and a stored `CoroutineScope` start coroutines no one owns. Dovy has no unowned task outside an explicit `TaskScope`.
- **Cancellation:** Kotlin cancels by throwing `CancellationException`, which a `catch (e: Exception)` can swallow by mistake. In Dovy errors are `Result` values, so code that handles an `Err` never sees a cancellation, and `use` blocks still close their resources.
- **Threads:** you pick a `Dispatcher` for CPU or I/O work. Dovy fibers always run on every core, and known blocking calls move to an I/O thread on their own.
- **Safety:** Kotlin leaves races on shared state and lock ordering to you. Dovy checks locks and shareability at compile time.

### Dovy tasks vs Rust async

Rust is the other language that rejects data races at compile time, with `Send` and `Sync`. Dovy derives the same guarantee without annotations. The differences are in ergonomics:

- **Colouring:** Rust has `async fn` and `.await`, and a crate often ships blocking and async versions of the same API. Dovy has neither.
- **Runtime:** Rust needs an executor such as Tokio, chosen by each program; libraries tied to different executors don't mix. Dovy's scheduler is part of the language.
- **Ownership:** `tokio::spawn` needs a `'static` future and runs it detached; you keep structure by hand with `JoinSet`. Dovy tasks are structured by default and use their caller's values with no lifetime to write.
- **Cancellation:** dropping a Rust future cancels it at any `.await`, and making that safe is your job. A Dovy task is cancelled at a known cancellation point, and its `use` blocks close their resources.
- **What Rust keeps:** no runtime at all for `no_std` code, and full control of every allocation. Dovy trades that for not writing `Pin`, `Box<dyn Future>` or lifetimes.

### Dovy tasks vs Python asyncio

Python's `asyncio.TaskGroup` (3.11) gives the same structure as Dovy, with a scope that waits for its tasks and cancels them on failure. The differences are speed and colouring:

- **Cores:** `asyncio` runs every task on one thread, so CPU work stalls all of them, and threads or processes are a separate model. Dovy fibers run on every core, so concurrent code is also parallel code.
- **Colouring:** a coroutine is `async def`, every call to it needs `await`, and one forgotten blocking call (`time.sleep`, `requests.get`) freezes the event loop. Dovy has no colour, and a blocking call parks only its fiber.
- **Errors:** a `TaskGroup` raises an `ExceptionGroup` that every handler has to unpack with `except*`. Dovy raises the first failure with the others attached.
- **Typing:** type checkers are optional in Python. In Dovy a `Task<T>` and everything it shares are checked before the program runs.

### Dovy tasks vs C# and JavaScript async/await

C# `Task` and JavaScript promises made `async`/`await` popular, and both colour functions: an `async` function changes the type of everything that calls it. C# needs a `CancellationToken` passed by hand to every call, and a fire-and-forget `Task` runs on with no owner. JavaScript has one thread, so CPU work blocks every promise, and a rejected promise nobody awaits is only a warning. Dovy keeps `async` and `await` as words, but on uncoloured fibers that use every core, with an owner for every task and cancellation built in.

## Java and Go in Dovy

| Java | Go | Dovy |
|---|---|---|
| `new Thread(r).start()`, virtual threads | `go f()` | `async { }`, `scope.spawn { }` |
| `Future.get()` | Reading a result channel | `await task` |
| `ExecutorService` with `n` threads | `n` goroutines on a channel | `parMap(limit = n)`, or `n` fibers on a `Channel` |
| `synchronized` methods | `sync.Mutex` around fields | `shared class` |
| `wait`/`notifyAll` | `sync.Cond` | `waitUntil { }` |
| `BlockingQueue` | Buffered channel | `Channel<T>(capacity = n)` |
| `SynchronousQueue` | Unbuffered channel | `Channel<T>()` |
| `CompletableFuture.anyOf` | `select` on result channels | `race`, `raceAll`, `select` |
| `Thread.interrupt()` | `context.Context` cancellation | Scope cancellation, `timeout` |
| `ThreadLocal`, `ScopedValue` | `context.Context` values | `ContextKey<T>`, `with(a.to(x), b.to(y)) { }` |
| `ConcurrentHashMap`, `AtomicLong`, `LongAdder` | `sync.Map`, `atomic.Int64` | `ConcurrentMap`, `Atomic<Int>`, `Counter` |

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
