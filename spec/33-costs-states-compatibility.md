# 33. Costs, finished objects, recorded runs and compatibility

[Back to the index](../SPEC.md)

Everything in this chapter is a **design**, except `@NoCopy`, `copy()` and `dovy check --costs` (33.1), which are built in both compilers, `@Live` with the lint `maybe-finished` (33.2), the lint `check-then-act` (33.3) and `dovy check --compatibility` (33.5), all built in both, and recorded runs (33.4), which are built in both compilers. It holds five additions. Four are reports and checks of the tools, and two small rules reach the language, each with one annotation: `@NoCopy` (33.1) and `@Live` (33.2). No syntax is added.

| Section | What it adds | Kind |
|---|---|---|
| 33.1 | `dovy check --costs`, `@NoCopy` | A report, and one annotation that checks |
| 33.2 | A method that needs a live object is not called on a finished one | A compile error, and one annotation for the author of a type |
| 33.3 | The lint `check-then-act` | A warning |
| 33.4 | `dovy run --record`, `dovy replay` | A tool |
| 33.5 | `dovy check --compatibility` | A report, and what `dovy release` refuses |

What they share: each one tells the programmer something the compiler already knows or can know by a fixed rule, and none asks the programmer to write more in a program that does not use it.

## 33.1 Costs made visible

`dovy build --release --explain` ([27.4](27-performance.md#274-checks-that-cost-nothing-in-hot-loops)) reports what the optimizer left inside loops, and it depends on the backend. `dovy check --costs NAME` answers an earlier question, the same in every compiler and every build mode: **what does the language make this function do that its text does not show**, in a loop or not.

### What is a cost

| Cost | Where it comes from |
|---|---|
| Allocation | A new string, instance, closure or block, a collection growing, a new task: the list of `@NoAlloc` ([11.6](11-concurrency.md#116-shared-class)) |
| Copy of a buffer | A change to a collection or a string whose buffer something else holds ([10.3](10-memory.md#103-copies), [28.1](28-collections-and-streams.md#281-principles)) |
| Copy of a large value *(informative)* | A value of more than 64 bytes that is assigned, passed or returned where the compiler does not avoid the copy (10.3) |
| Box | A value converted to `any Trait` ([2.14](02-types.md#214-traits)) or to `dyn` ([2.15](02-types.md#215-the-dyn-type-locked-as-a-feature)) |
| Count *(informative)* | A reference count raised or lowered, after the compiler's own cancelling (10.4) |
| Dynamic call | A call through `any Trait`, `dyn`, an `open` method or a function value |
| Lock | An object lock or a collection's internal lock taken |
| Park | A point where the fiber may park, as `@NoSuspend` counts them |
| Transfer | Data moved between the host and a device ([27.7](27-performance.md#277-gpu-programming)) |
| Check | A bounds, overflow, division, conversion or condition check that is not proved ([32.8](32-facts.md#328-when-a-condition-is-not-proved)) |

A scalar that is assigned, a value of 64 bytes or less that is copied, and a call that is resolved at compile time are not costs and are never listed.

### How each cost is qualified

Every line of the report says three separate things: **when** the cost is paid (`always`, or `if` with the condition), **how much** (nothing for a constant cost, or `grows with` and what it grows with), and, for a cost the language would ask for and a rule of this section takes away, `removed` with the rule. For every cost but the two marked informative, the lines are decided by rules this section fixes, so that two compilers print the same ones. Counts and copies of large values depend on optimizations that 10.3 and 10.4 leave to each compiler and on the size of a pointer: they are printed only with `--costs --counts`, marked as this compiler's, and nothing is accepted or refused on them.

| Attribute | Meaning | Example |
|---|---|---|
| `always` | It happens each time the line runs | `any Shape` made from a `Circle`: one box |
| `if` | It happens under a condition the report names | `data.add(r)`: a copy of the buffer **if** something else holds it; an allocation **if** the buffer is full |
| `removed` | The language would ask for it and a rule of this section takes it away | A change to a buffer that is held once: no copy |
| `grows with` | Its size is not constant, and the report names what it grows with | A copy of the buffer: `data.count` elements |

They combine: `copy of the buffer if shared, grows with data.count`.

```kotlin dovy
fun append(record: Record) {
    var data = loadRecords()
    let backup = data
    data.add(record)
    save(data, backup)
}
```

```text
$ dovy check --costs append
append (store.dovy:12)
  13  loadRecords()      see loadRecords
  14  let backup = data  no copy: the buffer is now shared
  15  data.add(record)   copy of the buffer always: `backup` holds it (line 14), grows with data.count
                         allocation always: the copy
  16  save(data, backup) see save
  total: 1 allocation always, 1 buffer copy always; nothing in a loop
```

**Held once.** A copy of a buffer happens when a collection or a string is changed while something else holds its buffer. The rule that decides what the report says is fixed here, and it is deliberately coarse:

- It speaks of *places*: a local or an `inout` parameter, and a field of a place that is a value. An element of a collection is not a place for this rule: a collection inside a collection (`rows[0]` of a `List<List<Int>>`) is never known to be held once, since copying the outer buffer is what shares the inner ones.
- A place **becomes held once** when it receives a collection or string literal, the result of `copy()`, the operation this chapter adds to `List`, `Map` and `Set`, which returns the same contents in buffers nothing else holds (the elements themselves are shared, as an assignment shares them), or the result of a call whose summary says it **returns a fresh buffer**. It also becomes held once by a built-in operation that writes its buffer and whose contract says it always leaves the buffer unshared (`List.add`, `insert`, `swap` and `xs[i] = v` on a list, and not `removeWhere`, `remove`, `clear` or `Set.add` of an element already there, which may write nothing and leave the buffer shared; nor `Map[k] = v`, which always writes but only the parts of the map's storage the entry needs, so that the rest may stay shared). This is a property of the operation the call resolves to, on the receiver's type, as contracts are in [32.6](32-facts.md#326-across-functions-requires-and-ensures); an assignment is not such an operation. Assigning to a place, or to a value that contains it, ends held once unless the value assigned makes it so by this rule. A field of a value built by a constructor or a tuple is held once only if the expression written for it is one of these. An `inout` parameter of a `@NoCopy` function is held once on entry (below).
- **A string** has no `copy()`, and no operation makes a shared one held once: it becomes so by receiving a literal, a concatenation, or an interpolation of more than one part (`"$s"` alone may be `s` itself). `s += t` adds in place only to a `var` of the function itself; on an `inout` parameter or a field it always makes a new string. Text that must be added to without a hidden copy starts from `var t = ""`, then `t += s`.
- **A local that ends its own block** gives its buffer away: in `let m = { var t = [1]; t.add(2); t }` the block's variable is gone, so `m` is held once when `t` was. `[a: 1]` and `[:]` are such blocks.
- **Returns a fresh buffer** is part of a function's summary: every `return` gives a literal, a `copy()`, a call that returns a fresh buffer, or a local that is held once there; like "may keep", it is computed over the call graph, a call inside a cycle of calls or one the build cannot see answering no. The built-in operations state it: `map`, `filter`, `List.generate`, `toList` of a sequence of characters and the sorted copies (`sorted`, `sortedBy`, `sortedWith`, `sortedDescending`) do, as does a collection made empty, `List<Int>()`, and so do `keys`, `values` and `entries` of a map, which make new lists ([28.2](28-collections-and-streams.md#282-traits)); a view, such as `inverse` of a `BiMap`, does not, since it shares the storage ([28.3](28-collections-and-streams.md#283-the-collections)).
- It **stops being held once**, until it becomes so again, when a holder appears: another binding, field or element the place, or a value that contains it, is assigned to or added to (`rows[0] = xs`, `rows.add(xs)`: the element is not a place, and it is still a holder); a lambda or a task that captures it; a `for` over it, for the whole loop, since the loop reads the collection as it was ([28.1](28-collections-and-streams.md#281-principles)); a view taken from it, whether or not the view is given a name; an argument position that **may keep** it; and an `inout` argument position, unless the callee's summary says it **keeps it held once**, which means that the parameter, taken as held once on entry, is held once at every return by these same rules, with the same answer for cycles and for calls the build cannot see.
- **Where paths join**, a place is held once only if it is on every path that arrives, and a copy is `always` only if the holder is there on every path; otherwise it is `if`.
- **May keep** is defined, not left to an optimizer: a parameter may be kept when the function's body stores it or a value that contains it, directly or through a local it was assigned to, in a field, a collection, a top-level binding or an `inout` parameter, returns it, captures it in a lambda or a task, passes it to a parameter that may be kept (never `copy()`), or passes it to a call through a function value. It is the least set closed under that rule over the call graph; a call through `any Trait`, `dyn` or an `open` method takes every implementation, and a call the build cannot see may keep. These three answers are part of the function's summary in the package's metadata, beside its effects (11.6).
- **Three states.** At each point a place is *held once* (above), *shared* (a holder appeared, on every path that arrives, that is still in scope and read later), or *possibly shared* (anything else: a buffer from a call, a holder on some paths only).

  | Change by | Held once | Shared | Possibly shared | Afterwards |
  |---|---|---|---|---|
  | An operation that always writes | no copy (`removed`) | copy `always` (line 15) | copy `if` shared | held once |
  | An operation that may write nothing | no copy | copy `if` it writes | copy `if` it writes and the buffer is shared | held once stays so; otherwise possibly shared |

  After `let backup = data; data.removeWhere { it < 0 }`, `data` is possibly shared: the removal detached it if it removed something. A `data.add(3)` that follows is reported with a copy `if` shared, not `always`. `@NoCopy` refuses a change to a place that is shared or possibly shared.
- **Always** is said of a copy only when the holder is certain: a `let` that was given the place itself (`let backup = data`) and is read later. A holder that is a `var`, that took the place inside another value or on one path only, or that nothing reads again, gives `if shared`. A change to text that is not in a `var` of the function, and a change to a collection that a `for` goes over, are `always` too.
- **Calls are not expanded**: a line that calls a function says `see NAME`, when something it does, or something it calls, is a cost; a call that costs nothing is not listed. What the compiler writes for a type, such as its `show()`, is called by the lines that use it, and costs at the line of the type. `--costs --deep NAME` adds, under each call, the lines of the callee, through the call graph: a call through `any Trait` lists each implementation, and a call the build cannot see says `unknown`. A call to a function that is being expanded higher on the same path says `recursive` and is not expanded again; a function already expanded on another path (the bottom of a diamond) says `see NAME, above`. The functions of the prelude (`List.map`) are not expanded: `--costs List.map` asks for one. A name that both the program and the standard library have means the program's.
- **Totals count places in the code, not runs.** The total is the number of lines of each kind, `always` and `if`, outside loops, in the function's text, and names the loops that hold the others. Lines in the two branches of one `if` are both counted. It is not what a run pays: nothing is multiplied by the turns of a loop, and recursion gets no number.
- **`--costs --counts NAME`** adds what this compiler leaves of the two informative kinds, once it has lent and moved what it can ([10.15](10-memory.md#1015-nocount-no-reference-counting-proved)): under the report of each function asked for, the lines that count a reference, with its name, those that let one go, and those that copy a value of more than 64 bytes. A generic function has one list for each way its instances differ. What only a failure runs is left out, and so is the code of a lambda, which is a function of its own. Whether a count is atomic is known only when the program runs: it is for an object that several fibers hold.
- **Checks.** A line lists what is tested when it runs and written nowhere: that an index is in the list, that the result of an operation on integers fits its type, that a divisor is not 0, that a shift is less than the bits of its type, that a number fits the type it is converted to, and that a value meets the condition of its type or of a `requires` or an `ensures`. A check that is proved is not listed ([32.10](32-facts.md#3210-using-proofs) says which proofs remove the check from the program). `dovy check --facts NAME` gives the proof, or what is missing for one.

  ```kotlin dovy
  fun nth(xs: List<Int>, i: Int): Int {
      if i < 0 or i >= xs.count {
          return 0
      }
      return xs[i] + 1
  }
  ```

  ```text
  $ dovy check --costs nth
  nth (store.dovy:20)
    24  return xs[i] + 1  check always: that the result fits `Int`
    total: 1 check always; nothing in a loop
  ```

  The index is proved, and the addition is not. A `require` or an `assert` of the program is in its text, so it is not listed, and neither is its message, which is made only when it fails. A check of an `ensures` where a `?` ends the function is made `if` it does. What a function of the standard library tests of its arguments, such as the position given to `removeAt`, belongs to that function and is not repeated at the call. In a generic function, an operation on a type parameter is not listed, since whether it is checked depends on the type.
- The report is produced from the checked program before any backend runs. What a backend removes afterwards is the business of `--explain`, and `--costs` never claims it.

### `@NoCopy`

```kotlin dovy
@NoCopy
fun normalize(samples: inout List<f32>, gain: f32) {
    for i in 0..<samples.count {
        samples[i] = samples[i] * gain
    }
}
```

- Marked `@NoCopy`, a function must not make **a copy of a buffer that the program did not write**, `always` or `if`, through any call it may make. It is proved as `@NoAlloc` is, over the call graph, and the error names the path and the holder: `` `normalize` is `@NoCopy`, but `trim` may copy the buffer of `xs`: it is passed to `keep`, which may keep it ``.
- **The caller answers for an `inout` argument, and this changes where a copy is made.** An `inout` collection parameter of a `@NoCopy` function is held once on entry, and so are the collections in the fields of an `inout` value, `self` of a `mut fun` included: a call makes them so before the call. A string, and a collection that may be null, are left as they are, and count as possibly shared. Where the argument is held once in the caller, nothing is done. Otherwise the buffer is copied at the call if it is shared, where it is the caller's cost, listed in the caller's report and refused if the caller is itself `@NoCopy`. This is the one thing `@NoCopy` changes in the code that runs: a shared buffer is copied before the call even on a path where the callee would not have written to it.
- **Traits and overrides.** A method that implements a trait method or overrides an `open` method may be `@NoCopy` only if the method it implements or overrides is, so a call through `any Trait` knows whether to make the argument held once. The other way needs nothing written: what implements or replaces a `@NoCopy` member is held to it.
- **What `@NoCopy` does not refuse:** a copy the program writes, `xs.copy()`; the growth of a buffer that is full, which is an allocation and `@NoAlloc`'s to refuse; copies of large values and counts, which are informative. `@NoCopy` and `@NoAlloc` are written together for a function that must do neither.
- **A function value.** A lambda written in the function, or given to the function it calls, is checked as part of it. A call of a parameter, or of a function value that is not known, is refused, as `@NoAlloc` refuses it.
- `@NoCopy` is never switchable ([13](13-annotations-and-comptime.md)), and it is part of the function's public surface (33.5).

## 33.2 A method that needs a live object

[9.7](09-errors.md#97-deterministic-cleanup) promises that using an object after its `use` block is "a compile error where the compiler can see it and a failure otherwise". This section says where the compiler sees it. Most things remain correct on a closed object: reading what it holds, asking whether it failed, comparing it, removing it from a pool, calling `close()` or `finish()` again (9.7 defines both). So nothing is refused by default. The author of a type says which methods cannot work once the object is finished, with one annotation, and programs that use the type write nothing.

```kotlin dovy
class File : Closeable {
    @Live pub fun readAll(): Result<Bytes> { ... }
    @Live pub fun write(data: Bytes): Result<Unit> { ... }
    pub fun path(): Path { ... }
    pub fun close() { ... }
}

fun export(path: Path): Result<Unit> {
    let file = File.open(path)?
    let text = file.readAll()?
    file.close()
    print(file.path())              // accepted: `path` is not `@Live`
    let more = file.readAll()?      // error: `readAll` needs a live `File`, and `file` was closed on line 4
    Ok(Unit)
}

fun reply(response: Response, a: Page, b: Page) {
    response.send(a)                // `send` is `@Consumes` and `@Live`, and returns nothing
    response.send(b)                // error: `send` needs a live `Response`, and `response` was consumed on line 2
}

fun settle(tx: Tx): Result<Unit> {
    match tx.commit() {
        Ok(_) -> Ok(Unit)
        Err(e) -> {
            tx.rollback()     // accepted: nothing here says the commit succeeded
            Err(e)
        }
    }
}
```

**`@Live`** is written on a method of a class that is `Closeable` or has a `@Consumes` method ([10.14](10-memory.md#1014-types-that-must-be-consumed)), or on a trait method, where it binds every implementation. On an `open` method it binds every method that replaces it, and `@Consumes` binds in the same two ways. Written on anything else, where nothing could finish the object, it is an error. It is the author's declaration that the method needs a live object. The compiler trusts it and does not verify it: like `@Consumes`, it is a compile-time rule only, and what the method does at run time on a finished object is the type's own code, as today. So the error reports a call the author declared wrong, which for the standard library is a call that fails, or that gives something to read with which fails (`lines()` of a closed file).

**When an object is finished.** A *name* is a `let`, a parameter, or a `var` that no lambda changes; `self` is not one. The object a name holds becomes finished, until the name is assigned again or passed `inout` (the callee may have put another object there: after `file.close(); reopen(&file)`, `file.readAll()` is accepted), after one of these, written through the name:

- `name.close()`, the `close` of `Closeable` (9.7), not another method of that name;
- a call of a `@Consumes` method whose result is `Unit`;
- a call of a `@Consumes` method whose result is a `Result`, such as `finish()` of a file, followed directly by `?`, as a statement or inside a larger expression (`let n = name.commit()?`). Past the `?`, it succeeded.

Nothing else finishes it: not `name?.close()`, not a `Result` that is matched or stored (the `Err` case is the program's to handle, as in `settle`), not a finish made by a callee, through another name or a field, by another fiber or inside a lambda. The body of a lambda starts with nothing finished, whatever was closed before it was written, since it may run at another time.

**The error.** Calling a `@Live` method through a name is a compile error where the object is finished on every path that arrives. Where it is finished on some paths only (`if flag { file.close() }`, or a `close()` in a loop's body seen from the top of the next turn), the lint `maybe-finished` warns. Every other use of a finished object is accepted. `@Suppress("maybe-finished")` on the function or on its type silences the lint, like any lint ([18.4](18-tooling.md#184-lints)).

```text
error: `readAll` needs a live `File`, and `file` was closed on line 4
help: call `readAll` before that, or give `file` a new object

warning: maybe-finished: `write` needs a live `File`, and `file` may have been closed on line 12
```

- The error does not depend on who else holds the object: an object this function has closed is closed for everyone. That is why no ownership is needed.
- No run-time check is added or removed. A call that certainly breaks the declared need for a live object becomes a compile error.
- This is the per-function analysis `@MustConsume` already runs (10.14), reading the same calls. `@MustConsume` reports an instance that is not consumed on a path; this reports a `@Live` call after it certainly was. `@Consumes` keeps its meaning: it discharges an obligation and does not by itself forbid anything afterwards.
- The standard library marks the methods that need an open object of files (`fs.File`), sockets (`net.TcpStream`, `TcpListener`, `UdpSocket`), TLS connections, WebSockets, event sources and streamed HTTP requests and responses. Until a type marks its methods, nothing changes for it.
- The programs that show it: `run/live.dovy`, `errors/live.dovy`, `errors/live_std.dovy`.

## 33.3 A test and an action in two steps

Each call on a `shared class` is atomic, and two calls are not one ([11.6](11-concurrency.md#116-shared-class)): between a test and the action it decides, another fiber can change the object. The compiler warns where it sees the two. It stays a **warning**: the compiler does not know the meaning of the test, and some of these are intended.

```kotlin dovy
shared class Account(pub(read) var balance: Int) {
    pub fun withdraw(n: Int) { balance -= n }
    pub fun withdrawIfCovered(n: Int): Bool {
        if balance < n then return false
        balance -= n
        return true
    }
}

fun pay(account: Account, n: Int) {
    if account.balance >= n {       // warning: check-then-act
        account.withdraw(n)
    }
}
```

```text
warning: check-then-act: `account.balance` is tested here and `account.withdraw` changes `account` on line 12; another fiber can change `account` between the two
help: do both in one method of `Account`, or hold its lock over both: `locked(account, account) { ... }`; `@Suppress("check-then-act")` on the function keeps it as it is
```

**What a method reads and writes.** The compiler keeps for each method of a `shared class` two sets of the class's `var` fields: those it may read and those it may write, through any call, on this object or another of its class. An operation on a field that is an atomic or a thread-safe collection counts as a read or a write of that field, as [28.4](28-collections-and-streams.md#284-thread-safe-collections) classes the operation.

**When it is reported.** All of these hold:

1. A value is read from a `shared class` instance or a thread-safe collection of 28.4 (the atomics included) through a name: a `var` field, a method that writes nothing, or a reading operation of 28.4 (`count`, `isEmpty`, `contains`, `get`, `first`, `peek`, `load`). A name is a local that is never assigned, a parameter, `self` or a `lazy let`, followed by fields that cannot change: `jobs.waiting` is one, and so always the same object.
2. That value decides whether a later call runs. It is the condition of an `if`, a `while`, a `require` or a `match`, or part of it, directly or through a `let` it was stored in (`let b = account.balance; if b >= n { ... }`). The call is inside what the condition guards, or after it when a branch leaves (`if not account.covers(n) then return`). What a loop's body decides ends with the turn. An `assert` states what is already true and is not a test here.
3. The call is made through the same name and may write something the test read: for a `shared class`, the fields it writes meet the fields read; for a thread-safe collection, it is a writing operation of 28.4.
4. The call does not itself say whether it acted. It does when its result is a `Bool`, a `T?` or a `Result`, and that result is tested (in a condition, a `match`, `?` or `??`) or returned to the caller, who can test it: `pop`, `push` on a bounded queue, `putIfAbsent`, `compareAndSet`, `withdrawIfCovered`. `let job = queue.pop()` and then a test of `job` is the correct way to write it. The compiler does not know what a result means, so a method that always acts and returns a `Bool` about something else escapes the warning.
5. The lock of the object that is read is not held over both: the two are not inside `locked(x, y) { ... }` with that name, nor inside a method of its class that holds the lock. An object reached through one whose lock is held (`account.history` inside `locked(account, account)`) counts as held too. Holding the lock of another instance of the class does not count, and a task started inside holds none of them.

There is one warning for a test and one for a call, however many of the others there are. Only the project being checked is looked at, not its dependencies.

**What it suggests.** For a thread-safe collection, the single operation of 28.4 that does both: `putIfAbsent`, `getOrPut`, `compute`, `compareAndSet`, or `pop` and a test of its result. For a `shared class`, a method of the class, or `locked`, which takes two objects: `locked(account, account)` holds the lock of one.

`@Suppress("check-then-act")` on the function or its type silences it, like any lint ([18.4](18-tooling.md#184-lints)). It does not look for deadlocks: lock-order cycles are already compile errors (11.6), and waits that never end are outside it.

## 33.4 Recorded runs

```text
$ dovy run --record              # writes app.dovytrace
$ dovy replay app.dovytrace      # runs the same build again, the same way
```

A failure that shows once in a thousand runs is found once and then run again at will, under the debugger. This is a tool: it changes no rule of the language and costs nothing in a run that is not recorded.

**Why a recording can be small.** Safe Dovy code has no data race ([11.8](11-concurrency.md#what-the-model-guarantees)). A fiber's steps depend on another fiber only at the points where the language lets one observe or wait for another, and those points are a closed list, the **ordered operations**:

- taking and releasing an object lock, `locked`, `waitUntil`; channel operations and `select`; atomics with the default, sequentially consistent order ([25.6](25-semantics.md)); `lazy let`, `Once`, `Latch`, `Semaphore` and the other waiting tools of 11.8;
- the linearizable operations of the thread-safe collections (28.4), which a recording may hold as the atomic steps they are made of, provided every such step is seen by the program built for recording and recorded in its place in the order, with its outcome where the order does not fix it (whether a compare-and-swap swapped); the value a step reads is fixed by the order and is not written, not even as a digest, since it is often the address of a block of the collection's own storage, which is not the same in a replay and which the program never sees. A step it cannot see is a mark. A bulk operation (`putAll`, `clear`, `removeIf`), which 28.4 says is not atomic as a whole, is recorded as the element operations it is made of;
- once a second fiber has been started, each release of a reference to an object shared between fibers whose end the program can see, since the last of them decides which fiber runs its `close()` and drop ([10.12](10-memory.md#1012-owners-the-cycle-collector-and-destruction)), with the test that a shared list of such objects has one holder before it is changed in place. Every such release is recorded and not only the one that reaches zero, because which one is last is known only when it happens, and a replay must hold the others back until their turn. The end of an object can be seen when it has a `close()`, is a task, is of a class some `weak` reference names, or holds something of these; the end of any other object changes nothing a program observes, and is not recorded;
- each reading of a `weak` reference to a shared object, with whether the object was still there;
- starting and ending a fiber, cancelling one, and each look a fiber takes at whether it is cancelled, with its answer: a cancellation is seen only at a cancellation point ([11.4](11-concurrency.md)), never at a time-slice yield. A preemption is not recorded or counted, because what it can change for a program is reproduced by the recorded operations and inputs, the scheduler's own figures (20.10) among them, which are inputs;
- every wait whose outcome the order above does not fix alone, with that outcome: a timed attempt to take a lock (`tryWith`), obtained or given up; the order in which fibers start to wait, where that order decides who is woken, and otherwise the waiter that was chosen, as for a `waitUntil` whose condition reads a parameter and so differs from one fiber to the next; the timeout that fires, with its block and the fibers it asks to stop, whether or not any of them then sees the request, which the looks at the cancellation record; the attempt that closes a cycle of waits, with the fiber that made it, and the moment every fiber is found waiting with no cycle, so that a deadlock of either kind (11.6) fails in the replay in the same fiber with the same message. A park or a wake is not recorded apart when it follows from these, and an implementation that cannot reproduce such a decision marks the operation as unsupported;
- a line written to the output or the error output, since the lines of two fibers interleave by scheduling.

A replay keeps the scheduler's time slice, so a fiber that only computes cannot keep the replay's carrier to itself. A fiber that comes to an ordered operation before its turn is set aside before the operation has any effect another fiber or the outside could see, and without holding the carrier, which goes on running the fibers that can run and delivers the recorded timeouts and other outside events in their recorded order. When no fiber can run and the next recorded operation cannot be made, the replay stops with "diverged at operation N" instead of waiting. This finds a replay that cannot go on, beside the other divergences told below, which are found when an operation or its result differs. It cannot find every computation that runs for ever: a fiber that computes without end and never comes to its next operation keeps the replay running, as it would keep the program running, and is stopped by hand.

A run is reproduced by its inputs and by the order of those operations, without recording memory. What is not a single point in that order is recorded as an **input**, with its result: `count`, `isEmpty` and iteration of a thread-safe collection, which 28.4 defines as readings; the seed of hashing; identity hashes and the order `locked(a, b)` chose; the part of a striped `Counter` a fiber adds to; the number of cores; evictions under memory pressure and the entries a `WeakMap` loses; what the runtime reports about itself (`runtime.stats()` and the like). The moments the cycle collector runs destructors in a fiber are not an input: each fiber counts its own candidates, so in the same build they follow from the fiber's own steps.

**What is recorded.** `dovy run --record prog.dovy`, with no file named, records into `prog.dovytrace`; `dovy run --record FILE prog.dovy` names the file. A program recorded or replayed is built for recording, so that its atomic operations can be seen; a run that is not recorded is built as before.

| Part | Recorded | Replayed |
|---|---|---|
| Inputs | The arguments, each environment variable read, each reading of a clock, each value from a random source, the signals the system sent, and the inputs listed above | The program reads the recorded values |
| Order | The order of the ordered operations, the timeouts that fired and the deadlock of a program whose fibers all wait | The scheduler runs the fibers, on one carrier, so that the same order results. A timeout fires at its place in the order, not by the clock |
| The outside | The result of each operation of `fs`, `net` and `os` of the standard library, and each line of the console: the bytes read, the count written, the error; a signature or an encryption that draws a random value | Those operations touch nothing and return what was recorded: no file is read or written, no connection made, no program started |
| Simulations | A test clock and a simulated cluster ([19.9](19-testing.md#199-concurrency-in-tests)): the readings of the virtual clock, and the messages between the nodes, which are ordered operations | The replay simulates nothing and gives what was recorded |
| C functions | The result of each call of a C function declared `writes = false` (below) | The function is not called |

- The bytes a program writes are in the digest of the operation, so a replay that would write others diverges there. What the program writes to its own output and error output, by `print` or through `fs.stdout()`, is shown again; what a program it started wrote there itself is not, since it is not started.
- A parallel loop ([14](14-numerics-and-ai.md)) runs its parts one after another while it is recorded or replayed. Its parts write nothing another part writes, so the result is the same.
- A recording made with another number of carriers (`DOVY_THREADS`) replays without that variable: the variables that only tune the runtime are not part of the build.

**C functions.** The compiler cannot see what a C function does to memory, so a call of one ends the recording, unless its declaration says that it is only a reading:

```kotlin dovy
@Foreign("abs", writes = false)
unsafe fun cAbs(n: c.Int): c.Int
```

`writes = false` says that the C function writes no memory of the program's and calls no Dovy function back. A recording then holds its result, and a replay gives it back without calling C. Like the rest of an `unsafe` declaration, the compiler trusts it. What it can check, it does, at the declaration: the result is `Unit`, a number, a `Bool`, a `Char` or a C enum, since an address or a structure from a function that was not called would hold nothing; no parameter is a function C can call; and `writes` is written `true` or `false`. In a run that is not recorded the argument changes nothing.

**What a recording never claims.**

- **Unsupported operations are reported, not guessed.** A run that reaches something no recording can hold (an atomic operation with another memory order, `Relaxed`, `Acquire` or `Release`, whose results no single order of operations explains; a platform thread of 11.8, which the fiber scheduler does not order; an `unsafe` block that shares memory between fibers; a call of a C function that is not declared `writes = false`; memory mapped from a file; a device) is recorded with a mark at that point: the mark is the recording's last entry, nothing of the run after it is written, the program goes on as if it were not recorded, and `dovy run --record` names the operation and its place when the program ends. `dovy replay` stops there with the operation and its line: "replay is exact up to here". It never continues as if it were exact.
- **A replay that diverges says so.** Each recorded operation carries its kind, its fiber, its object, and a digest of its arguments and of its result, so that two writes of the same length with different bytes are told apart. The result is the one the program is given, never where the runtime keeps it: no address enters a digest or a comparison, and an operation whose result the order fixes, as an atomic step's, is compared by its kind, its place and the outcome recorded with it. The digest is keyed, as for secrets below: the key is random, made for each recording and written to `FILE.key` beside it, readable by its owner only and never inside the recording, so that the digest of a hidden setting cannot be checked against guesses without the key. That is all the key protects: the inputs, outputs and behaviour a recording holds can still tell a secret. A replay needs the key and stops at the start without it. The recording holds the digest of a fixed text under its key, so a key that is not the recording's is told apart from a divergence and refused at the start, by name. An object is named by its number in the recording, not by its bytes or its address. A replay whose next operation or result differs stops with "diverged at operation N", which means a different build or an unsupported operation that was missed. The recording names its build, and `dovy replay` refuses another one; a program built for recording is another build than the same sources built for an ordinary run.
- **Secrets.** The settings of a configuration type marked `@Hidden` ([24.3](24-conveniences.md#243-configuration)) are not in the recording, which holds a keyed digest of each. That covers each place the configuration reads them from: an environment variable, a file of the secrets directory, a `${env:...}` or `${file:...}` in a hidden setting, and the `.env` file, as a whole. It also covers an option of the command line, `--login.password=VALUE` or `--login.password VALUE`: the recording keeps the option and leaves its value out when a key of it is the name of a field marked `@Hidden` or `@Skip`, in the program or a package it imports, or when it gives whole a setting that holds one, whichever type reads it. An option that the configuration refuses may be a secret under a wrong name, so its value is left out too: under the root of a configuration type that holds a hidden setting, any key that is none of its settings, as in `--login.pasword=VALUE`. In a replay the program has its arguments whole, with the values of the file below. A replay never performs a real operation, not even to read a secret again, so it takes them from a file:

  ```bash
  dovy replay prog.dovytrace --secrets mine.txt
  ```

  ```text
  APP_DATABASE_PASSWORD=hunter2
  /run/secrets/tls-key=@tls-key.pem
  --login.password=hunter3
  ```

  Each line gives a variable, a file or an option by the name the program read it under, then its value, or `@` and a file that holds it, beside this one. The replay checks each value against its digest. Without `--secrets` it runs up to the first secret, stops there and names it, so that is how to learn which ones a recording needs.

  That is the whole of what is left out. A secret that enters as ordinary input, an environment variable read by hand, a hidden setting written in a configuration file, an option whose misspelled key is outside the root of the configuration (`--logn.pasword`), or a password in the bytes of a request, is recorded as those bytes. So a recording is written readable by its owner only, is treated like a core file, and `--record-key FILE` encrypts it (below). The three files are apart and none stands for another: `FILE.key` checks digests, `--secrets FILE` gives the hidden settings, `--record-key FILE` reads an encrypted recording.
- **Encryption.** `dovy run --record --record-key my.key prog.dovy` encrypts the recording with the 32 bytes of `my.key`, and `dovy replay prog.dovytrace --record-key my.key` reads it. When there is no such file, `dovy run` makes it, with a new random key that its owner only can read; a file that is there is never written, so one key serves any number of recordings. The recording is encrypted part by part as it is written, with ChaCha20-Poly1305: nothing of it is on the disk in clear, a program that is killed leaves a recording that can be replayed up to there, and a recording that was changed, or a key that is not its own, is refused by name. Keep the key apart from the recording: whoever has both reads it.
- **Size and cost.** An ordered operation takes about 4 to 6 bytes, a reading of the clock 20, another input about 12 to 20 and its value. On an Apple M5 Pro, in release builds, a program that only computes takes the same processor time recorded or not; taking and releasing a lock takes about 0.1 microseconds more for each of the two; reading a file of 4 KB takes 16 microseconds more, since the bytes go to the recording too. A program that does little but take locks or read files therefore uses about twice the processor time while it is recorded. `--record-limit SIZE` stops the recording when it reaches that size, and the recording says so: the replay is exact up to that point and ends there. Nothing is dropped from the start, since starting a replay later would need a copy of the whole memory, which a recording does not hold.

`dovy replay --until N` stops at the Nth ordered operation, under the debugger if asked. Going back is running the replay again to an earlier number.

## 33.5 Compatibility checked by the compiler

`dovy check --compatibility TAG` compares a package's public API with an earlier version, given by its tag or its number (`1.4.0`), and gives each difference a verdict. Nothing is changed or released. `dovy release` makes the same comparison with the last version, and refuses a breaking change without the version that chapter 12 asks for: the major one, or the minor one before 1.0 ([26.1](26-evolution.md#261-what-is-versioned), [12](12-modules-and-packages.md)).

```kotlin dovy
// 1.4.0
pub fun price(n: Int): String = "${n * 2} EUR"

pub fun top(a: Int, b: Int): Int = if a > b then a else b

pub enum State { Open, Closed }
```

```kotlin dovy
// now
pub fun price(n: Int): String {
    sleep(1ms)
    return "${n * 2} EUR"
}

pub fun top(a: Int, b: Int): Int {
    require(a >= 0)
    return if a > b then a else b
}

pub enum State { Open, Closed, Lost }

@NoAlloc
pub fun half(n: Int): Int = n / 2
```

```text
$ dovy check --compatibility 1.4.0
breaking     price: may now park: price → `sleep`
             a caller that holds a lock, or is marked `@NoSuspend`, stops compiling
note         State.Lost: added
             a `match` that names every case, with no `else`, stops compiling
note         price: may now copy a buffer: it calls a function value, which may copy anything (price → sleep → ContextKey.get)
             a caller marked `@NoCopy` stops compiling
note         top: may now fail: top → a failed `require` (src/shop.dovy:8)
             a caller marked `@NoFail` stops compiling
compatible   half: added
1 breaking change: the next version is 2.0.0
compared: signatures, annotations, contracts, and which functions park, take a lock, allocate, fail or copy a buffer; not what they compute
```

**What is compared.** Every `pub` and `protected` declaration under `src/`, tests left out: functions, types and their members, properties, constants, the members of `extend` blocks, and each trait an `extend` block implements when both the type and the trait can be named from outside. A type removed is one difference, not one for each of its members. A type that is not public counts too when a caller can hold a value of it: a public type extends it, a public function gives it, a public field holds it, or a function type a caller writes takes it. Its public members are compared as the others are, under its own name, and the report says through which public declaration callers have them. Its constructor and its other members are out of reach, and a private type that only appears as a parameter is the package's own affair. Four things are read of each:

- **Its signature**, types and nullability included. A declaration removed or with another signature is breaking.
- **The annotations that promise or ask something**, by the table below. Another annotation that differs is a changed signature. `@Deprecated` and `@Suppress` are always compatible, and so are `@Cold`, `@Inline` and `@NoInline`, which only say how a function is compiled.
- **What its body may do** ([11.6](11-concurrency.md#116-shared-class)): park, take a lock, allocate, fail, copy a buffer that `@NoCopy` would refuse, or do one of these as a parameter does. Both versions are checked for it from their source; the old one is written to a temporary directory, and the repository is left as it is. Locks of the standard prelude are left out, since none is held while a program's code runs.
- **What a caller does with a value and writes no call for**: letting go of it, which runs the `close()` of what it holds, showing it, `==` and `<`, using it as the key of a map, giving it to another task, a `for` over it. The answer depends on types that no signature shows, so the tool asks the compiler: each version is checked with a small function for each of these. One that may newly park or take a lock is breaking, and so is one that no longer compiles.

**What is built.** All of the above, in both compilers, and the condition of a `pub` type, for the conditions that [32.16](32-facts.md#3216-what-is-built) reads: comparisons of `it` or `it.count` with constants, a flag, a value that may be null, a predicate. So are the `requires` and `ensures` of a function, a method, a trait method and an `open` method, for the clauses 32.16 reads, wherever the type with the condition is written: on a parameter, a result or a field, inside `List<Port>`, or in a function type. A type alias or a predicate that is not public is compared when something public names it. Of the row of notes, a function that newly may allocate, fail or copy a buffer is told; what newly happens to a parameter or a result is told only where it makes the function itself copy. Allocating and failing are known of a function the lowered program holds code of: a generic one that nothing in the package calls is left out.

**Conditions and contracts.** With chapter 32 a signature also carries conditions, and a changed one is not always breaking:

```kotlin dovy
// 1.4.0
pub type Port = Int where it in 1..65535
```

```text
breaking     net/Port: the condition changed from `it in 1..65535` to `it in 1024..65535`
             a caller that passes 1 compiled and is now refused
```

**The rule for a condition.** Let *old* and *new* be the two conditions on the same thing. "*a* implies *b*" is decided by the procedure of [32.9](32-facts.md#329-what-is-proved), so every compiler gives the same answer, and it has three outcomes: proved, disproved, and not decided.

**What is assumed.** An implication is asked under the *standing assumptions*, and a witness must meet them too, so that no value a legal caller could never produce decides anything: the conditions of the types of every place named, `count >= 0` for every count, and the relations 32.6 gives between a place, its value on entry and the result. For an `ensures`, the old `requires` is assumed as well: the question is whether the old `requires` and the new `ensures` imply the old `ensures`. With `requires x >= 0` unchanged, `ensures result >= 0` becoming `ensures result >= x` is compatible, and `x = -1` is not a witness against it.

**Disproved needs a witness, found by a fixed search.** 32.9 proves; it does not produce a value when it fails. So when "*a* implies *b*" is not proved, the tool looks for values of the places that meet the assumptions and *a*, and not *b*. The search is fixed in every detail, so that every compiler reaches the same verdict:

1. It applies only when the assumptions and both conditions are built from comparisons of integers and counts, from flags, and from tests for null. A flag, and whether a place holds null, is a place with the values 0 and 1. For floats, enum cases, type tests and opaque conditions there is no search: a proof gives compatible, and anything else is not decided.
2. The places are numbered once for the two versions together, by 32.9's rule, reading in this order, and a place keeps the first number it gets: the old condition; the new condition; then the standing assumptions, which are the old `requires` clauses in the order they are declared, the type conditions of the parameters in the order of the parameters and then of the result, and last the other assumptions (`count >= 0`, the relations of 32.6), parameter by parameter in the same order and then the result.
3. The candidates of a place are a set: each constant that a written comparison names for it, in the assumptions or either condition (declared type conditions and contracts included), read with the places on one side and the number on the other and divided by the factor of the place, rounded down (`3 * x != 21` names 7), that constant plus one and minus one, zero, and the two ends of its base type. The bounds a built-in integer type has by itself (32.9) give those two ends only, with no neighbours. Values outside the base type are dropped, duplicates count once, and the set is sorted in increasing order. An `Int` parameter compared only with 0 and 1 has exactly six candidates: the least `Int`, -1, 0, 1, 2 and the greatest `Int`.
4. Assignments are tried in lexicographic order of the places' numbers, the highest-numbered place changing fastest. Each complete assignment counts as one, whether or not it meets the assumptions, and the search stops after 4,096.
5. Each is checked by evaluating the assumptions and both conditions in exact integers. The first that meets the assumptions and *a*, and not *b*, is the witness, printed in the report ("a caller that passes 1").

With no proof and no witness the outcome is not decided.

- All the `requires` of a function are compared as one condition, their conjunction, and so are its `ensures`. What counts is the meaning, not the number of clauses: a clause that is added and already follows from the others, or a redundant one that is removed, is compatible when that is proved.
- A clause joined by `and` is read as its parts, so that one part that cannot be decided does not hide what the others say.
- A predicate is the same when it has the same full name and is applied to the same arguments. The metadata holds a digest of each predicate's body and of the functions it calls; when one differs, the outcome is not decided. The report says so once, under the name of the predicate, and not at each condition that calls it.

| Change | Verdict |
|---|---|
| The `requires` of a function | Compatible when *old* implies *new* is proved: everything a caller could pass is still accepted (a weaker one, or an added clause that the old ones imply). Breaking when a witness shows a call that was accepted and no longer is |
| The `ensures` of a function | Compatible when, under the old `requires`, *new* implies *old* is proved: everything a caller could rely on still holds (a stronger one, or a removed clause that the others imply). Breaking when a witness shows a result the new contract allows and the old one did not |
| The type named for a parameter, a result or a field (`Int` to `Port`, or back) | Breaking, as any changed signature: the type of a result is inferred into callers' variables, and `var xs = [f()]` passed as `inout List<Int>` stops compiling when `f` returns a `Port` ([32.2](32-facts.md#322-types-with-a-condition)) |
| The condition of a `pub` type alias | Compatible only when both hold: callers build values of it and read values of it. The `Port` above is breaking |
| An opaque condition ([32.7](32-facts.md#327-opaque-conditions)) | Compatible when it is the same predicate, by name, in the same position. Whether a predicate whose body changed still means the same is not decided |
| A contract of a trait method or an `open` method | As a parameter and a result for callers, and the reverse for implementers and overriders, who must now meet it: compatible only when both implications hold each way |
| The summary: newly may park, a new lock, a new lock order | Breaking, as 11.6 already says |
| The summary: newly may fail, may allocate, may copy; a parameter that newly may be kept; a result that no longer returns a fresh buffer; an `inout` parameter no longer kept held once | A **note**, not breaking, for a function that is not marked: a package that uses no annotation is not made to change its major version by a new `+`. The note names the callers' annotations it can break (`@NoFail`, `@NoAlloc`, `@NoCopy`). This is a choice with a price, stated here: a minor version of a package can make a marked caller of an unmarked function stop compiling, and that caller then changes its source. A function that wants to promise it marks itself, and then the change is breaking |
| `@NoFail`, `@NoAlloc`, `@NoSuspend`, `@NoCopy` on a `pub` function | Removing one is breaking. Adding one is compatible, with two exceptions that are breaking: on a trait method or an `open` method, whose implementations and overrides in other packages must now meet it; and `@NoCopy` on a function with an `inout` collection or string parameter, which moves a copy to its callers |
| `@Live` on a method (33.2) | Adding it is breaking: a caller can now be refused. Removing it is compatible |
| `@MustConsume` on a type, `@Consumes` on a method | Adding `@MustConsume` is breaking. Removing `@Consumes` from a method of a `@MustConsume` type is breaking. Adding `@Consumes` is breaking when the type has a `@Live` method, since a call after it can now be refused, and compatible otherwise. Removing `@MustConsume` is compatible |
| A method added to a `pub` trait with no default body, or one that loses its default body | Breaking: every implementation in another package that does not write it stops compiling |
| A default body given to a method or a property of a `pub` trait that had none | Breaking: every implementation in another package now replaces a default, and must say `override` |
| What a caller does with a value and writes no call for | Breaking when it newly may park or takes a new lock, or when it no longer compiles: a type that was the key of a map and has no `==` any more. A note when it newly may allocate or fail |
| A trait an `extend` block no longer implements for a type, or implements for fewer (`extend<T> List<T>: Show` becoming `extend<T: Ord> List<T>: Show`) | Breaking: a value used as that trait stops compiling. One newly implemented is compatible |
| A case added to a `pub` enum | A **note**: a `match` in another package that names every case, with no `else`, stops compiling ([8.2](08-control-flow.md#82-match)). It is not breaking, so that an enum can grow in a minor version, as it could before |
| Any other declaration added | Compatible |
| Anything else that differs | Breaking, as chapter 12 says of a changed signature |

**Three verdicts, and notes.** Each difference is `breaking`, `compatible`, or `not decided` with the reason, such as an old version that does not compile here. `dovy release` refuses `breaking` without the version it needs. It refuses `not decided` too, unless the release answers for it with `--compatible NAME`, where NAME is the one the report gives: the author's word, which goes into the message of the version's tag for users to read. A note refuses nothing, and goes into the tag's message too.

**What it does not check.** What a function computes: one that returns different values is compatible as far as the tool can tell, and the report says so on its last line. Performance and layout are outside the guarantee already (26.3).

## 33.6 What is left out on purpose

| Left out | Why |
|---|---|
| Typestate in types (`File<Open>`, `File<Closed>`) | It needs a type per state and ownership of the object to change its type. 33.2 gets the certain cases from one annotation on the type's methods |
| Refusing every use of a finished object | Reading it, comparing it and closing it again are correct and common. Only what its author marks is refused |
| Counts and copies of large values as rules | They depend on each compiler's optimizations; they are shown, and decide nothing |
| Removing the run-time state check of a resource | It would need proof that no alias finished the object; that is ownership, which `@NoCount` ([10.15](10-memory.md#1015-nocount-no-reference-counting-proved)) proves of a function and not of an object |
| An estimate in bytes or nanoseconds in `--costs` | It depends on the run. The report says what happens and what it grows with |
| `@NoCopy` refusing growth | Growth is an allocation; one annotation per thing refused |
| Deadlock and starvation detection in `check-then-act` | Lock-order cycles are already errors (11.6); the rest needs the meaning of the program |
| Replaying unsafe code that shares memory | Its interleavings are not ordered by the operations a recording holds |
| Behavioural compatibility beyond contracts | Not decidable; contracts are what a package promised |

## 33.7 How each addition meets the design rules

| Principle | Costs, `@NoCopy` | Live methods | `check-then-act` | Recorded runs | Compatibility |
|---|---|---|---|---|---|
| Readability | Nothing is added to code that does not ask | Nothing is written | Nothing is written | Nothing is written | Nothing is written |
| Writability | One annotation, where wanted | One annotation for a type's author, none for its users | The fix is one call | One flag | One command |
| Understandability | Four words with fixed meanings | "Certainly finished on every path, and the method says it needs a live object" is the whole rule | Five conditions, all visible at the place | Exact, or stopped with the reason | Two implications |
| Safety | Removes nothing | A certain violation of the declared requirement becomes a compile error; every run-time check stays | Finds a wrong program that has no data race | Never replays wrongly in silence | A narrowed condition cannot ship as a minor version |
| Performance | Hidden copies are named, and refused on request | No cost | No cost | No cost unless recording | No cost |
| Consistency | `@NoCopy` is proved like `@NoAlloc` | The analysis of `@MustConsume`, read the other way | The lint of 11.6 and the operations of 28.4 | The model of 11.8 and the simulation of 19.9 | The procedure of 32.9 |
| Verifiability | The lines that decide anything are the same in every compiler | The error names the line that finished it | The warning names both lines | Divergence is detected | Every difference has a verdict and a reason |

The governing rule: each addition is paid for by the compiler and the tools. A program that uses none of them is written exactly as before.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
