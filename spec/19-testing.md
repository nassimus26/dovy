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
- **Integration tests that must prove the public API.** A file under `tests/` marked `@PublicApiOnly` at its top is checked with normal visibility, so it fails to compile if it needs anything that is not `pub`.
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
| `assertNear(a, b, tolerance)` | Floats and tensors within a tolerance |
| `assertFails { ... }` | That a block fails; returns the failure, so `assert assertFails { f() }.message.contains("range")` |
| `assert r is Err(NotFound(_))` | A specific error, with a pattern |
| `assertSnapshot(value)` | Against a stored snapshot (19.10) |

One keyword covers what other frameworks need dozens of matcher functions for.

## 19.4 Fallible tests

A test body may use `?`. An `Err` that reaches the end fails the test and prints the error with its cause chain.

```kotlin dovy
test "config loads" {
    let config = Config.load("testdata/app.toml")?
    assert config.port == 8080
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

An expensive fixture shared by many tests is a `lazy let` in test code: it is built once per run, the first time a test needs it, and must be shareable between fibers like every `lazy let`. Tests that use it still run in parallel.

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

**Status (clock):** the clock exists as `TestClock` in the prelude: `clock.run { }` sets it as a context value, so the block and every task started in it read it, and `clock.advance(d)` moves it one deadline at a time, letting the fibers woken at each deadline run until they wait again (no fiber has touched the clock for a millisecond of real time) before moving on. `sleep`, `timeout`, `Instant.now()`, log records, span start times and the clocks of `cache`, `resilience` and `schedule` read it; a `timeout` arms its runtime timer far ahead and the clock fires it, from whichever fiber moves the clock, when it reaches the limit (`run/test_clock.dovy`, in every build and the reference interpreter). `test` is a binding of the prelude: `dovy test` gives each test fresh fakes (both compilers' runners), and `test.clock` is that test's `TestClock`, in place from the first time the test asks for it (so a test that never asks keeps the real clock and its real sleeps), until `test.realClock()`. `test.database()` (in `sql`, imported as `sql.{database}`) is an empty in-memory database with the project's `migrations/` applied, the test's alone, and `test.conflict(db, writes = 1)` makes the next writes through `db` fail with a conflict (24.6). `test.env` is the test's `TestEnv`: `set(name, value)`, `remove(name)` and `clear()` hide the process's variables from `os.env`, the configuration sources, `TimeZone.system()` and `term`, for that test and the tasks it starts alone (a child process started with `os.run` still gets the process's own environment). `test.random(seed, crypto = false)` starts a SplitMix64 sequence for the test: from then on `math.Random()` takes its seed from it and `Uuid.v4()` and `Uuid.v7()` their random bits, and `crypto.random` too with `crypto = true`, so a failing test repeats with the same values; a test that never asks draws from the system. `test.network` refuses, in every test, connections and name lookups for any machine but the test's own (loopback addresses, `localhost`, Unix sockets), with a `PermissionDenied` `NetError` that names `test.network.allow(...)`; `allow("host:port")`, `allow("host")` or `allow("*")` lets them through and `refuse(...)` closes one more, loopback included. `test.http.on(method, url)` (`"*"` for any method, a URL ending in `*` for a prefix; the last matching rule answers) `.returns(status, body, headers)`, `.returnsBytes` or `.fails(message)` answers `http.send`, `get`, `post`, `sendHttp2`, `sendHttp3`, `http.Client` and the typed clients of `@HttpClient` without a connection, `rule.calls` counts them and `test.http.requests` lists them; other requests go out under `test.network`. `test.disk` (in `fs`, imported as `fs.{disk, realDisk}`, since a binding named `fs` would hide the package) is a `SimDisk` (19.9) set for the rest of the test through `ContextKey.setForTest`, which any package may use to give a test a fake of its own; `write(path, text)` makes the directories above, `read` and `has` look, and `test.realDisk()` goes back to the real file system. Outside a test, `test` fails naming `dovy test` (`build.rs` `dovy_test_gives_each_test_its_fakes`). Not yet: the deadlines of `select` under `test.clock`.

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
- `test.disk` is a simulated file system that `fs` uses inside the test, on one node or each node of `test.cluster` ([29.11](29-distributed-execution.md#2911-observability-debugging-and-testing)). Faults are injected by policy, from the test's seed: writes torn at any sector, data written but not synced lost at a crash, renames and creates not made durable by `fs.syncDir` undone, read errors, a full disk, and slow devices. `test.fs.crash()` drops everything not synced, so recovery code is tested against what a real crash leaves.
- `dovy test --race` runs with a scheduler that explores different interleavings, and reports deadlocks and failures with the schedule that produced them, which `--schedule` replays.

**Status (2026-12-11).** `deterministic(seed, explore) { ... }` in the prelude runs its block, and every task it starts, as a deterministic simulation: on a carrier of its own that never steals or is stolen from and is never preempted, on a virtual clock that jumps to the next deadline whenever no fiber of the simulation is ready, so `sleep`, `timeout`, `Instant.now()` and every timer read virtual time and hours pass at once; with `explore`, the seed picks which ready fiber runs next, so the same seed replays an interleaving exactly and other seeds try others (`run/deterministic_simulation.dovy`). The reference interpreter runs it on its own virtual time, with the seed as its schedule. `dovy test --race[=N]` runs each test under N schedules (20 by default) and reports the first failing one with its seed, and `dovy test --schedule SEED` replays it. A simulated cluster run inside it replays to the nanosecond (`run/cluster_deterministic.dovy`), also while other tests run in the same process: a fiber of a simulation that finds a lock held by a fiber outside it (a context key's values, an object both reach) waits for it on its own carrier instead of letting the simulation's other fibers run meanwhile. A simulation cancelled by a time limit is torn down in full: a dying object's `close()` finishes its waits before the cancellation goes on, while the timeouts it arms itself still fire. Not yet: deadlocks inside a simulation are reported by the test's time limit rather than at once, and real I/O inside one is not refused.

## 19.10 Snapshot tests

`assertSnapshot(render(page))` compares a value's `show()`, or a string, against a file stored beside the test under `__snapshots__/`, and shows a diff. `dovy test --update-snapshots` accepts the new output, and review sees it as a normal file change.

## 19.11 Benchmarks

```kotlin dovy
bench "parsing a large document" {
    let text = embed("testdata/large.json")
    measure { Json.parse(text) }
}
```

`dovy bench` runs each benchmark until the timing is stable and reports the mean, the spread, allocations per run, and the change against a saved baseline. Benchmarks always run in release mode.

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
| `dovy test --no-run` | Build the test runner and print its path, without running it |
| `dovy test --update-goldens` | Write the golden images that `toMatchGolden` compares with, instead of comparing ([30.12](30-user-interfaces.md#3012-testing-component-tests-and-application-tests)) |

**Status:** `dovy test --coverage` measures line coverage of the project's own files, outside its tests: the compiler marks the first statement of each source line in each block, the test binary records the lines that run, and a statement counts as run when any line it spans ran. It prints the share per file with the lines not run, and writes `target/test/lcov.info`; `--coverage-min` fails the run below its percentage. Branch coverage and the editor view are not done yet.

- **`--release`** builds the tests and the program with the release backend, so `@When(profile = "release")` holds; the runner and its objects are in `target/test/release`, and the reports stay in `target/test`.
- **`--changed`** reads the uncommitted changes from Git (`git status`: modified, added, renamed and untracked files), so the project must be in a Git repository. A test is affected when a changed Dovy file of the build is in the test's package or in a package that package imports, directly or through other packages; the files of path dependencies count like the project's own. Any other changed file under the project's directory (the manifest, the lock file, embedded data, schemas, a deleted source file) affects every test, except Markdown files and what is under `target/`. The tests left out count as filtered out, and a line on standard error says what was found (`--changed: 2 changed files in the build`). It combines with filters and tags.

- **`--target NAME`** builds the tests and the program for another target ([23.4](23-targets-and-execution.md#234-cross-compilation)), so `Target.os()`, `@When(os = ...)` and the sizes of C types are the target's, and runs the runner there. A target with this machine's system and processor runs directly (`linux-x64-musl` on `linux-x64`; Intel macOS programs on Apple silicon). Any other runs through a *runner program*, which gets the path of the test runner as its last argument and passes on its output and exit status. It is, in this order: the words of the environment variable `DOVY_TEST_RUNNER`; the target's `runner` in `dovy.toml`, a string split at blanks or a list of the program and its arguments; an emulator `dovy` knows and finds on the `PATH`, which is `qemu-aarch64` or `qemu-x86_64` (or their `-static` builds) for Linux on the other processor, pointed with `-L` at `/usr/aarch64-linux-gnu` or `/usr/x86_64-linux-gnu` when the directory is there, and `wine64` or `wine` for Windows programs of this machine's processor. Without one the run stops before building anything and says how to name one. The runner, its objects and the reports (`junit.xml`, `lcov.info`) of another target are in `target/test/NAME`, and the tests run in the project's directory as always. A runner program can also copy the tests to a device and run them there, as long as it passes the results back on its standard output.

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
- Every test has a time limit of 60 seconds, changed per test with `@Timeout(d)` or for the project in `dovy.toml`. A test that hits it fails with the stack of every fiber it started.
- Services are tested in process with `TestClient`, `test.database()` and `wire` overrides ([chapter 24](24-conveniences.md#2410-testing-these-features)).
- Output is quiet on success and detailed on failure. Results are also written as JUnit XML for continuous integration.
- `--format teamcity` prints the id-based form of TeamCity service messages: node `0` is the run, each file with selected tests a suite under it, each test a node under its file. Tests run in parallel, so a test's `testStarted` comes with its result, carrying its `duration`; a failure carries the first line of the message and the whole message as details; ignored tests come first. Each node's `locationHint` is `dovy://FILE:LINE` (a file's suite has no line). What the tests print goes to standard output between the messages, and the summary stays on standard error.

## 19.13 Migrated tests

`dovy migrate` translates JUnit, pytest and PHPUnit tests into `test` blocks: `@Test` methods become tests, `@BeforeEach` becomes a setup function, parameterized tests become table tests, and Mockito and `unittest.mock` usage becomes `mock<T>()`, `spy` and `stub`. Tests that reached private members through reflection become plain accesses, since test code sees every member. The original tests, run unchanged against the migrated program, decide whether a migration is accepted ([16.1](16-migration.md#161-the-promise)); the translated tests must agree with them, and are the project's tests from then on.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
