# 19. Short versions

## Intro

Tests are part of the language: write a `test` block, run `dovy test`. Mocks, a fake clock and benchmarks are included.

## 19.1

{example}

- A test has a name in plain words, and can be in any file. By habit, the tests of `pricing.dovy` go in `pricing_test.dovy`.
- Tests run at the same time, each with its own clock, files and network. Mark one `@Serial` if it must run alone.
- They are never part of the program you ship.

## 19.2

A test can use everything in its project, private parts included.

{example}

The other rules stay: a test cannot change a `let`, or build an object its `init` would refuse.

## 19.3

{example}

When it fails, `assert` shows the value of each part, and the difference between two large values:

{example}

| Write | Checks |
|---|---|
| `assertNear(a, b, tolerance)` | Two numbers are close |
| `assertFails { ... }` | The block fails |
| `assert r is Err(NotFound(_))` | The error is this one |

## Fluent assertions: `assertThat`

To check a whole collection or object in one readable line:

{example}

## 19.6

There is no setup or teardown to learn. Shared preparation is a function, and `use` cleans up at the end of the test, even when it fails.

{example}

## 19.7

Replace a part of the program with a false one, in tests only.

## Mocks

{example}

- `mock<T>()` works for any trait and any class.
- `returns` gives its answer. A call you did not prepare makes the test fail.

## Free functions and global bindings

{example}

`stub` replaces a function until the end of the test, for this test only.

## Fakes for the outside world

| Fake | Lets you |
|---|---|
| `test.clock` | Move time forward: `test.clock.advance(5min)` |
| `test.disk` | Use files that exist only in memory |
| `test.http` | Choose the answers of a website |
| `test.random(seed)` | Get the same random numbers each time |
| `test.database()` | Use an empty database |

A test cannot reach the real network unless you allow it, so it never calls a real service by mistake.

## 19.8

Instead of choosing examples, state a rule that is always true:

{example}

Dovy tries many random values. When one breaks the rule, it finds the simplest one that does.

## 19.9

- Every fiber a test starts ends with it, and its failure fails the test.
- With `test.clock`, `sleep(1h)` returns at once.
- `dovy test --race` tries different orders of execution, to find the bugs that show up only sometimes.

## 19.10

`assertSnapshot(value)` compares a value with a copy saved in a file, and shows what changed. To accept the new version, run `dovy test --update-snapshots`.

## 19.12

| Command | Runs |
|---|---|
| `dovy test` | All the tests |
| `dovy test pricing` | Those whose name contains `pricing` |
| `dovy test --release` | The same, on the fast build |
| `dovy test --fail-fast` | Until the first failure |

A test may take 60 seconds. `@Timeout(d)` changes that for one test, and `[test] timeout` in `dovy.toml` for the project. One that does not stop is ended, and the tests it interrupted run again.

## 19.14

A test can also check what the code costs: its time, and its memory.

## Benchmarks

{example}

`dovy bench` measures a piece of code until the result is stable. `@Param` runs it once for each of several values. `--compare` shows the change since a saved result or a branch, and `--check` fails when it became slower.

## Performance assertions in tests

{example}

The number of allocations is exact, so it is checked in every build. Times are checked only in release builds, because they depend on the machine.

## Profiling in tests

{example}

`@Profile` records where the time goes during a test, and adds the picture to the report.
