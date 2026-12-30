# 19. Testing

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**. Testing is part of the language and of the `dovy` tool, not a library to choose: one way to write a test, one way to mock, one runner.

## 19.1 Tests

```kotlin dovy
test "deposit increases the balance" {
    let account = Account(id = 1, balance = Money(100))
    account.deposit(Money(50))
    assert account.balance == Money(150)
}
```

- A `test` block has a name in plain language and a body. It may appear in any file. By convention, tests for `pricing.dovy` live in `pricing_test.dovy` in the same package.
- A test is found by its file and its name, in reports, in an editor's test tree and by `dovy test "name"`: two tests of one file with the same name are an error. Tests of different files may share a name.
- **Test code** is every `test` and `bench` block, every file whose name ends in `_test.dovy`, everything under `tests/` and `benches/`, and every declaration in those files, such as helper functions and fakes.
- Test code is compiled only by `dovy test` and `dovy bench`. A normal build skips it: `test` and `bench` blocks are left out, and the files are not read.
- Tests run in parallel, each on its own fiber, with its own clock, random source, file system and network fakes (19.7), so parallel tests cannot disturb each other. A test that must run alone is marked `@Serial`.

## 19.2 Test access: every member, whatever its visibility

**Test code can use every declaration of the project it belongs to, whatever its visibility.** A test reads and assigns any field, calls any method, property, constructor or function, and uses any type, including those with no modifier (private), `internal` and `protected` ones, in any package of the project.

```kotlin dovy
// src/orders/pricing.dovy
class PriceBook(rates: Map<Sku, Money>) {
    var hits = 0                                  // private
    fun lookup(sku: Sku): Money? {                // private
        hits += 1
        rates[sku]
    }
}

// src/orders/pricing_test.dovy
test "lookup counts hits" {
    let book = PriceBook([Sku("A"): Money(5)])    // private members are reachable from tests
    assert book.lookup(Sku("A")) == Money(5)
    assert book.hits == 1
    book.hits = 0                                 // a private `var` can be assigned too
}
```

The rules:

- **Access is a property of the code that refers, not of the declaration.** Test access does not change any declaration's visibility. A private method stays private to the program, to the documentation, to the public API that `dovy release` checks ([12.4](12-modules-and-packages.md#commands)) and to every other package. Nothing is widened to be tested, and no annotation such as "visible for testing" exists or is needed.
- **Visibility is relaxed, typing is not.** Test code cannot assign a `let` field, cannot call a `mut fun` on a `let` binding, and cannot construct a value that breaks an `init` block: construction from a test still runs `init`, guards and `require`. Tests see the program as its own code does, not a way around its rules.
- **The project, not its dependencies.** Test access covers every package of the project and its workspace. A dependency is tested in its own repository; its private members are not reachable, so a dependency can change its internals without breaking its users' tests.
- **By name too.** `test.reflect(x)` gives a `Reflected` handle ([13.5](13-annotations-and-comptime.md#135-reflection)) that reaches every member of a type of the project, whether or not it is marked `@Derive(Reflect)`; `reflect(x)` reaches what the type's author chose, in tests as elsewhere.
- **Integration tests that must prove the public API.** A file under `tests/` marked `@PublicApiOnly` at its top is checked with normal visibility, so it fails to compile if it needs anything that is not `pub`. (Done, in both compilers: the annotation sits on the file's first declaration; `crates/dovy_cli/tests/build.rs`, `public_api_only_tests_see_only_the_public_api`.)
- **It cannot leak.** A non-test file that refers to a declaration of test code, or to the `test` module, is a compile error, so no release binary, library or exported symbol can contain test code or depend on it. Dead-code elimination in test builds keeps private declarations that only tests use.

Mechanism: `dovy test` type-checks the project twice in one pass, once as the program and once as the test view. The program is checked with the visibility rules of [chapter 6](06-visibility.md) and must compile on its own; test code is then checked against the program with visibility checks turned off for the references it makes. The test binary links both. A release build never contains the test view.

## 19.3 Assertions

```kotlin dovy
assert total == 150
assert user.email?.endsWith("@example.com") ?? false
assert result is Ok(_)
assert list.isEmpty, "expected no warnings, got ${list.count}"
```

A failing `assert` shows the expression and the value of each part:

```
assert account.balance == Money(150)
       |       |       |  |
       |       |       |  Money(150)
       |       |       false
       |       Money(140)
       Account#3f2a
```

A failing `==` between two large values also prints a diff: line by line for strings, element by element for collections (added, removed and changed entries, with their index or key), and field by field for values and `@Data` classes, nested to the first difference.

| Form | Checks |
|---|---|
| `assert cond` | Any condition, with the values of its parts |
| `assertNear(a, b, tolerance)` | Floats within a tolerance; for tensors, `assertThat(a).isCloseTo(b, within = tolerance)` |
| `assertFails { ... }` | That a block fails; returns the failure, so `assert assertFails { f() }.message.contains("range")` |
| `assert r is Err(NotFound(_))` | A specific error, with a pattern |
| `assertSnapshot(value)` | Against a stored snapshot (19.10) |

One keyword covers what other frameworks need dozens of matcher functions for.

### Fluent assertions: `assertThat`

`assert` covers a single condition. For the checks AssertJ makes readable in Java (what a collection contains and in which order, every element satisfying a rule, two objects compared field by field except some, several failures reported at once), test code also has `assertThat`, Dovy's AssertJ. It is in the prelude of test code, so it needs no import and no dependency, and a normal build never compiles it (19.1).

```kotlin dovy
assertThat(order.lines)
    .hasSize(3)
    .extracting { it.sku }
    .containsExactly("A-1", "B-2", "C-3")

assertThat(users)
    .filteredOn { it.active }
    .allSatisfy { assertThat(it.email).endsWith("@example.com") }

assertThat(saved).isEqualToIgnoring(expected, "id", "createdAt")

assertThat { repo.find(UserId(9)) }
    .failsAs<NotFound>()
    .satisfies { assertThat(it.message).contains("9") }

softly {
    assertThat(invoice.total).isEqualTo(Money(150))
    assertThat(invoice.currency).isEqualTo("EUR")
    assertThat(invoice.lines).isNotEmpty()
}   // reports every failed check, not only the first
```

- **One subject per kind of value**, chosen by the compiler from the value's type, so only the checks that make sense for it complete in the editor: numbers (`isBetween`, `isCloseTo(x, within = 0.01)`, `isPositive`), strings (`startsWith`, `contains`, `matchesPattern(regex)` for the whole text, `containsMatch(regex)` for a part of it, `isEqualToIgnoringCase`, `isBlank`), collections and streams (`hasSize`, `contains`, `containsExactly`, `containsExactlyInAnyOrder`, `containsOnly`, `doesNotContain`, `isSorted`, `hasNoDuplicates`, `allSatisfy`, `anySatisfy`, `noneSatisfy`, `extracting`, `filteredOn`, `first`, `element(i)`), maps (`containsKey`, `containsEntry`, `extractingValue`), nullable values (`isNull`, `isNotNull` narrowing to the value), `Result` (`isOk`, `isErr<E>()` narrowing to the value or the error), blocks (`fails()`, `failsAs<E>()` for an `Err` holding an `E`, `failsWith(text)`, `completesWithin(d)`), time (`isBefore`, `isAfter`, `isCloseTo(t, within = 1s)`, which durations have too), files and paths (`exists`, `isFile`, `hasContent`, on the path's text, imported by name, as in `import fs.{exists, hasContent}`), tensors (`hasShape`, `isCloseTo`), and JSON (`isEqualToJson(text, ignoring = ["lines[*].id"], anyOrder = true)`, with `import json.{isEqualToJson}`). The checks of files, tensors and JSON are extensions of their packages, imported by name like any other.
- **Recursive comparison:** `usingRecursiveComparison()` compares two objects field by field, walking into every nested object, value, list, set, map and optional field, as AssertJ's does:

  ```kotlin dovy
  assertThat(actual)
      .usingRecursiveComparison()
      .ignoringFields("id", "customer.createdAt")
      .ignoringFieldsOfType<Instant>()
      .ignoringFieldsMatching(Regex(".*Cache"))
      .ignoringCollectionOrder()
      .withTolerance(0.001)
      .withTimeTolerance(1s)
      .withComparatorForFields({ a: String, b: String -> a.lower() == b.lower() }, "email")
      .comparingOnlyFields("customer", "lines")
      .isEqualTo(expected)
  ```

  - The two sides may be different types (a DTO against an entity): fields are matched by name, and `strictTypeChecking()` requires the same types.
  - Cycles are followed once.
  - `@Hidden` fields are compared but never printed.
  - A failure lists every differing field by its path (`customer.address.city`, `lines[2].price`) with both values, and the fields present on one side only.
  - `isNotEqualTo` and `allSatisfy` accept the same configuration. A project sets the start of every comparison of its tests once, in its `dovy.toml`; what a check says is added to it, and a tolerance the check gives replaces it:

    ```toml
    [test.recursive-comparison]
    ignore-fields = ["id"]
    ignore-types = ["Instant"]
    ignore-fields-matching = [".*Cache"]
    ignore-collection-order = true
    strict-types = false
    tolerance = 0.001
    time-tolerance = "1s"
    ```
- **Other comparisons:** `isEqualToIgnoring(x, "id", "createdAt")` as a short form, `withComparator` of a recursive comparison for every value of a type, and `assert`'s `==`, which prints the same field-by-field diff without the options.
- **Messages:** every failure starts with the subject's expression as the test writes it, `[order.lines] expected ...`, unless that is a literal, a list or a block (`@ArgumentText`, 13.2), then says its value, what was expected and a diff; `.describedAs("the invoice of $id")` puts its own words in the expression's place.
- **Soft assertions:** `softly { }` collects every failed check of its block and fails once with all of them; `@Softly` on a test does the same for the whole test.
- **Custom assertions:** an extension function on `Subject<Invoice>` adds `assertThat(invoice).isPaid()` with the same messages and chaining, so a project grows its own vocabulary as AssertJ's custom assertions do.
- **Performance:** `assertThat { block }` also offers the checks of [19.14](#1914-performance-and-profiling-tests): `allocatesAtMost(ByteSize.kib(16))` and `allocatesNothing()`, imported from `perf`, which count what the block allocated in all, freed since or not; and `completesWithin(200us)`. Each gives the subject of what the block gave.
- **Migration:** tests migrated from Java ([19.13](#1913-migrated-tests)) keep their AssertJ, Hamcrest and Truth checks, translated call for call into `assertThat`.

**Status:** done (roadmap Phase 7, fluent assertions). `assert` with the values of its parts (both sides of a comparison of numbers, strings, characters, booleans and values such as a `Result` or a list; `run/assert_values.dovy`), the diffs, `assertFails` and `assertNear` for floats (`run/assert_fails.dovy`) are done; `assertSnapshot` (19.10) is done too. Done in both compilers, in the prelude's `assertions.dovy`: `assertThat` and `Subject<T>`, its checks as extensions by type (`Eq` and `Ord` values, `Int`, `f64`, `Bool`, `String`, nullable values, `List`, `Map`, `Result`, and blocks: `assertThat { ... }` runs the block in `fails`, `failsWith` and `succeeds`), `extracting`, `filteredOn`, `first`, `element`, `allSatisfy`, `anySatisfy`, `noneSatisfy`, `satisfies`, `matches`, `describedAs`; `usingRecursiveComparison()` over nested values, classes, tuples, lists, sets, maps and nullable fields, of one type or of two whose fields are matched by name, with `ignoringFields`, `ignoringFieldsMatching(Regex)`, `ignoringFieldsOfType<X>()`, `ignoringFieldsOfTypes(names)`, `comparingOnlyFields`, `ignoringCollectionOrder`, `strictTypeChecking`, `withTolerance(x)`, `withTimeTolerance(d)`, `withComparator`, `withComparatorForFields` and `isNotEqualTo`, its failure listing each differing path and never the value of a `@Hidden` field; `isEqualToIgnoring`; subjects for sets, times (`Instant` and the other dates), files (`std/fs`), JSON (`std/json`) and tensors (`std/tensor`); `failsAs<E>()` and `completesWithin`; `softly { }`, per fiber, and `@Softly` on a test; custom checks as extensions of `Subject<T>` (`run/assert_that.dovy`, `run/assert_more.dovy`, `run/assert_that_more.dovy`, `run/assert_packages.dovy`), and of what a block allocates (`std/perf`, `run/assert_allocations.dovy`). The defaults of `dovy.toml` (`selfhost_test`). The checks of Java's libraries are translated by `dovy migrate checks` ([19.13](#1913-migrated-tests)).

## 19.4 Fallible tests

A test body may use `?`. An `Err` that reaches the end fails the test and prints the error with its cause chain.

```kotlin dovy
import config
import config.{Sources}

value ServerConfig(pub port: Int = 0)

// testdata/app.toml contains the line `port = 8080`.
test "config loads" {
    let settings = config.load<ServerConfig>(Sources(dir = "testdata", env = [:], args = []))?
    assert settings.port == 8080
}
```

## 19.5 Parameterized and table tests

```kotlin dovy
test "parsing durations" for (input, expected) in [
    ("5s", 5s),
    ("2min", 2min),
    ("1h", 1h),
] {
    assert Duration.parse(input) == Ok(expected)
}
```

Each row is reported as its own test, named after its values, and can be run alone: `dovy test "parsing durations[2min]"`. The source after `in` may be any `Iterable`, such as a list built by a function or the lines of a file in `testdata/`.

## 19.6 Fixtures, setup and cleanup

There are no setup or teardown hooks. Shared setup is a function, and cleanup is `use`, which runs on success, on failure and on a time-out:

```kotlin dovy
fun testDb(): TestDatabase = TestDatabase.create(schema = embed("schema.sql"))

test "inserting a user" {
    use db = testDb()
    let repo = UserRepo(db.pool)
    repo.add(NewUser("Ada"))?
    assert repo.count()? == 1
}
```

An expensive fixture shared by many tests is a `lazy let` in test code: it is built once in each test process, the first time a test there needs it (and so again when `dovy test` has to start a new process after a test that would not stop, 19.12), and must be shareable between fibers like every `lazy let`. Tests that use it still run in parallel. A fixture that makes something outside the process (a database, a directory, an account on a service) must bear being built again beside what an earlier process left there, for instance by giving it a fresh name each time: the process that is ended runs no `close()`.

## 19.7 Mocks, stubs, spies and fakes

Mocks are generated by the compiler, for the exact type, with no reflection and no proxy objects at run time. They exist only in test builds.

### Mocks

```kotlin dovy
test "sends a welcome mail" {
    let mailer = mock<Mailer>()
    mailer.returns(Mailer.send, Ok(Unit))
    let service = SignupService(mailer)

    service.register("ada@example.com")?

    assert mailer.calls(Mailer.send).count == 1
    assert mailer.calls(Mailer.send)[0].to == "ada@example.com"
}
```

- **What can be mocked.** `mock<T>()` works for any trait and for any class, including a class that is not `open` and its non-`open` methods. Values and enums are data and are never mocked: a test builds a real one.
- **How a final class is mocked.** The test build knows every `mock<C>()` in the program. For each mocked class `C`, and only in the test binary, calls to `C`'s methods check one bit in the object's header and go to the mock when it is set. Release builds, and test builds of classes that no test mocks, keep direct calls.
- **Stubbing.** `m.returns(T.method, value)` sets a result, `m.fails(T.method, "message")` makes the call fail, and `m.answers(T.method) { call -> ... }` computes the result from the arguments, which `call` exposes by parameter name. A stub may be limited to some arguments with `where`: `m.returns(Rates.get, Ok(rate), where = { it.from == Eur })`. The last matching stub wins.
- **Strict by default.** A call to a method that returns something other than `Unit` and has no stub fails the test, naming the method and its arguments. `mock<T>(relaxed = true)` returns the type's `Default` instead.
- **Verifying.** `m.calls(T.method)` is a `List` of typed call records, one field per parameter, so checks are ordinary `assert`s with their diffs. `m.calls()` lists every call to the mock in order, and `assertCallOrder(a.calls(A.open), b.calls(B.write), a.calls(A.close))` checks an order across mocks. `m.assertNoOtherCalls()` fails on calls that no assertion looked at.
- **Properties and fields** of a mocked class are stubbed like methods: `m.returns(User.name, "Ada")`.
- **Mocks are typed.** `T.method` is a reference to the real method, so renaming it renames every stub and check, and a wrong argument type is a compile error.

### Spies

`spy(x)` wraps a real object, of a class or behind a trait, and records every call while forwarding it to the real implementation. Any method can still be stubbed on the spy, and the rest stay real:

```kotlin dovy
test "the cache is consulted before the database" {
    let db = spy(InMemoryDb())
    let repo = CachedRepo(db, Cache(size = 10))
    repo.find(1)
    repo.find(1)
    assert db.calls(InMemoryDb.find).count == 1
}
```

### Free functions and global bindings

```kotlin dovy
test "a failed rate lookup falls back to the last known rate" {
    stub(fetchRate) { from, to -> Err(Timeout) }
    stub(settings, Settings(fallbackRate = Decimal("1.1")))
    assert convert(Money(10), to = Usd) == Money(11)
}
```

`stub(f) { ... }` replaces a top-level or static function, and `stub(binding, value)` a `lazy let`, for the rest of the test. The replacement is held in the test's context ([11.9](11-concurrency.md#119-context-values)), so it applies to the test's own fibers and to those it starts, never to tests running in parallel, and it ends with the test. In the test build, calls to a function that some test stubs check the context; every other call is direct.

### Fakes for the outside world

The standard library reads time, randomness, the file system, the network, the environment and the database through context values, with the real implementation as the default. Each test starts with fresh fakes it can drive:

| Fake | Replaces | Example |
|---|---|---|
| `test.clock` | `Instant.now()`, `sleep`, timers, `timeout`, `@Every`, `@Cron`, `@Cached` expiry | `test.clock.advance(5min)` |
| `test.random(seed)` | Every seeded generator and `Uuid.v4()`; `crypto.random` only when asked | `test.random(seed = 42)` |
| `test.disk` | `File`, `Path` and directory operations, on a simulated disk in memory | `test.disk.write("app.toml", text)` |
| `test.http` | Outgoing HTTP from `http` and typed clients | `test.http.on("GET", "https://api.example.com/rates").returns(200, json)` |
| `test.network` | DNS, TCP and UDP; unmatched connections fail | `test.network.refuse("db.internal:5432")` |
| `test.env` | `os.env` and configuration sources | `test.env.set("PORT", "9090")` |
| `test.database()` | A real empty database with the migrations applied, rolled back after the test ([24.10](24-conveniences.md#2410-testing-these-features)) | `use db = test.database()` |

A test that needs the real thing asks for it: `test.realClock()`, `test.realDisk()`, `test.network.allow("api.example.com:443")`. Outgoing network access is refused by default in tests, so a test can never call a production service by accident.

**Status (test fakes).** `test` is a binding of the prelude. `dovy test` gives each test fresh fakes:

- `test.clock` is a `TestClock`. `sleep`, `timeout`, `Instant.now()`, logs, spans and the clocks of `cache`, `resilience` and `schedule` read it. `clock.advance(d)` moves it and runs the fibers it wakes.
  - It moves one deadline at a time, and only once every fiber of the clock waits: those started in the test or in `run`, and any other that one of them woke, until that one waits again. The runtime counts them, so a slow machine changes nothing.
  - A fiber that waits for a socket, a pipe or the standard input may go on at any time. While there is one, the others must also stay still for 5 ms before the first move, and 1 ms after each. File operations are waited for.
  - A fiber that never waits holds each move for 10 seconds at most.
- `test.database()` is an empty in-memory database with the project's migrations applied. `test.conflict(db)` makes the next write fail with a conflict (24.6).
- `test.env` hides the process's environment variables for that test.
- `test.random(seed)` makes `math.Random`, UUIDs and, if asked, `crypto.random` repeatable.
- `test.network` refuses connections to other machines until `allow(...)`.
- `test.http.on(method, url).returns(...)` answers HTTP requests without a connection, and records them.
- `test.disk` is a simulated disk (19.9).
- `ContextKey.setForTest` lets any package give a test a fake of its own.

Not yet: the deadlines of `select` under `test.clock`.

## 19.8 Property tests and fuzzing

```kotlin dovy
test "sorting is idempotent" for list in arbitrary<List<Int>>() {
    assert list.sorted().sorted() == list.sorted()
}
```

`arbitrary<T>()` generates random values of any type with a derived or written generator, and shrinks a failing case to a minimal one. The seed is printed, so a failure can be replayed with `--seed`.

`dovy test --fuzz "sorting is idempotent"` runs a property test as a coverage-guided fuzzer, using the same generators, until it is stopped or finds a failure. Failing inputs are saved under `testdata/fuzz/` and run as ordinary cases from then on.

## 19.9 Concurrency in tests

- `async`, `await`, channels and `shared class` work in tests as anywhere else, and every fiber a test starts belongs to the test: it is cancelled and awaited when the test ends, and its failure fails the test.
- `test.clock` is virtual: `sleep(1h)` returns at once and timers fire in order, so time-dependent code is tested without waiting.
- `test.disk` is a simulated file system that `fs` uses inside the test, on one node or each node of `test.cluster` ([29.11](29-distributed-execution.md#2911-observability-debugging-and-testing)). Faults are injected by policy, from the test's seed: writes torn at any sector, data written but not synced lost at a crash, renames and creates not made durable by `fs.syncDir` undone, read errors, a full disk, and slow devices. `test.disk.crash()` drops everything not synced, so recovery code is tested against what a real crash leaves.
- `dovy test --race` runs with a scheduler that explores different interleavings, and reports deadlocks and failures with the schedule that produced them, which `--schedule` replays.

**Status (2026-12-11).** `deterministic(seed, explore) { ... }` is in the prelude.

- The block and its tasks run on one carrier, never preempted, on a virtual clock. Hours of `sleep` pass at once.
- With `explore`, the seed picks which ready fiber runs next, so the same seed replays an interleaving exactly.
- `dovy test --race[=N]` runs each test under N schedules (20 by default) and reports the first failing seed. `dovy test --schedule SEED` replays it.
- Simulated clusters replay to the nanosecond.

Not yet: deadlocks inside a simulation are reported by the test's time limit rather than at once, and real I/O inside one is not refused.

## 19.10 Snapshot tests

`assertSnapshot(render(page))` compares a value's `show()`, or a string, against a file stored beside the test under `__snapshots__/`, and shows a diff. `dovy test --update-snapshots` accepts the new output, and review sees it as a normal file change.

- **The file** is `<test file>.<test name>.snap`, with each run of characters other than letters, digits, `-` and `_` written `_`; the second snapshot of a test ends in `-2`. `assertSnapshot(value, name = "invoice")` names it `invoice.snap`, for a snapshot two tests share or one that should survive the renaming of its test.
- **A missing snapshot fails** and shows the value: a snapshot is only ever written on request, so a build server cannot accept one by itself. Golden images do the same ([30.12](30-user-interfaces.md#3012-testing-component-tests-and-application-tests)).
- **The diff** shows the lines from the first that differs to the last, with two equal ones on each side. The file ends with a line break, and line ends written by Git on Windows are read as `\n`.
- `assertExpands(source, snapshot)` does the same with the code annotations generate ([13.9](13-annotations-and-comptime.md#139-writing-your-own-annotations)).

## 19.11 Benchmarks

```kotlin dovy
bench "parsing a large document" {
    let text = embed("testdata/large.json")
    measure { Json.parse(text) }
}
```

`dovy bench` runs each benchmark until the timing is stable and reports the mean, the spread, allocations per run, and the change against a saved baseline. Benchmarks always run in release mode. Parameters, modes, comparisons and regression checks are in [19.14](#1914-performance-and-profiling-tests).

## 19.12 Running tests

| Command | Does |
|---|---|
| `dovy test` | All tests, dev build, in parallel |
| `dovy test pricing` | Tests whose package or name contains `pricing` |
| `dovy test "lookup counts hits"` | One test by its exact name |
| `dovy test --release` | The same tests against the optimized build |
| `dovy test --jobs 4` | At most 4 tests at once; the default is the number of cores. Over several members of a workspace ([12.6](12-modules-and-packages.md#126-workspaces)), their tests are built at once and run one member after the other |
| `dovy test --fail-fast` | Stop at the first failure |
| `dovy test --watch` | Run the tests, then again whenever a file of the project changes |
| `dovy test --changed` | Only tests affected by uncommitted changes, found from the dependency graph of the packages |
| `dovy test --coverage` | Line and branch coverage, as a report, in the editor, or as LCOV |
| `dovy test --coverage-min 80` | Fail when coverage is below 80% |
| `dovy test --doc` | Only documentation examples ([18.6](18-tooling.md#186-documentation)) |
| `dovy test --tag slow`, `--skip-tag slow` | Select by `@Tag` |
| `dovy test --format teamcity` | Results as TeamCity service messages on standard output, as each test ends, for IDE test trees |
| `dovy test --target linux-arm64` | The tests built for another target and run through its runner program, such as qemu |
| `dovy test --profiles` | Record every test, one after the other, and write its flame graph ([19.14](#1914-performance-and-profiling-tests)) |
| `dovy test --no-run` | Build the test runner and print its path, without running it |
| `dovy test --update-snapshots` | Write the files that `assertSnapshot` and `assertExpands` compare with, instead of comparing (19.10) |
| `dovy test --update-goldens` | Write the golden images that `toMatchGolden` compares with, instead of comparing ([30.12](30-user-interfaces.md#3012-testing-component-tests-and-application-tests)) |

**Status:** `dovy test --coverage` measures line coverage of the project's own files, outside its tests: the compiler marks the first statement of each source line in each block, the test binary records the lines that run, and a statement counts as run when any line it spans ran. It prints the share per file with the lines not run, and writes `target/test/lcov.info`; `--coverage-min` fails the run below its percentage. Branch coverage and the editor view are not done yet.

- **`--release`** builds the tests and the program with the release backend, so `@When(profile = "release")` holds; the runner and its objects are in `target/test/release`, and the reports stay in `target/test`.
- **`--changed`** reads the uncommitted changes from Git (`git status`: modified, added, renamed and untracked files), so the project must be in a Git repository. A test is affected when a changed Dovy file of the build is in the test's package or in a package that package imports, directly or through other packages; the files of path dependencies count like the project's own. Any other changed file under the project's directory (the manifest, the lock file, embedded data, schemas, a deleted source file) affects every test, except Markdown files and what is under `target/`. The tests left out count as filtered out, and a line on standard error says what was found (`--changed: 2 changed files in the build`). It combines with filters and tags.

- **`--target NAME`** builds the tests for another target ([23.4](23-targets-and-execution.md#234-cross-compilation)) and runs them there.
  - A target with this machine's system and processor runs directly (`linux-x64-musl` on `linux-x64`, Intel macOS programs on Apple silicon).
  - Any other runs through a *runner program*, which gets the test runner's path as its last argument. It is, in order: `DOVY_TEST_RUNNER`; the target's `runner` in `dovy.toml`; or an emulator on the `PATH` (`qemu-aarch64` or `qemu-x86_64` for Linux, `wine64` or `wine` for Windows, what starts a microcontroller's program ([23.8](23-targets-and-execution.md#238-embedded-and-freestanding-programs))). Without one, the run stops before building and says how to name one.
  - Reports (`junit.xml`, `lcov.info`) go in `target/test/NAME`. A runner can also copy the tests to a device, as long as it passes the results back on its standard output.

  ```toml
  [target.linux-arm64]
  runner = ["qemu-aarch64", "-L", "/usr/aarch64-linux-gnu"]

  [target.windows-x64]
  runner = "wine64"
  ```

- **`--watch`** runs the tests, then waits and runs them again at every change, until it is stopped: the loop of working with tests beside the code.
  - What is watched is what `dovy run --watch` watches ([18.7](18-tooling.md#187-repl-and-scripts)), with the test code and the development dependencies: every source file of the build, `dovy.toml`, and the files under `config/` and `migrations/`. In a workspace it is so for each member the run covers. They are read again four times a second.
  - Each run is a whole `dovy test` with the same options, so `dovy test --watch pricing` keeps to one package, and `dovy test --watch --changed` to what the uncommitted changes can affect. A program or a test that does not compile is a run that failed, with its errors.
  - Lines on standard error tell the runs apart: `[tests] passed; waiting for a change` or `[tests] failed; waiting for a change` after each, and `[tests] change seen, running` before the next.
  - A change made while the tests run is not lost: the next run starts when this one ends.
  - It cannot be combined with `--no-run`.
- **`--no-run`** builds the test runner and prints `Built PATH` on standard error. With `--target` it needs no runner program: the tests can be copied to the machine they are for and run there, where the runner prints the results on its standard output.
- A run fails when the runner ends without having run every selected test, whatever its exit status, and names the tests that did not run.

**Status (`--target`, `--no-run`):** implemented in `dovy test` and in the test command of the compiler written in Dovy, for the native targets; tested for `linux-arm64` under qemu (`selfhost_cross`).

**Status (`--watch`):** implemented in `dovy test` and in the test command of the compiler written in Dovy, with the same reports, tested by the `selfhost_unit` test `dovyc_runs_tasks_and_watches_runs_as_dovy_does`. A file a program reads by itself (data beside the code, golden images) is not watched.

**Status (`--release`, `--changed`, `--doc`):** implemented in `dovy test` and in the test command of the compiler written in Dovy, with the same reports (`selfhost_test`). `--changed` works on packages, not yet on single declarations.

- `@Ignore("reason")` skips a test. `@When(...)` restricts it to a platform.
- Every test has a time limit of 60 seconds, changed for one test with `@Timeout(d)` and for the project in `dovy.toml`. The limit asks the test to stop, as a `timeout` does ([11.4](11-concurrency.md#114-cancellation-and-timeouts)), and its cleanup then has a grace period of 10 seconds.

  ```toml
  [test]
  timeout = "30s"      # a test with no `@Timeout`
  grace = "5s"         # what a test past its limit has to stop in
  ```

  - The limit and the grace period are measured on the machine's monotonic clock, never on `test.clock`: a test that sleeps a day of virtual time is not near its limit.
  - A test whose limit has passed has failed, even when it then finishes normally. The grace period adds nothing to the time it is allowed.
  - A test that spins without a cancellation point does not answer its limit. `dovy test` keeps the time from outside the process the tests run in: when a test still runs at the end of its grace period, the stack of every fiber is printed (not on Windows, nor through a runner program), and the process is ended. A process that has not written its stacks within ten seconds is ended without them.
  - What was established there is kept: the result of every test that had finished, and the failure of every test whose own limit had passed, even if it was still in its own grace period. The other tests that were running there, stopped before their limit, are not failures: they run again from the start in a new process, with the tests not yet started. `--fail-fast` starts no other process.
  - So a test can run more than once in a run of `dovy test`, and what it did outside the process, on a service that `test.network.allow(...)` lets it reach, can happen twice. A test whose outside effects must not be repeated is marked `@Serial`: nothing runs beside it, so no other test's limit can end its process.
  - `--coverage` counts nothing for a process that was ended.
  - Benchmarks have no limit kept from outside, and neither has a test runner started by hand (`--no-run`).
- Services are tested in process with `TestClient`, `test.database()` and `wire` overrides ([chapter 24](24-conveniences.md#2410-testing-these-features)).
- Output is quiet on success and detailed on failure. Results are also written as JUnit XML for continuous integration.
- `--format teamcity` prints the id-based form of TeamCity service messages: node `0` is the run, each file with selected tests a suite under it, each test a node under its file. Tests run in parallel, so a test's `testStarted` comes with its result, carrying its `duration`; a failure carries the first line of the message and the whole message as details; ignored tests come first. Each node's `locationHint` is `dovy://FILE:LINE` (a file's suite has no line). What the tests print goes to standard output between the messages, and the summary stays on standard error.

## 19.13 Migrated tests

`dovy migrate` translates JUnit, pytest and PHPUnit tests into `test` blocks: `@Test` methods become tests, `@BeforeEach` becomes a setup function, parameterized tests become table tests, and Mockito and `unittest.mock` usage becomes `mock<T>()`, `spy` and `stub`. Tests that reached private members through reflection become plain accesses, since test code sees every member. The original tests, run unchanged against the migrated program, decide whether a migration is accepted ([16.1](16-migration.md#161-the-promise)); the translated tests must agree with them, and are the project's tests from then on.

The checks need no model, since each has one form. `dovy migrate checks CartTest.java --out src/cart_test.dovy` writes the checks of JUnit 4 and 5, AssertJ, Hamcrest and Truth in Dovy, call for call:

| Java | Dovy |
|---|---|
| `assertEquals(150, cart.getTotal())` | `assert cart.total == 150` |
| `assertThrows(NotFound.class, () -> repo.find(9))` | `assertThat { repo.find(9) }.failsAs<NotFound>()` |
| `assertThat(lines).extracting("sku", "qty").contains(tuple("A-1", 2))` | `assertThat(lines).extracting { (it.sku, it.qty) }.contains(("A-1", 2))` |
| `assertThat(total, is(greaterThan(100)))` | `assertThat(total).isGreaterThan(100)` |
| `assertThat(ratio).isWithin(0.01).of(0.33)` | `assertThat(ratio).isCloseTo(0.33, within = 0.01)` |

Each test method becomes a `test` block, `@DisplayName` its name, `@Tag` and `@Disabled` their annotations, and a `SoftAssertions` variable `@Softly`. The variables, the calls, `if` and `for` over a collection around the checks are written in Dovy as well. An exception of Java's own library, such as `IllegalArgumentException`, is a failure in Dovy, so its check becomes `fails()` and its message. What has no plain form stays in the file as a comment with its line, and the command ends with the count: `48 of 48 checks translated; 0 other statements left in comments`.

## 19.14 Performance and profiling tests

What JMH gives a Java project for benchmarks, and what a Java team builds by hand around it (allocation counters, heap checks, a profiler started from a test), is part of `dovy test` and `dovy bench`. The numbers come from the runtime's own counters ([20.10](20-debugging.md#2010-runtime-metrics-and-monitoring)), so a test needs no agent and no setup.

### Benchmarks

`bench` blocks ([19.11](#1911-benchmarks)) have what JMH has:

```kotlin dovy
import perf.{consume, measure}

@Param("size", [100, 10_000, 1_000_000])
bench "sorting" { size: Int ->
    let items = randomList(size, seed = 1)
    measure(warmup = 1s, time = 3s) { consume(items.sorted()) }
}

bench "map lookups" {
    let m = ["key-500": 500]
    measure("hit") { consume(m["key-500"]) }
    measure("miss") { consume(m["key-501"]) }
}
```

- Warm-up, measured time or iteration count per `measure`; `consume` keeps a result from being optimized away, as JMH's `Blackhole` does.
- `measureWith(setup, cleanup, label, runs, warmup) { value -> ... }` is for a block that uses up what it works on: `setup` makes a value for each run and `cleanup` puts it away, also after a failure, and neither is timed or counted. What all the runs share is made before the call.
- `@Forks(n)` runs a benchmark in `n` processes of its own, one after the other, from 1 to 100, and reports them together: the runs are added up, the mean and the spread are those of all the runs, and the median is the middle one. `[bench] forks` in `dovy.toml` says it for the project and `dovy bench --forks n` for one run. Without any of them, the benchmarks share one process.
- Modes: mean time per operation, throughput, single-shot time (cold start), and sampled latency with percentiles.
- `@Param("size", [100, 10_000])` runs a benchmark once per value of its parameter `size`, whose type is written: `bench "sorting" { size: Int -> ... }`. The values are literals. With several parameters, every value of one meets every value of the others. Several `measure` blocks in one benchmark are compared in one table.
- Each result reports time per operation with its spread, and per operation: bytes and objects allocated, cycle-collector time, peak live bytes, lock waits.
- `dovy bench` saves a baseline per machine in `target/bench/`; `--compare NAME` shows the change since the results saved as `NAME`, or since a branch, tag or commit of Git: its files are checked out in a temporary directory, away from the working tree, and its benchmarks run first, on the same machine; and `[bench] regress = "5%"` fails `dovy bench --check` in CI when a benchmark regresses by more than that, beyond noise.

### Performance assertions in tests

A test asserts on what a block of code costs. Counts (allocations, objects, live bytes, lock waits, fibers) are exact and the same in every build, so they are checked in every run. Times depend on the machine, so time limits are checked only in release builds (`dovy test --release`) and are reported as skipped in dev builds; a test that means something only there is left out of the others with `@When(profile = "release")` ([12.7](12-modules-and-packages.md)).

```kotlin dovy
import perf.{measure, measureFibers, assertNoAllocation, memoryDelta}

test "parsing stays fast and lean" {
    let text = embed("testdata/order.json")
    let r = measure(runs = 200) { Json.parse(text) }
    assert(r.median < 200us)
    assert(r.p99 < 1ms)
    assert(r.allocatedBytesPerRun <= 16 * 1024)
}

test "the hot path does not allocate" {
    let buf = Buffer(4096)
    assertNoAllocation { encoder.writeInto(buf, order) }
}

test "a thousand requests leak nothing" {
    let d = memoryDelta { repeat(1000) { app.handle(request) } }
    assert(d.liveBytes < 1024)            // after a cycle collection
    assert(d.fibers == 0)                  // every task finished
}

test "no lock waits under load" {
    let r = measureFibers(64, runs = 10_000) { cache.get(key) }
    assert(r.lockWaitTime < 1ms)
}
```

- `measure` returns a value with the median, mean, percentiles and spread of the time, and per run the bytes and objects allocated, the peak live bytes (`peakLiveBytes`: the most one run allocated and held at once, seen in the last warm-up run; null without one, and where programs cannot record themselves), the cycle-collector time and the lock waits; `measureFibers(n)` runs the block from that many fibers at once.
- `assertNoAllocation`, `assertMaxAllocations(n)`, `memoryDelta` and `@NoAlloc` ([23.8](23-targets-and-execution.md)) check allocation. The first two count what the block's own fiber allocates and the tasks the block starts, and nothing of what runs beside it; `memoryDelta` and `measure` count the whole program, a fiber started earlier that works for the block included, so a test that uses them is marked `@Serial`; `assertFasterThan(other, m, by = 10.0)` compares two measurements of one run rather than a time with a fixed figure, which holds across machines; saved results are compared by `dovy bench --check`.
- A failing assertion on allocations prints the counts and the places, recorded while the block ran, those with the most bytes first: `3 blocks, 192 bytes: labels (src/main.dovy:4)`. One check records at a time; when two overlap, or one runs inside `profile(memory = true)`, the check gives its counts without the places.
- `assertRunsWithin(limit, runs, warmup) { }` measures the block and checks its median in release builds. When it is over, the block runs again under the profiler, and the message lists the functions with the most time of their own: `  61.3% json.Lexer.next`. `assertWithin(limit, m)` checks a measurement already made, so it has the figures alone.

### Profiling in tests

```kotlin dovy
@Profile(cpu = true, memory = true)
test "checkout under load" { load(1000) { app.checkout(cart) } }

@Serial
test "parsing time goes to the lexer" {
    let p = profile(memory = true) { for _ in 0..<500 { Json.parse(text) } }
    assert(p.share("json.Lexer") > 50.0)
    assert(p.allocations.all { not it.place.contains("lexer.dovy") })
}
```

- `@Profile(cpu = true, memory = false, waits = false)` records a test with the profilers of [20.9](20-debugging.md#209-profiling), and the test runs alone, as with `@Serial`: what is recorded is the program. The recording and its flame graph are written to `target/test/profiles/<file>.<test>.dovyrec` and `.html`, those of the memory with `.memory` and of the waits with `.waits` before the extension, also when the test fails. The run names the pages at its end, and `junit.xml` has each as a property `profile` of the test.
- `dovy test --profiles` records the CPU of every test that has no `@Profile` of its own, one test after the other.
- `profile(cpu, memory, waits, rate) { }` records a block and gives a `Profile`: `share(name)`, the percentage of the time spent in the functions named `name` or below it (`json.Lexer` for all of its methods) and in what they call; `hottest(n)`; `allocations` and `waits`, by place; `save(path)`. `profileTo(path) { }` writes the files and gives what the block gives.
- Memory is recorded in full, not sampled, so the counts of `allocations` are exact and a block that allocates a lot runs slower.
- Each profiler makes one recording at a time, and the first keeps it: a `profile` inside another, or while `dovy profile` records the program, runs its block and records nothing, and a tool is told that the program is recording itself.
- Programs record themselves on Linux, macOS and Windows; elsewhere, or when built with `[profile] monitor = false`, the block runs, the profile is empty and `canProfile()` is false.

**Status:** in progress, roadmap step 7.3, item 11. Done, in both compilers: `bench` blocks, compiled like tests and left out by `dovy test`; `dovy bench [filter] [--dev] [--no-run]`, which finds them in source files, `*_test.dovy` files and every file under `tests/` and `benches/`, builds them in release mode, runs them one after the other and prints a table per benchmark with a row per `measure` (runs, median, mean and spread, p99, allocations and bytes per run). `measure`, `consume`, `assertNoAllocation`, `assertMaxAllocations`, `memoryDelta` and `costOf` are the `perf` package's (`import perf.{measure, ...}`), read from the runtime's counters with the cost of reading them taken off, so counts are exact in every build (`run/perf_measure.dovy`). `measure(label, runs, warmup)` gives a `Measurement` with `median`, `mean`, `spread`, `min`, `max`, `p90`, `p99`, `percentile(p)`, `allocationsPerRun`, `allocatedBytesPerRun`, `lockWaits`, `lockWaitTime`, `cycleTime` and `summary()`. `measureFor(time)` runs for a time, in batches, with `perSecond` for the throughput; `measureFibers(n)` runs from n fibers at once, whose own costs are taken off (a function of its own, since what several fibers run must be shareable); `assertWithin(limit, m)` and `assertFasterThan(other, m, by)` check times in release builds only. `dovy bench --save NAME` writes `target/bench/NAME.tsv`, `--compare NAME` shows what changed, and `--check` fails when a median rose by more than `--regress` percent (5) with means further apart than twice their standard error, or when a run allocates more. `@Param`, `@Forks`, `[bench] forks` and `regress`, `measureWith`, the places in the message of a failing check on allocations, `profile`, `@Profile` and `dovy test --profiles` are done in both compilers (`selfhost_test`, `run/perf_profile.dovy`). `--compare` takes a branch, tag or commit too. `peakLiveBytes`, the column `peak bytes` and `assertRunsWithin` close the list; a time is compared with saved ones by `dovy bench --check` alone, as only benchmarks save their results. The compiler's own benchmark gates (`dovy bench-gate`, [27.9](27-performance.md#279-benchmark-gates)) are separate.

---

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
