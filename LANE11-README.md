# Lane 11: tasks, channels, the scheduler and the web server

Branch `lane11-tasks-web`, started from `speed-joined` at `b2f15321f`,
with `speed-joined` merged again at `1f4f095`.
Nothing here is released. Figures are in section 4 and what is left in
section 6.

## 1. What was joined

Work that was finished after 0.5.7 and was not in `speed-joined`, brought
in part by part, each with its tests.

| Part | From | How | Notes |
|---|---|---|---|
| Runtime after 0.5.7: short locks, the per-carrier queues, wakes without `LOCK` | up to `657d6f916` | merge | `424d75800` left out, as asked. One conflict, in `compiler/src/mir/effects.dovy`: lane 8's list kept, `ShortEnter` and `ShortExit` added to it. |
| The repair of small shared classes of one family (`shorten`, `shortenLocks`, test `shared_small_family`) | `8c36d7a` | cherry-pick | The repair in `compiler/src/mir/lockorder.dovy` did not compile (`List` has no `pop`): now `removeLast() ?? break`. |
| Field types of `Channel` written | `47a3dec0c` | cherry-pick | See section 2: the cause is repaired too. |
| Web server | `web-after-057` (`aaefdebd0`) | merge | One conflict in `fiber.rs` (`signal_now`). |
| Scheduler part of the Dovy DB branch | `after-057-dovy-db-one-row-writes` (`b062b8ccf`) | merge, runtime only | Reviewed: the time a carrier spun before it slept, `offload_sync`, and the `LOCK` given up around the wait of `io_main`, all as `ffi_enter` already does. The changes under `db/` are **not** taken: they meet lane 5's work in `db/core/src/locks.dovy` and `memtable.dovy`, and are lane 5's to join. |
| Builds of one project at the same moment | `build-at-once` (`d4e0733be`) | merge | Its missing test is written: `builds_of_one_project_at_once_all_succeed` in `crates/dovy_cli/tests/build.rs`, and the same for the compiler written in Dovy in `selfhost_llvm.rs`. On the compiler before the change it fails with "file truncated" at the link. |

## 2. Why `shared_channel` lost two messages

`tests/conformance/errors/shared_channel.dovy` expects five errors. With
the field types of the prelude's `Channel` left unwritten
(`let items = ChannelItems<T>(…)`), both compilers gave two.

The cause: what a shared class holds is asked at two moments. The early
question (`shared_parts` in `crates/dovy_hir/src/lib.rs`, `heldBy` in
`compiler/src/hir/shareable.dovy`) runs while bodies are checked, when a
field without a written type has no type yet: it counted such a field as
holding nothing, so `Channel<Plain>` looked shareable. The late pass
(`sharing::check`, `sharedParams`) knows the inferred types and gives the
missing messages, but it ran only for a program with no other error. The
test has other errors, so the late pass never ran.

The repair, in both compilers: when the program has other errors, the late
pass still runs for what only it can know (`sharing::late` in
`crates/dovy_hir/src/sharing.rs`, `sharedLate` in
`compiler/src/check/sharing.dovy`), leaving out what the early question
had already refused, so no message comes twice. Test:
`tests/conformance/errors/shared_late_beside.dovy`, a class with an
unwritten field beside an unrelated error. The written field types of
`Channel` stay: they cost nothing.

## 3. New work

### A task's end and its waiter meet without a lock

`crates/dovy_runtime/src/fiber.rs`. A task that ended took one of 64 locks
(`END_LOCK`) to say so and to find who awaits it, and the fiber that awaits
took the same lock. With one task per job, that line of memory went from
carrier to carrier for every task: 80 ms of 1,029 ms of processor time in
`tasks` on three carriers, 86 % of it on the one instruction that takes the
lock. The waiter is now one word changed by compare-and-swap: nobody, the
waiting fiber, or "ended". Neither side takes a lock; a cancellation takes
the waiter out by the same step. No check is removed.

Measured with 500,000 tasks, 25 runs of each in turns, on three carriers
pinned to three cores (the fourth core takes the noise of the machine):
the median went from 466 ms to 431 ms, the least time from 407 ms to
375 ms, 8 % less. On four carriers over four cores the difference is
inside the noise (medians of 394 ms and 392 ms).

### The answer of a statement is left in one object

`db-drivers/postgres/src/lib.dovy`. A fiber that runs a statement on a
pooled connection waited for its answer at a `Channel<Answer>` of one item
made for that statement: five objects (the channel, its items, its
waiting fibers and two lists) made and given back for each statement. It
is now one shared object, `Reply`, with the same three operations (`put`
keeps the first answer, `take` waits and can be cancelled, `close`). No
check is removed, and what a cancelled caller does is unchanged.

One query of the web service: 29,823 instructions for each request instead
of 31,602 (callgrind, 5.6 % less), and 77,082 requests per second instead
of 74,346 (median of 5 runs of each in turns, same compiler; least 72,391
against 66,296). 20 queries and 20 updates are unchanged (17,057 against
16,671 and 7,256 against 7,229 at the median, inside the noise). Tested
with the driver's suites against a PostgreSQL 16 server (`postgres`:
`the_driver_talks_to_a_real_server`,
`statements_of_many_fibers_share_connections` with the leak check;
`db_drivers` with `DOVY_DRIVERS=postgres`) and the answers that
`bench/web/web.py` checks. This change came after the table of section 4,
whose "Dovy after" row does not have it.

### What was tried and not kept

- **A shorter pause between two looks at a short lock** (`SHORT_PAUSE`
  16, 64, 256 instead of 1024): slower or the same on `tasks`, never
  better. Not changed.
- **The fields of a fiber's record grouped by who writes them** (three
  lines of memory for a running task instead of five): 386 ms against
  392 ms, inside the noise. Not kept.
- **A receiver that takes several items of a channel under one lock**:
  designed, not built. Keeping the capacity exact needs a count that both
  sides write, and the gain was estimated under 8 % of `tasks`; see
  section 6.

## 4. Figures

One machine: 4 virtual cores, Linux, clang 23.1.7, the rules of
`bench/METHOD.md` (same algorithm, the sizes of `bench/compare.py`:
`tasks` 500,000, `pipeline` 1,000,000, `channels` 200,000). 21 runs in
turns; the machine is shared, so the least time is given first and the
median after it. "Before" is `speed-joined` at `b2f15321f`; "after" is
this branch. The 0.5.7 figures of the task (another machine) are in the
last column for reference only.

| Program | Before | After | C | 0.5.7, other machine (Dovy / C) |
|---|---|---|---|---|
| `tasks` | 567 / 975 ms | **339 / 394 ms** | 282 / 315 ms | 449 / 231 ms |
| `pipeline` | 32.8 / 42.2 ms | 33.3 / 41.7 ms | 26.2 / 33.8 ms | 33 / 26 ms |
| `channels` | 39.5 / 51.8 ms | **33.2 / 48.2 ms** | 276 / 304 ms | |

`tasks` is 40 % faster than before by the least time and 60 % by the
median (the joined runtime work, then the waiter). It is 20 % behind C by
the least time; C has no tasks to create (a pool of threads takes job
numbers from a counter). `pipeline` did not change: see section 6.
No program measured got slower.

The web service of `bench/web`, one core for the server, two for
PostgreSQL 16, one for `wrk` with 64 connections, 8 seconds after 3 of
warm-up, median of 3 runs, requests per second (and the cores the server
used):

| | JSON | One query | 20 queries | 20 updates |
|---|---|---|---|---|
| Dovy before | 145,181 (1.00) | 61,370 (1.00) | 19,907 (0.95) | 7,675 (0.58) |
| **Dovy after** | 143,157 (0.93) | **69,889** (1.00) | **21,552** (0.84) | 7,626 (0.46) |
| C (h2o, libpq) | 148,168 (0.88) | 77,152 (0.99) | 20,912 (0.65) | 7,625 (0.38) |
| Rust (hyper, tokio-postgres) | 146,949 (0.92) | 79,227 (0.99) | 13,105 (0.97) | 5,869 (0.72) |
| 0.5.7, other machine: Dovy / C / Rust | 186,298 / 280,316 / 272,884 | 80,617 / 102,913 / 95,892 | | 8,075 / 9,672 / 6,690 |

On this machine the JSON test and the two tests of 20 statements are
bound by the load generator or by PostgreSQL, not by the server: there the
cores used say more than the rate. After the join the Dovy server answers
the same JSON load with 7 % less processor, one query 14 % faster, 20
queries 8 % faster with 12 % less processor, and 20 updates with 21 % less
processor. Against C: 3 % behind on JSON, 9 % behind on one query, 3 %
ahead on 20 queries, equal on 20 updates. The slowest 1 % of Dovy:
0.71 ms, 2.35 ms, 6.93 ms and 17.14 ms (C: 0.79, 1.63, 14.45, 48.30).
Memory: Dovy 15 to 25 MiB, C 5 to 6, Rust 11 to 14.

Instructions per request, counted with callgrind (no noise): 9,660 for a
JSON request and about 31,500 for one query. A quarter of both is giving
objects back (`dovy_rt_release`, `release_rest`, `free_alone`,
`dovy_rt_retain`): about 13 objects die per JSON request and about 60 per
query.

## 5. What was tested

- Conformance programs with tasks, channels or shared classes (269 of
  `tests/conformance/run`): dev builds pass, on the final runtime.
  Release builds of the same 269: pass.
- `errors_are` (345 programs with expected errors): passes, with the new
  `shared_late_beside`.
- The compiler written in Dovy: `selfhost_llvm
  the_dovy_compiler_builds_programs_that_run` passes (it builds itself and
  runs programs, with the builds at once); its `check` gives the same
  errors as the Rust compiler on `shared_late_beside`, `shared_channel`,
  `shared_late` and `script_api_shared`.
- `build builds_of_one_project_at_once_all_succeed`: passes, and fails on
  the compiler before the change.
- `tutorials` (every example of the tutorial and the guide): passes.
- The runtime checks (`cargo check`) for `x86_64-pc-windows-msvc`,
  `aarch64-apple-darwin` and `aarch64-unknown-linux-gnu`: pass.
- `selfhost_mir` (5 tests: the Dovy compiler reads, writes, verifies and
  covers as the Rust compiler does): passes.
- Suites that drive the scheduler: `recorded_runs`, `recorded_order`,
  `recorded_turns`, `recorded_objects`, `recorded_outside`, `switches`,
  `monitor`, `web`, `exit`, `debugger`: all pass.

After the last merge of `speed-joined` (`1f4f095`, the joins of lanes 1,
2, 3, 4, 7, 8 and 9; no conflict): `errors_are`, the dev builds of the 269
programs, `selfhost_llvm the_dovy_compiler_builds_programs_that_run` and
the test of builds at once pass again; release builds of the 75 of them
that are about tasks, channels, locks, cancellation and scopes pass too.
The figures of section 4 were taken before that merge; after it the three
programs take the same time (15 runs in turns, least times: `tasks` 405 ms
against 413 ms on a busier machine, `pipeline` 30.7 against 31.5,
`channels` 32.5 against 37.4).

Not tested: nothing was run on Windows, macOS or Arm (checked for types
only); GitHub CI was not used (`[skip ci]`); the `db/` suites, since
`db/` is unchanged here.

## 6. What is left

- **`tasks` against C** (339 ms against 282 ms here). With one task per
  job, about 360 ns of work each, a second carrier adds no speed: the
  work of one core (480 ms of processor) becomes 900 ms on two. The time
  goes to memory that moves between cores for every task: the fiber's
  record and the task's object are written by the fiber that starts the
  task and by the carrier that runs it, the channel's lock and its fields
  by every sender and by the receiver (112 ms of 900 on the channel's
  short lock, 56 ms on the first write to the record at the task's end,
  45 ms on the lock of the fibers that wait, 40 ms on the ready queue's
  lock). What would pay: a channel whose receiver takes a batch under one
  lock while the capacity stays exact; a task started on the carrier that
  will run it. Both are designs, not repairs.
- **`pipeline`** (33 ms against 26 ms). The three lambdas are already one
  loop with no list in between (10.7 instructions for each element
  against 6.5 in C). What is left is the overflow check on `it * round`
  and a signed remainder where C's compiler proved the value positive:
  ranges of values, which belong to the lane of checks (lane 12).
- **The web server against C on one query** (9 % behind). The server's own
  code is flat (no function above 5 %); a quarter of the instructions is
  objects given back. The channel made for each answer is gone
  (section 3); about 55 objects still die for each query (the statement,
  its values, the rows, the response), and cheaper ends of objects
  (lane 10) are what is left.
- **The `db/` part of `after-057-dovy-db-one-row-writes`**: for lane 5.
- **`Random()` without a seed** costs about 1,600 instructions (5 % of a
  one-query request, which makes one): 440 to ask whether a test gave a
  seed, 550 to read the seed back from text, the rest for the call that
  draws it. A seed that comes back as a number needs a new operation in
  every runtime (C, Java, Python, Go, wasm), so it is not done here.
- A clock read for each fiber made ready (`enqueue`, `ready_here`): 4 % of
  `tasks` on one carrier, 1.7 % of a JSON request. A cheaper clock was not
  tried.
