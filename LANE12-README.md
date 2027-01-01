# Lane 12: checks, calls and maps

Branch `lane12-checks-maps`, started from `speed-joined` (b2f15321f), joined
with it again at 61e91bf0. Machine
for every figure here: a 4-core cloud container, clang 18.1.3, x86-64-v3.
Instructions are counted with `valgrind --tool=callgrind` at one eighth of
each program's compare size, `DOVY_HASH_SEED=7`.

## Paused on the owner's request

Nothing is running. State when paused:

**The 0.5.7 candidate, `std-groups` at b68cd8c61** (it holds this lane's
checker and map work as commit ae72986be). Failures first: **none**.

| Suite on b68cd8c61 | Result |
|---|---|
| `errors_are_reported_as_specified` | passed |
| Conformance programs near the change, dev (`programs_run_as_specified`, prefixes map, set, hash, requires, contract, ensures, loop, proved, priority, collections, mask, update, counts, heap, facts, index, if_) | passed |
| The same programs, release builds | passed |
| `selfhost_lower` (4 tests) | passed |
| `the_dovy_compiler_checks_bodies_as_the_rust_compiler_does` | passed (632 s) |
| 27 programs written to break the change (below), with the candidate's compiler | all behave as with the compiler before the change, dev and release |

Not run by me on b68cd8c61: the whole dev, release and mixed conformance
(other lanes run them), `selfhost_llvm`, the warnings check.

The code of ae72986be is the same as d1753851 of this branch in all 21
files, but for the wrapping of one expression in `flow.rs`.

**This branch at d1753851.** Failures first: **none**.

| Suite on d1753851 | Result |
|---|---|
| `the_dovy_compiler_checks_bodies_as_the_rust_compiler_does` | passed (1435 s) |
| `selfhost_lower` (4 tests) | passed |
| `selfhost_llvm` (3 tests) | passed |
| `errors_are_reported_as_specified` | passed |
| Programs near the change, dev and release | passed |

Not run on d1753851: the whole dev and release conformance, the warnings
check (56 minutes), times in ms.

**Attempts to break the change.** 27 small programs: a list shortened inside
a loop through another name, a called function, an `inout`, a closure, an
object that points to itself; a loop variable stepped backwards, doubled, or
by an `if`; a mask wider than the list and a mask minus one; methods with
`requires` that shorten their own receiver between calls; a map emptied and
refilled by its own update function, replaced through another name while
counting, read by the new value of its own entry; overflow in a counted
entry; a priority queue under 2,000 random pushes and pops. Each stops with
the same error at the same line, or prints the same, with the compiler
before and after, in dev and release. `Map.__updateAlone` cannot be called
from a program (private). Nine of them are now in `tests/conformance/run`
(39370699): `proved_index_*`, `requires_after_receiver_shrinks`,
`requires_twice_on_changed_receiver`, `map_update_changes_the_map`,
`map_counted_reads_same_map`, `map_counted_in_shared_object`.

One thing seen on the way that is right, not wrong: in
`while i < xs.count { i = 2 * i + 1; s += xs[i] }` the compiler warns that
the loop's test is always true. It is: the read `xs[i]` stops the program
unless `i < xs.count`, so the test can never be false.

**Started and set aside, not committed:** 405869b (entry polls of short
functions) applies with one conflict in `spec/decisions.md`; its own tests
pass; instructions: channels -9.6%, switch -3.8%, others unchanged. Not
tested further.

## Tests run for release-0.5.7 (2ce8342ea)

Failures first:

- **`mixed_builds_run_as_specified`, part 1 of 16: `library_random` fails.**
  Lines `archives` and `bytes` print 373625033 and 613821121 where
  `library_random.out` says 657408664 and 473570867. It is no fault of the
  mixed build: the dev and the release build of 2ce8342ea print the same two
  numbers, and the compression library is written in Dovy, so nothing of the
  machine is in them. The expected file was behind the compression work at
  that commit; the release branch brought it up to date afterwards (6d83da9e,
  "what gzip, zlib and Zstandard write now"). Nothing to fix on my side.
  Every other program of that part passed. On main (5932d832) the program
  passes alone in dev, mixed and release builds.

| Suite | Parts | Result |
|---|---|---|
| `release_builds_run_as_specified` | 30 to 59 of 60 | all 30 passed |
| `programs_name_existing_sections` | whole | passed |
| `mixed_builds_run_as_specified` | 16 parts | parts 0 and 2 to 8 passed; part 1 has the one failure above; parts 9 to 15 **not finished** (stopped: the candidate moved to `std-groups`) |

The first run in 4 parts was cut by a restart of the container after 75
minutes, so it was started again in 16 parts that can be taken up where they
stopped. The branch moved after 2ce8342ea: the later commits were not run
here.

## What is verified on this branch, and what is not

| Commit | What | State |
|---|---|---|
| b90dbb8e | Join of `compilers-after-057` (b0503dffa): lists that one place alone has, calls to itself in place | Whole dev conformance passed (4 parts); release conformance only for the programs near it. It is in release-0.5.7 |
| 494dd0e0 | f768a3397, the priority queue's inner functions with `requires` | **Costs 18% of graph's instructions alone** (finding 1); good only with the receiver change of fdf3eca0 |
| fdf3eca0 | Loop bounds found unstated, receivers read in place, masks, counted map entries | `selfhost_lower` failed on it (24 functions) |
| 2e619cb4 | The two compilers made to agree | `selfhost_lower` 4 of 4; `the_dovy_compiler_checks_bodies_as_the_rust_compiler_does` passed |
| d1753851 | Join of speed-joined 61e91bf0 | `selfhost_lower`, bodies, `selfhost_llvm`, `errors_are_reported_as_specified` and the programs near the change in dev and release all passed. **Not run**: the whole dev and release conformance, `the_dovy_compiler_warns_as_the_rust_compiler_does` (56 minutes), times in ms |

Nothing after b90dbb8e is for 0.5.7.

## Findings

1. **A `requires` on a method copies its receiver.** A call of a method with a
   `requires`, on a receiver that may change (a `var`, or `self` in a `mut
   fun`), puts the receiver in a temporary first (`check/contract.rs`,
   `hold_receiver`). The copy holds the receiver's lists, so a write after
   the call copies the whole buffer, every turn of a loop, and the
   single-holder list forms of `compilers-after-057` are lost for the type.
   This is why f768a3397 alone makes graph 18% slower. The change in fdf3eca0 reads
   the receiver where it is when every argument is a constant or another
   variable (nothing runs between the receiver and the call).
2. **Function-value doubt (`others_change`) costs little.** Forcing it off
   (unsound, to measure only) gains 1.3% of havlak's instructions and about
   2% of graph's, nothing on hashmap, inventory or knucleotide. The functions
   that lose their proofs in the benchmark programs are `Map.update`,
   `Map.__updateAlone`, the merge sort's passes with a comparison function,
   `PriorityQueue` with an order, and `Finder.findLoops`. A sound general
   rule exists (a value no class field, captured variable or global holds
   cannot be reached by other code), but it needs a whole-program pass in
   both compilers for that 1 to 2%. Not built. Built instead: the one case
   the compiler itself guarantees, `Map.__updateAlone`, whose function only
   computes with numbers.

## What the checker proves now that it did not (d1753851 over speed-joined)

Each is in both compilers, with a program in `tests/conformance/run`.

| What | How it is proved | Program |
|---|---|---|
| The index and the `fits Int` of a loop variable whose bounds the source never states (`while i < xs.count` with `var i = 0` far above) | Where a loop starts, `0 <= i` and `i <= c - 1` are offered for each count `c`; one is kept only if the entry proves it and every way back through the loop proves it again. Same rule as for the facts the entry states | `loop_bounds_unstated` |
| A fact on `i` across `i = 2 * i + 1`, `i = (i - 1) / 2` | What was known of the old value and still holds of the new one is proved at the assignment, not dropped | `loop_bounds_unstated` |
| No copy of the receiver for a call of a method with `requires` | The copy protects the receiver from what runs between reading it and the call. With only constants and other variables as arguments nothing runs there | `requires_receiver_in_place` |
| The index checks inside `Map`'s lookup and in-place update | The lookups say `ensures result < pairs.count`, which the checker proves from the loop; a miss is masked so the result is negative | `mask_bounds`, `map_counted_in_place` |
| `m[k] = f(m[k])` on a map with whole-number values: one lookup, no doubt about the function | The compiler writes that function itself and it only computes with numbers, so it cannot change the map | `map_counted_in_place` |

Two rules I wrote first are gone, because speed-joined brought better ones
from another lane (`check/ranges`): the value of an `if` whose branches give
numbers, and what a mask leaves.

Making the two compilers agree took three changes, all of the same kind: the
Rust checker reads part of a body where the Dovy checker reads all of it (or
the other way), and the new candidates made that visible.
`if_number_in_loop` holds the cases.

- A body with a loop and nothing else to prove is now read whole by the Rust
  checker, as the Dovy checker always did.
- On a partial reading of a loop, both follow a count (`xs.count`) now.
- Cost in compile time: a dev build of the compiler itself went from 17.3 s
  to 18.1 s on this machine (two runs each, before the join).

## Instructions, before and after (millions, small size)

`base` is speed-joined 61e91bf0, which already has the join of
`compilers-after-057` (richards -36%, graph -27%, deltablue -18%,
binary-trees -14%, list -14%, havlak -5% against b2f15321f). `now` is
d1753851. Programs not listed moved by less than 0.5%. The threaded programs
(spawn, channels, matmul_fiber, tasks, parcels) vary by up to 4% from run to
run with the same machine code, so they say nothing.

| Program | C | base | now |
|---|---|---|---|
| fannkuch | 99.7 | 117.0 | -8.1% |
| hashmap | 12.5 | 31.8 | -2.0% |
| graph | 96.4 | 120.5 | -1.5% |
| inventory | 226.4 | 349.0 | -1.4% |
| knucleotide | 28.1 | 90.8 | -1.1% |
| logs | 103.3 | 161.4 | -0.8% |
| words | 19.6 | 32.1 | -0.8% |
| set | 41.2 | 82.7 | -0.7% |

No program is slower. Times in milliseconds were not measured yet: the
machine was running the release tests on three of its four cores.

## Where inventory's time is (profile at full size, 3 million orders)

Dovy runs 3.02 billion instructions, C 1.85. By function: the shelf's lookup
14%, the text hash 9% (46 instructions a call, two calls an order), building
`"sku-$k"` 10% (`dovy_rt_concat` and `dovy_rt_fmt_i64_in`) plus 3% to release
it, the set's growth 9%, the growth of the lists of totals 6%. C keeps the
name in a 16-byte buffer on the stack and never allocates it. So the largest
single part is text, not the map: a short text that does not leave the
function needs no allocation. That belongs to the maps-and-text lane; I did
not start it.

## Left to do

- The suites marked "still running" and "not run" above, then times in ms.
- Commits not in speed-joined that still apply and were not taken yet:
  405869b (entry polls of short functions), b7601f6, 7fe9cd4, 09fde71,
  2e996d6, 1fe68dd (radix sort ranges), 466ad2e and 7165a2b (vector loops,
  conflicts in `lower/inplace.rs`).
- The unfinished map trial bbe78dc25 was not taken: its store after calling
  the function value has no bounds test, which is unsound when that function
  changes the map. The sound part is here in another form.
- The "is it shared" test on lists outside private fields, and the overflow
  check in pipeline.
