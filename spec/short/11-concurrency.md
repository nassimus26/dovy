# 11. Short versions

## Intro

Run many things at once with fibers: light threads that you start with `async` and wait for with `await`. Any function can wait, and none needs a special mark.

## 11.1

A fiber is a light thread: it costs about a microsecond to start and a few kilobytes, so a program can run millions. When a fiber waits, for a file, the network or a lock, its OS thread runs another one.

## Running, parking and holding a thread

| The fiber | The OS thread |
|---|---|
| Computes | Runs it, and shares its time with the others |
| Waits for the network, a timer, a lock or a task | Is free at once for other fibers |
| Calls C or Python | Is held until the call returns |

So one library serves both kinds of program: there is no "async version" of a function.

## How fibers are scheduled

There is one OS thread per core. An idle thread takes work from a busy one, and a loop that never ends cannot block the other fibers.

## 11.2

```kotlin dovy
fun load(name: String, wait: Duration): String {
    sleep(wait)
    return "$name loaded"
}

fun main() {
    let user = async { load("user", 30ms) }
    let orders = async { load("orders", 10ms) }
    print("both have started")
    print(await user)
    print(await orders)
}
```

```text
both have started
user loaded
orders loaded
```

- `async { ... }` starts a task and gives a `Task<T>` at once.
- `await task` waits for its result.

A function that calls one of these stays an ordinary function.

## 11.3

A task never outlives the block that started it. When the block ends, its tasks have ended too: nothing is left running behind.

```kotlin dovy
fun work() {
    async {
        sleep(20ms)
        print("the task ends")
    }
}                                     // waits here for its task

fun main() {
    work()
    print("after work()")
}
```

```text
the task ends
after work()
```

## Who owns a task

- A task belongs to the block that holds it, and cannot be stored in a field, returned or sent elsewhere.
- You can keep several in a local list.
- For work that must go on longer, use `spawn` with a scope that owns it:

{example}

## Loops

`await` in a loop does one thing after the other:

```kotlin dovy
fun load(page: Int): String {
    sleep(10ms)
    return "page $page"
}

fun main() {
    for n in 1..3 { print(load(n)) }                   // one after the other
    print([4, 5, 6].parMap(limit = 3) { load(it) })     // all at once
}
```

```text
page 1
page 2
page 3
[page 4, page 5, page 6]
```

To run the turns at once, use `parMap` with a limit on how many run together.

## Failures

When one task has a bug and fails, the others started by the same call are stopped, and the failure goes on to the caller.

{example}

- The other failures are attached to the first, never lost.
- A cancelled task is not a failure, and is not reported.
- `catchFailure { }` stops a failure there.

## Errors from work run at once

Choose what one error does to the others by the name of the function:

| Write | On an error |
|---|---|
| `xs.parMap(limit) { ... }` | The others go on; you get every result, good or bad |
| `xs.tryParMap(limit) { ... }` | The others stop; you get the first error |
| `for x in xs { f(x)? }` | The loop ends there |

## How this compares

Unlike in Java, Python or Dart, forgetting to wait for a task is not possible, and a task that would outlive its owner does not compile.

## 11.4

```kotlin dovy
fun slow(): String {
    sleep(5s)
    return "the answer"
}

fun main() {
    let answer = timeout(50ms) { slow() } ?? "too late"
    print(answer)
}
```

```text
too late
```

- `timeout(2s) { ... }` stops the work after a delay, and `task.cancel()` stops one task.
- A task stops at its next wait, not in the middle of a computation, and its `use` blocks close.
- Cancelling a task cancels those it started, and waits for them.
- A loop that never waits cannot be stopped: the compiler warns, and `checkCancelled()` in it is the fix.

## 11.5

Only data that is safe to share can go to another fiber. The compiler works it out, so there is nothing to declare.

| Type | Can it cross? |
|---|---|
| Numbers, text, values, and collections of them | Yes, as a copy |
| `shared class` | Yes, the same object |
| A plain `class` | No: it stays in its fiber |

## 11.6

A `shared class` is an object that several fibers can use. Each method that touches a `var` field takes the object's lock for you.

```kotlin dovy
shared class Counter {
    var count = 0

    pub fun increment() {
        count += 1
    }

    pub get value: Int = count
}

fun main() {
    let counter = Counter()
    (1..100).toList().parMap(limit = 8) { counter.increment() }
    print(counter.value)
}
```

```text
100
```

- Fields that never change are read without a lock.
- `counter.n += 1` from outside is one step, under the lock.

## What the compiler proves about object locks

Two classic mistakes do not compile:

- **Waiting while holding a lock:** a method of a `shared class` that reads the network, for instance.
- **Taking two locks in opposite orders,** which could block both fibers for ever.

{example}

## 11.7

A channel passes values from one fiber to another.

```kotlin dovy
fun main() {
    let jobs = Channel<Int>(capacity = 2)

    async {
        for n in 1..4 { jobs.send(n) }
        jobs.close()
    }

    for n in jobs { print("job $n") }        // ends when the channel is closed and empty
}
```

```text
job 1
job 2
job 3
job 4
```

{table}

## 11.9

A context value is seen by the code inside a `with` block and by the tasks it starts, without passing it through every call. Use it for a request id, a deadline or a transaction.

```kotlin dovy
lazy let requestId = ContextKey<String>()

fun log(text: String) {
    print("[${requestId.get() ?? "none"}] $text")
}

fun main() {
    requestId.with("req-42") {
        log("start")
        let task = async { log("in a task") }
        await task
    }
    log("outside")
}
```

```text
[req-42] start
[req-42] in a task
[none] outside
```

It ends with the block, so it never leaks into the next request.

## 11.10

Fibers use all the cores. For heavy computation, use the same tools: `async`, `parMap`, or `list.parallel()` for `map`, `filter`, `reduce` and `sort`.

## 11.11

A long call into C or Python holds its OS thread. The runtime then starts another thread, so the other fibers go on. If you know that a block will hold its thread, say it: `blocking { ... }`.

## 11.12

A `Supervisor` starts a long-lived task again when it fails, always or up to a limit, with a growing delay.

{example}

## 11.13

The same model works on several machines:

| On one machine | Across machines |
|---|---|
| `async { }`, `parMap` | `node.run { }`, `parMap(on = ...)` |
| `shared class` | `Remote<T>`: the object stays on its machine and receives calls |
| `Channel<T>` | The same channel, with an end on each machine |

A call to another machine returns a `Result`, because the network can fail. See [chapter 29](29-distributed-execution.md).
