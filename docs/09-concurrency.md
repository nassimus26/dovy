# Concurrency: fibers, threads and shared state

Dovy programs do many things at once with **fibers**: light tasks that cost a few kilobytes, so a program can run hundreds of thousands of them. Fibers run on a pool of operating-system threads, one per core by default, so concurrent code is also parallel code. Blocking calls (reading a file, waiting on a socket, sleeping) park only the fiber, never the thread. There is no `async` colouring of functions: any function can wait.

The [concurrency](../tutorials/11-concurrency.md) and [multithreading](../tutorials/12-multithreading.md) tutorials introduce these ideas step by step.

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

A failure inside a task reaches whoever awaits it, and a failing scope cancels the tasks it started before it waits for them.

## Threads and parallel work

The thread pool has one thread per core; the `DOVY_THREADS` environment variable sets another number. The simplest way to use every core is `parMap`, which maps a list on fibers and keeps the order of the results:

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

The lambda given to `parMap` is a `shared` function: the compiler checks that it captures only what can safely cross threads.

## Channels and select

A `Channel<T>` carries values between fibers. With a capacity it buffers; without one, a send waits until a receiver takes the value. `close()` ends it, and `receive()` then gives `null`.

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

A channel can also be read with `for item in channel { }`. `select` waits on several channels at once, and an `after` arm gives up after a time:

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

## Shared state: shared classes

A `shared class` is the one kind of mutable object that several fibers may use at once. Each method runs under the object's lock, so its fields are never seen half-changed, and `waitUntil { condition }` waits inside a method until another fiber makes the condition true. The compiler rejects sharing anything else between threads, so a data race cannot compile.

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

A program where every fiber waits on another is a deadlock; Dovy detects it and stops with exit status 70, rather than hanging.

## Lock-free collections and atomics

For hot shared data, the `sync` package has collections that many fibers change at once without a lock around them: `ConcurrentMap`, `ConcurrentSet`, `ConcurrentQueue`, `ConcurrentDeque`, `ConcurrentPriorityQueue`, `ConcurrentSortedMap` and `ConcurrentSortedSet`, `CopyOnWriteList` and `CopyOnWriteSet`, a single-producer `SpscQueue`, a `WorkStealingDeque`, and the counters `Counter` and `Atomic<T>`.

```kotlin dovy preview
import sync.*

let map = ConcurrentMap<String, Int>()
let counter = Counter()
let total = Atomic<Int>(0)
// From any number of fibers at once:
map.merge("k3", 1) { a, b -> a + b }
counter.increment()
total.add(5)
```

## Cancellation and timeouts

`timeout(limit) { }` runs a block and gives `null` if the time runs out. The block is cancelled at its next waiting point (a sleep, an await, a channel, a lock's condition) or at `checkCancelled()` in a long computation, and cancelling a scope cancels the tasks it started.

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

## Streams

A `Seq<T>` is a pull stream: lines of a file, chunks of a socket, rows of a query, or values you produce. Its stages (`map`, `filter`, `batch`, `buffer`, `mapConcurrent`, `merge`, `timeout`) are fused into one loop, and the concurrent ones run on fibers. `Broadcast` sends each value to every subscriber, and `Signal` holds a value whose changes can be read as a sequence.

## Across machines

The same model reaches across a cluster: remote tasks, remote objects and sharded state, with a deterministic simulator to test them. See [Distributed systems](16-distributed-systems.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
