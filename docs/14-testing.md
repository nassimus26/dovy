# Testing

Tests are part of the language: a `test` block sits next to the code it checks, and `dovy test` finds, builds and runs every test in parallel. Test code sees the private members of its own package, so nothing has to be made public to be tested, and none of it is part of a normal build.

This guide walks through a small project with its tests, then covers assertions, the test runner, line coverage, time you control, concurrent code, services and clusters, and the habits that keep a test suite fast and trustworthy. The project and its commands below are part of the compiler's test suite: each `dovy` command prints what is shown.

## Tests next to the code

A project's tests live in three places, and none of them is part of a normal build:

- `test "name" { }` blocks in any source file, next to the code they check;
- files whose names end in `_test.dovy`, for longer tests of the same package;
- the `tests/` directory of the project, for tests that use the package from outside, through its public API only.

Here is a package that keeps stock levels, with its tests beside it. `Stock` is a `shared class`, so the last test can hammer it from eight fibers at once:

```kotlin dovy
// file: shop/src/stock/stock.dovy

pub value Item(pub sku: String, pub count: Int)

pub enum StockError { Unknown(sku: String), Short(sku: String, missing: Int) }

pub shared class Stock {
    var levels: Map<String, Int> = [:]

    pub fun add(sku: String, n: Int) {
        levels[sku] = (levels[sku] ?? 0) + n
    }

    pub fun reserve(sku: String, n: Int): Result<Int, StockError> {
        let have = levels[sku] ?? return Err(StockError.Unknown(sku))
        if have < n {
            return Err(StockError.Short(sku, n - have))
        }
        levels[sku] = have - n
        return Ok(have - n)
    }

    pub fun level(sku: String): Int = levels[sku] ?? 0
}

pub fun restockNeeded(count: Int, minimum: Int): Int = if count >= minimum { 0 } else { minimum * 2 - count }

test "reserving takes from the level" {
    let s = Stock()
    s.add("pen", 10)
    assert s.reserve("pen", 3) == Ok(7)
    assert s.level("pen") == 7
}

test "reserving more than the level fails and changes nothing" {
    let s = Stock()
    s.add("pen", 2)
    assert s.reserve("pen", 5) == Err(StockError.Short("pen", 3))
    assert s.reserve("ink", 1) == Err(StockError.Unknown("ink"))
    assert s.level("pen") == 2
}

test "restocking, case by case" {
    let cases = [(10, 5, 0), (5, 5, 0), (4, 5, 6), (0, 5, 10)]
    for (count, minimum, expected) in cases {
        assert restockNeeded(count, minimum) == expected
    }
}

test "many fibers reserving never oversell" {
    let s = Stock()
    s.add("pen", 100)
    var tasks: List<Task<Int>> = []
    for i in 0..<8 {
        tasks.add(async {
            var got = 0
            for j in 0..<20 {
                if s.reserve("pen", 1).ok() != null {
                    got += 1
                }
            }
            got
        })
    }
    var total = 0
    for t in tasks {
        total += await t
    }
    assert total == 100
    assert s.level("pen") == 0
}
```

```kotlin dovy
// file: shop/src/main.dovy
import stock.{Stock}

fun main() {
    let s = Stock()
    s.add("pen", 10)
    print(s.reserve("pen", 4))
    print(s.reserve("pen", 9))
}
```

```text
shop$ dovy run
Ok(6)
Err(Short(sku=pen, missing=3))
```

What the tests show:

- **`assert` takes any condition.** When it fails, the report shows the expression and, for `==`, both sides.
- **Results and enums compare with `==`**, so a test states the exact error it expects: `Err(StockError.Short("pen", 3))`, not just "some error".
- **Table tests are loops.** The cases are data, a tuple per case, and the failure report says which assertion failed with which values.
- **Concurrent tests count, they do not watch.** The last test does not try to observe an interleaving; it checks the invariant that must hold under every interleaving: 100 pens, never more reserved.

## Time you control

Code that reads the clock or sleeps is hard to test against a real clock: the test is slow, and it fails when the machine is busy. Inside `TestClock().run { }`, `sleep`, `timeout`, `Instant.now()`, cache expiry, retry back-off, rate limits, circuit breakers and scheduled jobs all read a clock that moves only when the test calls `clock.advance(d)`. Fifteen minutes pass in microseconds, and every run does the same thing: `advance` returns once every task the clock woke waits again, however long its work takes. The second file of the package holds stock for a customer and lets the hold lapse; its first version also has a test with a wrong expectation:

```kotlin dovy
// file: shop/src/stock/holds.dovy
// A hold keeps stock aside for a customer, and lapses after 15 minutes.
import dovy.time.{Instant}

pub shared class Holds {
    var until: Map<String, Instant> = [:]

    pub fun hold(customer: String) {
        until[customer] = Instant.now() + 15min
    }

    pub fun active(customer: String): Bool {
        let end = until[customer] ?? return false
        return Instant.now() < end
    }
}

test "a hold lapses after 15 minutes" {
    let clock = TestClock()
    clock.run {
        let holds = Holds()
        holds.hold("ada")
        clock.advance(14min)
        assert holds.active("ada")
        clock.advance(1min)
        assert not holds.active("ada")
    }
}

test "a wrong expectation, to see the report" {
    assert restockNeeded(4, 5) == 5
}
```

`dovy test` runs every test of the project, one per core, and reports each failure with the assertion, both sides and the line:

```text
FAIL test "a wrong expectation, to see the report" (src/stock/holds.dovy, 0 ms)
  assertion failed: restockNeeded(4, 5) == 5
    left:  6
    right: 5
    at test "a wrong expectation, to see the report"  src/stock/holds.dovy:31

test result: FAILED. 5 passed, 1 failed; 0.01 s
```

The expectation was wrong (4 below a minimum of 5 needs 6 to reach twice the minimum), so the test goes, and the run is green:

```kotlin dovy
// file: shop/src/stock/holds.dovy
// A hold keeps stock aside for a customer, and lapses after 15 minutes.
import dovy.time.{Instant}

pub shared class Holds {
    var until: Map<String, Instant> = [:]

    pub fun hold(customer: String) {
        until[customer] = Instant.now() + 15min
    }

    pub fun active(customer: String): Bool {
        let end = until[customer] ?? return false
        return Instant.now() < end
    }
}

test "a hold lapses after 15 minutes" {
    let clock = TestClock()
    clock.run {
        let holds = Holds()
        holds.hold("ada")
        clock.advance(14min)
        assert holds.active("ada")
        clock.advance(1min)
        assert not holds.active("ada")
    }
}
```

```text
shop$ dovy test
test result: ok. 5 passed, 0 failed
```

Each test also has `test`, its own set of fakes. `test.clock` is a `TestClock` already in place for the whole test, from the first time the test asks for it, so `let clock = test.clock` at the top does what `TestClock().run { }` does without the block; `test.realClock()` puts the real one back. A test that never asks keeps the real clock. With `import dovy.sql.{database, conflict}`, `test.database()` gives the test a database of its own, in memory, with the project's migrations applied, and `test.conflict(db)` makes the next write through it fail with a conflict, so the code that retries or reports it is tested:

```kotlin dovy no-run
test "a lapsed hold frees the stock" {
    let clock = test.clock
    let db = test.database()
    // ... hold stock, then:
    clock.advance(16min)
}
```

`test.env` changes the environment the test sees: `set`, `remove` and `clear` hide the process's variables from `os.env`, configuration sources and the programs the test starts, for this test alone. `test.random(seed = 42)` makes the test's randomness repeat: `math.Random()` without a seed, `Uuid.v4()` and `Uuid.v7()` draw from one sequence started by the seed (and `crypto.random` too with `crypto = true`), so a test that fails fails the same way next time:

```kotlin dovy no-run
test "the port comes from the environment" {
    test.env.set("PORT", "9090")
    test.random(seed = 42)
    assert loadSettings().port == 9090
}
```

A test never reaches another machine by accident: connections and name lookups for anything but the test's own machine are refused unless `test.network.allow("host:port")` lets them through, and `test.network.refuse(...)` takes down one more, to test what happens when a service is gone. `test.http.on(method, url)` answers HTTP requests in place of the server, for `http.send`, `http.Client` and the typed clients of `@HttpClient`, and `test.http.requests` lists what the code sent. With `import dovy.fs.{disk, realDisk}`, `test.disk` gives the test an empty disk in memory, so files it writes are its own:

```kotlin dovy no-run
test "rates come from the provider" {
    test.http.on("GET", "https://rates.example.com/eur").returns(200, "{\"usd\": 1.1}")
    test.disk.write("conf/app.toml", "currency = \"EUR\"\n")
    assert currentRate()? == 1.1
    assert test.http.requests.count == 1
}
```

## Mocks, spies and stubs

A test of one class should not need the mail server, the database and the tax service that class talks to. A *test double* stands in for one of them: it answers what the test says, and remembers how it was called. The compiler generates doubles from the real declarations, so a double always has the methods, the parameters and the result types of what it replaces, and a stub that no longer matches the code is a compile error, not a test that passes for the wrong reason.

| Write | To get |
|---|---|
| `mock<Mailer>()` | An object that is a `Mailer`, does nothing real, and records every call |
| `spy(Ledger())` | The real object, which records every call and can be given answers |
| `stub(vatPercent) { country -> Ok(10) }` | Another body for a function, until the test ends |
| `stub(taxService, "http://...")` | Another value for a `lazy let`, until the test ends |
| `http.StubServer.start()` | A real HTTP server on a free port, which answers what the test says |

`mock`, `spy` and `stub` exist only in test code: a `test` block, or a function of a file whose name ends in `_test.dovy`. A normal build has none of them, and no code to support them.

The program for this part charges a customer: it asks a tax service for the rate, writes the payment in a ledger and sends a receipt.

```kotlin dovy
// file: billing/src/main.dovy
import dovy.http

internal trait Mailer {
    fun send(to: String, text: String): Result<Unit>
}

internal value BadAddress(text: String) : Error {
    get message = "not an address: $text"
}

internal class Ledger {
    var paid: Map<String, Int> = [:]

    pub fun record(customer: String, cents: Int) {
        paid[customer] = total(customer) + cents
    }

    pub fun total(customer: String): Int = paid[customer] ?? 0
}

internal lazy let taxService: String = "https://tax.example.com"

internal fun vatPercent(country: String): Result<Int> {
    let answer = http.get("$taxService/vat/$country")?
    return Ok(answer.body.decodeUtf8()?.toInt() ?? 0)
}

internal class Billing(mailer: any Mailer, ledger: Ledger) {
    pub fun charge(customer: String, cents: Int): Result<Int> {
        let vat = vatPercent("fr").ok() ?? 20
        let total = cents + cents * vat / 100
        ledger.record(customer, total)
        mailer.send(customer, "You paid $total cents")?
        return Ok(total)
    }
}

fun main() {
    print(vatPercent("fr").ok() ?? 20)
}
```

### A mock stands in for a trait

`mock<Mailer>()` makes an object that can go wherever an `any Mailer` is expected. `returns` gives the answer of one of its methods, named as `Mailer.send`, and `calls` gives the calls it received, each a value with one field per parameter:

```kotlin dovy
// file: billing/src/mailer_test.dovy
test "a charge sends a receipt" {
    let mailer = mock<Mailer>()
    mailer.returns(Mailer.send, Ok(()))
    let billing = Billing(mailer, Ledger())

    assert billing.charge("ada@example.com", 1000)? == 1200

    let sent = mailer.calls(Mailer.send)
    assert sent.count == 1
    assert sent[0].to == "ada@example.com"
    assert sent[0].text == "You paid 1200 cents"
}

test "a mail that cannot be sent fails the charge" {
    let mailer = mock<Mailer>()
    mailer.returns(Mailer.send, Ok(()))
    mailer.fails(Mailer.send, "the mail server is down", where = { it.to.endsWith("@down.example") })
    let billing = Billing(mailer, Ledger())

    assert billing.charge("ada@example.com", 1000).ok() == 1200
    let r = catchFailure { billing.charge("bob@down.example", 1000) }
    assert r.ok() == null
}

test "an answer computed from the call" {
    let mailer = mock<Mailer>()
    mailer.answers(Mailer.send) { call ->
        if call.to.contains("@") { Ok(()) } else { Err(BadAddress(call.to)) }
    }
    assert mailer.send("ada@example.com", "hello").ok() != null
    assert mailer.send("ada", "hello").ok() == null
}

test "a strict mock refuses what the test did not plan" {
    let strict = mock<Mailer>()
    let r = catchFailure { strict.send("ada@example.com", "hello") }
    assert r.ok() == null

    let relaxed = mock<Mailer>(relaxed = true)
    assert relaxed.send("ada@example.com", "hello").ok() != null
}
```

- **`returns(Mailer.send, value)`** answers every call with the value. The value has the method's result type, checked by the compiler.
- **`fails(Mailer.send, "message")`** makes the call fail, as a bug in the real one would.
- **`answers(Mailer.send) { call -> ... }`** computes the answer from the call's arguments.
- **`where = { ... }`** on any of the three keeps the answer for the calls it accepts. The last matching answer given wins, so a general answer comes first and the special cases after it.
- **A mock is strict.** A call the test gave no answer for fails, and the message names the method, its arguments and what to write. `mock<Mailer>(relaxed = true)` answers such calls with an empty value instead: `0`, `false`, `""`, an empty collection, `null`, `Ok(...)` of one of those.
- **`calls()`** without a method lists every call with the method's name; `assertNoOtherCalls()` fails if the mock received a call no `calls(...)` of the test looked at.

### Classes, and spies

A class is mocked the same way, whether or not it is `open`: `mock<Ledger>()` is a `Ledger`, so it goes wherever a `Ledger` is expected, and its methods answer what the test says. Its `init` blocks do not run.

A spy is the real thing, observed. `spy(Ledger())` returns the ledger it was given: its methods run as written and are recorded, and a method given an answer with `returns`, `fails` or `answers` uses it instead. `assertCallOrder` takes calls of any doubles and checks they happened in that order:

```kotlin dovy
// file: billing/src/ledger_test.dovy
test "the ledger is asked once per charge" {
    let ledger = spy(Ledger())
    let mailer = mock<Mailer>(relaxed = true)
    let billing = Billing(mailer, ledger)

    billing.charge("ada@example.com", 1000)?

    assert ledger.total("ada@example.com") == 1200
    assert ledger.calls(Ledger.record).count == 1
    assert ledger.calls(Ledger.record)[0].cents == 1200
    assertCallOrder(ledger.calls(Ledger.record), mailer.calls(Mailer.send))
}

test "a mock of a class answers what the test says" {
    let ledger = mock<Ledger>()
    ledger.returns(Ledger.total, 5000)
    assert ledger.total("ada@example.com") == 5000
    assert ledger.calls(Ledger.total)[0].customer == "ada@example.com"
    ledger.assertNoOtherCalls()
}
```

Values and enums are never mocked: they are data, and a test builds a real one.

### Stubs, and a stand-in HTTP server

`stub(f) { ... }` replaces the body of a top-level function for the rest of the test, in the test and in every task it starts; `stub(name, value)` does the same for a `lazy let`. The next test sees the real ones again.

When the code under test makes HTTP calls, `http.StubServer` is the service it calls: a real server on this machine, on a free port, so the request goes through the client, the network and the parsing the real one would. `on(method, path)` says which request gets which answer, and `requests` lists what arrived:

```kotlin dovy
// file: billing/src/vat_test.dovy
import dovy.http.{StubServer}

test "the rate of the tax service is applied" {
    stub(vatPercent) { country -> Ok(10) }
    let billing = Billing(mock<Mailer>(relaxed = true), Ledger())
    assert billing.charge("ada@example.com", 1000)? == 1100
}

test "the tax service is asked for the country" {
    use tax = StubServer.start()?
    tax.on("GET", "/vat/fr").returns(200, "20")
    tax.on("GET", "/vat/de").returns(503)
    tax.on("GET", "/vat/it").returns(200, "22").after(50ms)
    tax.on("GET", "/vat/es").fails()
    stub(taxService, tax.url)

    assert vatPercent("fr")? == 20
    assert vatPercent("it")? == 22
    assert vatPercent("es").ok() == null
    assert tax.requests.count == 3
    assert tax.requests[0].path == "/vat/fr"
    assert tax.requestsTo("GET", "/vat/de").count == 0
}
```

| On a `StubServer` | What it does |
|---|---|
| `StubServer.start()` | Starts it on a free port (`port`, `url`); `use` closes it at the end of the test |
| `on("GET", "/vat/fr")` | Names the requests of a method and a path; a path ending in `*` takes every path that starts like it, and `on("*", ...)` any method. The last rule given that matches answers |
| `.returns(200, "20", headers = [...])` | The status, the body and the headers of the answer |
| `.after(50ms)` | Waits before answering, to test a timeout |
| `.fails()` | Closes the connection without an answer, as a server that crashed does |
| `.calls` | How many requests that rule answered |
| `requests`, `requestsTo("GET", "/vat/fr")` | The requests received, with `method`, `path`, `query`, `headers` and the body |
| `unmatched` | The requests no rule answered; they get a 404 |

```text
billing$ dovy test
test result: ok. 8 passed, 0 failed
```

`test.http.on(...)` (above) answers without a network at all and is enough for most tests; a `StubServer` is for when the bytes on the wire matter, or when the code under test is another program.

## Running a subset

A name on the command line runs the tests whose names contain it, which is how an editor runs the test under the cursor:

```text
shop$ dovy test lapses
test result: ok. 1 passed, 0 failed, 4 filtered out
```

| Command | What it does |
|---|---|
| `dovy test` | Runs every test, in parallel, one per core |
| `dovy test <text>` | Only the tests whose names contain the text |
| `dovy test --fail-fast` | Stops at the first failure |
| `dovy test --jobs 2` | Runs at most two tests at once |
| `dovy test --tag slow` / `--skip-tag slow` | Only, or all but, the tests with a tag |
| `dovy test --watch` | The tests again at every change, until stopped |
| `dovy test --changed` | Only the tests affected by uncommitted changes |
| `dovy test --doc` | Only the examples in documentation comments |
| `dovy test --release` | Runs the tests against the optimized build |
| `dovy test --device cuda,metal,cpu` | Runs the tests once on each device, the one `Device.best()` opens; a device that is not there is reported as skipped. A kernel's variants for a device are compared there with the portable kernel, and one that gives something else fails its launch |
| `dovy test --coverage` | Measures line coverage and writes `target/test/lcov.info` |
| `dovy test --coverage-min 80` | Fails when coverage is below 80% |
| `dovy test --race` | Runs each test as a deterministic simulation under 20 schedules (or `--race 100`) |
| `dovy test --schedule <seed>` | Replays the one schedule a `--race` failure named |
| `dovy test --format teamcity` | Reports in the format IDE test trees read |
| `dovy test --target linux-arm64` | Builds the tests for another target and runs them through qemu, wine or the `runner` of `[target.linux-arm64]` in `dovy.toml` |
| `dovy test --no-run` | Builds the test runner and prints its path |
| `dovy test --update-snapshots` | Writes the files `assertSnapshot` compares with, instead of comparing |
| `dovy test --update-goldens` | Writes the golden images of user-interface tests instead of comparing with them |

Annotations on a test change how it runs:

```kotlin dovy preview
@Timeout(30ms)          // the default limit is 60 seconds
@Tag("slow")            // selected with --tag, skipped with --skip-tag
test "answers quickly" {
    assert lookup("ada") == 5
}

@Serial                 // runs alone, after the parallel tests
test "rebuilds the shared index" { ... }

@Ignore("waiting for the new tax rules")
test "VAT on books" {
    assert false
}
```

A test past its limit is asked to stop, and has failed even if it then ends well. One that never looks up, such as `while true { }`, cannot be asked: after 10 more seconds `dovy test` prints the stack of every fiber, ends the process and runs the tests that were interrupted beside it again in a new one. Both times can be set for the project:

```toml
[test]
timeout = "30s"      # for a test with no @Timeout
grace = "5s"         # what a test past its limit has to stop in
```

`--changed` asks Git which files have uncommitted changes, new files included, and runs the tests of the packages that can see them: a test runs when a changed file is in its package, or in a package its package imports, directly or through others. A change to anything else in the project, such as `dovy.toml` or a data file, runs every test; Markdown files and `target/` are left out. It needs the project to be in a Git repository.

`--watch` keeps the tests beside the work. It runs them, waits, and runs them again whenever a source file, `dovy.toml` or a file under `config/` or `migrations/` changes, with the options it was given:

```text
$ dovy test --watch pricing

test result: ok. 12 passed, 0 failed; 0.03 s
[tests] passed; waiting for a change
[tests] change seen, running
```

Code that does not compile yet is a run that failed, with its errors, and the next change runs again. Ctrl-C ends it.

## Snapshots

For a long output, such as a page, a report or generated code, compare with a file instead of writing the text in the test:

```kotlin dovy preview
test "the invoice page" {
    assertSnapshot(render(invoice))
}
```

The file is in `__snapshots__/`, beside the test. `dovy test --update-snapshots` writes it, you read it once and commit it. When the output changes, the test fails with the lines that differ:

```text
the value differs from the snapshot `src/__snapshots__/invoice_test.the_invoice_page.snap` (- stored, + now):
    <h1>Invoice 42</h1>
  - <p>Total: 10.00</p>
  + <p>Total: 12.00</p>
    <p>Thank you</p>
`dovy test --update-snapshots` accepts it
```

`assertSnapshot(value, name = "invoice")` chooses the file's name. To test an annotation of yours, `assertExpands("@Builder value Point(x: Int)", snapshot = "point_builder")` compares the code it generates.

## Examples in documentation

A code block marked `dovy` in a `///` comment is a test. `dovy test` compiles and runs it with the others, so the example a reader copies is one that works:

```kotlin dovy preview
/// The price with tax, in cents.
///
/// ```dovy
/// assert withTax(1000, percent = 20) == 1200
/// assert withTax(0, percent = 20) == 0
/// ```
pub fun withTax(cents: Int, percent: Int): Int = cents + cents * percent / 100
```

```text
$ dovy test --doc
test result: ok. 1 passed, 0 failed, 5 filtered out
```

The example is named after what it documents (`doc: withTax`, then `doc: withTax #2` for a second one), so `dovy test "doc: withTax"` runs it alone. It is written as the body of a test in the file's package: it uses the package's names and the file's imports, `assert` and `?` work as in any test, and a failure or a compile error names the line of the comment. A block marked `dovy no-run` is compiled but not run, for an example that would call a real service; blocks in other languages, and unmarked ones, are left alone.

## Coverage

`dovy test --coverage` records which lines of the project's own files the tests ran (tests themselves are not counted), prints the share per file with the lines not run, and writes `target/test/lcov.info` for editors and CI services:

```text
shop$ dovy test --coverage
test result: ok. 5 passed, 0 failed

coverage: 73.3% of lines (11 of 15)
  src/main.dovy           0.0%  not run: 5-8
  src/stock/holds.dovy  100.0%
  src/stock/stock.dovy  100.0%
```

`main` is not run by the tests, which is expected: it is checked by running the program. `--coverage-min 80` makes CI fail when coverage drops below a threshold. Coverage says what was not tested; it does not say that what ran was checked, so read it as a list of places to look at, not as a score.

## Concurrent code

A test of concurrent code can pass a thousand times and fail on the thousand-and-first, because the interleaving changed. Dovy gives three tools:

- **Assert invariants, not interleavings**, as the oversell test does. Totals, counts and sorted results are the same under every schedule.
- **`dovy test --race`** runs each test as a deterministic simulation under many schedules: every fiber on one carrier, a virtual clock, and a seed that picks which ready fiber runs next. A failure prints its seed:

```text
shop$ dovy test --race
test result: ok. 5 passed, 0 failed
```

- **`dovy test --schedule <seed>`** replays exactly the interleaving that failed, as many times as debugging takes. In code, `deterministic(seed, explore = true) { }` does the same for one block ([concurrency guide](09-concurrency.md#testing-concurrent-code)).

## A failure that shows once: record it

Record the run of a program, then run it again exactly the same way, as often as you need:

```text
dovy run --record                 # writes dice.dovytrace, for a project named dice
dovy replay dice.dovytrace        # the same run again
dovy replay dice.dovytrace --until 120
```

The replay gives the program the same random numbers, times, files and answers from the network, and the same order between its tasks. It writes no file and opens no connection. `--until N` stops at step N: choose one just before the failure to look at the program there.

If the program does something that cannot be recorded, the replay stops there and says so. A recording can hold passwords or other private data that the program read: keep it to yourself, or encrypt it with `--record-key my.key`.

Read more: [recorded runs](../spec/33-costs-states-compatibility.md#334-recorded-runs).

## Services, databases and clusters

| To test | Use |
|---|---|
| HTTP handlers and controllers | `router.handle(Request("GET", "/todos"))` answers without a network ([Web services](10-web-services.md)) |
| Repositories and SQL | `sql.memory()` gives an in-memory database with the same SQL ([Data and repositories](12-data-and-repositories.md)) |
| Components with dependencies | Dependency injection profiles replace a component for a test ([Application services](11-application-services.md)) |
| Code that writes files and must survive a crash | `fs.SimDisk`, which keeps only what was synced when the test "crashes" it |
| A cluster | `cluster.simulate(nodes = 5, faults = ...)` in one process, deterministic under a seed ([Distributed systems](16-distributed-systems.md#testing-a-cluster)) |
| Time | `TestClock`, as above |
| Code that calls a trait, a class or a function | `mock<T>()`, `spy(x)` and `stub(f)`, [as above](#mocks-spies-and-stubs) |
| Code that calls an HTTP service | `test.http.on(...)`, or `http.StubServer` for a real server on a free port |

Mocks, spies and stubs are [above](#mocks-spies-and-stubs). Property tests and benchmarks in `bench` blocks are specified in [chapter 19 of the specification](../spec/19-testing.md).

## Fluent assertions

`assert` checks one condition and shows the value of each part. For longer checks, `assertThat` reads as AssertJ does, with no import ([spec 19.3](../spec/19-testing.md#fluent-assertions-assertthat)):

```kotlin
assertThat(order.lines).hasSize(3).extracting { it.sku }.containsExactly("A-1", "B-2", "C-3")
assertThat(users).filteredOn { it.active }.allSatisfy { assertThat(it.email).endsWith("@example.com") }
assertThat(saved).usingRecursiveComparison().ignoringFields("id", "customer.createdAt").withTolerance(0.001).isEqualTo(expected)
assertThat { stock.take(3) }.failsWith("out of stock")
softly {
    assertThat(invoice.total).isEqualTo(150)
    assertThat(invoice.lines).isNotEmpty()
}
```

- The checks offered depend on the value's type: numbers (`isBetween`, `isPositive`, `isCloseTo(x, within = 0.01)`), strings (`startsWith`, `contains`, `isBlank`, `isEqualToIgnoringCase`), lists (`hasSize`, `contains`, `containsExactly`, `containsExactlyInAnyOrder`, `containsOnly`, `isSorted`, `hasNoDuplicates`, `allSatisfy`, `extracting`, `filteredOn`, `first`, `element(i)`), maps (`containsKey`, `containsEntry`, `extractingValue`), nullable values (`isNull`, `isNotNull` giving the value's subject), sets, times (`isBefore`, `isAfter`, `isCloseTo(t, within = 1s)`), `Result` (`isOk`, `isErr`) and blocks (`fails`, `failsAs<NotFound>()` giving the error's subject, `failsWith`, `succeeds`, `completesWithin(200ms)`).
- Files, JSON and tensors have their checks in their packages, imported by name: `import dovy.fs.{exists, hasContent}`, `import dovy.format.json.{isEqualToJson}` (`assertThat(body).isEqualToJson(expected, ignoring = ["id", "lines[*].createdAt"], anyOrder = true)`) and `import dovy.ai.tensor.{hasShape, isCloseTo}`.
- `usingRecursiveComparison()` walks every nested object, value, list, set, map and nullable field and reports each differing field by its path (`customer.address.city`, `lines[0].price`). The two sides may be of different types, such as an entity and its DTO: fields are matched by name. Options: `ignoringFields`, `ignoringFieldsMatching(Regex(".*Cache"))`, `ignoringFieldsOfType<Instant>()`, `comparingOnlyFields`, `ignoringCollectionOrder()`, `strictTypeChecking()`, `withTolerance(x)` for floating-point numbers, `withTimeTolerance(1s)`, `withComparator({ a: Money, b: Money -> a.cents == b.cents })` for every value of a type and `withComparatorForFields(same, "email")` for some fields. A `@Hidden` field is compared, never printed. `assertThat(saved).isEqualToIgnoring(expected, "id", "createdAt")` is the short form.
- With `import dovy.observe.perf.{allocatesNothing, allocatesAtMost}`, a block is checked for what it allocates: `assertThat { encode(order) }.allocatesNothing()`, or `.allocatesAtMost(ByteSize.kib(4))` with `import dovy.memory.ByteSize`. The count is exact and the same in every build, and the check goes on with what the block gave.
- A project gives every such comparison of its tests the same start in `dovy.toml`, under `[test.recursive-comparison]`: `ignore-fields`, `ignore-types`, `ignore-fields-matching`, `ignore-collection-order`, `strict-types`, `tolerance` and `time-tolerance = "1s"`. A check adds its own options to them.
- `softly { }` reports every failed check of its block at once, and `@Softly` on a test does so for the whole test; a message starts with the expression you check, `[order.total] expected ...`, and `.describedAs("the invoice of $id")` puts a name of yours there. Your own checks can do the same with a parameter `@ArgumentText expression: String = ""`.
- A project adds its own checks as extensions: `extend Subject<Invoice> { pub fun isPaid(): Subject<Invoice> { if not actual.paid { failWith("expected $actual to be paid") }; return self } }`.

## Turning an annotation off in a test

A test sometimes needs the plain function under `@Cached`, `@Retry` or a wrapping annotation of yours. `disabling` runs a block without it, and `replacing` puts another annotation in its place ([spec 13.6](../spec/13-annotations-and-comptime.md#changing-what-an-annotation-does)):

```kotlin
import dovy.caching.{Cached}

annotation Failing on Function {
    comptime fun apply(target: FunctionDecl) = target.wrap { call -> fail("no connection") }
}

test "a changed price is read again" {
    disabling(Cached) {
        prices.set("tea", 4)
        assert priceOf("tea") == 4
    }
}

test "the page survives a failing service" {
    replacing(Traced, with = Failing) {
        assert page().contains("try again")
    }
}
```

Both return the value of their block, hold for the tasks the block starts and no other, and can be nested: the innermost decides. A replacement takes the arguments of the use for the parameters it shares with the annotation it replaces, by name and type. They work in tests only, and the program you ship has no trace of them. A service already running when the block starts keeps its annotations: start it inside the block.

## Testing your own annotations

An annotation is tested by compiling code that uses it, in a test block ([spec 13.9](../spec/13-annotations-and-comptime.md#testing-an-annotation)). The compiler compiles the snippet while it checks the test, with the declarations of the test's package in scope, so the annotation's checks and the code it generates run as they would in a program:

```kotlin
test "a nullable @Id is refused" {
    assertCompileError("""
        @Entity("users") value User(@Id id: Int?, name: String)
    """, contains = "cannot be nullable", at = "id")
}

test "an entity gets its table name" {
    assertCompiles("""
        @Entity("users") value User(@Id id: Int, name: String)
        fun use(u: User): String = u.tableName()
    """)
}
```

- `assertCompiles(source)` fails with every error the snippet has; `assertCompileError(source, contains, at)` and `assertCompileWarning(source, contains, at)` pass when one error or warning contains `contains` and, when `at` is given, points at that text of the snippet.
- The snippet is a string the compiler knows. It sees the package's declarations, its private ones included, but not its imports of other packages yet.
- `dovy expand file.dovy` prints a file with the members its annotations generated, as `extend` blocks marked with the annotation.
- Not yet: `assertExpands` with a stored snapshot.

## Performance tests and benchmarks

Benchmarks and performance checks are tests like the others, with no harness to set up ([spec 19.14](../spec/19-testing.md#1914-performance-and-profiling-tests)). Their numbers come from the runtime's own counters, so allocation counts are exact and the same in every build. `measure`, `consume` and the assertions come from the `perf` package:

```kotlin
import dovy.observe.perf.{measure, consume, assertNoAllocation, assertMaxAllocations, memoryDelta}

test "the hot path does not allocate" {
    let xs = squares(100)
    assertNoAllocation { total(xs) }          // fails with the count if it does
}

test "parsing stays lean" {
    let r = measure(runs = 200) { parse(text) }
    assert(r.allocationsPerRun <= 12)         // exact, in every build
    assert(r.allocatedBytesPerRun <= 4096)
    print(r.summary())                        // median, mean ± spread, p99, allocations
}

test "a thousand requests leak nothing" {
    let d = memoryDelta { for _ in 0..<1000 { app.handle(request) } }
    assert(d.liveBlocks == 0)                 // after a cycle collection
    assert(d.fibers == 0)                     // every task finished
}

bench "making lists" {
    measure("100 squares", runs = 200) { consume(squares(100)) }
    measure("1000 squares", runs = 50) { consume(squares(1000)) }
}
```

`dovy bench` builds the `bench` blocks in release mode and runs them one after the other; `dovy test` leaves them out. Each `measure` gives a row:

```text
bench "making lists" (src/main_test.dovy)
                runs   median     mean  ± spread      p99  allocations/run  bytes/run
  100 squares    200   585 ns   597 ns     28 ns   710 ns               10       3712
  1000 squares    50  1.34 µs  1.36 µs     34 ns  1.46 µs               15      26120
```

- `@Param` runs a benchmark once for each value, or for each combination of several:

  ```kotlin
  @Param("size", [100, 10_000])
  bench "sorting" { size: Int ->
      let xs = randomList(size)
      measure { consume(xs.sorted()) }
  }
  ```

  The runs are named `sorting[size=100]` and `sorting[size=10_000]`, and either name is a filter for that one. Values are integers, floats, strings, booleans or durations.
- `dovy bench making` runs the benchmarks whose name contains `making`; `--dev` builds without optimizing, to check them quickly.
- `consume(x)` keeps a result from being optimized away, as JMH's `Blackhole` does.
- Counts cover the whole program, so a test that measures runs nothing else meanwhile. Times depend on the machine: assert on them in release builds (`dovy test --release`).
- `measureFor(1s) { ... }` runs a block for a time instead of a count, and times short ones in batches; `measureFibers(64, runs = 10_000) { cache.get(key) }` runs it from 64 fibers at once and shows what its locks cost.
- What a benchmark needs is plain code before its `measure`. When each run changes what it works on, `measureEach({ randomList(1000) }) { xs -> xs.sort() }` makes a new value for each, outside what is timed and counted; `cleanup = { xs -> ... }` gives it back.
- `dovy bench --forks 5` runs each benchmark in 5 new processes and joins their results, which shows what differs from one start to the next. With `measure(runs = 1, warmup = 0)` it gives the time of a cold start.
- The table also shows lock waits and the time of the cycle collector when there are some.
- Where the system tells a program what the processor counted, the table has the instructions and cycles of a run, and on Linux its cache misses and mispredicted branches; `m.hardware` has them in a test. Instructions hardly change from run to run, so they show a small change that times hide. macOS tells the first two, Windows the cycles, and most virtual machines nothing (`whyNotCounted()` says why).
- The column `peak bytes` is the most a run had allocated and not freed at one moment; `peakBytes { ... }` gives it in a test.
- `assertRunsWithin(200us) { parse(text) }` measures a block and, when its median is over the limit, names the functions that took the time.
- `assertWithin(200us, m)` puts a limit on a measurement's median, and `assertFasterThan(old, new, by = 10.0)` compares two. Both check in release builds, and say in a dev build that they did not.

Save the results of a run and compare later ones with them:

```sh
dovy bench --save baseline      # writes target/bench/baseline.tsv
dovy bench --compare baseline   # shows what changed
dovy bench --compare main       # builds and runs the benchmarks of a branch first
dovy bench --check              # fails when something got worse
```

```text
against `baseline`
                               before    after  change   95% of the mean
  making lists: 100 squares    585 ns   702 ns  +20.0%  +18.9% to +21.3%  slower
  making lists: 1000 squares  1.34 µs  1.33 µs   -0.7%    -1.4% to +0.3%  same
```

A measurement is slower when its median rose by more than 5% and the 95% confidence interval of the mean's change is above zero. `--regress 10` sets another limit for a run, and `dovy.toml` for the project:

```toml
[bench]
regress = "5%"
forks = 3
```

`--check` also fails when a run allocates more than before, which is exact on every machine. Times only compare on one machine: in CI, save the baseline on the machine that checks.

### See where the time goes

A failing allocation check names the places that allocated. For time, record a profile: of a block, to assert on it, or of a whole test, to look at it.

```kotlin
import dovy.observe.perf.{profile}

test "parsing time goes to the lexer" {
    let rec = profile { for _ in 0..<500 { parse(text) } }
    assert(rec.share("Lexer") > 50.0)        // percent of the samples
    print(rec.hottest(3))
}

@Profile(cpu = true, memory = true)
test "checkout under load" { load(1000) }
```

- `profile(memory = true, locks = true) { ... }` also records `rec.allocations()` and `rec.waits()`; `rec.save("parse.dovyrec")` keeps the recording for `dovy profile show`.
- `@Profile` writes `target/test/profiles/checkout_under_load.dovyrec`, and a page for a browser beside it. The report names both.
- `dovy test --cpu-profile` and `dovy bench --cpu-profile` do it for every test and benchmark.
- Recorded tests run one at a time.

## Habits that keep a suite fast and trustworthy

1. **One behaviour per test, named as a sentence.** "reserving more than the level fails and changes nothing" says what broke when it fails.
2. **Exact expectations.** Compare whole values and exact errors; `assert r.ok() == null` hides the wrong error.
3. **No real time.** Use `TestClock` instead of `sleep` in tests; a test that waits a second is a suite that waits minutes.
4. **No shared state between tests.** Tests run in parallel; each builds what it needs. Mark the rare exception `@Serial`.
5. **No network in unit tests.** Routers, memory databases and simulated clusters answer in-process; keep real services for a few tagged integration tests.
6. **Race-check concurrent code** with `--race` in CI, and keep the seed of any failure as a regression test.
7. **Run on every change.** `dovy test --watch` in a terminal beside the editor, or `dovy test --changed` before a commit, the full suite with `--coverage-min` in CI, and `dovy fmt --check` beside it.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the specification.
