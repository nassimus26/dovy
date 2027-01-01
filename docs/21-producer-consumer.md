# Producers and consumers

A producer makes work, a consumer handles it, and a queue between them lets each run at its own speed. This is the most common shape of concurrent code: a web handler that queues e-mails for a sender, a crawler whose fetchers feed parsers, a log pipeline that batches writes. In Java it is built on `BlockingQueue`; in Dovy it is built on `Channel<T>`, with the lock-free queues of the `sync` package for producers that must never wait.

This page explains the concepts, gives the API of each queue, maps Java's types to Dovy's, and walks through complete programs: backpressure, several producers and consumers, a worker pool, timeouts, stream pipelines and lock-free hand-off. Every program on this page is part of the compiler's test suite and prints what is shown under it. The [concurrency guide](09-concurrency.md) covers fibers, tasks and shared classes, which this page builds on.

## The concepts

- **Queue.** The place where produced items wait for a consumer. In Dovy a producer and a consumer are fibers, so waiting costs a parked fiber of a few kilobytes, never an OS thread.
- **Bounded or unbounded.** A bounded queue holds at most `capacity` items. When it is full, a producer waits: this is **backpressure**, and it is what keeps a fast producer from filling memory faster than consumers drain it. An unbounded queue never makes a producer wait, so memory is the only limit.
- **Blocking or non-blocking.** A blocking queue parks a consumer until an item arrives and a producer until there is room. A non-blocking queue answers at once: `pop` gives `null` when empty, and a bounded `push` gives `false` when full.
- **Closing.** A producer that has finished says so by closing the channel. Consumers then receive what is left and stop: there is no "poison pill" item to invent, and no count to agree on.
- **Fan-out and fan-in.** Several consumers reading one channel share its items (each item goes to exactly one of them). Several producers writing one channel merge their items into it.
- **Rendezvous.** A channel of capacity 0 holds nothing: each `send` waits until a consumer takes the item, as Java's `SynchronousQueue` does.

## Choosing a queue

| You need | Use | Waits? |
|---|---|---|
| Producers and consumers that wait for each other, with backpressure | `Channel<T>(capacity = n)` | Yes: `send` parks when full, `receive` parks when empty |
| A hand-over where the producer knows the item was taken | `Channel<T>()` (capacity 0) | Yes: each `send` waits for a `receive` |
| Producers that must never wait, many producers and consumers | `ConcurrentQueue<T>()` (unbounded) or `ConcurrentQueue<T>(capacity = n)` (drops when full) | No |
| One producer and one consumer, fastest possible | `SpscQueue<T>(capacity = n)` | No |
| Work items ordered by priority | `ConcurrentPriorityQueue<T>` | No |
| Taking from both ends, or undo stacks | `ConcurrentDeque<T>` | No |
| Fork-join work: an owner that pushes and pops, thieves that steal | `WorkStealingDeque<T>` | No |
| A pipeline of stages with concurrency per stage | `Seq<T>` with `buffer`, `mapConcurrent`, `batch` | Pull-based: each stage waits for the next to ask |
| A worker pool over a list you already have | `list.parMap(limit = n) { }` | Yes, for the results |

The rule of thumb: start with a bounded `Channel`. Reach for a `sync` queue only when a producer must never park (for example, a request handler recording metrics) and you have a plan for a full or empty queue.

## Java's types in Dovy

| Java | Dovy | Notes |
|---|---|---|
| `ArrayBlockingQueue<E>(n)` | `Channel<T>(capacity = n)` | Bounded, FIFO, blocking |
| `LinkedBlockingQueue<E>(n)` | `Channel<T>(capacity = n)` | Same thing in Dovy; the storage is a ring |
| `LinkedBlockingQueue<E>()` (unbounded) | `Channel<T>(capacity = n)` with a large `n`, or a `ConcurrentQueue<T>` with a consumer that polls | A channel always has a bound: choose it, since unbounded queues are how services run out of memory |
| `SynchronousQueue<E>` | `Channel<T>()` | Rendezvous: capacity 0 |
| `LinkedTransferQueue.transfer(e)` | `send` on a `Channel<T>()` | Returns once a consumer took the item |
| `put(e)` / `take()` | `send(x)` / `receive()` | `receive` gives `null` once closed and drained |
| `offer(e)` / `poll()` | `trySend(x)` / `tryReceive()` | Never wait |
| `offer(e, t, unit)` / `poll(t, unit)` | `timeout(t) { ch.send(x) }` / `timeout(t) { ch.receive() }` | `null` when the time ran out |
| A poison-pill item | `close()` | Consumers drain what is left, then stop |
| `drainTo(list)` | A loop on `tryReceive()` until it gives `null`, or a `for` loop after `close()` | |
| `ConcurrentLinkedQueue<E>` | `ConcurrentQueue<T>()` | Lock-free, unbounded |
| `ConcurrentLinkedDeque<E>` | `ConcurrentDeque<T>` | Lock-free |
| `PriorityBlockingQueue<E>` | `ConcurrentPriorityQueue<T>` | Non-blocking: `pop` gives `null` when empty |
| `DelayQueue<E>` | `scope.after(delay) { }` per item, or a `ConcurrentPriorityQueue` keyed by due time | |
| `Executors.newFixedThreadPool(n)` | `n` worker fibers reading one `Channel`, or `list.parMap(limit = n)` | See "A pool of workers" |
| `ExecutorService.submit` / `Future.get` | `async { }` / `await` | |
| `CountDownLatch(n)` | Await the `n` tasks, or `TaskScope.join()` | |
| `ForkJoinPool` | The scheduler itself: fibers are spread over cores by work stealing (`WorkStealingDeque`) | |
| `BlockingQueue` with several consumer threads | Several fibers in `for item in channel` | Each item goes to one consumer |

## The `Channel<T>` API

`Channel<T>` is in the prelude: no import. `T` must be shareable (values, strings, numbers, collections of them, or `shared class` instances), because items cross fibers.

| Operation | Gives | Behaviour |
|---|---|---|
| `Channel<T>(capacity = n)` | | A bounded channel of `n` slots; `Channel<T>()` is a rendezvous |
| `send(x)` | | Parks while the channel is full; fails with "send on a closed channel" after `close()` |
| `receive()` | `T?` | Parks while the channel is empty; `null` once it is closed and drained |
| `trySend(x)` | `Bool` | `true` if the item went in, `false` if full or closed; never parks. A channel without capacity has no room to put it in, so it is always `false` there |
| `tryReceive()` | `T?` | An item if one is waiting, else `null`; never parks |
| `close()` | | No more sends; items already in the channel can still be received; parked receivers wake up |
| `isDrained` | `Bool` | Closed and empty |
| `for item in channel { }` | | Receives until the channel is closed and drained |
| `select { x from a -> ...; after 5s -> ... }` | the arm's value | Waits on several channels at once; see the [concurrency guide](09-concurrency.md#channels-and-select) |

All of them are cancellation points except the `try` forms: a `timeout` or a closing scope around a parked `send` or `receive` ends it.

## Backpressure with a bounded channel

The producer below can run at most three items ahead of the consumer. Its fourth `send` parks until the consumer takes one, so the queue never holds more than three items, however slow the consumer is.

```kotlin dovy
// One producer, one consumer, a buffer of 3: the producer runs ahead of
// the consumer by at most 3 items, then waits (backpressure).
shared class Log {
    var lines: List<String> = []

    pub fun add(line: String) {
        lines.add(line)
    }

    pub get all: List<String> = lines
}

fun main() {
    let queue = Channel<Int>(capacity = 3)
    let log = Log()
    let producer = async {
        for i in 1..6 {
            queue.send(i)                 // parks while 3 items wait
            log.add("produced $i")
        }
        queue.close()                     // no more items: the consumer's loop ends
    }
    sleep(20ms)                           // the producer fills the buffer, then waits
    log.add("consumer starts")
    var total = 0
    for item in queue {                   // receives until closed and drained
        total += item
        sleep(1ms)
    }
    await producer
    for line in log.all.take(4) {
        print(line)
    }
    print("total $total")
}
```

```text
produced 1
produced 2
produced 3
consumer starts
total 21
```

The log shows the producer stopped after three items: the consumer had not started yet, so the producer parked on its fourth `send`. The capacity is how far producers may run ahead; it bounds both memory and latency (an item waits behind at most `capacity` others).

## Several producers, several consumers

Each item goes to exactly one consumer, and consumers that are free take the next item, so slow items do not hold the others up. The channel must be closed once, after the **last** producer has finished: here one task starts the producers, awaits them and then closes. Each consumer's `for` loop ends when the channel is closed and drained, and returns its own totals, so no shared state is needed.

```kotlin dovy
// Three producers and four consumers share one bounded channel. A
// coordinator task closes the channel once every producer has finished;
// each consumer stops when the channel is closed and drained.
value Order(id: Int, amount: Int)

fun produce(orders: Channel<Order>, from: Int, count: Int) {
    for i in 0..<count {
        orders.send(Order(from + i, (from + i) % 7 + 1))
    }
}

fun consume(orders: Channel<Order>): (Int, Int) {
    var handled = 0
    var sum = 0
    for o in orders {
        handled += 1
        sum += o.amount
    }
    return (handled, sum)
}

fun main() {
    let orders = Channel<Order>(capacity = 16)
    // The producers run inside one task, which closes the channel when
    // the last of them has finished: a block waits for its own tasks.
    let producing = async {
        let a = async { produce(orders, 0, 100) }
        let b = async { produce(orders, 1000, 100) }
        let c = async { produce(orders, 2000, 100) }
        await a
        await b
        await c
        orders.close()
    }
    var consumers: List<Task<(Int, Int)>> = []
    for _ in 0..<4 {
        consumers.add(async { consume(orders) })
    }
    var handled = 0
    var sum = 0
    for c in consumers {
        let (n, s) = await c
        handled += n
        sum += s
    }
    await producing
    print("handled $handled orders, amount $sum")
}
```

```text
handled 300 orders, amount 1200
```

The producers are started inside one `async` block because a `Task` cannot be stored outside the block that started it or captured by another task: the block that starts the producers is the one that knows when they are all done.

## A pool of workers

The Dovy equivalent of `Executors.newFixedThreadPool(4)` is four fibers reading one jobs channel. Results come back on a second channel with the index of their job, so the caller can put them back in order. A job that fails sends an error instead of stopping its worker, and the results channel is closed when every worker has stopped.

```kotlin dovy
// A fixed pool of 4 workers, like Java's Executors.newFixedThreadPool(4):
// jobs go in on one channel, results come back on another with the job's
// index, so the caller can put them back in order. A job that fails sends
// an error instead of stopping its worker.
value Job(index: Int, text: String)
value Done(index: Int, result: Result<Int, String>)

fun work(job: Job): Result<Int, String> {
    if job.text.isEmpty {
        return Err("job ${job.index}: empty text")
    }
    sleep(2ms)
    return Ok(job.text.byteCount)
}

fun main() {
    let texts = ["fibers", "channels", "", "select", "shared", "classes", "atomics"]
    let jobs = Channel<Job>(capacity = 4)
    let results = Channel<Done>(capacity = 4)
    let pool = async {
        var workers: List<Task<Unit>> = []
        for _ in 0..<4 {
            workers.add(async {
                for job in jobs {
                    results.send(Done(job.index, work(job)))
                }
            })
        }
        for w in workers {
            await w
        }
        results.close()                     // every worker has stopped
    }
    let feeder = async {
        for (i, t) in texts.indexed() {
            jobs.send(Job(i, t))
        }
        jobs.close()                        // the workers stop once it drains
    }
    var byIndex: Map<Int, Result<Int, String>> = [:]
    for d in results {
        byIndex[d.index] = d.result
    }
    await feeder
    await pool
    for i in 0..<texts.count {
        match byIndex[i] ?? Err("missing") {
            Ok(n) -> print("${texts[i]}: $n bytes")
            Err(e) -> print("failed: $e")
        }
    }
}
```

```text
fibers: 6 bytes
channels: 8 bytes
failed: job 2: empty text
select: 6 bytes
shared: 6 bytes
classes: 7 bytes
atomics: 7 bytes
```

Shutdown follows the data: closing `jobs` ends each worker's loop once the queue is drained, and the pool task closes `results` when the last worker has returned, which ends the caller's loop. Nothing is cancelled and nothing is lost.

When the work is a list you already have, `parMap` is the same pool in one line, with the results in order:

```kotlin dovy preview
let sizes = texts.parMap(limit = 4) { work(Job(0, it)) }
```

## Waiting, not waiting, and waiting for a while

Java's `BlockingQueue` has four ways to put and take: wait, give up at once, wait at most some time, and fail. Dovy has the first three on every channel; the fourth is a `trySend` whose `false` you turn into a failure.

```kotlin dovy
// The four ways to put and take, as in Java's BlockingQueue:
// wait (send/receive), give up at once (trySend/tryReceive), and wait at
// most some time (timeout around send or receive).
fun main() {
    let q = Channel<String>(capacity = 2)
    print(q.trySend("a"))                         // offer: true, there was room
    print(q.trySend("b"))
    print(q.trySend("c"))                         // full: false, nothing waits
    let sent = timeout(20ms) { q.send("d") }      // offer(e, 20, ms): gives up after 20 ms
    print(sent == null)
    print(q.receive() ?? "none")                  // take: "a"
    print(q.tryReceive() ?? "none")               // poll: "b"
    print(q.tryReceive() ?? "empty")              // poll on an empty queue: null at once
    let got = timeout(20ms) { q.receive() }       // poll(20, ms): null after 20 ms
    print(got == null)

    // A rendezvous channel (capacity 0, like a SynchronousQueue): each
    // send waits until a receiver has taken the item.
    let hand = Channel<Int>()
    let giver = async {
        hand.send(42)
        "handed over"
    }
    print(hand.receive() ?? 0)
    print(await giver)

    // After close: sending fails, receiving drains what is left, then null.
    let last = Channel<Int>(capacity = 4)
    last.send(1)
    last.send(2)
    last.close()
    print(last.trySend(3))
    print("${last.receive() ?? 0} ${last.receive() ?? 0} ${last.receive() == null}")
}
```

```text
true
true
false
true
a
b
empty
true
42
handed over
false
1 2 true
```

## Pitfall: forgetting to close

A consumer that reads with `for item in queue` stops only when the queue is closed. If no producer closes it, the consumer waits forever. Dovy does not hang: when every fiber is waiting and nothing can wake one, the program stops with exit status 70.

```kotlin dovy preview
fun main() {
    let queue = Channel<Int>(capacity = 8)
    let producer = async {
        for i in 1..3 {
            queue.send(i)
        }
        // Forgot queue.close()
    }
    var total = 0
    for item in queue {
        total += item
    }
    await producer
    print(total)
}
```

```text
failure: deadlock: every fiber is waiting, and nothing can wake one
```

The rules that avoid it:

- Exactly one place closes a channel: the producer when there is one, or the task that awaits all producers when there are several.
- Close after the last `send`, also on the failure path. A producer that may fail is best written as a task whose caller closes the channel after `await`, which runs whether or not the task failed.
- A consumer that must stop early, before the channel is closed, is cancelled through its scope or a `timeout`, not by waiting for an item.

## Pitfall: deadlocks and rendezvous

- **Sending to yourself.** A fiber that sends on a full channel (or on a rendezvous channel) and only later receives from it waits for itself. Use a capacity large enough for what one fiber sends before it receives, or receive in another task.
- **Two channels in opposite directions.** A requester that sends a request and waits for a reply, while the responder is blocked sending a reply to an earlier request nobody reads, is a cycle. Give each reply its own channel with `capacity = 1` (see the actor example in the [concurrency guide](09-concurrency.md#actors-a-fiber-that-owns-its-state)), or read replies in their own task.
- **Waiting for a task that waits for you.** Awaiting a consumer before closing its channel deadlocks: close first, then await.

When every fiber of the program waits, all of these end with the same message and exit status 70. A cycle among some fibers while others still run is not detected yet: the fibers in it wait until a `timeout` or their scope cancels them, which is one more reason to put a `timeout` around waits a user is waiting on.

## Pitfall: unbounded memory

A queue without a bound converts a slow consumer into a memory leak. Dovy's channel always has a bound, so the choice is explicit:

- Size the capacity for the burst you expect, not for the worst case. A full channel that makes producers wait is the system telling the caller to slow down; pass that on (an HTTP handler can answer 503 instead of queueing more).
- When producers must never wait, use a bounded `ConcurrentQueue` and decide what a full queue means: drop and count (below), drop the oldest, or sample.
- Do not hide a bounded channel behind an unbounded buffer, such as a `List` a producer appends to while the consumer is busy: the memory risk comes back.

## Producers that never wait: lock-free queues

A request handler that records an event should not park because the event writer is slow. The `sync` queues never park: a bounded `ConcurrentQueue` returns `false` when it is full, so the producer can drop the event and count it, and `pop` returns `null` at once when there is nothing to take, so a flusher can drain in batches.

```kotlin dovy
import dovy.sync.{ConcurrentQueue, Counter}

// Producers that must never wait: request handlers record events in a
// lock-free queue and go on. A bounded queue drops what does not fit and
// counts the drops; a flusher drains in batches.
value Event(source: Int, n: Int)

fun main() {
    let events = ConcurrentQueue<Event>(capacity = 1024)
    let dropped = Counter()
    let handlers = async {
        [0, 1, 2, 3, 4, 5, 6, 7].parEach { s ->       // eight handlers at once
            for n in 0..<200 {
                if not events.push(Event(s, n)) {       // full: never parks, returns false
                    dropped.increment()
                }
            }
        }
    }
    await handlers
    var flushed = 0
    var batches = 0
    while not events.isEmpty {
        var batch: List<Event> = []
        while batch.count < 500 {
            let e = events.pop() ?? break             // empty: null at once
            batch.add(e)
        }
        flushed += batch.count
        batches += 1
    }
    print("flushed $flushed in $batches batches, dropped ${dropped.sum()}")
    print(flushed + dropped.sum())
}
```

```text
flushed 1024 in 3 batches, dropped 576
1600
```

The total is always 1,600: every event was either flushed or counted as dropped. How many are dropped depends on timing, so the program prints the sum, not the split, as tests should.

| Queue | Producers and consumers | Bound | When full | When empty | Progress |
|---|---|---|---|---|---|
| `ConcurrentQueue<T>()` | Many and many | None | Never full | `pop` gives `null` | Lock-free |
| `ConcurrentQueue<T>(capacity = n)` | Many and many | `n` | `push` gives `false` | `pop` gives `null` | Lock-free |
| `SpscQueue<T>(capacity = n)` | One and one | `n` | `push` gives `false` | `pop` gives `null` | Wait-free |
| `ConcurrentDeque<T>` | Many at both ends | None | Never full | `removeFirst`, `removeLast` give `null` | Lock-free |
| `WorkStealingDeque<T>` | One owner, many thieves | None | Never full | `pop`, `steal` give `null` | Owner `push` wait-free, others lock-free |
| `ConcurrentPriorityQueue<T>` | Many and many | None | Never full | `pop` gives `null` | Lock-free |

A consumer of a non-blocking queue must decide what to do when it is empty. Spinning on `pop` burns a core; sleep between empty polls, drain on a timer (`scope.every(100ms) { }`), or use a `Channel` for the wake-up and a queue for the data. The [thread-safe collections guide](22-thread-safe-collections.md) describes each type in full.

## The blocking queue, written by hand

`Channel` is a blocking queue with the waiting built in. The same thing can be written with a `shared class`, whose methods hold the object's lock, and `waitUntil`, which releases the lock while it waits for a condition. It is a good way to see what a channel does, and the pattern to use when a queue needs a rule a channel does not have (a queue that merges duplicate items, or takes items in priority order and blocks).

```kotlin dovy
// A blocking queue written by hand with a shared class: what Channel does for you.
shared class BoundedQueue(limit: Int) {
    var items: List<String> = []
    var closed = false

    pub fun put(item: String) {
        waitUntil { items.count < limit }
        items.add(item)
    }

    // null once the queue is closed and empty.
    pub fun take(): String? {
        waitUntil { items.count > 0 or closed }
        if items.isEmpty {
            return null
        }
        return items.removeAt(0)
    }

    pub fun close() {
        closed = true
    }
}

fun main() {
    let queue = BoundedQueue(2)
    let consumer = async {
        var got: List<String> = []
        while true {
            let item = queue.take() ?? break
            got.add(item)
        }
        got
    }
    for w in ["a", "b", "c", "d", "e"] {
        queue.put(w)
    }
    queue.close()
    print(await consumer)
}
```

```text
[a, b, c, d, e]
```

There is no `notify` to forget: the runtime re-checks the waiting conditions whenever a method of the object returns.

## Pipelines with streams

When the work is a chain of stages, a `Seq<T>` expresses the whole pipeline. `buffer(n)` lets the producer run up to `n` items ahead in a task of its own, `mapConcurrent(k)` runs `k` calls at once and keeps the order, and `batch(size, wait)` groups items for a bulk write, flushing a smaller batch after `wait`. Every stage is pulled by the next one, so backpressure runs through the whole chain without a channel in sight, and closing the sequence cancels the stages' tasks.

```kotlin dovy
fun enrich(id: Int): String {
    sleep(10ms)
    return "order-$id"
}

fun main() {
    // Producer: emits as fast as the pipeline pulls; `buffer` lets it run ahead by 8.
    let orders = Seq<Int>.produce {
        for id in 1..10 {
            it.emit(id)
        }
    }
    let batches = orders
        .buffer(8)
        .mapConcurrent(4) { enrich(it) }
        .batch(4, 100ms)
        .toList()
    for b in batches {
        print("save $b")
    }
}
```

```text
save [order-1, order-2, order-3, order-4]
save [order-5, order-6, order-7, order-8]
save [order-9, order-10]
```

`mapUnordered(k)` gives results as they finish instead of in order, `merge` reads two sources as they produce, and `timeout(d)` ends a sequence that waits too long.

## Performance

- **A channel operation costs a lock and, when it has to wait, a park.** In a release build on a 4-core container, a `send` or `receive` that does not wait takes about 20 ns, and handing items from a producer fiber to a consumer fiber through a channel of capacity 64 about 65 ns per item, parks included. Batching (sending a `List` of items, or `batch` in a pipeline) amortizes this when items are tiny.
- **Capacity is a latency and memory budget, not a speed setting.** Throughput depends on producers and consumers being busy; a capacity of a few times the number of consumers is usually enough to keep them busy. A much larger buffer only stores more work in flight.
- **Count consumers by the resource they use.** For CPU-bound work, about one consumer per core (the thread pool size, set by `DOVY_THREADS`). For I/O-bound work, as many as the remote side tolerates: fibers are cheap, connections are not.
- **Lock-free queues win under contention, not alone.** A `ConcurrentQueue` never parks, which helps producers on hot paths, but a consumer that polls an empty queue wastes CPU. Prefer a `Channel` when consumers would otherwise poll.
- **`SpscQueue` is the fastest queue** when there really is one producer and one consumer (two fibers in a pipeline, a thread feeding an audio callback).
- **Do not share a lock with the queue.** Producers that also update a shared counter under a `shared class` lock serialize on that lock, not on the queue. Use a `Counter`, which is striped per core.
- **Measure in a release build.** `dovy build --release app.dovy -o app` and time the real workload. A channel whose consumers are almost always parked has more consumers than it needs; one whose producers are almost always parked needs more consumers or faster ones.

## Checklist

1. Bounded `Channel` by default; a capacity sized for bursts.
2. One owner closes each channel, after the last send, on every path.
3. Consumers loop with `for item in channel`, so they stop by themselves.
4. Results come back on their own channel, closed when the last worker stops.
5. A `timeout` around any wait that a user is waiting on.
6. Lock-free queues only where a producer must not wait, with a plan for full and empty.
7. Tests that print totals, not interleavings, or that run under `deterministic(seed) { }` ([testing concurrent code](09-concurrency.md#testing-concurrent-code)).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
