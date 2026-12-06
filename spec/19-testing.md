# 19. Testing

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked**.

## 19.1 Tests

```kotlin dovy
test "deposit increases the balance" {
    let account = Account(id = 1, balance = Money(100))
    account.deposit(Money(50))
    assert account.balance == Money(150)
}
```

- A `test` block has a name in plain language and a body. It may appear in any file. By convention, tests for `pricing.dovy` live in `pricing_test.dovy` in the same package.
- Tests see every `internal` declaration of their package, and a test file sees the private declarations of the file it tests (`pricing_test.dovy` those of `pricing.dovy`), so helpers are tested directly without being widened ([6.2](06-visibility.md#62-rules)).
- Test code is compiled only by `dovy test`. It adds nothing to a normal build.
- Tests run in parallel, each on its own fiber. A test that must run alone is marked `@Serial`.

## 19.2 Assertions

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

One keyword covers what other frameworks need dozens of matcher functions for. `assertFails { ... }` checks that a block fails, and `assertNear(a, b, tolerance)` compares floats.

## 19.3 Fallible tests

A test body may use `?`. An `Err` that reaches the end fails the test and prints the error.

```kotlin dovy
test "config loads" {
    let config = Config.load("testdata/app.toml")?
    assert config.port == 8080
}
```

## 19.4 Table-driven tests

```kotlin dovy
test "parsing durations" for (input, expected) in [
    ("5s", 5s),
    ("2min", 2min),
    ("1h", 1h),
] {
    assert Duration.parse(input) == Ok(expected)
}
```

Each row is reported as its own test.

## 19.5 Setup and cleanup

There are no setup or teardown hooks. Shared setup is a function, and cleanup is `use`:

```kotlin dovy
fun testDb(): TestDatabase = TestDatabase.create(schema = embed("schema.sql"))

test "inserting a user" {
    use db = testDb()
    let repo = UserRepo(db.pool)
    repo.add(NewUser("Ada"))?
    assert repo.count()? == 1
}
```

## 19.6 Test doubles

Because dependencies are expressed as traits, a double is another implementation. `mock<T>()` generates one at compile time:

```kotlin dovy
test "sends a welcome mail" {
    let mailer = mock<Mailer>()
    let service = SignupService(mailer)

    service.register("ada@example.com")?

    assert mailer.calls(Mailer.send).count == 1
    assert mailer.calls(Mailer.send)[0].to == "ada@example.com"
}
```

`mailer.returns(Mailer.send, Err(Timeout))` sets a result. `fake<Clock>()` and `ContextKey` overrides replace time and other ambient dependencies.

## 19.7 Property tests

```kotlin dovy
test "sorting is idempotent" for list in arbitrary<List<Int>>() {
    assert list.sorted().sorted() == list.sorted()
}
```

`arbitrary<T>()` generates random values of any type with a derived or written generator, and shrinks a failing case to a minimal one. The seed is printed, so a failure can be replayed.

### Fuzzing

`dovy test --fuzz "sorting is idempotent"` runs a property test as a coverage-guided fuzzer, using the same `arbitrary<T>()` generators, until it is stopped or finds a failure. Failing inputs are saved under `testdata/fuzz/` and run as ordinary cases from then on.

## 19.8 Snapshot tests

`assertSnapshot(render(page))` compares against a stored file and shows a diff. `dovy test --update-snapshots` accepts the new output.

## 19.9 Concurrency in tests

- `async` and `await` work in tests as anywhere else.
- `test.clock` is a virtual clock: `sleep(1h)` returns at once and timers fire in order, so time-dependent code is tested without waiting.
- `dovy test --race` runs with a scheduler that explores different interleavings, and reports deadlocks and failures with the schedule that produced them.

## 19.10 Benchmarks

```kotlin dovy
bench "parsing a large document" {
    let text = embed("testdata/large.json")
    measure { Json.parse(text) }
}
```

`dovy bench` runs each benchmark until the timing is stable and reports the mean, the spread, allocations per run, and the change against a saved baseline. Benchmarks always run in release mode.

## 19.11 Running tests

| Command | Does |
|---|---|
| `dovy test` | All tests, dev build |
| `dovy test pricing` | Tests whose package or name matches |
| `dovy test --release` | The same tests against the optimized build |
| `dovy test --coverage` | Line and branch coverage, as a report or in the editor |
| `dovy test --changed` | Only tests affected by uncommitted changes |
| `dovy test --doc` | Only documentation examples |

- Tests under `tests/` are integration tests: each file is a separate program that sees only the public API.
- `@Ignore("reason")` skips a test. `@When(...)` restricts it to a platform.
- Every test has a time limit of 60 seconds, changed per test with `@Timeout(d)` or for the project in `dovy.toml`. A test that hits it fails with the stack of every fiber it started.
- `@Tag("slow")` labels a test. `dovy test --tag slow` and `--skip-tag slow` select by label.
- Services are tested in process with `TestClient`, `test.database()` and `wire` overrides ([chapter 24](24-conveniences.md#2410-testing-these-features)).
- Output is quiet on success and detailed on failure. Results are also written as JUnit XML for continuous integration.

## 19.12 Migrated tests

`dovy migrate` translates JUnit, pytest and PHPUnit tests into `test` blocks: `@Test` methods become tests, `@BeforeEach` becomes a setup function, parameterized tests become table-driven tests, Mockito and `unittest.mock` usage becomes `mock<T>()`. These translated tests are what verifies the migration itself.
