# Lane 12: checks, calls and maps

Branch `lane12-checks-maps`, started from `speed-joined` (b2f15321f). Machine
for every figure here: a 4-core cloud container, clang 18.1.3, x86-64-v3.
Instructions are counted with `valgrind --tool=callgrind` at one eighth of
each program's compare size, `DOVY_HASH_SEED=7`.

## Tests run for release-0.5.7 (2ce8342ea)

Failures first: **none so far**.

| Suite | Parts | Result |
|---|---|---|
| `release_builds_run_as_specified` | 30 to 59 of 60 | all 30 passed |
| `programs_name_existing_sections` | whole | passed |
| `mixed_builds_run_as_specified` | 4 of 4 | **not finished**: the container restarted after about 75 minutes, with three of the four parts past the letter `s` and no failure printed. Started again in 16 parts (the same programs); results are added below when they end |

The branch moved to e43669aaa afterwards (lint, licence headers, the order of
functions in `std/fs/fs.dovy`): that commit was not run here.

## What is verified on this branch, and what is not

| Commit | What | State |
|---|---|---|
| b90dbb8e | Join of `compilers-after-057` (b0503dffa): lists that one place alone has, calls to itself in place | Whole dev conformance passed (4 parts); release conformance only for the programs near it. It is in release-0.5.7 |
| 494dd0e0 | f768a3397, the priority queue's inner functions with `requires` | **Costs 18% of graph's instructions as it is** (see below); only good together with the receiver change of fdf3eca0 |
| fdf3eca0 | Unfinished: loop bounds, receivers in place, masks, counted map entries | **Not to be joined.** `selfhost_lower` fails: the Dovy checker proves some conversions and sums the Rust checker does not |

## Findings

1. **A `requires` on a method copies its receiver.** A call of a method with a
   `requires`, on a receiver that may change (a `var`, or `self` in a `mut
   fun`), puts the receiver in a temporary first (`check/contract.rs`,
   `hold_receiver`). The copy holds the receiver's lists, so a write after
   the call copies the whole buffer, every turn of a loop, and the
   single-holder list forms of `compilers-after-057` are lost for the type.
   This is why f768a3397 makes graph 18% slower. The change in fdf3eca0 reads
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

## Instructions, before and after (millions, small size)

`base` is speed-joined b2f15321f, `join` is b90dbb8e, `wip` is fdf3eca0 (not
verified). Programs not listed did not move by more than 1%.

| Program | C | base | join | wip |
|---|---|---|---|---|
| richards | 753.7 | 2885.7 | -36.2% | -36.2% |
| graph | 96.4 | 167.5 | -27.4% | -28.6% |
| deltablue | 404.5 | 1116.5 | -17.9% | -17.9% |
| binary-trees | 265.0 | 561.1 | -14.0% | -14.0% |
| list | 67.0 | 91.5 | -13.7% | -13.7% |
| fannkuch | 99.7 | 119.6 | 0.0% | -8.3% |
| hashmap | 12.5 | 35.2 | 0.0% | about -6% |
| havlak | 512.6 | 915.6 | -5.0% | -5.0% |

Times in milliseconds were not measured yet.

## Left to do

- Make the two checkers agree (`selfhost_lower`), then `selfhost_llvm`, the
  whole dev and release conformance, and `errors_are_reported_as_specified`
  on fdf3eca0.
- Commits not in speed-joined that still apply and were not taken yet:
  405869b (entry polls of short functions), b7601f6, 7fe9cd4, 09fde71,
  2e996d6, 1fe68dd (radix sort ranges), 466ad2e and 7165a2b (vector loops,
  conflicts in `lower/inplace.rs`).
- The unfinished map trial bbe78dc25 was not taken: its store after calling
  the function value has no bounds test, which is unsound when that function
  changes the map. The part that is sound is in fdf3eca0 in another form
  (the lookup ensures its result is an entry's place, proved by the checker).
- After the release: the "is it shared" test on lists outside private
  fields, and the overflow check and value ranges in pipeline.
