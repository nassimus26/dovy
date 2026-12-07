# 11. Concurrency

[Back to the index](../SPEC.md)

Fibers with `async`/`await` and no function colouring are **Locked**. The rest of the chapter is **Locked** as well.

## 11.1 Fibers

Every task runs on a fiber: a lightweight thread scheduled by the runtime over a pool of OS threads.

- Starting a fiber costs about a microsecond and a few kilobytes. A program may run millions.
- Blocking operations (I/O, `sleep`, waiting for a lock, a channel or a task) park the fiber and free the OS thread for another.
- **There is no function colouring.** Any function may block. Ordinary calls never need `await`, and there are no `async fun` declarations.

```kotlin dovy
fun handle(req: Request): Response {
    let user = db.findUser(req.userId)?       // parks this fiber; the thread serves other requests
    let page = render(user)
    Response.ok(page)
}
```

## 11.2 `async` and `await`

```kotlin dovy
fun dashboard(id: Int): Dashboard {
    let user   = async { fetchUser(id) }
    let orders = async { fetchOrders(id) }
    let ads    = async { fetchAds(id) }
    Dashboard(await user, await orders, await ads)
}
```

- `async { ... }` starts a child fiber and returns a `Task<T>` at once.
- `await task` waits for the result. If the task failed, the failure continues in the awaiting fiber.
- These are the only two uses of the keywords.

Helpers for common shapes:

```kotlin dovy
let pages = urls.parMap { fetch(it) }                       // one task per element, results in order
let pages = urls.parMap(limit = 8) { fetch(it) }            // at most 8 at a time
let first = race({ fetchFrom(primary) }, { fetchFrom(mirror) })   // first to finish; the other is cancelled
```

## 11.3 Structured concurrency

- A task belongs to the block that started it. The block does not finish until all its tasks have.
- If the block exits early, or one task fails, the remaining tasks are cancelled and awaited.
- A `Task` cannot be stored in a field, returned or sent elsewhere, so it cannot outlive its scope. The compiler checks this.
- Long-lived background work uses `spawn`, which needs an explicit owner:

```kotlin dovy
shared class Mailer(scope: TaskScope) {
    pub fun start() {
        scope.spawn { while true { deliver(queue.receive()) } }
    }
}
```

A `TaskScope` is closed like any `Closeable`; closing it cancels and awaits its tasks. The program's root scope lives as long as `main`.

## 11.4 Cancellation and timeouts

```kotlin dovy
let page = timeout(2s) { fetch(url) } ?? cachedPage        // T?: null if the time ran out
```

- Cancellation is cooperative. It takes effect at the next point where the fiber would park, and at `checkCancelled()` in long computations.
- A cancelled fiber unwinds like a failure, running `use` cleanups. Cleanup code itself is not interrupted.
- `timeout(d) { ... }` cancels the block after `d` and gives null.
- `Deadline` values propagate to child tasks through the context ([11.9](#119-context-values)).

## 11.5 What may cross fibers

A type is **shareable** if using it from two fibers at once cannot cause a data race. The compiler derives this; it is never declared.

| Type | Shareable? |
|---|---|
| Primitives, `String`, `Duration` | Yes |
| Values, enums, tuples and collections of shareable types | Yes. They are copied or moved, so nothing is shared |
| An instance of a `shared class` | Yes |
| An instance of a plain `class`, and anything containing one | No. It belongs to the fiber that created it |
| A function or lambda | Only if everything it captures is shareable |

What the compiler checks:

- An `async` block, `spawn` and `parMap` may capture only shareable values.
- `Channel<T>` requires `T` to be shareable.
- A top-level `let` and a `static let` must be shareable.
- Generic code states the requirement as a bound: `fun broadcast<T: Share>(item: T)`.

The result: no data races in safe code, and no ownership annotations in ordinary code.

## 11.6 `shared class`

```kotlin dovy
shared class Counter {
    var count = 0                        // private

    pub fun increment() {
        count += 1
    }

    pub get value = count
}

let hits = Counter()
urls.parMap { url ->
    hits.increment()
    fetch(url)
}
```

- A `shared class` may be used from any number of fibers.
- Its fields must be of shareable types.
- Immutable fields are read without locking.
- A method or property that reads or writes a `var` field holds the object's lock for the duration of the call. The lock is re-entrant. A fiber waiting for it parks; it does not block an OS thread.
- A `shared class` with no `var` fields needs no lock at all and is the cheapest way to share read-only data.
- A class annotated `@Component` or `@Controller` is a `shared class` without the keyword ([24.4](24-conveniences.md#244-dependency-injection)).
- A `var` field read or written from outside the class holds the lock for that one access. A compound assignment such as `counter.n += 1` holds it for the whole read-modify-write. A `var` field of a shared class cannot be passed as `inout`. Since its fields are values, which are copied out, or shareable objects with their own protection, no unlocked mutable access can escape a call.

This is the model of a monitor: an object whose methods all hold its lock. It needs no annotation in ordinary code and makes migration direct. It prevents data races but not deadlocks ([Q4](decisions.md#q4)).

The monitor model has two known traps, and the compiler reports both:

- **Parking while holding the lock.** A method that does I/O, sleeps or awaits a task while holding the object's lock serializes every other caller behind that wait. A lint reports a call that may park inside a method that holds the lock, and suggests reading the state into locals, releasing, and doing the slow work outside.
- **Check, then act.** Each call is atomic; a sequence of calls is not. `if counter.value < 10 { counter.increment() }` can exceed 10 when two fibers run it. A lint reports two calls on the same `shared class` instance where the result of the first decides the second, and suggests one method that does both under the lock.

## 11.7 Channels

```kotlin dovy
let jobs = Channel<Job>(capacity = 100)

async {
    for job in loadJobs() { jobs.send(job) }
    jobs.close()
}

for job in jobs {              // ends when the channel is closed and empty
    run(job)
}
```

| Operation | Behaviour |
|---|---|
| `send(x)` | Parks while the channel is full |
| `receive()` | `T?`; parks while empty; null once closed and empty |
| `trySend(x)` / `tryReceive()` | Never park |
| `close()` | No more sends; pending items can still be received |

`Channel<T>(capacity = 0)` is a rendezvous: each `send` waits for a `receive`.

Waiting on several channels at once:

```kotlin dovy
select {
    msg from inbox     -> handle(msg)
    job from jobs      -> run(job)
    after 5s           -> print("idle")
}
```

`select` takes the first arm that is ready; when several are, the first one written, so the order of the arms is a priority. `after` gives a timeout arm. Without `after`, a `select` whose channels are all closed and drained gives null, so `select { ... } ?? break` ends a loop. Its value is the value of the arm taken.

## 11.8 Classic shared-memory concurrency

Fibers are how work is started. For coordinating access to shared state, Dovy has the full classic toolkit of locks, conditions and atomics, in the `sync` module. Every primitive works the same way from a fiber and from a platform thread: a fiber that has to wait parks, a thread blocks.

### Locks

```kotlin dovy
let lock = Lock()                      // re-entrant

lock.with {                            // holds the lock for the block
    updateLedger()
}

let done = lock.tryWith(timeout = 50ms) { updateLedger() }     // null if the lock was not obtained
if done == null then log.warn("ledger busy")
```

`with` releases the lock on every exit path. `use guard = lock.acquire()` holds it to the end of the enclosing block.

A lock that owns the data it protects is safer than a lock next to the data, because the data cannot be reached without it:

```kotlin dovy
shared class Inventory {
    let stock = RwLock<Map<Sku, Int>>([:])          // many readers or one writer
    let reserved = Atomic<Int>(0)

    pub fun available(sku: Sku) = stock.read { it[sku] ?? 0 }

    pub fun restock(sku: Sku, n: Int) {
        stock.write { map -> map[sku] = (map[sku] ?? 0) + n }
    }
}
```

`Inventory` has no `var` fields, so it has no object lock of its own. Its methods lock exactly what they touch, for as long as they need. This is the fine-grained alternative to the automatic lock of 11.6.

| Type | Use |
|---|---|
| A `shared class` with `var` fields | The simple default: every method holds the object's lock |
| `Lock` | A critical section |
| `Mutex<T>` | Protecting one value: a lock plus the data it guards |
| `RwLock<T>` | Read-mostly data |
| `Condition` | Waiting for a state change under a lock |
| `Semaphore(permits)` | Limiting concurrent access: `sem.with { ... }` |
| `Atomic<T>` | Counters, flags and references without a lock: `load`, `store`, `add`, `compareAndSet`, `update { }` ([28.4](28-collections-and-streams.md#atomics)) |
| `Once<T>` | Computing a value once |
| `Latch(count)` | Waiting until N events have happened |
| `Barrier(parties)` | Releasing N workers together |
| `Promise<T>` | A value set once and awaited by many |

### Waiting for a condition

```kotlin dovy
shared class BoundedQueue<T: Share>(capacity: Int) {
    var items: Deque<T> = Deque()

    pub fun put(item: T) {
        waitUntil { items.count < capacity }       // releases the object's lock while waiting
        items.addLast(item)
    }

    pub fun take(): T {
        waitUntil { items.isNotEmpty }
        items.removeFirst()
    }
}
```

Inside a `shared class`, `waitUntil { condition }` releases the object's lock, parks, and resumes with the lock held once the condition is true. The runtime re-checks waiting conditions whenever another method of the object returns, so there is no `notify` to forget. `Condition` with explicit `wait`, `signal` and `signalAll` is available for use with a `Lock`.

### Concurrent collections

| Type | Use |
|---|---|
| `ConcurrentMap<K, V>`, `ConcurrentSet<T>` | Hash map and set changed from many fibers; lock-free reads |
| `ConcurrentSortedMap<K, V>`, `ConcurrentSortedSet<T>` | Ordered, lock-free skip list |
| `CopyOnWriteList<T>`, `CopyOnWriteSet<T>` | Read-mostly data such as listeners and routing tables; readers never wait |
| `ConcurrentQueue<T>`, `SpscQueue<T>`, `ConcurrentDeque<T>`, `WorkStealingDeque<T>`, `ConcurrentPriorityQueue<T>` | Lock-free and wait-free queues that never park |
| `Channel<T>` | A blocking or rendezvous queue between producers and consumers |
| `Atomic<T>`, `AtomicArray<T>`, `Counter` | Single values updated without a lock |

Algorithms, costs and the exact progress guarantee of each operation are in [chapter 28.4](28-collections-and-streams.md#284-thread-safe-collections).

### Platform threads

```kotlin dovy
let audio = Thread.start(name = "audio", priority = High) {
    mixer.run()
}
audio.join()
```

A `Thread` is a dedicated OS thread. It is for the cases fibers do not fit: a library that must be called from one specific thread, real-time work that needs a priority or core affinity, or a loop that must never be descheduled. The same sharing rules apply: the block may capture only shareable values.

### Limiting and scheduling work

| Need | Dovy |
|---|---|
| A bounded pool of workers | `parMap(limit = n)`, or a `Semaphore(n)` around the work |
| Submit a task and get its result later | `async { }`, `Task<T>` |
| Run later or repeatedly | `scope.after(5s) { }`, `scope.every(1min) { }` |
| Data-parallel computation | `list.parallel()` |
| Per-thread data | `ContextKey`, inherited by child tasks |
| Sleep | `sleep(200ms)` |
| Interrupt | Cancellation; 11.4 |

### What the model guarantees

- **Safety is checked.** A plain `class` cannot reach another fiber or thread at all, so "forgot to synchronize" is a compile error, not a production incident. The primitives above are how state becomes shareable.
- **No memory-model puzzles.** There are no data races in safe code, so there is no `volatile`, no double-checked locking idiom and no unsafe publication to reason about.
- **Waiting is cheap.** A fiber waiting on a lock, a condition or a semaphore costs a few kilobytes, not an OS thread.
- **Deadlock is still possible** with locks, as in any language. The runtime detects a cycle of waiting fibers and reports it with the stack of each ([chapter 20](20-debugging.md#203-fibers-in-the-debugger)).

## 11.9 Context values

```kotlin dovy
const requestId = ContextKey<String>()

requestId.with("req-42") {
    handle(request)            // anywhere below, including child tasks:
}

log("request ${requestId.get() ?? "none"}")
```

A context value is visible to the code inside `with` and to every task started there. It replaces thread-local variables, and is how deadlines, request identifiers and transactions travel without being passed through every call.

## 11.10 Parallelism

Fibers run in parallel on all cores by default. CPU-bound work uses the same tools as I/O-bound work: `async`, `parMap`, and `list.parallel()` for data-parallel pipelines (`map`, `filter`, `reduce`, `sort`). Because values are copied or moved between fibers and shared objects are synchronized, parallel code has the same safety guarantees as sequential code.

## 11.11 Blocking the thread

Three things can hold an OS thread: a long loop with no calls, a blocking system call the runtime does not know about, and a call into C or Python. The scheduler handles each:

- A check at loop back-edges lets a long loop yield.
- A foreign call that runs long causes the scheduler to start a replacement thread, so other fibers keep running.
- `blocking { ... }` marks a block known to hold a thread, and moves it to a separate pool at once.

## 11.12 Supervision

`Supervisor` in the standard library restarts failed long-lived tasks according to a policy (always, with back-off, up to a limit), in the style of Erlang. It is a library built on `TaskScope`, not a language feature.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
