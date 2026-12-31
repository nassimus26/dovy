# Lane 1: numbers and vectors

Branch `lane1-numbers`, on `perf-base` (5e66db811). Every "before" is that commit. Two sessions worked on it: **part 1** is e94728892 and 6fb0f8b17, **part 2** everything after. This file joins the notes of both.

**Take both parts.** Part 1 alone gives wrong results in some `while` loops (below).

## Result

Times in ms, median of 21 runs taken in turns (15 for fft-plain, 9 for levenshtein-plain). Instructions in millions, counted by callgrind.

| Program | Before | Now | C | Rust | Instructions before | now |
|---|---|---|---|---|---|---|
| levenshtein (600) | 151.3 | 150.0 | 144.6 | 139.9 | 1,700 | 1,190 |
| fft (262144) | 98.1 | **83.7** | 74.0 | 73.2 | 787 | 417 |
| stencil (1500) | 91.9 | **86.0** | 88.8 | 83.7 | 178 | 117 |
| levenshtein, plain | 450.1 | **406.7** | 804.0 | 1,248.2 | 6,371 | 6,189 |
| fft, plain | 184.1 | 178.8 | 157.9 | 167.5 | 674 | 625 |

`stencil` has one Dovy form; its C is `reference.c`, its Rust `best.rs`.

**Not level everywhere.** stencil is level. levenshtein is 4% behind C and 7% behind Rust. fft is 13% behind both (it was 33%). The plain fft is 13% behind C. The reasons are under "What is left".

Machine: a shared cloud VM, 4 cores, Intel Xeon 2.60 GHz, Linux 6.18. Built for x86-64-v3 with clang 23.1.7 (both Dovy's back end and C) and rustc 1.100.1, with the flags of `bench/compare.py`. The machine is noisy: the same binary moved by 5 to 10% from one series to another, so compare within a row. With the machine's own clang 18 the picture is the same: fft 97.0 to 81.5, stencil 88.1 to 83.8, levenshtein 150.4 to 150.6, levenshtein-plain 419.7 to 415.0, fft-plain 175.1 to 174.5.

The first part of the lane was suspected of making levenshtein-plain 13% slower. With neither clang does that show: 419.7 before, 415.4 after that commit.

The other session measured parts 1 and 2 on a second machine (Xeon 2.10 GHz, clang 18, medians of 31 runs): levenshtein 153.8 to 147.4 (C 143.8, Rust 144.2), fft 87.7 to 76.6 (C 73.6, Rust 71.5), stencil 52.9 to 45.8 (C 47.4, Rust 45.5). That is 3%, 7% and 1% behind the best rival.

## A wrong result, fixed

Found while reading the code. In `for` loops it was there before this lane, in dev and release builds and in both compilers, and is in 0.5.0, 0.5.6 and `main`. Part 1 spread it to `while j < n` loops, which were right before:

```dovy
for j in 1..<n {
    xs[j] = xs[j - 1] + 1
    xs[at[j]] = 100 * j
}
```

The next turn took `xs[j - 1]` from a register and missed the second write when `at[j]` was `j`. Such an element is now carried over only when the loop writes the list in one place. **`main` needs this fix whatever happens to the rest of the lane**: it is the `writes` argument of `carry_plan` (`affine.rs`) and `carryPlan` (`affine.dovy`), tested by `again` and `againWhile` in `run/loops_in_loops.dovy`.

## What changed

In both compilers, with equal output. Part 1:

- **`while` loops prove the lists they write**, as `for` loops did, and a list literal in the body (`v.shuffle([0, 0, 1, 2])`) no longer stops that. One without a turn skips the tests.
- **Fills with `Int` arithmetic**, `row.add(f64((i * 31 + j * 17) % 10))`, run without checks where the ranges of the variables keep it inside `Int`.
- **Lists that trade places** in a loop are made their blocks' only users once, before it.
- **`for x in (a..<b).step(k)`** counts by `k` and makes no cursor.
- **`List.swap`** is compiled where it is called.

Part 2:

1. **Short loops inside a loop** (new: `lower/nest.rs`, `lower/nest.dovy`). The range test before an innermost loop took longer than the loop itself in the rows of a table and the first passes of a transform: about 95 instructions for one or two turns in fft. When the bounds and indices of all the inner loops follow the outer variable or stay the same, the furthest index is tested once, before the outer loop. If the test fails, the loop runs as written and fails at the same turn.
2. **Range tests ask only what is not known.** The ranges of the function's `Int` variables, which now include a list's count and a loop by steps, answer the rest; of two indices of one list only the further one is tested; integers are compared instead of floats.
3. **`List.swap` in a loop that writes the list in place** reads the block and the count once.
4. **Loops by steps in the compiler written in Dovy.** The first part of the lane did not recognise them there, so the two compilers differed. (6fb0f8b17.)
5. **`__prefetch` in a steady loop** is accepted by the Rust compiler as it was by the other: a difference between the two that was older than the lane.
6. **The heap grows by 1 MB at a time on Linux** (`M_TOP_PAD`), not by 128 KB: stencil takes 3,190 page faults and not 5,340, with the same peak memory.

The spec (27.4) describes the new cases. No check was removed without a proof or a test in its place, there is no new `unsafe` in `std`, and no benchmark was changed.

## The other programs

The machine code of 45 of the 69 benchmark programs changed. All were timed against the base.

Faster by more than 3%: list-plain 0.65 of the time, int-sum-plain 0.83, simd-clamp-plain 0.85, levenshtein-plain 0.90, matmul-plain 0.92, cd-plain 0.92 to 0.97, matmul_while 0.89 to 0.94, matmul_fiber 0.94, sort-plain 0.96.

None is slower by more than 3% once measured again, but several crossed that line in one series and were looked at:

- **inventory**: 1.04 to 1.05 in some series, 0.97 to 1.00 in others. It runs 0.1% more instructions. Built with three other alignments of the code, new against old is 1.001, 1.001 and 0.988, so the difference is where the code lies. This is the one to watch on another machine.
- **simd-dot** 1.16, then 0.99 over 41 runs; same instruction count.
- **words, format, append, seq, spectral-norm, knucleotide**: 1.03 to 1.07 in one series, 0.97 to 1.01 over 21 runs.
- **logs-plain, set-plain, concurrent-map, binary-trees-plain**: 1.03 to 1.10 in one series, 0.99 to 1.01 over 21 runs. **parcels-plain**: 1.025 by the median of 11 runs, 0.97 by the least.

## Tests

| Test | Result |
|---|---|
| Conformance suite, dev | 1,110 programs, all pass |
| Conformance suite, release | 1,110 programs, all pass |
| Error messages of the suite | pass |
| `selfhost_lower`, `selfhost_mir`, `selfhost_llvm` | 4, 5 and 3 tests, all pass |
| MIR of the two compilers on 47 benchmark programs | 1,212 of 1,212 functions equal |
| MIR verifier on the 558 suite programs without imports | clean |
| Random loops against a model in Python, dev and release | 13,800 results equal, about a quarter of them failures |

The suite ran on 4fb80b0a9. After it only `run/loops_in_loops.dovy` changed (the `while` form of the wrong result was added); it and the other `loops_` programs were run again, in dev and release. On part 1 alone the other session also ran `headers`, `lints`, `costs`, `facts`, `snapshots` and `explain`.

New in the suite: `run/loops_in_loops.dovy`, and from part 1 `loops_without_turns`, `lists_filled_with_sums`, `lists_trading_places` and `loops_by_steps`. The random test was a tool of the session and is not in the repository. Not run: the mixed builds of the suite, the `selfhost` tests over every program (`DOVY_SELFHOST_ALL=1`; they take one in eight), the rest of `cargo test`, any other system or processor (Arm, macOS, Windows).

## What is left, and why

- **fft, 13%.** About half is the form of the program: `best.dovy` has a loop on vectors and a second one for the rest, C has one loop that clang vectorizes. C written in Dovy's form takes 79.2 ms against 74.1 for its own, and Dovy 83.2 in the same series (with `restrict` that C takes 94.1). The other 5% is the bookkeeping between the short passes: more values than registers, so some are kept on the stack. Fusing a multiply and an add on its own, which C does and Dovy doesn't on purpose, costs next to nothing here (C without it: 72.0 against 70.6).
- **levenshtein, 4% to C.** The vector loops are the same instructions as C's. What remains for each row is what Dovy checks (`curr[0]` exists, `i + 1` fits an `i32`) and one more addition for each vector, from how the program is written. The part to C is close to the noise of code placement: turning one LLVM pass off, which left the loops alike, moved Dovy by 3 to 4%.
- **levenshtein, 7% to Rust.** Rust's rows are arrays of 80, a length known when it compiles, so the loops are unrolled in full. Dovy's program uses lists, whose length is known when it runs.
- **stencil, level.** The inner loop is the same instructions as C's. The 3% to Rust is the order in which the program makes its rows: Rust makes one grid, then the other; Dovy and C alternate.
- **fft, plain, 13% to C.** Not looked into: its loops go on by a variable step, which the new test does not cover.

## Found on the way, not touched

- Two `dovy build` of files with one name into one folder at the same time overwrite each other's object: one may link the other's program, or fail to link (`undefined reference to main`), which happens when two of the `selfhost` test programs run at once.
- A release build of 1,500 statements or more is compiled in parts, with less inlined across them, so a small growth of the library can take a program over that line.
