# Testing

Tests are part of the language: a `test` block sits next to the code it checks, and `dovy test` finds, builds and runs every test in parallel. Test code sees the private members of its own package, so nothing has to be made public to be tested.

## Writing tests

```kotlin dovy preview
pub fun discounted(cents: Int, percent: Int): Int = cents - cents * percent / 100

test "a discount takes a percentage off" {
    assert discounted(1000, 15) == 850
    assert discounted(0, 50) == 0
}

@Timeout(30ms)
@Tag("slow")
test "answers quickly" {
    assert lookup("ada") == 5
}

@Ignore("waiting for the new tax rules")
test "VAT on books" {
    assert false
}
```

Tests live in three places, and none of them is part of a normal build:

- `test` blocks in any source file;
- files whose names end in `_test.dovy`;
- the `tests/` directory of the project, for tests that use the package from outside.

When `assert a == b` fails, the message shows the expression and both sides.

## Running them

| Command | What it does |
|---|---|
| `dovy test` | Runs every test, in parallel, one per core |
| `dovy test --fail-fast` | Stops at the first failure |
| `dovy test --jobs 2` | Runs at most two tests at once |
| `dovy test --tag slow` / `--skip-tag slow` | Only, or all but, the tests with a tag |
| `dovy test --changed` | Only the tests affected by uncommitted changes |
| `dovy test --release` | Runs the tests against the optimized build |
| `dovy test --coverage` | Measures line coverage and writes `target/test/lcov.info` |
| `dovy test --coverage-min 80` | Fails when coverage is below 80% |
| `dovy test --format teamcity` | Reports in the format IDE test trees read |

`@Serial` runs a test alone, after the parallel ones, and `@Timeout` sets its time limit (60 seconds by default).

## Time, disks and clusters you control

Code that sleeps, waits, retries or schedules is hard to test against a real clock. Inside `TestClock().run { }`, `sleep`, `timeout`, `Instant.now()`, cache expiry, retry back-off, rate limits, circuit breakers and scheduled jobs all read a clock that moves only when the test advances it: hours pass in milliseconds, and every run does the same thing.

```kotlin dovy preview
let clock = TestClock()
clock.run {
    let job = async {
        sleep(3h)
        "done"
    }
    clock.advance(3h)
    assert await job == "done"
}
```

The `fs` package has a simulated disk that can lose what was not synced, and `cluster.simulate(nodes = 5)` runs a whole cluster inside one process over a simulated network that loses, delays and cuts messages, deterministically from a seed. See [Distributed systems](16-distributed-systems.md).

## Testing services

A controller's router answers requests without a network (`router.handle(Request("GET", "/todos"))`), `sql.memory()` gives a database for tests, and dependency injection replaces a component for one test. The [web services](10-web-services.md) and [data](12-data-and-repositories.md) guides show both.

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the specification.
