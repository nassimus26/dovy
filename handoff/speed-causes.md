# Speed causes across programs: hand-over

Stopped 31 December 2026, 11:50 UTC. Everything below can be started from
this file and GitHub alone.

## Goal

Find the causes behind many slow spots of compiled Dovy code against C,
measure each, build what pays, and say plainly what does not. Rules that
hold: no benchmark trick; a check or guarantee that C lacks stays, with its
cost written down; a check goes only when it is proved; a change in what the
compilers write is made in both compilers (`crates/` and `compiler/src/`)
with equal output; no program may get slower.

## Where the work is

- Branch `claude/project-thread-yq8oqb`, head `53af1094`.
- Based on `c1ca1edb8` (the 0.5.7 head).
- Five commits on that base, oldest first:

| Commit | What | State |
|---|---|---|
| `466ad2e1` | A loop over a list's vectors that stores them back (`storePartial`, `Simd.loadPartial`) asks once whether the list is shared | finished |
| `7165a2b3` | In such loops a vector read or write tests its range in two comparisons | finished |
| `1fe68dd5` | The prelude's radix sort tells the compiler what its digits and shifts can be | finished |
| `f768a339` | The priority queue's inner functions state what they need (`requires`), so their moving loops check no index | measured, suites not run |
| `53af1094` | Trial in the proving pass, behind `DOVY_TRIAL_BOUNDS` | unfinished, never built, do not join |

## Done, with figures (instructions counted by callgrind, sizes cut by 8)

- simd-clamp: 127.3 to 71.0 million (C 57.3). First two commits.
- sort: 288 to 213 million (C 140); 64 to 60 ms at full size (C 50).
- Queue test (numbers, texts, values with a key): 198.2 to 184.9 million.
  graph: 159.7 to 157.9 million.
- On all 39 benchmark programs the first three commits make none slower.

## Tested and not tested

- First three commits: `selfhost_lower` (with `DOVY_LOWER_ONLY=simd`) and
  `selfhost_llvm` pass; new conformance programs `simd_lanes_in_place` and
  `sort_radix_ranges` give the same output in dev and release, old and new;
  80 conformance programs that sort or use vectors pass. The full
  conformance suites were not run by this lane.
- `f768a339`: only the queue test and graph were run (same output). No
  conformance suite, and the compiler written in Dovy was not rebuilt with
  it. It changes only `std/collections/priority.dovy`.
- `53af1094`: nothing. It did not finish compiling.

## Half done, exactly where

`crates/dovy_hir/src/check/flow.rs`, function `turns` (how a loop keeps
facts). A loop keeps only the inequalities that are written among the
facts at its entry and that every turn leaves true. A bound the entry can
prove but does not state is never tried. So after

```
var i = heap.count - 1
while i > 0 { ... i = (i - 1) / 2 }
heap[i] = element
```

the last write keeps its index check, though `0 <= i < heap.count` holds.
A test written before the loop, even one that is always false, puts the
fact in the list and the check goes. The trial offers, for each number the
loop changes, `0 <= i` and `i <= count - 1` for each list whose count the
loop leaves, when the entry proves them. To finish it:

1. Build it and run `dovy check --costs PriorityQueue.raise` (and `sink`,
   `placeOf`) on a program that uses `PriorityQueue<Int>`: lines 75, 227 to
   233 and 249 of `std/collections/priority.dovy` should lose their checks.
2. Make sure no new `known-condition` warning appears on any program that
   was clean, and that the rounds limit (`MOST_ROUNDS`) does not now drop
   candidates that stood before.
3. Write the same in `compiler/src/check/flow.dovy`, with the same
   numbering of places, and run `selfhost_hir` and `selfhost_lower`.
4. Look at compile time: each candidate costs a proof per turn.

Two smaller gaps of the same pass, seen but not begun:
`i = if c { r } else { r - 1 }` loses bounds that the statement form
keeps; `while true` with a `break` in the middle proves less than
`while cond`.

## Open causes, with size

- graph, 20% of instructions in index checks. Not a gap to close: the
  proofs in `PriorityQueue.settle` and `push` exist, but the lowering sets
  all proofs of a function aside when it changes `self` and calls a
  function value (`others_change` in `crates/dovy_mir/src/lower/borrow.rs`,
  field `doubted`), because the comparison function could change the queue.
  This is a guarantee C does not give. Moving the searches into functions
  that change nothing removes the checks but holds the list for the call:
  15% more instructions. Dead end unless holding a list becomes a few
  instructions in place.
- graph, 17% in the test "is this list shared" and 14% in the test "is it
  the empty list": with the lane for compiled code (lists that nothing
  else holds).
- Richards: every index left is a number read from a list. Nothing proves
  it. Kept.
- binary-trees 0.78, list 0.77, pipeline 0.88 of C's speed: list tests and
  unfolded calls (compiled-code lane), overflow checks (kept).
- Per call: stack test 2 to 5% (kept), frame pointer 0.

## Next steps, in order

1. Run the conformance suites on `f768a339`, then join it.
2. Finish the trial as described above, or drop commit `53af1094`.
3. Count all 39 programs after each.

## How to build and measure

- `cargo build --release -p dovy_cli` gives `target/release/dovy`. The
  standard library is inside it: rebuild after changing `std/` (1 minute).
- Use one clang for everything and name it (the figures here are clang 23).
- `dovy check --costs NAME file.dovy` lists every check a function still
  makes, by line. `dovy mir-text file.dovy` shows the calls; names are in
  hexadecimal.
- Scripts in `handoff/speed-causes/` (paths inside them are of the machine
  they ran on: change them): `abs.sh NAME DIR SIZE VARIANT` builds one
  program at a small size, with one check switched off through the
  stand-in `abl/clang` if asked; `ir.py` counts a list of programs
  (`small.txt`, `kern.txt`, `mine.txt`); `hot.sh BINARY` prints the hot
  instructions with counts; `miss.sh` counts cache misses; `tm.sh` times at
  full size against C. `cost-table.md` has what each check costs on twelve
  programs.

## Traps

- Wall time swings by 14% between runs on a shared machine: price small
  effects in instructions, and time with many runs in turns.
- valgrind counts a block copy per byte: matmul, saxpy and simd-dot look
  slower than C at small sizes and are not.
- Maps hash with a random key: hashmap and knucleotide counts move alone.
- `dovy build` keeps objects beside the output: one fresh folder a variant.
- One unsigned comparison for every vector read made spectral-norm 22%
  faster and levenshtein 7% slower: it is kept only in in-place loops.
- A function that changes nothing, called from one that changes `self`,
  makes the caller hold every list of `self` for the call.

## Does not pay

Reserving room before loops that add (under 1%); the overflow-checked
vector sum of int-sum (kept); cache layout (misses are level with C except
sort, binary-trees, hashmap, pipeline, cd).
