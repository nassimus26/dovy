# Lane 5: Dovy-DB, its drivers and Dovy-Cache with the checks the compiler proves

Branch `lane5-modern-db-cache`, on top of `perf-base` (5e66db811). Each commit is one step in one product and can be taken or left on its own, with two exceptions: the commits on `db/geo` and `db/search` that give functions their arguments by name need the commit before them on `db/core` (the adapters `ofOne` to `ofFive`), and the commits that only add marks come after those that change the same files.

Two commits need the one that corrects them: `4960b8894` (the arguments of Dovy-Cache's commands) is a fifth slower without `9ebddd553`, and `1c8d8a634` (the types of `db/core`) copies more without `4cc6eb34e`.

This is not a rewrite of every module. The conditions that could be proved with the language as it is were proved, module by module, starting where the most were; what is left, and why, is at the end.

## Figures

Conditions of each product's own code, tests left out, as `dovy check --facts` counts them. "Checked" is tested when the program runs.

| | Proved before | Checked before | Proved now | Checked now |
|---|---|---|---|---|
| Dovy-DB (`db/`) | 1305 | 3104 | 1608 | 2774 |
| Drivers (`db-drivers/`) | 184 | 310 | 217 | 245 |
| Dovy-Cache (`cache/`) | 945 | 1592 | 1124 | 1396 |
| **All** | **2434** | **5006** | **2949** | **4415** |

Indexes of lists alone, the checks a loop pays for:

| | Checked before | Checked now |
|---|---|---|
| Dovy-DB | 1373 | 1087 |
| Drivers | 70 | 51 |
| Dovy-Cache | 597 | 412 |

| | Dovy-DB | Drivers | Dovy-Cache |
|---|---|---|---|
| Functions marked | 307 | 0 | 100 |
| of them `@NoSuspend` / `@NoAlloc` / `@NoFail` | 307 / 148 / 77 | | 99 / 41 / 12 |
| Types with a condition | 15 | 3 | 1 |
| `requires` and `ensures` | 8 | 0 | 0 |
| `require` that replaces the checks after it | 12 | 1 | 119 |
| `@Suppress("unproved-condition")`, with its reason | 2 | 2 | 1 |

No `unsafe` and no trusted fact was added. No check was removed that was not proved, and none was weakened: `u8(x & 255)` became `u8.wrapping(x)`, which gives the same byte for every `x`.

<details><summary>By package (proved / checked)</summary>

| Package | Before | Now |
|---|---|---|
| `db/core` | 302 / 982 | 455 / 973 |
| `db/sql` | 291 / 534 | 292 / 521 |
| `db/server` | 47 / 71 | 47 / 72 |
| `db/cluster` | 81 / 186 | 92 / 173 |
| `db/search` | 250 / 749 | 350 / 604 |
| `db/geo` | 170 / 290 | 182 / 172 |
| `db/vectors` | 21 / 24 | 31 / 24 |
| `db/graph` | 20 / 14 | 20 / 14 |
| `db/documents` | 12 / 17 | 12 / 17 |
| `db/timeseries` | 22 / 56 | 31 / 46 |
| `db/hybrid` | 4 / 1 | 4 / 0 |
| `db/keyspaces` | 1 / 5 | 1 / 3 |
| `db/s3` | 0 / 0 | 0 / 0 |
| `db/migrate` | 10 / 23 | 10 / 23 |
| `db/flow` | 0 / 3 | 1 / 0 |
| `db/node` | 21 / 4 | 21 / 1 |
| `db/replica` | 9 / 38 | 5 / 36 |
| `db/replicate` | 41 / 103 | 51 / 91 |
| `db/replicate-stream` | 3 / 4 | 3 / 4 |
| `db-drivers/migrate` | 87 / 27 | 92 / 2 |
| `db-drivers/mongo` | 24 / 73 | 20 / 58 |
| `db-drivers/mysql` | 21 / 74 | 50 / 69 |
| `db-drivers/postgres` | 39 / 130 | 35 / 115 |
| `db-drivers/sqlite` | 13 / 6 | 20 / 1 |
| `cache/core` | 785 / 1200 | 966 / 1028 |
| `cache/lua` | 144 / 369 | 144 / 367 |
| `cache/flow` | 7 / 21 | 5 / 1 |
| `cache/server` | 9 / 2 | 9 / 0 |

</details>

## What was rewritten

### Dovy-DB

- **Core.** `Width` (1 to 8 bytes), `Natural`, `Priority` (0 to 255), `Bits` (0 to 62) and an encryption that has a master key are types; `putFixed`, `fixedAt`, `beKey`, the variable-length integers, `bitsFor`, `packInts` and the `Keyring` rely on them. A log record keeps its place beside its bytes, where two lists had to agree. The search for a deadlock and the release of a savepoint's locks use no index. 199 functions are marked: the codecs, the memtable, the row cache, the lock table, the log's cuts and the engine's commit steps never park, and the look-ups never allocate. The hot paths of aggregation and column scans were left as they are, for the team that works on their speed.
- **Extensions.** `ofOne` to `ofFive` hand a SQL function its arguments by name: `ofTwo({ a, b -> ... })` instead of `a[0]` and `a[1]`. 107 functions of PostGIS and of the text search use them.
- **Search.** Lists that belong together (documents, scores, lengths) are tested once and then read without checks. The four weights of a rank, a phrase's place for each word and a mark for each token are stated.
- **Geo.** A ring is walked without indexes, so `insidePolygon` is proved never to fail; a matrix has nine cells. The predicates of the plane and of the sphere carry all three marks.
- **Vectors.** Two vectors that are measured have the same length, stated once: `dot` and `distance` never park, allocate or fail. `insertSorted` changes its list in place and no longer copies it for each vector found.
- **Time series.** A chunk is made of at least one point, a bucket has a length above zero. The integer part of a number is taken by the language, where a search by halves stood.
- **Cluster, replicas, replications, SQL and the small packages.** A backup has a value for each key, tested once; rows of a fixed shape are counted once; a password is hashed by `crypto.pbkdf2`; sums of times are held at the end of what a number holds.

### Drivers

- **SQLite and `migrate`** have `unproved-condition = "deny"`: 20 of 21 and 92 of 94 conditions are proved, the others are in functions that say why they are checked.
- **PostgreSQL, MySQL, MongoDB.** Hand-written Base64 encoders and PBKDF2 gave way to the standard library's. They were compared first on 301 texts and 246 keys, all the same, and hashing a password at 4096 rounds takes 0.6 ms instead of 3.0 ms (dev build). The Base64 *decoders* stay: the library's also takes the alphabet for URLs and blanks, which would change what counts as a stored password.

### Dovy-Cache

- **Commands.** 118 handlers begin with how many arguments they need (`require(a.count >= 3)`), taken from Redis's arity in the command table, and read them without a check. As a `requires` it made every command 17% to 30% slower (gap 13), so it is not one.
- `clampRange` gives natural numbers; `BITOP` works in place, where it made a list for each source.
- The keyspace, the types a key holds and the protocol's reader are proved never to park: they run under the store's lock.
- **`cache/server`** has `unproved-condition = "deny"`.

## Tests run

On the final code, all passed: 681 tests of 23 packages in dev, `db/stress` among them, 652 tests of 22 packages in release, and the 19 checks of the drivers in both. `perf-base` was run first in the same way and passed the same, but for `db/cluster` in release, which was run on the new code only.

Not run: `db/stress` in release, the suites of other projects (Redis's own, redis-py, ioredis), the drivers against real servers, and the conformance suite of the compilers, since no compiler changed. `cache/server` and `db/node` have no tests: they compile, and the first was run under `redis-benchmark`. No existing test was changed but for unused names and imports.

## Speed

Release builds of the base and of this branch, run in turns on 4 shared cores: the median of nine runs after one that is not counted, as `bench/METHOD.md` says. Both gave the same results. The machine is noisy: the base program measured against itself moved by up to 10%, so where a difference mattered, instructions were counted with callgrind.

| Dovy-DB | Time against the base |
|---|---|
| Commits, reads by key | +1.3%, +0.1% |
| Loads of rows, of columns | +3.5%, +4.8% (see below) |
| Scans of rows, of columns | -0.3%, -1.6% |
| SQL: inserts, reads by key, groups | +8.8% (see below), +0.1%, +0.2% |
| Text search: inserts, queries | -3.9%, -3.6% |
| PostGIS functions: inserts, queries | -7.0%, -1.2% |
| Vectors: added, searched | -7.7%, -4.5% |
| Chunks of a time series | -30.2% |

Loads and SQL inserts were measured again alone, with fifteen runs: +5.7%, +9.6% and -5.7%, no steadier than before. Their instructions are 0.2% *fewer* than the base's (4.173 against 4.181 thousand million). One cause of more copying was found on the way and repaired after these measurements: the writes of a transaction were listed without making room for them first. By time alone, the 3% for loads is not shown; by instructions it is.

| Dovy-Cache, `redis-benchmark -P 16` | Against the base | The base against itself |
|---|---|---|
| SET, GET, INCR | +0.0%, +5.7%, -2.7% | -6.0%, +10.4%, -0.9% |
| LPUSH, RPOP, SADD | -3.2%, -6.9%, +0.8% | -4.7%, -4.3%, +4.8% |
| HSET, ZADD | +2.4%, -8.1% | +4.9%, -7.5% |

Here more is better. Over nine commands it executes 1.1% more instructions than the base. `BITOP` answered 15% more requests, measured before the last change to the commands and while the machine was busy.

## Changes a caller can see

Each makes a wrong call an error where it is written, or at the call, instead of a failure further in.

| Where | Was | Is |
|---|---|---|
| `dovydb.beKey(n, width)` | `Int` | `Width`: 1 to 8 |
| `BackupSchedule.start(keep)` | `Int` | `Natural`. A negative one removed every backup and then failed |
| `dovydb_timeseries.encodeChunk(points)` | any list, an empty one failed | `SomePoints`: at least one |
| `ClusterDatabase.restore(batch)` | `Int`, 0 never ended | `KeysAtOnce`: 1 or more |
| `dovydb_sql.passwordVerifier(iterations)` | `Int` | `Rounds`: 1 or more |
| `sqlite.Connection.open(busyTimeoutMillis)` | `Int`, failed past 32 bits | `CInt` |
| `dovycache.clampRange` | `(Int, Int)?` | `(Natural, Natural)?` |
| The `cmd...` functions of `dovycache` | failed at a missing argument | fail as they start |

New public names: in `dovydb`, `Natural`, `Width`, `Priority` and `ofOne` to `ofFive`; `Natural` in `dovycache`; the types in the table.

Three results differ, all where the program used to stop with a failure:

- Damaged data in Dovy-DB that names a length near 2^63 is reported as damaged. The sum that found it overflowed before.
- `VectorIndex.exact` finds nothing when it is asked for 0 vectors, and a live top-n whose limit and offset add up past 2^63 gives all the rows there are.
- Times and options near the end of a 64-bit number (`--lost-after`, a job's delay, a limit of `hybridSearch`) are held there.

## Compiler gaps

Nothing was changed in either compiler. `dovy` and `dovyc` accept the same code: on the five packages compared (`sqlite`, `migrate`, `postgres`, `db/vectors`, `cache/flow`) they give the same number of conditions, proved and checked.

1. **`unproved-condition = "deny"` cannot be used in a package with tests.** It also covers the test files, and the test runner the compiler writes itself, so `dovy test` does not build: `<test runner>:24: this needs a result that fits the type: nowNanos() - start`. `db/s3`, `db/hybrid`, `db/flow`, `db/keyspaces` and `cache/flow` have nothing unproved outside functions that say so, and can take the setting the day it leaves out tests.
2. **A named constant has no value for the prover**, though 32.1 allows a `const`: `n % SIZE` with `const SIZE: Int = 8` "needs a divisor that is not 0", and `where it in 0..MOST` is "not read yet".
3. **The count of a `Bytes` is no place.** `requires i + 8 <= b.count` is refused, `b[i]` is not listed, and not even `b.count >= 0` is known. In a database most conditions are about `Bytes`; this is the largest gap. A condition on the result of `Bytes.count` in the prelude would already remove about half of the 27 checks of types in `db/core`.
4. **`n & 7` is not known to be in 0..7**, nor is anything of `>>` on a number that is not negative.
5. **What a list's functions give is not known**: the count of `List.generate(n)`, the `i` it hands its lambda, the `i` of `xs.indexed()`, that `indexOf` gives a place of the list, that `split` gives at least one piece.
6. **`xs.count + 1` may overflow**: a count has no upper bound for the prover.
7. **`let at = h.at` loses the condition** of the field `at: Place`; `let at: Place = h.at` keeps it.
8. **A branch given as an argument is checked** though both its ends are proved: `take(if some { 0 } else { p })`. The same as the result of a function is proved.
9. **`Int(x)` of an `i32` that is not a name** is not known to fit 32 bits; with a `let` before it, it is.
10. **`Bytes.readI64` counts as allocating**, so no function that reads a key can be `@NoAlloc`.
11. **`List.indices`** (32.3) does not exist, and a bound of a type is refused from 2^62 - 1 on, with the message for something that cannot be read.
12. **`dovy fix`** renames a variable to `_name` as "never used" where its only use is in a `comptime for` (`indexes` in `db/migrate/src/models.dovy`), and changes the files of the packages a project depends on by path, those of its tests included.
13. **A checked `requires` costs the function that calls, on every path.** `runKeyed` of Dovy-Cache is a `match` with some 170 calls, of which one runs. With a `requires` on each function called it took 1,200 instructions more for each command (callgrind: 79 million before, 127 million after, for 40,000 commands). Why was not looked into; the work seems to be done on entry, for all the calls.

```kotlin dovy
const SIZE: Int = 8
type Place = Int where it in 0..1000
class Holder(pub var at: Place = 0)

fun constant(n: Int): Int = n % SIZE                                             // 2: checked
fun mask(xs: List<Int>, n: Int): Int = if xs.count == 8 { xs[n & 7] } else { 0 } // 4: checked
fun left(b: Bytes, at: Place): Int = if at < b.count { b.count - at } else { 0 } // 3: checked
fun third(n: Int): Int {
    let xs = List.generate(n) { i -> i }
    return if n > 3 { xs[3] } else { 0 }                                         // 5: checked
}
fun found(xs: List<Int>, x: Int): Int {
    let at = xs.indexOf(x) ?? return 0
    return xs[at]                                                                // 5: checked
}
fun next(h: Holder): Int {
    let at = h.at
    return at + 1                                                                // 7: checked
}
fun take(p: Place): Int = p
fun branch(some: Bool, p: Place): Int = take(if some { 0 } else { p })           // 8: checked
```

## What is left, by module

- **`db/core`** (973 checked): `memtable`, `columns` and `db` read lists that agree by construction but are fields of a class, which the prover does not relate. It takes one list of records, or the gaps 2 to 4. `StoredFold`, `AggFolder` and `Table.scanStored` were not touched, on purpose.
- **`db/sql`** (521): `Session.rowsOf`, `eval`, `insert`, `RowChanges.note`, `pairPlan`, `rangeOf`. The number of operands of an `Expr.Op` could be part of its type; that changes the parser and the executor together. Only marks were added there.
- **`db/search`** (604): the stemmers, the parser of `tsquery` and `SegmentWriter.encode`. **`db/geo`** (172): `Side`, `centroid`, the writers of formats.
- **`db/cluster`** (173): `kvGetAll`, `scanAs`, `kvTableJoin` and `kvRunThere` read a reply's lists side by side. **`db/replicate`** (91): the columns of rows by number.
- **`db/server`, `db/graph`, `db/documents`, `db/migrate`, `db/replicate-stream`**: only unused names and imports were removed, where there were any. `db/node` has one condition left. `db/stress`, `db/bench`, `db/compare`, `db/examples` and `db/flow-check` were not rewritten.
- **PostgreSQL, MySQL, MongoDB** (242): the offsets in the buffers of the wire, which are gap 3, and the slots of the pools. No function of a driver is marked.
- **`cache/core`** (1028): the keyspace keeps eight lists by slot, the ring of a list divides by its own length, and 638 are sums. **`cache/lua`** (367): the interpreter's registers.

