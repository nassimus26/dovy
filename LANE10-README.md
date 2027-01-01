# Lane 10: objects and memory

Branch `lane10-objects`, from `speed-joined` at `b2f15321f`.

Goal: creating, holding and freeing small objects and small lists costs less in compiled Dovy, in both compilers and the runtime, with every guarantee kept.

## 1. Where the instructions go, before any change

Compiler `b2f15321f`, both compilers built in release. Linux x86-64, 4 cores, clang 18.1.3 for C and for Dovy's builds, everything for x86-64-v3. Instructions are counted by `valgrind --tool=callgrind`, at the sizes of `lane10/sizes.txt` (those of `bench/compare.py` cut by about 8). The outputs of `parcels`, `richards`, `binary-trees`, `cd`, `deltablue`, `havlak` and `graph` agree with C (`bench/compare.py --quick`); `list` is not one of that runner's programs, its output is compared by `lane10/ir.py`.

Millions of instructions:

| Program | C | Dovy | Dovy / C |
|---|---|---|---|
| parcels | 484 | 1,158 | 2.39 |
| richards (best form, a list for each field) | 754 | 2,886 | 3.83 |
| richards, plain form (objects) | 754 | 3,579 | 4.75 |
| deltablue | 405 | 1,116 | 2.76 |
| havlak | 513 | 916 | 1.79 |
| cd | 737 | 1,250 | 1.70 |
| binary-trees (best form, nodes in a list) | 265 | 561 | 2.12 |
| binary-trees, plain form (an object a node), against C's nodes in one block | 265 | 655 | 2.47 |
| list | 67 | 92 | 1.37 |
| graph | 96 | 167 | 1.74 |

Share of Dovy's instructions that each kind of work takes:

| Program | Blocks made | Blocks freed, objects taken apart | Counting of holders | "Is this list shared" | "Is it the empty list" |
|---|---|---|---|---|---|
| parcels | 1.5% | 5.4% | not measured | not measured | 2.6% |
| richards | 0.0% | 0.0% | 0% | 23.0% | 11.4% |
| richards, plain | 0.0% | 0.0% | 11.5% | 0.5% | 0.3% |
| deltablue | 2.5% | 3.3% | 2.1% | 14.5% | 0% |
| havlak | 5.1% | 9.1% | 6.3% | 6.9% | 0% |
| cd | 1.9% | 2.4% | 0% | 4.3% | 0% |
| binary-trees | 0.0% | 0.2% | 0.5% | 4.6% | 0% |
| binary-trees, plain | 11.8% | 46.1% | (in the column before) | 0% | 0% |
| list | 0% | 0% | 1.4% | 10.9% | 0% |
| graph | 1.6% | 0% | 2.8% | 18.8% | 11.9% |

How each column was measured:

- **Blocks made:** blocks that generated code takes from the pool in place (counted exactly, at 12 instructions each: the pool's address, the head of its list, the count, the two header words), plus the runtime's functions that make or grow blocks (`dovy_rt_list_reserve` is nearly all of it). `lane10/shares.py`.
- **Blocks freed:** blocks given back in place (8 instructions each), the program's own `drop$$` functions, which walk an object's fields, and the runtime's functions that free (`free_alone`, `destroy_one`, `release_rest`, `dovy_rt_release`, `dovy_rt_release_into`).
- **Counting of holders:** the program built with no counting and no freeing at all (`norc` of `lane10/abl/clang`), less the freeing of the column before. An upper bound; a program built so is not one anybody may ship.
- **"Is this list shared":** the program built as if no list were ever shared (`nocow`). An upper bound of what the test and the branch cost, and of what LLVM can do once they are gone.
- **"Is it the empty list":** built as if a list read or written by index were never the empty one (`nonull`).

`parcels` under `norc` and `nocow` prints another result (it counts on blocks being freed), so those two columns are empty for it.

What the table says:

1. **Making and freeing blocks is not where most of the gap is.** Only `binary-trees` in its plain form (58%), `havlak` (14%), `parcels` (7%), `deltablue` (6%) and `cd` (4%) spend a visible share there. The pool's quick path is already written into the generated code: 12 instructions to make a block, 8 to free one.
2. **The two tests on lists are the largest share this lane can reach:** 34% of `richards`, 31% of `graph`, 15% of `deltablue`, 11% of `list`, 7% of `havlak`.
3. **Taking an object apart field by field** is 38% of plain `binary-trees` (`drop$$Node`, 39 instructions a node).
4. What is left of `richards` after both tests (2.5 times C) is index checks on numbers read from lists, and calls: lane 12.

## 2. What was done

Five steps, each in both compilers, in this order on the branch:

1. **Joined `compilers-after-057`** (`a4c3b5f`, not this lane's work): lists that one variable, field or `inout` parameter alone has skip the shared test and the empty-list test; a short function that calls itself has the call written in place once. It was not in `speed-joined`.
2. **Drop functions destroy in place** (`5ef5789`). A drop function that holds the only reference to a list, or to an element whose class is known exactly, releases the elements by a direct call and frees the block, where it called the runtime, which put the block on a work list (about 300 instructions an object on that way). Only where the compiler's marks say what letting go runs, so the checks of effects (a `close()` that parks under a lock) answer as before; a value a `with` set is left to the runtime. Test `lists_dropped_in_place`.
3. **A list lent as it is stays its variable's alone** (`1bc247d`). Giving a list, not `inout`, to a function used to end "one variable alone has it" for the whole function. It now stays when the function keeps nothing of the list, changes nothing others see, and the other arguments change nothing either. A function that calls itself can be such a function. Test `lists_lent`, which also has the cases that must keep each holder's own list (kept by the function, changed while lent, changed by another argument).
4. **The first block of a list comes from the pool** (`c1a61ef`). The first `add` to a list with no block, or to the shared empty one, called `dovy_rt_list_reserve`. Release builds take the block from the thread's pool in a helper written into the program (`dovy.list.grow`), out of line.
5. **Joined `speed-joined`** at `1f4f095a` (`ccce154`), no conflict.

## 3. Before and after

Millions of instructions (callgrind), sizes of `lane10/sizes.txt`. "Start" is `b2f15321f`; "after step 1" is the join alone; "now" is step 4; after the join of step 5 the seven programs counted again (richards plain, deltablue, havlak, cd, both binary-trees, json) are unchanged.

| Program | C | Start | After step 1 | Now | Now / start | Now / C |
|---|---|---|---|---|---|---|
| richards | 754 | 2,886 | 1,842 | 1,842 | 0.64 | 2.44 |
| richards, plain | 754 | 3,579 | 3,579 | 3,579 | 1.00 | 4.75 |
| deltablue | 405 | 1,116 | 917 | 913 | 0.82 | 2.26 |
| havlak | 513 | 916 | 870 | 796 | 0.87 | 1.55 |
| cd | 737 | 1,250 | 1,248 | 1,245 | 1.00 | 1.69 |
| binary-trees | 265 | 561 | 482 | 407 | 0.73 | 1.54 |
| binary-trees, plain | 265 | 655 | 633 | 633 | 0.97 | 2.39 |
| list | 67 | 92 | 79 | 79 | 0.86 | 1.18 |
| graph | 96 | 167 | 122 | 121 | 0.72 | 1.26 |
| json | 122 | 230 | 230 | 224 | 0.97 | 1.84 |
| regex | 474 | 98 | 99 | 96 | 0.98 | 0.20 |

What this lane's own three changes give, against step 1: havlak 0.915, binary-trees 0.845, json 0.974, regex 0.968, deltablue 0.995, cd 0.998, graph 0.996.

**No program is slower.** All 45 programs of `lane10/sizes.txt` were counted before and after. Two move by more than 1% without a cause in the code: `parcels` and `set`. The same `parcels` binary gives 1,105 to 1,237 million from one run to the next (it hashes addresses), so its figures say nothing at this scale and it is left out of the table; `set` moved by +3.9%, +1.1% and -1.5% in three counts of builds that differ in nothing it runs.

**Times.** At the start, median of 7 runs, Dovy / C in ms: binary-trees 321 / 274, graph 466 / 410, parcels 722 / 376, richards 1,189 / 636, deltablue 513 / 469, havlak 412 / 303, cd 489 / 399 (a build overlapped the end of that run). **Not measured again after the changes:** the machine ran the test suites until the end of the session, and times taken beside them say nothing. The after-figures above are instructions only.

## 4. What was tested, and what was not

On this branch at `04ed2b0` (all five steps):

- `selfhost_lower` 4 of 4 and `selfhost_llvm` 3 of 3: the compiler in Dovy lowers and writes the same LLVM IR as the Rust one, the new helper included.
- Release-build conformance, with `DOVY_CONFORMANCE=required`: shards 0 to 19 of 24 passed. **Shards 20 to 23 did not run**: the session was cut.
- Development-build conformance, 24 of 24 shards with the leak check, on steps 1 to 3, **before** step 5. Not run again after the join.
- `lists_dropped_in_place` and `lists_lent`: same output from the compiler of the start and the new one, development and release builds, `DOVY_CHECK_LEAKS=1`, no leak.
- The MIR of both compilers compared on `lists_alone`, `fields_alone`, `inout_list_grown`, `raft_large_entries`, `close_inside_close`, the two new programs and binary-trees: the same.
- **Not run:** the memory proof (`cargo test --release -p dovy_mir --lib every_conformance`); `mixed_builds_run_as_specified`; the times.

On `release-0.5.7` at `2ce8342ea`, which holds this branch, asked for by the merge session:

- Leak check, development and release builds, on `field_taken`, `lent_results`, `lists_lent`, `lists_dropped_in_place`: exit 0, expected output, no leak.
- `release_builds_run_as_specified`, parts 0 to 29 of 60: running when this was written; the result follows in the next commit.

A fault found and fixed on the way: with step 2 the compiler in Dovy refused `openapi_import` and `raft_large_entries` ("holds the lock ... may park"), because the in-place release named the drop function of a value that a `with` holds, which the marks leave out on purpose. Step 2 now takes the in-place way only where a mark exists, and both compilers ask the marks.

## 5. Tried, does not pay

- **The first block written into each `add`** instead of out of line: 1% better on four programs, but `graph` 2.9% slower (the functions that add grow and are inlined less). Out of line gives 0.4 to 0.8% and slows nothing.
- **The plain case tested before the jump table in the inline release:** no program changes by 0.1%.
- **A quick exit in drop functions for an object whose fields are all empty** (a leaf): plain binary-trees 1.0% slower. LLVM keeps the frame on the short way too, so only the branches are added.
- **The runtime's slow release** (`dovy_rt_release` to `destroy_one`) looks like 8% of havlak, but that is the program's own drop functions running under it; the runtime's part is under 1%.
- **Not tried, on purpose:** freeing a list's block by a size class computed from its room. One block that does not follow the rule would be put on the wrong free list and handed out too small. It would save about 55 of the 63 instructions a list free costs (4.3% of havlak, 2.1% of cd).

## 6. What is left, and where Dovy does more than C

- **Lists of lists** (`rows[w].add(v)`): havlak 4.7%, cd 4.2% (the program built as if no list were shared). The outer list is made unique (`reserve(.., 0)` in `lower/element.rs`) and the inner `add` tests again; the "alone" rules cover only lists of numbers. Needs: fields whose rows never leave the outer list, and the alone forms for the row. The next step for this lane.
- **Counting of holders** is what C does not do at all. Built with no counting and no freeing (an upper bound, and it misses some forms): plain richards 11.5%, havlak 13.7%, json 10.6%, deltablue 6.5%. In plain richards a store of a reference costs 7 to 8 instructions for the new holder and 9 to 12 for the old one.
- **Plain binary-trees**, 2.39 times C: making a node is 12 instructions from the pool plus 5 to fill it, taking it apart 39 (`drop$$Node`), against about 40 for C's `malloc` and `free` together. The rest is in `check` and `make` (stack test, overflow tests, the test of a failed call): lane 12.
- **richards** (best form), 2.44 times C: nothing of objects is left in it; index and overflow checks, lane 12.
- **A list freed** costs 63 instructions (`dovy_rt_free_dead` 14, `pool::dealloc` 49, which looks the size class up by address).

## Tools

- `lane10/ir.py OUT TAG=path/to/dovy ...`: builds every program of `lane10/sizes.txt` with each compiler and with C, counts instructions, four at a time, prints the ratio to the first compiler and `BAD` where an output differs.
- `lane10/shares.py BINARY`: made, freed, `drop$$` and the runtime's parts, for one program.
- `lane10/abl/clang`: the stand-in for clang of the speed-causes lane (from `handoff/speed-causes/abl`), which switches one kind of check off in the IR to price it.
