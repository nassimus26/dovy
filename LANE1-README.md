# Lane 1: numbers and vectors

Branch `lane1-numbers`, on `perf-base` 5e66db811. Two sessions worked on it:

- **Part 1**, commits e94728892 and 6fb0f8b17, by the session that wrote this file.
- **Part 2**, commits 2630e36b5 and 4fb80b0a9, pushed by another session on top of part 1. This file says of it only what its commit messages say and what was measured or run here.

## Take both parts: part 1 alone has a wrong result

`xs[j] = xs[j - 1] + 1; xs[at[j]] = v` in a loop gives the next turn the element from before the second write. `perf-base` has this fault in `for` loops, in dev and release. **Part 1 spread it to `while j < n` loops, which were right before.** The conformance suite, run in full on part 1, did not see it. Part 2 repairs both: checked here in dev and release. `perf-base` itself, and any other branch on it, still has the fault in `for`.

## Result

Machine: Intel Xeon 2.10 GHz (model 207), 4 virtual cores, Linux x64, LLVM/clang 18.1.3, rustc 1.100.1. Times in ms, median of 31 runs that take turns, after one that is not counted, wall time with start-up. Built with `--release --cpu x86-64-v3` at the sizes of `compare.py`.

| Program | Before | Part 1 | Parts 1 and 2 | C | Rust | After / before | After / best rival |
|---|---|---|---|---|---|---|---|
| levenshtein (600) | 153.8 | 148.1 | 147.4 | 143.8 | 144.2 | 0.96 | 1.03 |
| fft (262144) | 87.7 | 84.2 | 76.6 | 73.6 | 71.5 | 0.87 | 1.07 |
| stencil (1500) | 52.9 | 48.0 | 45.8 | 47.4 | 45.5 | 0.87 | 1.01 |

- **stencil** is level with C and Rust, **levenshtein** within 3%, **fft** still 7% behind Rust and 4% behind C.
- The host is shared and noisy: the middle half of the runs is 5 to 37 ms wide. An earlier run of the same kind gave part 1 0.98, 0.97 and 0.94 of the time before. The figures are not comparable with those of the brief, taken on another machine with clang 23.
- Instructions executed do not depend on noise (callgrind, millions, part 1 only):

| Program | Before | Part 1 | C |
|---|---|---|---|
| levenshtein | 1761 | 1422 | 1056 |
| fft | 849 | 617 | 356 |
| stencil | 178 | 131 | 144 |

## What changed in part 1

In both compilers.

1. **`while` loops prove the lists they write.** The indices of `while j < m { ..; curr.store(j + 1, v); j += 8 }` were tested once before the loop for the lists it reads, not for those it writes: the plan was made before those were known to be written in place. Both loops of levenshtein now run without a check a turn, and LLVM unrolls the second. A list literal in the body, as in `v.shuffle([0, 0, 1, 2])`, no longer stops this.
2. **A counted `while` without a turn skips the tests.** The loop for what a vector loop leaves is often empty, and its tests cost more than it did.
3. **Fills with `Int` arithmetic.** `row.add(f64((i * 31 + j * 17) % 10))` runs without checks where the ranges of the function's variables keep it inside `Int`.
4. **Lists that trade places.** `let t = prev; prev = curr; curr = t` in a loop: both are made their blocks' only users once, before it, and not again at each row.
5. **`for x in (a..<b).step(k)`** counts by `k`. It made a cursor on the heap and asked it for each integer.
6. **`List.swap`** is small enough to be compiled where it is called. Its failure is in a function of its own, with the same message and trace.

Part 1 adds no `unsafe` to `std`. No check goes away unless a test before the loop or the ranges prove it is not needed. No benchmark source was changed. The spec (27.4) describes the new cases.

Part 2, by its commit messages: short loops inside a loop are proven in range once for all of them; the test before a loop leaves out what is known; `swap` in a loop that writes the list reads its block once; the repair above; the heap grows by a megabyte at a time on Linux.

## The other benchmarks (part 1)

The generated code of 42 of the benchmark programs changed (33 benchmarks, best and plain forms). All print what they printed before. Medians of 11 runs in turns, base and new:

- Faster by more than 4%: `list` 0.71, `matmul` plain 0.88, `matmul_helper` 0.89, `simd-clamp` 0.90, `matmul_while` 0.91, `knucleotide` plain 0.92, `int-sum` 0.93, `dot` plain 0.94, `matmul_fiber` 0.94, `fft` plain 0.95, `saxpy` 0.95. `simd-clamp` and `knucleotide` had noisy runs before; their fastest runs differ less or not at all.
- **One is over the limit of 3% with part 1 alone: `levenshtein` plain, 1.03 in that run and 1.06 with 31 runs (354 to 375 ms).** Its inner loop has the same instructions as before, and the program executes 1% fewer. With one to five unused `if`s added to its source, which only move the code, the ratios are 0.995, 1.011, 1.020, 0.884 and 0.982, so it follows where the code lands and not what it does. Why this place is slow was not found (no hardware counters on this machine), and the program as written is slower with part 1. With part 2 it is not: 0.94 of the base (31 runs, very noisy; fastest runs 342 and 338 ms).
- **The other 41 programs were not timed with part 2.**
- The rest are within 3%.

## Tests

On part 1, in the container:

- Conformance: all 1,109 programs in dev and in release, on the default carriers and on one; the programs with errors.
- `selfhost_lower` (both compilers lower every function the same: functions, imports, projects, tests of projects), `selfhost_mir`, `selfhost_llvm` (the same LLVM IR and objects; `dovyc` builds programs that run), `headers`, `lints`, `costs`, `facts`, `snapshots`, `explain`.
- New programs, whose expected output comes from the unchanged base compiler: `loops_without_turns`, `lists_filled_with_sums`, `lists_trading_places`, `loops_by_steps`.

`selfhost_lower` caught a fault in e94728892: `dovyc` did not recognise loops by steps. 6fb0f8b17 repairs it.

On parts 1 and 2, here: nine conformance programs about these loops in dev and release, the wrong result above, and the output of the three benchmarks. **The whole suites were not run here on part 2; run conformance and `selfhost_lower` on the tip before merging.**

Not run: the mixed-build conformance suite, the projects' own tests (`db`, `stream`, `ui`, ...), macOS, Windows and Arm. Not measured: the languages other than C and Rust, and build times.

## Gaps kept on purpose

Costs as counted on part 1; part 2 lowers that of fft.

| Program | What Dovy does more | What it costs | What it gives |
|---|---|---|---|
| fft | Before each short loop, one test that every index of its lists is in range: about 45 instructions for up to 2.9 million short loops. C tests nothing; Rust cuts slices once a pass | The largest part of the 260 million instructions more than C | An index outside a list fails at its turn, with a trace, and never touches other memory |
| levenshtein | For each row: the counts of three lists against its length, that a list is the only user of its block, and that `i32(i + 1)` fits | Some 30 instructions more than C for each of 8.2 million rows (estimated from the counts above) | The same, and lists are values: a write never shows through another copy |
| stencil | A test a row that its rows are long enough | Not measurable | As above |

## What is left

- A conformance program for the wrong result above in a `while` loop, if part 2's `loops_in_loops` has only the `for`.
- **fft:** 7% behind Rust; not profiled again after part 2.
- **levenshtein:** the first loop is not unrolled by LLVM, as C's is. `best.dovy` adds one to `up` and to the diagonal apart where C adds it once after the minimum; the source was left as it is.

## Found on the way, not touched

- Two `dovy build` of files with one name into one folder at the same time overwrite each other's object (`.dovy-build/release/main.o`, or `target/dev/NAME.o` of a project): one may link the other's program without any error.
- A release build of 1,500 statements or more is compiled in parts, with less inlined across them. A small growth of the library can take a program over that line: `hashmap` plain ran 12% more instructions until `swap` was made smaller.
