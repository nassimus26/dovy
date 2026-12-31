# Lane 3: values in lists

Branch `lane3-list-values`, on top of `perf-base` (5e66db811). All "before" figures are of that commit.

**The owner ended the lane on 31 December 2026.** The code is complete and pushed. `cd` is not level with C and Rust, `deltablue` is over the limit, and nine test suites have no result (see "Tests").

## In short

- `cd`, with its source unchanged, takes **20% less time** (816 to 656 ms). C takes 523 ms and Rust 519: the gap to the better of the two went from 1.57 to **1.26 times**. It is not closed.
- Of the instructions that `cd` still runs beyond C, 45% are checks that Dovy makes on purpose, and 10% make and free lists. The rest is listed below.
- **One program is over the limit of 3%: `deltablue` runs 16% slower as built.** Its hot code is the same, at other addresses, and it runs 0.07% more instructions. See "Other benchmark programs".
- Three ways of writing a field of a value in a list still copied the whole value. They take a quarter to a tenth of the time now.

## What changed

1. **A field is written where it is, in more forms** (`lower/element`):
   - an element of a row: `rows[i][j].seen += 1`;
   - several fields of one element: `var c = cells[i]`, `c.place += c.speed * dt`, `c.seen = i`, `cells[i] = c`;
   - a value made on the spot, `cells[i].at = At(x, y)`, or given by a function that cannot reach the list.
2. **LLVM is told that the storage a `mut fun` or an `inout` parameter changes can be read during the whole call** (`param_text` in `dovy_codegen_llvm`, `paramText` in `codegen/function.dovy`). A loop then reads the lists of `self` once, before it starts.
3. **A list that starts empty at each turn of a loop takes the block of the turn before** (`lower/rooms`, new). It covers a `var` of the loop's body that starts as `[]`, or as a value made of empty lists such as an `@Soa` type's. The list is emptied at the end of the turn, as `clear()` does, and its block goes back when the loop ends. Three limits:
   - a block that something else still holds is left to it;
   - a block with room for more than 64 KB goes back at once, so a loop holds at most that much per list between turns;
   - a list that a turn stores elsewhere or gives back moves there, as before.
4. **A value that nothing can change is not copied for a call that changes something else.** `draw(x, y, m, number, &seen)` copied the 56 bytes of `m` for each of its eight calls. A `let` or a parameter is now given by its address; a variable that could change is still copied. The stack frame of `draw` went from 600 to 88 bytes.

Points 3 and 4 were added after the first report. All are in both compilers, with equal output. No check was removed, `std` and the benchmark programs were not touched, and there is no new `unsafe`. The prelude has one new hidden member, `List.__leaveTo`, whose body the compiler gives.

## Figures

Linux x86-64 virtual machine, 4 cores, Intel Xeon at 2.60 GHz, clang 18.1.3, rustc 1.100.1, programs built for x86-64-v3. Measured with `bench/compare.py`, 21 runs in turns after one that is not counted, medians. It is not the machine of the published figures (584 and 451 ms), so only the ratios compare. It is shared: the runs of one program spread by 5 to 47%.

| `cd` (20) | Time | Against C | Instructions |
|---|---|---|---|
| Dovy, before | 816 ms | 1.56 | 9,947 million |
| Dovy, now | 656 ms | 1.25 | 8,359 million |
| C | 523 ms | 1 | 4,908 million |
| Rust | 519 ms | 0.99 | 5,620 million |

By step, in instructions: points 1 and 2 took 2.4% off, points 3 and 4 another 13.6%.

Writing a field of an element, measured by the first session on another machine of the same kind (Xeon at 2.10 GHz, 9 runs):

| Program | Before (ms) | After (ms) | After / before | Runs |
|---|---|---|---|---|
| `cells[i].seen += 1` (already in place) | 28.7 | 28.5 | 0.99 | 9 |
| `rows[i][j].seen += 1` | 189.8 | 47.1 | 0.25 | 9 |
| three fields of one element | 262.3 | 45.4 | 0.17 | 9 |
| `cells[i].at = At(x, y)` | 268.2 | 28.6 | 0.11 | 9 |


These are small programs written for this lane: 20 million writes to 1,000 values of 80 bytes that hold a text and a list. They are not in the repository.

## Where the time of `cd` goes

Sampled processor clock (9 profiles each), scaled to the medians above, in ms:

| Part | Dovy, before | Dovy, now | C |
|---|---|---|---|
| Geometry and recursion (`draw`) | 245 | 223 | 191 |
| Tree: search, insert, rebalance | 301 | 278 | 293, with the next row |
| Adding a node to the six columns | 51 | 33 | |
| Making, growing and freeing lists | 107 | 29 | 0 |
| The frame's own loops | 37 | 41 | 10 |
| Comparing motions (`collide`, `meeting`) | 42 | 43 | 26 |
| Other | 33 | 9 | 3 |

The search in the tree is as fast as C's: the gap is around it.

**What the checks cost.** Every instruction that `cd` runs was counted and sorted by what it is for. Dovy runs 172 million more than C in one round of the simulation (418 against 246):

| Instructions, one round | Millions | What it gives |
|---|---|---|
| Is the index in range? | 40 | a wrong index stops the program instead of reading other memory |
| Does anything else hold this list? | 26 | a change never shows through a copy |
| Is there stack left? | 7 | a recursion without end stops with a stack trace |
| Did the call fail? | 5 | a failure in a call unwinds and frees what it holds |
| Runtime: making and freeing lists | 17 | see below |
| The rest | 77 | see below |

C makes none of these checks. Rust checks the index, and its compiler rules out the second one.

## What is left of the gap, and why

About 135 ms. Only the first part was measured apart:

- **Checks, kept on purpose:** 78 of the 172 million instructions, as above.
- **Six lists instead of one.** The program keeps its nodes in an `@Soa` type, so adding a node adds to six lists, each with a count, a room and a holder of its own; C writes one record of 32 bytes. What it gives: each column is an ordinary list that other code can read and that loops can work on with vectors.
- **The last call of `draw`.** C turns the last of its eight recursive calls into a jump, and makes 12% fewer calls. Dovy keeps the call, so that a stack trace shows every caller.
- **The list of motions of each voxel,** about 700 for each frame, is made and freed; C empties its lists and keeps them. The elements of the outer list hold references, which the new rule leaves out. The part of it that is freeing (about 2% of the time) belongs to the team that has the freeing of objects.

- These still copy the element: a `mut fun` called on it (`t.hit(3)` between the read and the store), since the function may fail halfway; a value from a lambda; a value from a function that could reach the list, when the list is in an object, `self` or an `inout` parameter; and an element of a `Map`.

## Other benchmark programs

All 69 programs of `bench/manifest.toml` and `bench/whole.toml` (51, and 18 best forms) were built with both compilers. 51 have the same machine code, line numbers aside. The other 18 give the same output. Times in turns, medians:

| Program | After / before | Runs | Instructions |
|---|---|---|---|
| `cd` | 0.81 | 11 | -16.0% |
| **`deltablue`** | **1.16** | 11 | +0.07% |
| `json-std` | 1.02 | 41 | +0.13% |
| `havlak` | 1.02 | 25 | +0.02% |
| `graph` | 1.01 | 25 | -0.45% |
| `knucleotide` | 1.01 | 41 | +0.17% |
| `parcels` | 0.99 | 25 | not counted: valgrind cannot run it |
| `inventory` | 1.01 | 11 | +0.14% |
| `inventory`, best form | 1.00 | 11 | +0.01% |
| `map` | 1.01 | 11 | -0.14% |
| `words` | 1.00 | 11 | -0.04% |
| `interpreter` | 0.99 | 11 | 0.00% |
| `regex` | 0.99 | 11 | 0.00% |
| `set` | 0.99 | 11 | +0.92% |
| `logs` | 0.98 | 11 | +0.11% |
| `logs`, best form | 0.99 | 11 | +0.02% |
| `hashmap`, best form | 0.99 | 11 | -0.36% |
| `knucleotide`, best form | 0.99 | 11 | -1.42% |

**`deltablue` breaks the rule of 3% as it is built, and nothing here repairs it.** It showed 18% and 16% in the two measurements made on a quiet machine. The work itself did not get slower:

- the loop that takes most of the time, and the function it calls (`execute`), have the same instructions in both builds, at other addresses;
- both compilers were given the program with 0 to 5 unrelated functions added, which only moves the code. The fastest of 5 runs went from 741 to 941 ms before this work, and from 731 to 892 ms with it; the means of the six are 805 and 780.

So the program changes by up to a quarter with where its code lands, before this work too, and it landed badly this time. The next change to the compiler may move it again. Placing hot loops with care would be work of its own.

## Tests

On the final code:

| Test | Result |
|---|---|
| conformance, every program, dev, with the leak check | passes (12 parts) |
| conformance, every program, release, with the leak check | passes (12 parts) |
| `selfhost_lower`, `selfhost_mir`, `selfhost_llvm` (both compilers give the same code, and the Dovy one builds itself to a fixed point) | pass (4, 5 and 3 tests) |
| unit tests of `dovy_mir` (26, one of which proves the memory code of every conformance program) and `dovy_codegen_llvm` (13) | pass |
| `costs` (4), `emitted` (1) | pass |
| `interp` | **did not finish**: stopped when the owner ended the lane, no result |

The conformance and `selfhost` runs were made before the last rebase, which only added the commit "The search for the store that ends the changes of an element stops at the first statement that is no change". The MIR of all 1,107 conformance programs is the same before and after the rebase. The unit tests, `costs` and `emitted` ran after it.

New programs: `run/elements_changed_in_rows.dovy` and `run/lists_kept_between_turns.dovy`. The compiler of `perf-base` gives the same output for both.

`robustness` of `dovy_mir` was run by the first session only, before points 3 and 4. It went over two time limits on a loaded machine (702 s against 600, and one input over 10 s) and takes as long on `perf-base`. No input broke the compiler.

Planned and **not started** when the lane ended: `differential`, `explain`, `facts`, `recorded_runs`, `recorded_objects`, `recorded_order`, `selfhost_recorded`, `debugger`. Run these and `interp` before a merge: point 3 changes when lists are made and freed.

Not run: the mixed conformance suite, the other `selfhost` tests, macOS, Windows and Arm.

## Tried and not kept

**Keeping a branch in a search along links.** In `at = if before then nodes[at].left else nodes[at].right`, LLVM merges the two reads into one with a computed address when both fields are in one list. Each step then waits for the one before. A rule that keeps the branch took the `cd` program written with a plain `List<Node>` from 905 to 681 ms (7 runs). It was left out for two reasons:

- searches for random keys got slower at every size tried: 12% with 30 nodes, 15% with 1,000, 13% with 30,000, 11% with 1,000,000;
- it changes nothing in `cd` as it is written, which keeps each field in a list of its own (`@Soa`), where the branch stays by itself.

It is a choice for the owner: it favours keys that come in a pattern over keys that come at random.
