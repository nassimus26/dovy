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

## Channels

A `Channel<T>` carries values from one fiber to another. `send` waits while the channel is full (its `capacity`), `for x in channel` receives until the channel is closed and empty, and `close()` says no more values will come. A producer, a worker and the main fiber form a pipeline above, without a lock in sight.

## Timeouts and `select`

- `timeout(100ms) { ... }` cancels the block when the time is up and gives `null`. Cancellation reaches every wait inside the block, so a slow query really stops.
- `select` waits on several channels at once and takes the first that has a value; `after 20ms` is the arm taken when nothing arrives in time.
- Durations are written with their unit: `50ms`, `2s`, `1min`, `10h`.

## Try it

Fetch ten prices with `parMap(limit = 3)` and print how long it took (`sleep` 50 ms in each), then the same with `limit = 10`.

Previous: [Dependencies](10-dependencies.md) · Next: [Multithreading](12-multithreading.md).

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
