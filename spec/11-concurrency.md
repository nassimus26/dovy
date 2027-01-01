# 11. Concurrency

[Back to the index](../SPEC.md)

Fibers with `async`/`await` and no function colouring are **Locked**. The rest of the chapter is **Locked** as well.

## 11.1 Fibers

Every task runs on a fiber: a lightweight thread scheduled by the runtime over a pool of OS threads.

- Starting a fiber costs about a microsecond and a few kilobytes. A program may run millions.
- Blocking operations (I/O, `sleep`, waiting for a lock, a channel or a task) park the fiber and free the OS thread for another.
- **There is no function colouring.** Any function may block. Ordinary calls never need `await`, and there are no `async fun` declarations.

**Status (2026-12-15).** Fibers are cheap on Linux and macOS.

- A fiber's stack is 8 MB of addresses, but only touched pages take memory: about 8 KB for a fiber that waits. A million sleeping fibers take 4.3 GB.
- Stacks have no guard page. Each function checks the room left as it starts ([9.6](09-errors.md)), so the system's limit on mappings no longer caps the number of fibers.
- A fiber takes a stack only while it runs, and stacks are reused. Starting and awaiting a fiber costs about 0.6 µs.
- A woken fiber runs right after its waker, so a million tasks each sending one item on a bounded channel take about a second.
- Locks, conditions and run queues each have a short lock of their own, so carriers rarely take the scheduler's lock.
- Timers wait in a heap per carrier. A million sleeping fibers start and wake in 10 s.
- Fibers waiting on one object at the same `waitUntil` are woken one at a time ([11.8](#waiting-for-a-condition)), so 100,000 receivers on a channel cost one wake-up per item.

On Windows a fiber's stack is also 8 MB of addresses. It starts with 64 KB of memory over guard pages, and the system gives it more as the fiber goes deeper, as it does for a thread's stack.

```kotlin dovy
fun handle(req: Request): Response {
    let user = db.findUser(req.userId)?       // parks this fiber; the thread serves other requests
    let page = render(user)
    Response.ok(page)
}
```

### Running, parking and holding a thread

A function's type never says whether it suspends: there is one kind of function. What a call does to its fiber depends only on what it does when it runs:

| The call | What happens to the fiber | What happens to the OS thread |
|---|---|---|
| Computes | Runs, yielding at its time slice | Busy with this fiber; other fibers of the carrier wait at most one time slice |
| Waits for I/O, a timer, a lock, a channel or a task | Parks: it is resumed when the wait ends | Freed at once for other fibers |
| Makes a blocking system call the runtime knows (files, the console, DNS) | Parks while an I/O thread makes the call | Freed at once |
| Calls into C or Python, or runs `blocking { }` | Runs on the thread for the whole call | Held; a replacement carrier runs the other fibers if the call is long ([11.11](#1111-blocking-the-thread)) |

`async { }` is not a kind of function either: it is an expression that starts a task ([11.2](#112-async-and-await)). Code written for one fiber works unchanged on many, and a library never has a blocking and a non-blocking version.

### How fibers are scheduled

- **Carriers.** One OS thread per core runs fibers; each has its own run queue. A fiber that becomes ready goes back to the queue of the carrier it last ran on, and a new fiber to its creator's.
- **Work stealing.** An idle carrier takes half of the queue of a busy one. A fiber moves with its objects, which stay confined to it, so their counts stay non-atomic: the hand-over between carriers is the synchronization. A fiber woken by another (a channel send, a join) is a hand-off its carrier runs within microseconds, so it may be taken only once it has waited 200 µs. A new task has no such wait: an idle carrier is woken and takes it at once, so tasks started together run together.
- **Bursts of tasks.** For 1 ms after a task starts, idle carriers keep looking for work instead of sleeping. Numeric code shares out each step (a matrix product split by rows) in tasks started again and again, microseconds apart, and a carrier that slept between two steps would take longer to wake than the step's work. A carrier spins this way only while it pays: while most of the time of its burst spins ends with a new task to run. A server that starts a task for every request is in a burst all the time, and its carriers stop spinning through bursts once their spins mostly end with nothing, or with a fiber that a short spin finds as well; they try again now and then. Outside bursts, at most half as many carriers spin as run fibers. A program that starts no tasks never spins this way.
- **Parallel loops.** The runtime function `dovy_rt_parallel(body, arg, count)` runs `body(arg, i)` once for every `i` below `count`, on the calling fiber and on the carriers that have nothing to run, and returns when every index has run. `body` is a top-level function passed as a `@Convention(C)` pointer ([15.2](15-interop.md)) and `arg` what it reads its work from. No fiber is made: an idle carrier takes an index while it spins, as the fiber it was parking, on its stack for C calls, and neither yields nor parks meanwhile, so `body` must not wait (no `await`, no lock that may be held, no I/O) and must write only what no other index writes; a failure in it ends the program, as in any function C calls. Starting a loop begins a burst, so carriers keep looking for the next loop's indices, and wakes the carriers that sleep. One loop is shared at a time: a loop started while another runs, inside `body`, on a thread outside the pool or with one carrier runs on its own fiber, in order. It is for kernels of numeric code (`tensor` shares its products and element-wise operations with it), where the work of one part is tens of microseconds and a task per part would cost as much to start as to run: four parts of 13 µs each take 18 µs with it and 31 µs as tasks. Tested by `run/parallel_loop`. Status: implemented.
- **Preemption, guaranteed.** Every loop back-edge and every function entry is a preemption point: one load and one branch, folded into the stack-limit check at function entry. Straight-line code between two of them is bounded by the size of the function, so every fiber reaches a preemption point within a bounded time, whatever it computes. The entry of a function that can be on no cycle of calls and runs at most 256 statements of the compiler's own form, those of what it calls included and the turns of its loops left out, needs none: the code around it has one, and the time between two stays bounded. A counted loop (`for i in a..<b`, `for x in list`) may make its check once every 1,024 turns instead of at each: its turns are bounded the same way, so the bound holds, and a loop of plain arithmetic stays free to become vector instructions ([27.5](27-performance.md)) in a program that runs fibers as in one that does not. A fiber that has run for its time slice, 10 ms by default, yields at the next one, and a CPU-bound fiber can never keep the other fibers of its carrier waiting. Foreign code is the one exception, and with it the Dovy functions it calls back, which yield once they have returned to it and it to Dovy ([15.8](15-interop.md)): a replacement carrier runs the other fibers meanwhile ([11.11](#1111-blocking-the-thread)).
- **No starvation.** Every carrier takes work from the shared queue of timers and I/O completions at least once every 61 scheduling decisions, even when its own queue never empties, and an idle carrier sleeps until a timer or an I/O event is due rather than spinning.
- **Blocking system calls.** Network I/O uses `io_uring`, `kqueue` or IOCP and parks only the fiber. File I/O goes through `io_uring` on Linux where the kernel supports it, and parks only the fiber. A call that the system cannot do asynchronously, such as reading the console, or a file on other systems, runs on a pool of I/O threads while the fiber parks. A foreign call that runs long gets a replacement carrier started for it ([11.11](#1111-blocking-the-thread)).
- **CPU-bound work** runs on the same carriers: `parMap`, `async` and `parallel()` split it, and time slices keep latency-sensitive fibers responsive. Work that holds a thread on purpose goes in `blocking { }`.

## 11.2 `async` and `await`

`async` here is an expression that starts a task, not a kind of function. A function never becomes `async` by calling one, so libraries are never split into blocking and non-blocking versions.

```kotlin dovy
fun dashboard(id: Int): Dashboard {
    let user   = async { fetchUser(id) }
    let orders = async { fetchOrders(id) }
    let ads    = async { fetchAds(id) }
    Dashboard(await user, await orders, await ads)
}
```

- `async { ... }` starts a child fiber and returns a `Task<T>` at once.
- `await task` waits for the result. If the task failed, the failure continues in the awaiting fiber; if a sibling's failure cancelled it, that sibling's failure does.
- These are the only two uses of the keywords.

Helpers for common shapes:

```kotlin dovy
let pages = urls.parMap { fetch(it) }                       // one task per element, results in order
let pages = urls.parMap(limit = 8) { fetch(it) }            // at most 8 at a time
let first = race({ fetchFrom(primary) }, { fetchFrom(mirror) })   // first to finish; the other is cancelled
let pages = urls.tryParMap(limit = 8) { fetch(it) }         // Result: the first Err cancels the rest
urls.parEach(limit = 8) { warm(it) }                        // for the effect only
let page  = raceOk([{ fetchFrom(primary) }, { fetchFrom(mirror) }])   // first Ok; all Err = Errors
```

`await` in a loop is sequential, as a plain call is; [11.3](#113-structured-concurrency) covers loops, and every other way a task can end.

**Status (2026-12-11).** `list.parMap(limit) { ... }`, `race(first, second)` and `raceAll(bodies)` are in the prelude (`run/par_map_race.dovy`): `parMap` runs its block on `limit` fibers at once (one per element when `limit` is 0), each taking the next element, and gives the values in the elements' order, a failure in one cancelling the others; a body of a race that fails does not win, and the race fails only when every body does, with the last failure.

## 11.3 Structured concurrency

A task belongs to the call that started it, and lives inside the block that holds it. No task outlives the block, so concurrency stays visible in the code's shape, as Java's `StructuredTaskScope` (JDK 28) and Python's `TaskGroup` make it, but with no scope object to open and no rule checked only at run time.

### Who owns a task

- `async { }` starts a task owned by the **call** running the expression, and held by the **block** holding the `Task` value: the variable's block, or, when the value is not kept, the block the expression's statement stands in. A task started as a statement runs beside the statements after it and is awaited where that block ends, not where its own statement does.
- A `Task` cannot be stored in a field, returned or sent to another fiber, so it cannot outlive its call. The compiler checks this (`errors/tasks.dovy`); Java checks the same thing at run time with `StructureViolationException`.
- A task may be kept in a local collection, such as `List<Task<T>>`: the collection then holds it, and its end is the task's end.
- Long-lived background work uses `spawn`, which needs an explicit owner:

```kotlin dovy
shared class Mailer(scope: TaskScope, queue: Channel<Mail>) {
    pub fun start() {
        scope.spawn { for mail in queue { deliver(mail) } }     // ends when the queue is closed and empty
    }
}
```

A `TaskScope` is closed like any `Closeable`; closing it cancels and awaits its tasks. The program's root scope lives as long as `main`: when `main` returns, it closes, and so do the tasks that these start in it as they end. Tasks that start others without end, more than 100 times one after the other, end the program with a failure (`run/root_scope_endless.dovy`).

### Every way out of a block

| How the block ends | What happens to its tasks that are still running |
|---|---|
| It reaches its end | Awaited. If one failed, the block fails with that failure |
| `return`, `break`, `continue`, or `?` with an `Err` or null | Awaited, as at the end: a jump never leaves work running, and never drops a failure |
| It fails, or its fiber is cancelled | Cancelled, then awaited, before the failure goes on |
| A task is cancelled with `task.cancel()` | That task alone fails with `cancelled` at its next cancellation point |

The last holder of a task does the waiting: a task in a variable and in a list is awaited when the list goes. When the block fails, the tasks that go with its lists, maps and tuples are cancelled first, as those of its variables are (`run/failing_holder_cancels.dovy`). Awaiting a task twice gives its result twice. The wait at a block's end is not a cancellation point of its own, so a cleanup that waits for its task while its fiber unwinds finishes; a cancellation that arrives during the wait is passed on to the tasks, and the block fails with it once they have stopped ([11.4](#114-cancellation-and-timeouts)).

### Loops

```kotlin dovy
for url in urls {
    let page = await async { fetch(url) }     // one at a time: same as `fetch(url)`
    save(page)
}
report()                                      // runs once every iteration has finished
```

- `await` inside a loop is sequential, and so is a plain blocking call: neither colours the function, both park only the fiber ([11.1](#111-fibers)). Code after the loop runs once every iteration has finished.
- A task started as a statement of a loop's body is awaited at the end of that turn, because the body is its block. The loop stays sequential, and the compiler warns of it and points to `parEach` and `parMap`.
- To run iterations at once, start the tasks first and await them after, or let `parMap` do it with a limit:

```kotlin dovy
var tasks: List<Task<Page>> = []
for url in urls {
    tasks.add(async { fetch(url) })           // all start now
}
let pages = tasks.map { await it }            // in order; the first failure cancels the rest

let pages = urls.parMap(limit = 8) { fetch(it) }   // the same, at most 8 at a time
urls.parEach(limit = 8) { warm(it) }              // for the effect only
```

### Failures

A failure is a bug, not a value ([9.6](09-errors.md#96-bugs-fail-require-assert)). Among the tasks one call started:

1. **The first failure wins.** It asks the call's other tasks to stop at once, wherever they are, and the owning fiber fails with it, once, at its next cancellation point: its next `await`, wait or park, a `checkCancelled()`, or the end of the block holding a task. The call still waits for every task, so no task outlives it; a task that reaches no cancellation point holds the failure back until it ends ([11.4](#114-cancellation-and-timeouts)). Like any failure it is raised once: code that handles it, such as `catchFailure { await task }`, has handled it. The owner is not interrupted between two cancellation points, so its own code never sees a half-done statement.
2. **Awaiting a task that a sibling's failure cancelled** gives that sibling's failure, not `cancelled`: the cause is never hidden behind its effect.
3. **Later failures are attached, never lost.** A second task that fails before its cancellation reaches it is added to the first failure's trace as `also failed in a sibling task: ...`. Java leaves unspecified which failure its `join()` reports, and Dart's `Future.wait` drops all but the first; Python groups them all in an `ExceptionGroup`, which every handler then has to unpack. Dovy raises the first and keeps the others with it.
4. **Cancellations are not failures.** A task ending with `cancelled` because its owner, a timeout or `task.cancel()` stopped it is never reported and never cancels its siblings.
5. **A catch boundary is a fence.** Tasks started inside `catchFailure { }` (or `timeout`) are their own group: when the boundary handles their failure, it cancels nothing outside it, and the owner stops failing with it.
6. **A failure nothing awaits is still raised.** A task the block did not await fails the block at its end; a task whose owner is already failing has its failure attached to the owner's.
7. **`spawn`ed tasks are the scope's, not the call's**: a failing one is counted on its scope and written to the standard error, and cancels nothing ([`Supervisor`](#1112-supervision) restarts them).

```kotlin dovy
fun dashboard(id: Int): Dashboard {
    let user   = async { fetchUser(id) }
    let orders = async { fetchOrders(id) }      // fails: `user` and `ads` are cancelled now
    let ads    = async { fetchAds(id) }
    Dashboard(await user, await orders, await ads)   // fails with `orders`' failure
}
```

### Expected errors are values

An error is a `Result` ([9.3](09-errors.md#93-result)), and a task returning one succeeded: its `Err` cancels nothing until the code decides so. `?` after `await` propagates it, and the block's end still awaits the other tasks:

```kotlin dovy
fun total(): Result<Int, ParseError> {
    let a = async { parse(first) }
    let b = async { parse(second) }
    Ok((await a)? + (await b)?)     // an `Err` in `a` returns at once; `b` is awaited, not lost
}
```

To stop the other tasks on the first `Err`, cancel them (`task.cancel()`), or use `tryParMap`, which does it for a loop: the helpers below name the policy.

### Errors from work run at once

A loop whose iterations run at once must say what one error does to the others. Dovy names the two policies in the helper's name, rather than in a flag, and both give back a `Result`, never throw:

| Write | Iterations | An `Err` in one | A failure (bug) in one | Gives |
|---|---|---|---|---|
| `for x in xs { f(x)? }` | One after the other | Leaves the loop; later ones never start | Unwinds the loop | The function's own result |
| `xs.parMap(limit) { f(it) }` | At once | Is that element's result; the others go on | Cancels the others, then goes on | `List<Result<R, E>>`, every element's result in order (collect all) |
| `xs.tryParMap(limit) { f(it) }` | At once | Cancels the ones running, never starts the rest | Same | `Result<List<R>, E>`: all values in order, or the first error to arrive (fail fast) |
| `xs.parEach(limit) { }` / `xs.tryParEach(limit) { }` | At once | `tryParEach`: as `tryParMap` | Same | `Unit` / `Result<Unit, E>` |
| `raceOk(bodies)` | At once | Does not win | Same | `Result<T, Errors<E>>`: the first `Ok`, the others cancelled; every error when none succeeds |
| `xs.lazy().tryMapConcurrent(n) { }` | At once, as a stream ([28.7](28-collections-and-streams.md#287-concurrent-stages)) | Ends the sequence; stages cancelled | Same | `Seq<R, E>` |

- **Collect all, then decide.** `parMap` with a block that returns a `Result` keeps each element's outcome, so the partial results are there: `results.oks()` are the values that came back, `results.errs()` the errors, and `results.allOk()` turns the list into `Ok` of every value or `Err(Errors<E>)` with every error and its index ([9.5](09-errors.md#several-errors-at-once)).
- **Fail fast.** `tryParMap` is `TaskScope` with a policy: the first `Err` closes the scope, which cancels the siblings in flight and leaves the elements not yet taken untouched; it returns once they have all unwound, so nothing runs behind it (11.4).
- **Limiting.** `limit` caps the iterations in flight (0: one per element). Finer control uses a `Semaphore` or `RateLimiter` inside the block ([11.8](#limiting-and-scheduling-work)).
- **Retries per element** go inside the block, so one element's retries hold its slot and never restart the others: `xs.tryParMap(limit = 8) { retry(times = 3) { fetch(it) } }`.
- **A time limit for the whole loop** wraps it: `timeout(5s) { xs.tryParMap { fetch(it) } }` is null when the timeout stopped the loop, and the iterations are cancelled.
- **Bugs are not errors.** A failure in one iteration is never turned into a value: the others are cancelled and the failure goes on, as everywhere in 11.3.

This takes the policies Java's `StructuredTaskScope` joiners (`allSuccessfulOrThrow`, `anySuccessfulOrThrow`, `awaitAll`), Python's `TaskGroup`/`gather(return_exceptions=True)` and Dart's `Future.wait(eagerError:)`/`ParallelWaitError` offer, keeps them as values in the result type instead of exceptions, and leaves no unstructured form: there is no `gather` that lets the other tasks run on after the first error.

**Status (2026-12-11):** `tryParMap`, `parEach`, `tryParEach`, `raceOk`, `Errors<E>`, `allOk`, `oks` and `errs` are in the prelude (`run/par_errors.dovy`). `parMap` runs on the same core, so a failure in one element cancels the others.


### How this compares

| Case | Java 28 `StructuredTaskScope` | Python 3.15 `TaskGroup` | Dart 3 | Dovy |
|---|---|---|---|---|
| Forgetting to await | Error at `close()` without `join()` | Waits at the end of `async with` | A lint; the future runs on, unowned | Awaited at the block's end; no scope to forget |
| A child outliving its owner | Run-time `StructureViolationException` | Prevented by the `async with` block | Allowed | Compile error |
| First failure | Cancels the others (default joiner) | Cancels the others and the body | No cancellation (`eagerError` only stops waiting) | Cancels the others; the owner fails at its next cancellation point |
| Several failures | Which one is unspecified | `ExceptionGroup` of all | The first; others dropped | The first, the others attached to it |
| Cancelled sibling, awaited | `Subtask.State.UNAVAILABLE` | `CancelledError` | Not cancellable | The sibling's failure, the real cause |
| Early exit | `close()` cancels | Waits | Futures run on | Waits; `task.cancel()` to stop early |
| Stopping a group early | `close()` | `TaskGroup.cancel()` (3.15) | Not possible | `task.cancel()`, `TaskScope.close()`, `tryParMap`, `race` |
| Bounded parallelism | A `Semaphore` by hand | A `Semaphore` by hand | A pool by hand | `parMap(limit = n)`, `TaskScope(limit = n)`, `Channel(n)` |

**Status (2026-12-11).** Implemented in the runtime, both backends and the reference interpreter (`run/structured_concurrency.dovy`): ownership by call and catch region, fail-fast cancellation of siblings and owner, the cause given when a cancelled sibling is awaited, later failures attached, every exit awaiting, `task.cancel()` and `TaskScope(limit = n)`. `TaskScope` has `spawn`, `after`, `every`, `join`, `close`, `active`, `failed` and `lastFailure` (`run/scopes.dovy`); `TaskScope.root` lives as long as `main`, and `TaskScope.current` is the scope of the innermost `within`, else the root. A field holding a `Task`, or a function returning one, is a compile error that points to `TaskScope.spawn` (`errors/tasks.dovy`). The compiler warns of a task started as a statement of a loop's body. Not yet: a failure of a task kept only in a collection is raised at the owner's next cancellation point rather than at the collection's end ([25.10](25-semantics.md)).

## 11.4 Cancellation and timeouts

```kotlin dovy
let page = timeout(2s) { fetch(url) } ?? cachedPage        // T?: null if the timeout stopped the operation
```

- Cancellation is cooperative. It takes effect at the next cancellation point: a park the fiber can leave (`sleep`, `await`, `waitUntil`, and the channel operations and `select`), and `checkCancelled()`. A time-slice yield is not one: a fiber that is preempted goes on where it was, so a loop that never waits calls `checkCancelled()` to be stoppable, and code between two cancellation points has no hidden exit. A built-in operation that the second case of [32.2](32-facts.md#322-types-with-a-condition) accepts, one that changes a plain collection or a string and calls no function of the program, does its allocation and copying first, where a cancellation leaves the old value in place, and then commits in a fixed number of instructions that are not interrupted; no function of the program is made uninterruptible ([32.2](32-facts.md#322-types-with-a-condition)) *(a design, with chapter 32)*. The wait for a block's tasks at its end passes a cancellation on to them and fails once they have stopped. A long computation that reaches no cancellation point calls `checkCancelled()` from time to time if it is to answer a cancellation.
- Waiting for a lock is not a cancellation point: the wait is short, and leaving it would add an exit to every locked method. A blocking system call is not one either: it runs to its end ([11.11](#1111-blocking-the-thread)).
- Cancellation is sticky: once a fiber is cancelled, every later cancellation point unwinds too, until the `timeout`, the catch boundary or the scope that cancelled it has handled it. Code that catches a cancellation by mistake cannot swallow it.
- Cancelling a scope or a call cancels every task in it, and their own tasks in turn, down the tree; it then waits for them all, so cancellation never leaves work running behind it. Cancelling is a request: it guarantees that nothing is left behind, not when the wait ends, and a task that reaches no cancellation point is waited for until it finishes. A `timeout` around a block that is waiting for its tasks cancels those tasks.
- A cancelled fiber unwinds like a failure, running `use` cleanups. **Cleanup is not interrupted**: a `close()` that runs while its fiber unwinds holds a cancellation from outside back until it returns, so a cleanup that waits (for its tasks, a connection's goodbye) finishes. The same holds for every `close()` that the language runs, also at the normal end of a block with a `use` and when a last reference goes: the cancellation is seen at the fiber's next cancellation point after it. A timeout armed inside the cleanup still asks it to stop, and cleanup code that must answer follows the same cooperative rule as any other.
- `task.cancel()` asks one task to stop. If the task sees the request and is cancelled, awaiting it fails with `cancelled`; if it had already finished normally, or finishes normally without seeing the request, awaiting it gives its value; if it had already failed, or fails by itself without seeing it, awaiting it gives that failure. One rule covers every late case: **a cancellation that the code never sees has no effect on its result**. A task that finishes normally after the request, having met no cancellation point, gives its value to whoever awaits it.
- `timeout(d) { ... }` asks the block to stop after `d`, waits for it and its tasks to finish or unwind, and gives null when the block was stopped by that request. It can last longer than `d`: a block that meets no cancellation point runs to its end, and by the rule above the `timeout` then gives the block's value, late; a block that never ends and never meets one keeps the `timeout` from returning. So a value means that the block completed, not that it completed within `d`; code that needs the time compares clocks. Leaving a `timeout` settles only the request that this `timeout` made: one it made and nothing saw is dropped there and does not reach the code after it, while a cancellation that came from an enclosing `timeout`, a scope or `task.cancel()` stays pending until its own boundary, so an inner `timeout` that gives a value late does not hide an outer one that has run out. A failure inside it that is not its own cancellation goes on unchanged.
- The lint `unresponsive-cancellation` warns where this is likely a mistake: a loop with no bound that the compiler can see, written inside a `timeout`, a task (`async`) or a test, with a path from one turn to the next that meets no cancellation point.
  - *No visible bound.* A `for` has one. A `while` has one when its condition reads something other than a `Bool` that the loop changes: `while i < n` with `i += 1` in the body. `while true`, and a loop that waits for a flag, have none.
  - *A path to the next turn.* One that leaves the loop (`break`, `return`, a failure) does not count, and a `continue` before the check does.
  - *A call* is a cancellation point when the function called always meets one before it returns, which is not the same as *may park* (11.6): a function that parks on one branch only may return without one, and one that only calls `checkCancelled()` never does. A call through a trait meets one unless some implementation may not. A call whose body the compiler cannot see is taken to meet one, so the lint is silent rather than wrong.
  - It suggests `checkCancelled()`, and `@Suppress("unresponsive-cancellation")` on the function silences it.
- `Deadline` values propagate to child tasks through the context ([11.9](#119-context-values)); a nested `timeout` takes the earlier of its own limit and its caller's.

## 11.5 What may cross fibers

A type is **shareable** if using it from two fibers at once cannot cause a data race. The compiler derives this; it is never declared.

| Type | Shareable? |
|---|---|
| Primitives, `String`, `Duration` | Yes |
| Values, enums, tuples and collections of shareable types | Yes. They are copied or moved, so nothing is shared |
| An instance of a `shared class` | Yes |
| An instance of a plain `class`, and anything containing one | No. It belongs to the fiber that created it |
| A function or lambda | Only if everything it captures is shareable. A value of a function type is shareable when its type is written `shared (A) -> R`: a lambda written where one is expected may capture only shareable values and no `var` |

What the compiler checks:

- An `async` block, `spawn` and `parMap` may capture only shareable values.
- A `Channel<T>`, a `Signal<T>` and a `Broadcast<T>` are shareable only when `T` is. One of plain objects can be used in the fiber that made it, and no other fiber can reach it (`errors/shared_channel.dovy`).
- **A sequence that a task pulls.** The concurrent stages of a `Seq` ([28.7](28-collections-and-streams.md)) run what comes before them in a fiber of its own, so the functions given to `map`, `filter` and the like there may use only shareable values and no `var`, as an `async` block. The compiler follows the sequence back to those functions, through variables, results and parameters: "`Seq.buffer` pulls a sequence in another fiber, so its functions can use only what is safe to share between fibers, and `tally` is a `Tally`" (`errors/shared_pulled.dovy`). A plain object that a function makes for the sequence it returns, as a reader of lines does, is fine: nothing else reaches it (`run/seq_pulled_fine.dovy`). A sequence given to such a stage belongs to its task, and the variable that held it is not used again (`errors/shared_pulled_again.dovy`).
- A lambda given where a `shared (A) -> R` is expected captures only shareable values and no `var`. A `shared` function can be used where a plain one is expected, not the reverse. This is how a value that holds functions, such as a router's handlers, is shared between fibers.
- A top-level `lazy let` and a `static lazy let` must be shareable ([3.2](03-bindings-and-functions.md#32-constants-and-top-level-bindings)).
- Generic code needs no annotation. The compiler works out which type parameters a function hands to another fiber, through the calls it makes, the values it stores and the traits it goes through, and each call that gives one of them a type that is not shareable is an error: "`later` hands its `T` to other fibers, so it must be safe to share, and `Tally` is not". `parMap`, `parEach` and every concurrent stage of `Seq` follow the same rule for their elements (`errors/shared_handed.dovy`, `errors/shared_stages.dovy`). A method that replaces its superclass's, and one a class has from its superclass and a trait calls, count for the object they are called on, where it is made or put behind the trait (`errors/shared_replaced.dovy`).
- **A task's result may be of any type**, shareable or not: `async { buildTree() }` gives its tree to the fiber that awaits it, and `parMap` gives each block's result to its caller. This is the one way an object changes owner ([10.12](10-memory.md#1012-owners-the-cycle-collector-and-destruction)), and nothing in it is taken on trust. A task can leave a reference behind only in something that outlives it: a task or a thread it started, a `shared` function it handed over, a shared object, a channel, a global or a context value. Each of these holds only shareable values, by the rules above, which are checked inside a task's body as everywhere else. So once the task has ended, a plain object it made can be reached through its result and through nothing else. The `Task` stays with the fiber that started it ([11.3](#113-structured-concurrency)), so one fiber receives the result and becomes its only owner. `unsafe` code and foreign code are outside this argument, as they are outside every guarantee of [10.7](10-memory.md#107-safety-guarantees).
- **Status.** The result of a task has no check of its own: its safety is the checks above. `errors/task_result_kept.dovy` tries to keep a reference to a result in each of those ways, and `run/context_own_fiber.dovy` in a context value. Not followed yet: a sequence that an object keeps in a field and also gives to a concurrent stage, and one that two variables hold.
- What crosses machines must also be **transferable**, a stricter property derived the same way: data that means the same on another machine, never an object with identity or a lock ([29.3](29-distributed-execution.md#293-what-may-cross-machines)).

The result: no data races in safe code, and no ownership annotations in ordinary code.

## 11.6 `shared class`

```kotlin dovy
shared class Counter {
    var count = 0                        // private

    pub fun increment() {
        count += 1
    }

    pub get value: Int = count
}

let hits = Counter()
urls.parMap { url ->
    hits.increment()
    fetch(url)
}
```

- A `shared class` may be used from any number of fibers.
- Its fields must be of shareable types. A field may have a type parameter's type: an instance is then shareable only when its fields are with the types it is given. `Store<Int>` may be read from any fiber, while `Store<Node>` of a plain `Node` hands that `Node` to every fiber, so it can be used in the fiber that made it but not kept in a `lazy let`, captured by a task or sent on a channel (`errors/shared_generic.dovy`). A type parameter that no field names is one the class keeps where the types do not show it, as the collections of `std.sync` keep their elements in words of their own ([28.4](28-collections-and-streams.md)): it must be shareable too (`errors/shared_words.dovy`). A `Channel`, a `Signal` and a `Broadcast` follow the same rule (`errors/shared_channel.dovy`), while a `ContextKey` holds any type, since it keeps a plain value to the fiber that gave it ([11.9](#119-context-values)). A field whose type its initializer gives, and a `lazy let`, are checked as a field with a written type is (`errors/shared_inferred.dovy`, `errors/shared_late.dovy`).
- A class that extends a generic `shared class` holds what that one is given: `Nodes : Store<Node>` stays in its fiber, as `Store<Node>` does. An object that is not safe to share cannot be made where its superclass is safe, since any fiber may take it as one: with `shared class Held<T>(x: T) : Base()`, `Held(node)` is an error and `Held(1)` is not (`errors/shared_superclass.dovy`).
- Immutable fields are read without locking.
- A method or property that reads or writes a `var` field holds the object's lock for the duration of the call. The lock is re-entrant. A fiber waiting for it parks; it does not block an OS thread.
- A `shared class` with no `var` fields needs no lock at all and is the cheapest way to share read-only data.
- A class annotated `@Component` or `@Controller` is a `shared class` without the keyword ([24.4](24-conveniences.md#244-dependency-injection)).
- A `var` field read or written from outside the class holds the lock for that one access. A compound assignment such as `counter.n += 1` holds it for the whole read-modify-write. A `var` field of a shared class cannot be passed as `inout`. Since its fields are values, which are copied out, or shareable objects with their own protection, no unlocked mutable access can escape a call.

**The lock in detail.**

- **It belongs to the fiber, not to the OS thread.** A fiber that holds a lock and is preempted or moved to another carrier still holds it.
- **Re-entry is by fiber.** A method that calls another method of the same object, directly or through a callback, from the same fiber, re-enters the lock. A task started inside the method is another fiber, so it does not.
- **Every waiter gets its turn.** A lock given back goes to the first fiber that asks, which may be the one that just had it: this keeps a busy object fast, and the fibers that wait are not served strictly in order. But a fiber that was woken for the lock and found it taken again a few times is handed it directly, so others that call the object in a loop cannot keep it waiting for ever (`run/shared_lock_turns.dovy`).
- **Small classes have a cheaper one.** In a release build, where every method of a class only computes, reads and writes its fields and calls functions that do the same, with no loop, no wait, no other lock and no object let go of, its lock is held for a few instructions: a fiber that finds it taken waits on its processor instead of parking, and the one that holds it is not stopped by the scheduler. The compiler finds these classes; a program behaves the same with either lock (`run/shared_small.dovy`).
- **Waiting releases it.** `waitUntil { }` releases the lock while it waits and takes it back before it returns ([11.8](#waiting-for-a-condition)). Nothing else releases it early.
- **Failure and cancellation.** A failure or a cancellation inside a method unwinds through it and releases the lock, leaving the fields as they were when it happened: nothing is rolled back. A fiber waiting for the lock is not cancelled there: waiting for a lock is not a cancellation point ([11.4](#114-cancellation-and-timeouts)), so a cancelled fiber takes the lock and unwinds at its next cancellation point.

### What the compiler proves about object locks

Dovy compiles the whole program, so the compiler knows every method that takes an object lock and everything each one calls. It uses that to turn the two classic failures of monitors from run-time surprises into compile errors.

**1. No parking while holding a lock.** The compiler infers, for every function, whether it may park: whether it can reach I/O, `sleep`, `await`, the end of a block that started a task, a channel, a `waitUntil` made while another object's lock is held, or a foreign call marked as blocking. Taking another object's lock is not parking in this sense: the wait is short, and the second proof below is what covers it. Nothing is annotated; the fact is computed from the call graph, through trait implementations and closures (a call through `any Trait` may park if any implementation may; a call through a function value, made here or by a function the value is given to, may park if a lambda of a type it may hold may, where a type parameter of a generic body stands for each type the program gives it, and `any Event` only for itself, and a lambda of a prelude function that the program never calls is none of them, `run/locks_kept_functions.dovy`; a lambda written in the call of a method runs under the lock of that method when the method may call it, and not when it only keeps it; a function that another function hands on to such a method, or calls in a lambda it gives it, runs under that lock too, `errors/locks_park_given_through.dovy`). Two cases are not followed: a function value that a locked method puts in a collection and whose elements it gives to another function value, as in `[f].forEach(h)`, and a nullable function that another function hands on once it has checked it. If it parks there, the object's lock stays held until it is done, and the other fibers that need the lock wait. A method or a property of a `shared class` that holds the object's lock and may park is a compile error, with the call path that parks:

```kotlin dovy
shared class Cache(client: HttpClient) {
    var entries: Map<Url, Page> = [:]

    pub fun get(url: Url): Result<Page> {
        let hit = entries[url]
        if hit != null then return Ok(hit)
        let page = client.fetch(url)?        // error: `get` holds the lock of `Cache` and `fetch` may park
        entries[url] = page                  //        (fetch → Connection.read → socket I/O)
        Ok(page)
    }
}
```

The fix is to keep the slow work outside the lock, which a `shared class` makes natural: an unlocked method that reads, works and then calls a short locked method to store. A method that must wait while holding the lock, for a reason the author has weighed, says so with `@ParksLocked`, which also appears in its documentation. `waitUntil` is not parking in this sense, since it releases the lock.

**2. No lock-order deadlocks.** While one object's lock is held, a call that takes another object's lock creates an edge between their classes. The compiler builds that graph over the whole program and rejects a cycle, showing both call paths:

```text
error: lock-order cycle: `Ledger` → `Account` → `Ledger`
  Ledger.post holds Ledger and calls Account.apply (ledger.dovy:14)
  Account.apply holds Account and calls Ledger.audit (account.dovy:31)
```

Two instances of the same class form a cycle with themselves (`a.transferTo(b)` taking `a`'s lock, then `b`'s). Code that needs both takes them together, `locked(a, b) { ... }`, which acquires them in a fixed order by identity, so no two fibers can take them in opposite orders: two objects of one class by address, and objects of two classes in the order the rest of the program takes the locks of those classes, whichever is written first. An object of a subclass has one lock: what a method takes as the lock of a `Shelf` may be that of a `LockedShelf`, and the graph counts it as both. When a program takes two classes in both orders, `locked` on them is part of the cycle that is reported. A lock taken by a call that is not written, such as `show()` in a string, reading a `lazy let` or `close()` when an object is let go of, is in the graph too: `"paid to $to"` in a method of `Account` that holds its lock, where `to` is another `Account`, is a cycle, and `"${self}"` is not, since a fiber that takes again the lock it holds waits for nothing. A lambda runs under the lock of what calls it, also when a function in between hands it on, under `locked(a, b)`, and when its type is marked `@NoSuspend`: taking a lock is not parking. The same holds for one given to a collection that runs it as one step under a lock of its own, such as `getOrPut`, `compute`, `merge` and `removeIf` of a `ConcurrentMap`: it may read any map, and does not change the one it runs in (`errors/locks_collections.dovy`, `errors/locks_map_two_keys.dovy`). What a `ConcurrentMap`, a `Cache`, a `Channel` or a `Topic` lets go of, a value replaced, removed or never received, is closed once the fiber holds no lock, so its `close()` may take any lock (`run/locks_map_close.dovy`, `run/locks_collections_close.dovy`). One case is not reported between two objects of one class: a lambda read from an object that keeps it, when nothing the locked method calls made it.

**What is sure and what is possible.** A generic function or class counts apart for each set of type arguments: what `seeG(low)` does says nothing of `seeG(high)`, and a `ConcurrentMap<Int, String>` is no `ConcurrentMap<String, Int>` (`run/locks_generic_apart.dovy`). A function that a call gives back is one of those that the called function is seen to give back, and a list that is made in a function, goes nowhere else and is gone through by a `for` holds what was put in it. So does a tuple or a `value` made there, or by a function it calls (`run/locks_known_functions.dovy`, `errors/locks_known_functions.dovy`, `errors/locks_known_values.dovy`). Sometimes the compiler does not know what is called: a function value read from a map or a field, or from a list by an index, may be any function of its type, a method of an `any Trait` that of any type behind it, and two maps of one type may be one map. A cycle that needs such a guess, in a call that is not written or through a function value, a `lazy let` or a collection, is a warning that names it, `possible lock-order cycle`, and the program compiles (`run/locks_possible.dovy`). A cycle of what is known is an error.

**Hidden calls count.** The call graph the proofs read includes every call the language makes for the program, not only those written: releasing the last reference to an object runs its `close()` and drop ([10.12](10-memory.md#1012-owners-the-cycle-collector-and-destruction)), so assigning a field, ending a scope or a last use under a lock is a call to the `close()` of every `Closeable` type the released value can hold; reading a `lazy let` may run its initializer or wait for another fiber running it; a failed constructor runs the cleanup of the fields already built; a block that started tasks joins them at its end; and annotation wrappers (`@Cached`, `@Transactional`) are calls of their own. The optimizer may move a release earlier only within the same lock region: it never moves one from outside a locked method to inside it, or across a lock taken or freed. A type whose `close()` the compiler cannot see (it comes through `any Closeable`, a plugin or a foreign callback) counts as parking and as taking an unknown lock.

Letting go of a reference that something else still holds ends no object, so it is no such call. This is why a method can hand back what a field held, and leave the closing to its caller, outside the lock:

```kotlin dovy
shared class Pool {
    var idle: List<Conn> = []

    pub fun drain(): List<Conn> {
        let all = idle
        idle = []          // ends nothing: `all` still holds the list
        return all
    }
}
```

The operations of a collection follow from this. Those that keep every element are allowed under a lock, whatever `close()` does: the sorts and `swap`, `add`, `addAll` and `insert`, reading, a new list of some of them (`take`, `drop`, `filter`, `sorted`, the `keys` and `values` of a map), and `removeAt`, `removeLast` or `remove` of a map when the method gives back what it took out (`run/locks_collections_moved.dovy`). Those that let go of one are not: `list[i] = v` and `map[k] = v`, which replace what was there, `clear`, a new value for the whole collection, and a removal whose result is dropped (`errors/locks_collections_let_go.dovy`). A comparison or a key that changes the list being sorted fails the sort, and the list stays as it made it (`run/sort_changed.dovy`). A set or a map whose keys are objects keeps a removed key until it closes its gaps, so adding or removing one may close it.

Closing a socket or a listener never waits, so it does not count as parking.

**Code the build cannot see.** The proofs are compositional: each function's summary (whether it may park, which classes' locks it may take, in what order) is part of its package's metadata, beside its signature, and a library built separately ships the summaries of its public functions. A change to a summary is a change to the library's interface, so `dovy release` treats a newly parking or newly locking public function as a breaking change ([12.4](12-modules-and-packages.md#124-dependencies-versions-and-resolution)). Where a call leads to code with no summary, it is treated as parking and as taking every lock:

- a plugin's methods ([23.9](23-targets-and-execution.md#239-libraries-dynamic-linking-and-plugins)) carry the summaries declared in their plugin interface, which the loader checks against the plugin's own metadata and refuses on a mismatch; an interface that declares none is unknown;
- a call made by reflection (`invoke` by name, [13.5](13-annotations-and-comptime.md#135-reflection)) is unknown;
- a foreign function is unknown unless its binding is marked `@NoCallback` and not `@Blocking`; a Dovy function C calls back into runs with its own summary, and C code that called it while a Dovy lock was held is the case above.

An unknown call is an error under an object lock, with the same message as a call that parks, unless the method is `@ParksLocked`. `@ParksLocked` waives the first proof for that method, and the second still holds for the locks the compiler sees, but not for what unknown code may take: so the claim of [29.4](29-distributed-execution.md) that no remote call is made under an object lock holds for every method except a `@ParksLocked` one, where a remote call is allowed and its deadlocks are left to the runtime check below.

**`@NoSuspend`.** The inference of the first proof also answers for any function: marked `@NoSuspend`, a function must not park, through any call it may make (trait implementations and lambdas included, unknown calls counting as parking, as above), and the error names the path, `` `pump` is `@NoSuspend`, but may park: pump → flush → `sleep` ``. It is for code that must keep its carrier: a loop that holds a spin lock or a thread-local resource, an audio or input callback, a hot path that must not be descheduled. `dovy check --effects NAME` prints what the functions called `NAME` may do and through which call: whether each parks, the lock it holds, and the other classes' locks it may take ([18.1](18-tooling.md#181-the-dovy-command)) (`errors/no_suspend.dovy`). The mark can stand on a trait's or an `open` method, which holds every implementation to it, and in a function type, `f: @NoSuspend () -> Unit`: [chapter 34](34-effects.md) gives the rule for all three marks. `@NoAlloc` and `@NoFail` make the same claim for allocation and failure (below).

**`@NoAlloc` and `@NoFail`.** Marked `@NoAlloc`, a function must not allocate on Dovy's heap, through any call it may make. Marked `@NoFail`, it must not fail. Both are proved on the lowered program, after the compiler's own proofs.

- An allocation is a new string, instance, closure or block, a list growing, or a new task. The text of a failure (`fail("$n is odd")`, the check of a condition) does not count: it is made once the function has failed. A `freestanding` program, which has no heap, makes it in a place of 512 bytes that it keeps for that: numbers, `Bool`, `Char` and constant texts joined together, and what does not fit is left out. A part that needs more, such as the `show()` of a class, counts there.
- A failure is `fail`, `require`, `assert`, a checked operation that can fail (overflow, division by zero, a lossy conversion, an index not proved in range), or a failure from a call.
- A loop counter's step after its test, a division by a constant other than 0 and -1, and wrapping arithmetic do not count.
- A call of a function a parameter gives counts for what is given: `change { it + 1 }` does what that lambda does. A lambda that captures is a new block. A call through a method table counts for what each method the program has there does, unless the trait's or the `open` method is marked. Any other call through a function value counts for both, unless its type has the mark ([chapter 34](34-effects.md)). A C function counts for neither.
- The error names the path: `` `mix` is `@NoFail`, but may fail: mix → scale → an integer overflow (main.dovy:12) ``.

Interrupt handlers and hard real-time loops ([23.8](23-targets-and-execution.md)) are the first users.

**What remains dynamic.** The proof covers object locks, the locks most code uses. A program can still wait forever on its own logic: a channel nobody sends on, a task that waits for its own awaiter, or explicit `Lock` objects taken in conflicting orders across `any` boundaries the compiler cannot see through. For those, the runtime keeps the graph of which fiber waits for which; a fiber whose wait would close a cycle fails with a `deadlock` failure that lists the fibers, what each waits for and their stacks, and a program whose every fiber waits fails the same way. The check runs only on the slow path of a wait.

**Check, then act** remains a lint, because it is about intent, not safety: each call is atomic, a sequence of calls is not. `if counter.value < 10 { counter.increment() }` can exceed 10 when two fibers run it. The lint `check-then-act` reports two calls on the same `shared class` instance where the result of the first decides the second, and suggests one method that does both under the lock ([33.3](33-costs-states-compatibility.md#333-a-test-and-an-action-in-two-steps)).

This is the model of a monitor: an object whose methods all hold its lock. It needs no annotation in ordinary code and makes migration direct, and with the two proofs above it is free of the two failures that made monitors hard to use. Deadlock in general remains possible through channels and explicit locks ([Q4](decisions.md#q4)).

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

The producer is started as a statement, so the block around these lines holds it ([11.3](#113-structured-concurrency)): it fills the channel while the loop below empties it, and is awaited where that block ends.

| Operation | Behaviour |
|---|---|
| `send(x)` | Parks while the channel is full |
| `receive()` | `T?`; parks while empty; null once closed and empty |
| `trySend(x)` / `tryReceive()` | Never park; without capacity there is no room, so `trySend` gives `false` |
| `close()` | No more sends; pending items can still be received |
| `capacity` | How many items it holds before `send` parks; 0 for a rendezvous |

`Channel<T>(capacity = 0)` is a rendezvous: each `send` waits for a `receive`. A `send` stopped while it waits, by a `timeout` or a cancellation, has sent nothing; one whose item was already received returns as usual.

A channel with a capacity keeps its items in a ring that grows up to that capacity, under a lock of its own that is held for a few instructions: a fiber that finds it taken waits on its processor, and the one that holds it is not stopped by the scheduler. Only a fiber that has to wait, for an item or for room, parks. With several senders and receivers, each item is received once, the items of one sender arrive in the order it sent them, and a received item is no longer held by the channel (`run/channel_crowd.dovy`).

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

    pub fun available(sku: Sku): Int = stock.read { it[sku] ?? 0 }

    pub fun restock(sku: Sku, n: Int) {
        stock.write { map ->                       // one writer; the block gives the new map
            var next = map
            next[sku] = (next[sku] ?? 0) + n
            next
        }
    }
}
```

The block of `read` receives the value. The block of `write` receives it and gives the new one, as `update` does on an `Atomic`: a block's parameter is not a variable, so nothing is assigned through it ([3.4](03-bindings-and-functions.md#34-parameters-and-arguments)). The lock hands its value to the block for the call and keeps no reference of its own meanwhile, so `var next = map` is a move and the change is made in place.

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
shared class BoundedQueue<T>(capacity: Int) {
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

Inside a `shared class`, `waitUntil { condition }` releases the object's lock, parks, and resumes with the lock held once the condition is true. The runtime re-checks waiting conditions whenever another method of the object returns, and when a method that may have changed the object starts to wait, as an unbuffered `send` does once its item is in place, so there is no `notify` to forget. A wait that follows a condition only checked again wakes no one, so two waiters cannot wake each other forever. Fibers waiting at the same `waitUntil` of an object, on a condition that reads only the object (its fields, with literals, operators on numbers, booleans, characters and strings, `if`, and `count` or `isEmpty` of a list, map or set), would all find the same answer: the runtime wakes the first of them, in the order they came, and the next one when that fiber's method returns or waits, so the cost of a change is one wake-up for each such `waitUntil`, however many fibers wait there. A condition that reads a parameter or a local, or calls anything else, is a condition of the fiber's own, checked by each. A method that starts with such a `waitUntil` has changed nothing when it waits, and wakes no one. `Condition` with explicit `wait`, `signal` and `signalAll` is available for use with a `Lock`. `BoundedQueue<T>` writes no bound on `T`: a queue of plain objects stays with the fiber that made it, and one that is shared holds shareable items, which the compiler checks where `T` is given ([11.6](#116-shared-class)).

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
lazy let requestId = ContextKey<String>()      // a key has identity, so it is a `lazy let`, not a `const`

requestId.with("req-42") {
    handle(request)            // anywhere below, including child tasks:
}

log("request ${requestId.get() ?? "none"}")
```

A context value is visible to the code inside `with` and to every task started there. It replaces thread-local variables, and is how deadlines, request identifiers and transactions travel without being passed through every call.

A context value is Dovy's answer to Java's `ScopedValue` (JEP 506), the replacement for `ThreadLocal` designed for virtual threads, and it has the same three properties:

- **Bound for a block, never set.** There is no `set` and no `remove`: a value exists from the start of `with` to its end, so it cannot leak into the next request a pooled fiber serves, as a forgotten `ThreadLocal.remove()` does. Code that needs a different value rebinds it for an inner block; the outer value comes back when the block ends.
- **Inherited by the tasks started inside.** A task started in the block sees the values bound when it was started, for its whole life, without copying (Java's `InheritableThreadLocal` copies a map per thread). Structured tasks (11.3) cannot outlive the block, so a value is never read after its scope in ordinary code.
- **Cheap to read.** `get` walks the fiber's frames to the key's innermost one, which holds the value itself: a read takes no lock, and costs about 25 ns, 40 ns under sixteen other keys. There is no cache for each key: one entry shared by every fiber would be fought over by the cores that read the key. Fibers reading one key at the same instant on every core still share the counts of its frame and its value, so a hot loop reads the key once, into a local.

```kotlin dovy
lazy let tenant = ContextKey<TenantId>()
lazy let locale = DefaultKey(Locale.English)   // `get` never returns null

with(tenant.to(t), locale.to(req.locale)) {     // several keys bound at once
    serve(req)
}

tenant.isBound()               // Bool
tenant.require()               // the value, or fails naming the key: "tenant is not bound here"
tenant.get() ?? fallback
locale.get()                   // Locale: a key with a default is never empty

locale.with(Locale.French) { render(page) }   // rebinding for an inner block
```

`with` takes up to six keys, each `key.to(value)`; the bindings end together when the block does, by a value, a `return` or a failure.

- **Only what is safe to share is shared.** A value, or an instance of a `shared class`, reaches every task started in the block. A plain object, or a value holding one, stays with the fiber that bound it: a task started there reads the key as unbound, and may bind an object of its own. So two fibers never hold one plain object, and a library may still keep its fiber's window or connection in a key. A counter that tasks update together is an `Atomic` or a `shared class`, bound like any value (`run/context_own_fiber.dovy`).
- **`@Requires(key)` on a function** states that it must run where the key is bound, and `@Requires(a, b)` names up to three. The compiler checks every call: it stands in a function with the same `@Requires`, or inside `key.with(...) { }` or `with(key.to(...)) { }`, or it is an error (`errors/context_requires.dovy`). A function that binds a key around the blocks it is given says so with `@Binds(key)`, and its blocks count. Calls the compiler cannot see (function values, `any Trait`, code the compiler writes, such as a route's) are checked as the function starts, and fail. A key here is any top-level `lazy let` of a type implementing `ContextBound`, whose `isBound` answers for it.
- **The caller and the transaction are such keys.** `@Requires(security.signedIn)` is a function called only for a caller who has signed in: inside `@Auth` or `actingAs { }` (24.12). `@Requires(sql.openTransaction)` is one called only inside `db.transaction { }` or a `@Transactional` method, and `sql.openTransaction.require()` is the database whose transaction is open, without passing it through every call (`run/context_transaction.dovy`). A `Database` stays with its fiber, so a task started inside is not in the transaction.
- **Unstructured escapes keep the value.** A task given to a scope that outlives the block (`scope.spawn`, [11.3](#113-structured-concurrency)) or a callback registered while the value was bound still sees it, which is what deadlines and trace spans need; `clearingContext { ... }` runs code with no values bound, for a job that must not inherit a request's identity.
- **Across nodes.** Keys made with `cluster.travelling` go with remote tasks (29.4), and a key with a default does when it is given one: `DefaultKey(Locale.English, cluster.travelling<Locale>("locale"))`; others stay on their node and read as unbound there.
- **Tests** bind values the same way, and `testContext(key.to(v)) { ... }` is `with` under a name that reads well in a test.

| Java | Dovy |
|---|---|
| `ThreadLocal<T>` with `set`/`get`/`remove` | `ContextKey<T>` with `with`/`get`; no `set`, so nothing to remove |
| `InheritableThreadLocal<T>` | Inheritance is the default, without copies |
| `ScopedValue.where(K, v).run(...)` | `K.with(v) { ... }` |
| `ScopedValue.where(A, a).where(B, b).run(...)` | `with(A.to(a), B.to(b)) { ... }` |
| `isBound()`, `orElse(x)`, `get()` throwing | `isBound()`, `get() ?? x`, `require()` |
| `StructuredTaskScope` inheritance | Every task started in the block (11.3) |

**Status:** `ContextKey<T>` is in the prelude with `with` and `get` (`run/scopes.dovy`). Each fiber holds a chain of frames, and a new fiber starts with its creator's, so a value reaches every task started inside `with`, however long it runs; a key forgets a value when the last fiber holding its frame lets it go. The `log` package's `withFields` and the `trace` package's current span are context values. `timeout` sets a `Deadline` in the context, the earlier of its own and the outer one, which `Deadline.current()` reads and remote tasks take to their node ([29.4](29-distributed-execution.md#294-remote-tasks)); keys made with `cluster.travelling` go with them too. Several keys at once, `DefaultKey`, `isBound`, `require`, `@Requires`, `@Binds`, `clearingContext` and `testContext` are in both compilers (`run/context_full.dovy`).

## 11.10 Parallelism

Fibers run in parallel on all cores by default. CPU-bound work uses the same tools as I/O-bound work: `async`, `parMap`, and `list.parallel()` for data-parallel pipelines (`map`, `filter`, `reduce`, `sort`). Because values are copied or moved between fibers and shared objects are synchronized, parallel code has the same safety guarantees as sequential code.

## 11.11 Blocking the thread

Three things can hold an OS thread: a long loop with no calls, a blocking system call the runtime does not know about, and a call into C or Python. The scheduler handles each:

- A check at loop back-edges lets a long loop yield.
- A foreign call that runs long causes the scheduler to start a replacement thread, so other fibers keep running.
  - **When.** The preemption ticker, which looks every 2 ms while a fiber waits for a carrier, finds a carrier inside one foreign call for 1 ms or more (so after two looks, about 4 ms) and hands its ready fibers over. Fibers that become ready while the call goes on do not wait again. A foreign call itself does nothing for this, and a program with no fiber ready is not woken.
  - **To whom.** To an idle carrier of the pool if there is one; else to a replacement, so that as many carriers as the pool has (`DOVY_THREADS`, or the cores) can run fibers. A program whose carriers are all in foreign calls that wait for Dovy, such as for a callback made by a thread of theirs, goes on, with a single carrier too.
  - **A callback that parks** has its carrier replaced at once, without the wait: the foreign frames under it may hold a lock ([15.8](15-interop.md)), so its thread runs no other fiber until the foreign call returns, except those that cannot run elsewhere: `main`, and a fiber that holds a foreign value bound to that thread.
  - **After the call.** The replacement gives its fibers back at their next preemption point, once the ticker sees more carriers than the pool has, and waits, without waking, for the next long call.
  - **Limit.** At most 64 replacements are started. Past that, or where the system gives no more threads, the fibers of a long call wait for it to return, and a callback that parks shares its carrier.
  - Tested by `run/c_replacement_carrier`. Status: implemented, for the carriers of the pool; the dedicated thread of Python calls ([15.3](15-interop.md)) and a simulation's carrier ([19.9](19-testing.md)) have no replacement.
- `blocking { ... }` marks a block known to hold a thread, and moves it to a separate pool at once.
- **A fiber with a thread of its own.** The fiber of a window ([30.3](30-user-interfaces.md)) owes its person an answer in time, and behind the tasks of a busy program it would wait a time slice for each. It takes its thread for itself, and so does the one that draws for it while the program is busy. Neither goes before the tasks: they leave the queue the tasks share. They stay on their threads, the tasks that could run there run on a replacement, as for a long foreign call, and the system shares the processors among the threads, so a window that always has work keeps no task waiting either. Another fiber may join such a thread: it runs there while the first one waits, and when that one yields after its time slice. A program that asks for none of this, a server or a tool, keeps its order. Tested by `run/own_thread`, with a single carrier too. Status: implemented, for the windows of Dovy-UI on macOS, Windows and Linux.

## 11.12 Supervision

`Supervisor` in the standard library restarts failed long-lived tasks according to a policy (always, with back-off, up to a limit), in the style of Erlang. It is a library built on `TaskScope`, not a language feature. A supervisor can also place work on other machines and restart it on a live node when its machine is lost ([29.6](29-distributed-execution.md#296-failure)).

## 11.13 Across machines

The model of this chapter extends to a cluster of machines running the same program ([chapter 29](29-distributed-execution.md)):

| On one machine | Across machines |
|---|---|
| `async { }`, `parMap`, `race` | `node.run { }`, `parMap(on = ...)`, `race(on = ...)`, giving `Result<T, RemoteError>` |
| `scope.spawn { }` | `scope.spawn(on = placement) { }`, owned by the same local scope and cancelled with it |
| A `shared class` instance | `Remote<T>`: the object stays on its home machine, other machines send it calls |
| `Channel<T>` | The same `Channel<T>`, with ends on two machines and backpressure across the network |
| Shareable: derived, with no bound to write ([11.5](#115-what-may-cross-fibers)) | Transferable: derived the same way, and written as the bound `Transfer` in generic code ([29.3](29-distributed-execution.md#293-what-may-cross-machines)) |
| Object locks, proved free of parking and lock-order cycles | Unchanged and local: a remote call parks, so the parking proof already forbids one under a lock |
| `Supervisor` | `Supervisor(on = placement)` |

Code written for fibers moves to a cluster by choosing where work runs and handling the extra failure the types show; nothing else about it changes.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
