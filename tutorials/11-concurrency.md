# Concurrency

**Level 11 · Advanced.** Doing several things at once with tasks, channels, timeouts and `select`.

In Dovy, any call may wait: for the network, a file, a timer. Waiting parks a lightweight *fiber*, not a thread, so a program can have hundreds of thousands of them, and there are no `async` functions to colour your code: the same function works whether it is called directly or in a task.

```kotlin dovy
fun fetchPrice(product: String): Int {
    sleep(50ms)
    return product.byteCount * 100
}

fun slowQuery(): String {
    sleep(2s)
    return "finished"
}

fun main() {
    let a = async { fetchPrice("book") }
    let b = async { fetchPrice("lamp shade") }
    print("both prices: ${await a + await b}")

    let prices = ["pen", "desk", "notebook"].parMap { fetchPrice(it) }
    print(prices)

    let jobs = Channel<Int>(capacity = 4)
    let results = Channel<String>(capacity = 4)
    let producer = async {
        for i in 1..3 {
            jobs.send(i)
        }
        jobs.close()
    }
    let worker = async {
        for job in jobs {
            results.send("job $job squared is ${job * job}")
        }
        results.close()
    }
    for line in results {
        print(line)
    }

    print(timeout(100ms) { slowQuery() } ?? "gave up after 100 ms")

    let quiet = Channel<Int>(capacity = 1)
    select {
        v from quiet -> print("got $v")
        after 20ms -> print("nothing arrived")
    }
}
```

```text
both prices: 1400
[300, 400, 800]
job 1 squared is 1
job 2 squared is 4
job 3 squared is 9
gave up after 100 ms
nothing arrived
```

## Tasks

`async { ... }` starts a block on a new fiber and gives a task; `await task` waits for its result. The two prices above are fetched at the same time, so the program waits 50 ms, not 100.

Tasks are *structured*: a task never outlives the block that started it. When a block ends, it waits for the tasks it started, and a failure in a task reaches the code that awaits it. Nothing runs on, forgotten, in the background.

`parMap` runs a function for each element at once and keeps the order of the results; `parMap(limit = 8) { ... }` bounds how many run together.

`await` in a loop is still one thing at a time: each turn waits for its task before the next starts, and the line after the loop waits for every turn. To run the turns at once, start the tasks first and await them after. And when one of several tasks fails, the others are cancelled straight away, and awaiting any of them gives the failure that caused it:

```kotlin dovy
fun fetch(page: Int, ms: Int): String {
    sleep(ms * 1ms)
    if page == 4 {
        fail("page 4 is broken")
    }
    return "page $page"
}

fun main() {
    for i in 1..2 {
        print(await async { fetch(i, 10) })    // one at a time
    }
    var tasks: List<Task<String>> = []
    for i in 1..3 {
        tasks.add(async { fetch(i, 10) })      // all three start now
    }
    for t in tasks {
        print(await t)
    }
    let broken = catchFailure({
        let slow = async { fetch(1, 500) }     // cancelled when page 4 fails
        let bad = async { fetch(4, 10) }
        await slow
    })
    match broken {
        Ok(page) -> print(page)
        Err(f) -> print("failed: ${f.message}")
    }
}
```

```text
page 1
page 2
page 1
page 2
page 3
failed: page 4 is broken
```

Every other case (leaving a block early, `task.cancel()`, limits, `Result` errors, timeouts and cleanups) has a runnable example in [every way a task can end](../docs/09-concurrency.md#every-way-a-task-can-end).

## Channels

A `Channel<T>` carries values from one fiber to another. `send` waits while the channel is full (its `capacity`), `for x in channel` receives until the channel is closed and empty, and `close()` says no more values will come. A producer, a worker and the main fiber form a pipeline above, without a lock in sight.

## Timeouts and `select`

- `timeout(100ms) { ... }` cancels the block when the time is up and gives `null`. Cancellation reaches every wait inside the block, so a slow query really stops.
- `select` waits on several channels at once and takes the first that has a value; `after 20ms` is the arm taken when nothing arrives in time.
- Durations are written with their unit: `50ms`, `2s`, `1min`, `10h`.

## Producers and consumers

The pipeline above is the start of the most common concurrent shape: **producers** make work, **consumers** handle it, and a channel between them lets each go at its own speed. This is what Java programs build with a `BlockingQueue`. Here a waiter takes orders and three cooks prepare them:

```kotlin dovy
// A kitchen: one waiter takes orders, three cooks prepare them.
value Order(table: Int, dish: String)
value Plate(cook: Int, table: Int, dish: String)

fun cook(id: Int, orders: Channel<Order>, plates: Channel<Plate>): Int {
    var cooked = 0
    for order in orders {                 // until the waiter closes the channel
        sleep(Duration(order.dish.byteCount * 1000000))
        plates.send(Plate(id, order.table, order.dish))
        cooked += 1
    }
    return cooked
}

fun main() {
    let orders = Channel<Order>(capacity = 2)     // the pass holds two tickets
    let plates = Channel<Plate>(capacity = 8)
    let dishes = ["soup", "steak", "salad", "pasta", "fish", "pie", "risotto"]

    let waiter = async {
        for (i, dish) in dishes.indexed() {
            orders.send(Order(i % 3 + 1, dish))  // waits while the pass is full
        }
        orders.close()
    }
    let kitchen = async {
        var cooks: List<Task<Int>> = []
        for id in 1..3 {
            cooks.add(async { cook(id, orders, plates) })
        }
        var total = 0
        for c in cooks {
            total += await c
        }
        plates.close()                            // every cook has gone home
        total
    }

    var served: List<String> = []
    for plate in plates {
        served.add("table ${plate.table}: ${plate.dish}")
    }
    await waiter
    print("cooked ${await kitchen} dishes")
    for line in served.sorted() {
        print(line)
    }
}
```

```text
cooked 7 dishes
table 1: pasta
table 1: risotto
table 1: soup
table 2: fish
table 2: steak
table 3: pie
table 3: salad
```

What to notice:

- **Backpressure.** The `orders` channel holds two tickets. When the cooks are busy and two tickets wait, the waiter's `send` parks until a cook takes one, so work never piles up faster than it is done.
- **Fan-out.** Three cooks read the same channel. Each order goes to exactly one cook, whichever is free first.
- **Closing tells consumers to stop.** The waiter closes `orders` after the last order; each cook's `for` loop ends once the channel is drained. The `kitchen` task closes `plates` once every cook has returned, which ends the main loop. Forget a `close()` and the consumers wait forever: Dovy stops such a program with a deadlock message rather than hanging.
- **No shared counters.** Each cook returns how many dishes it cooked, and the kitchen adds them up. Results that travel back through `await` and channels need no lock.
- **Print sorted results.** Which cook takes which order depends on timing; the sorted list does not.

`trySend` and `tryReceive` never wait, and `timeout(20ms) { orders.send(o) }` waits at most 20 ms. The [Producers and consumers](../docs/21-producer-consumer.md) guide covers worker pools, timeouts, lock-free queues and the pitfalls in depth.

Previous: [Dependencies](10-dependencies.md) · Next: [Multithreading](12-multithreading.md).

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
