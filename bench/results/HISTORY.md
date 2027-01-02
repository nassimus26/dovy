# Benchmark history

The measurements behind the status of chapter 27.9 of the specification, oldest first. The specification keeps only the current, dated status table; this file keeps what led to it. Raw data for each run is in this folder.

## Up to 2026-12-08

The suite and its runner exist. `bench/manifest.toml` defines each gate with the fields above, `dovy bench-gate` builds each program in a release build and its C reference with the manifest's flags, checks that both print the same results within the entry's precision (text exactly, numbers to the relative error given), alternates warm-up and timed runs, and applies the targets of 27.2 by suite (single benchmark and geometric mean) and the regression thresholds of gate 2, by medians and a Mann-Whitney test at 1% against a run saved with `--save`. A run on a machine that is not in the manifest's list is reported, not gated. `--gate` turns a failed gate into a failed command, and the test suite runs every benchmark at small sizes to check its results. Five benchmarks are in: n-body, spectral norm and binary trees in the general suite, a dot product in the numeric suite, and a `Simd` dot product in the SIMD suite. The first measurement, on a shared cloud machine rather than a gate machine (`bench/results/`), missed every target: n-body 2.4x, spectral norm 2.3x, binary trees 7.4x, the dot product 3.4x and the `Simd` dot product 6.1x the reference's time. Two runs on the same machine after the fixes below give n-body 1.24x to 1.27x, spectral norm 1.21x to 1.30x, binary trees 1.35x to 1.45x, the dot product 1.04x to 1.06x and the `Simd` dot product 1.05x to 1.56x (its reference's own time varied by half between the runs, which is what the dedicated gate machines are for). With the vector type in MIR (`bench/results/2026-12-08-container-linux-x64-fourth.json`): n-body 1.25x to 1.27x, spectral norm 1.19x to 1.20x, binary trees 1.19x to 1.20x, the dot product 0.81x to 1.02x and the `Simd` dot product 0.88x to 1.00x; the SIMD and numeric suites meet their targets, and the general suite (geometric mean 1.21x against 1.10x) does not yet. The `--explain` report then showed n-body's inner loop counting each body it read from the list: an element read with `let` from a list the function borrows and never reassigns now borrows the element (the block is shared with the caller, so copy on write keeps it unchanged while the function runs), and such a list's count is read once at entry and used by `xs.count` and every `xs[i]`, which is read in place, so the loop bound and the index checks agree for the optimizer. Reference-count operations left in n-body's loops went from 10 to 2 and its time from 1.25x to 1.13x to 1.15x (`bench/results/2026-12-08-container-linux-x64-fifth.json`); spectral norm went to 1.15x; the general suite is at 1.17x to 1.19x, with binary trees (allocation and destruction, no loops) the largest gap. The general suite (geometric mean 1.30x against 1.10x) misses its target; the numeric and SIMD suites are at their limit or above it. The fixes: classes whose references back to themselves are all `let` are never cycle candidates (10.5); release builds count references inline, calling the runtime only for shared, immortal or dying blocks, the last release, and types that can form cycles; a `let` that reads a `let` field of a parameter borrows it without counting; a constructor that only stores its parameters builds the instance in place, so the arguments the caller owns move into the fields; drop functions hand the blocks they release to the destruction under way instead of looking up the fiber's list again; leak counting runs only under `DOVY_CHECK_LEAKS`; element addresses are computed without overflow checks once the index is checked; `List.add` checks for room inline; `Simd.load` and `loadPartial` read all lanes at once when they are all inside the list; and every function returns through one exit, so that once inlined a failure path leaves through the caller's exit instead of rejoining the hot loop. A second round added a pool of small blocks per worker (10.10), which took binary trees to 1.16x to 1.20x, and made `Simd.loadPartial` return as soon as the whole vector is read: a third run gives n-body 1.19x, spectral norm 1.19x, binary trees 1.16x, the dot product 0.93x to 1.15x and the `Simd` dot product 1.28x (general suite 1.18x). What remains is overflow checks inside loops, and vectors that cross a branch: until MIR has a vector type, LLVM sees the lanes of a `Simd` as separate numbers once they meet in a join, and keeps the loop scalar. Still to come: the rest of each suite, the managed-stack comparison programs, compile-time and binary-size budgets in the gate, the dedicated machines, and runs on every merge.

## 2026-12-09, first run

On the shared cloud machine (`2026-12-09-gate-linux-x64.json`), with five new benchmarks: n-body 1.23x, spectral norm 1.17x, binary trees 1.00x, sort 1.16x, dynamic dispatch 1.30x, channels 0.63x, hash map 2.11x, stream pipeline 3.63x, dot product 1.03x, `Simd` dot product 1.02x; general suite 1.34x. Then: the hash mix inlined, slots that carry part of the hash, an index rebuild that no longer copies the entries, `m[k] = ... m[k] ...` with one lookup, and a list filled without a check per element took the hash map to 1.64x; chains of `map` and `filter` ending in `fold` fused into one loop took the stream pipeline to 1.29x (second run, `2026-12-09-gate-linux-x64-second.json`).

## 2026-12-09, third run

`Map` keeps each key beside its value in one list of pairs and a list of live flags only once an entry was removed, and a field of a list's element is read in place: the hash map went from 1.64x to 1.34x. All gates passed for the first time (`2026-12-09-gate-linux-x64-third.json`): general suite 1.07x, numeric 1.05x, SIMD 1.05x.

## 2026-12-10, comparison across languages after the performance lane's first block

`2026-12-10-languages-linux-x64.json`, on a shared cloud machine with the toolchains installed there (clang 18.1.3, rustc 1.97.0, Go 1.24.7, OpenJDK 21, Node.js 22, PHP 8.3, CPython 3.13: the machine could not download the latest releases the run of 9 December used, so the two runs compare by ratios only). Each benchmark that trailed was profiled first. Sort: the radix sorts choose their digits from the bits that differ between the keys, at most 11 a pass, and `sortedBy` moves the elements in its last pass; 0.76x of Rust became 1.21x. Binary trees: 70% of the instructions were the runtime's generic destruction; a drop function now destroys in place a field's instance whose class is known exactly, 825 million instructions became 488 million at depth 14, and 0.86x of C became 1.30x (Java, 0.42x, is now 0.78x). Dispatch: a trait call whose tables name at most four functions compares the address and calls the match directly, and trait values are counted inline; 0.90x of C stayed 0.90x in this run and 0.92x to 0.98x in interleaved runs, the remaining gap being the allocation of the shapes. Spectral norm: a list's count carries its range and a local that only takes values that are not negative says so, which removes the overflow checks on sums of indices; 0.83x of C became 0.99x. n-body: alias tags by field; level with C (1.02x), 0.80x of Rust, which keeps one body's velocity in registers because its two bodies cannot be the same. Not closed: pipeline (0.81x of C) and the checked `Int` sum (0.72x), whose checks depend on data, and dispatch.

## 2026-12-10, second run, after the end of `main` stopped freeing memory

`2026-12-10-languages-linux-x64.json` again, replacing the run above, on the same machine and toolchains. One change since: when `main` reaches the end of its body and no live object has a `close()` to run or a task to wait for, what dies is left to the operating system (10.12). Dispatch spent a third of its instructions destroying its million shapes at exit, which the C reference never does: 133.9 M instructions became 87.0 M at 300,000 shapes (C: 109.9 M), and the run went from 0.111 s to 0.098 s, 0.90x of C to 0.99x and 0.99x of Rust to 1.06x. The other programs moved by the noise of a shared machine, up to 7% either way (hash map 0.94x to 0.90x of C, `Simd` dot 0.95x to 1.00x, int-sum 0.72x to 0.83x, simd-clamp 1.61x to 1.33x), so only dispatch's change is the compiler's. The gaps that remain were traced: n-body against Rust is the unrolling of five inline bodies by rustc's newer LLVM (Dovy equals C under the same clang, and keeping the body's velocity in locals by hand changed nothing); pipeline against C is the five rounds C deletes because their results are all odd, which Dovy still scans for overflow; int-sum is the two extra vector operations of the exact overflow check.

## 2026-12-10, third run, after small blocks got a size class

`2026-12-10-languages-linux-x64.json` again, replacing the run above, same toolchains; the shared machine was about a third slower in absolute time than in the second run, so the two compare by ratios. One change since: every block of up to 256 bytes comes from the worker's pool, the compiler passes the size class it computed from the layout, and on x86-64 Linux the generated code reads the pool from a thread-local slot and pops, pushes or bumps inline, calling the runtime only when the class is empty (10.12). Binary trees at depth 14 went from 485.8 M instructions to 300.8 M and dispatch at 300,000 shapes from 87.0 M to 77.5 M. In the run: dispatch 0.99x of C became 1.07x and 1.06x of Rust became 1.20x; binary trees 1.27x of C became 1.33x, 1.46x of Rust 1.66x, and against Java 0.76x stayed 0.77x (at depth 18 the program is bound by memory traffic more than by instructions). The rest moved with the machine: hash map 0.90x to 1.05x of C, n-body 0.84x to 0.90x of Rust, channels 6.9x to 5.1x of C. Geometric means: C 1.39x, Rust 1.35x, Go 1.91x, Java 2.79x. Pipeline (0.82x of C), int-sum (0.85x) and n-body against Rust keep the causes found above.

## 2026-12-10, fourth run, after an outside review of the results

`2026-12-10-languages-linux-x64.json` again, replacing the run above, same machine and toolchains, with the runner changed first: integers in the outputs are compared exactly and a number that is not finite agrees only with itself (a difference past 2^53 and a NaN against a number used to pass), the timed runs take turns between the languages, every sample is kept with its median, and the compiler's commit is recorded. The review's points, each measured:

- Fusion changed which failure a chain reports (`[-1, MAX].map { it + 1 }.map { 10 / it }` divided by zero where the stages in turn overflow). A fused chain now fails as its stages do (28.5): with two parts that can fail, the loop's failures lead to the chain run again stage by stage. Pipeline: 168.3 M instructions became 178.3 M.
- Ranges. The compiler follows what a function puts in its own `List<Int>` and states the range on the reads (27.4). The five rounds of the pipeline whose results are all odd are deleted, as in C: 178.3 M instructions became 102.3 M (C: 85.6 M), and 0.82x of C and 0.93x of Rust became 0.98x and 1.06x.
- int-sum. No cheaper exact check was found (the wrapping sum, a bias and an OR are three operations a vector against C's one; any exact test of mixed signs needs two beside the sum), a summary cached in the list would have to be cleared by every write to any list, and hoisting the whole sum out of the benchmark's loop would remove what it measures. A C reference with the same checks (`reference_checked.c`, `__builtin_add_overflow`) takes 0.598 s where Dovy takes 0.301 s and unchecked C 0.254 s.
- n-body with `value Body` in the list (copied out, changed and stored back, since a field of a list's element cannot be assigned in place): 0.270 s against 0.261 s with classes, C 0.262 s, Rust 0.207 s. The layout is not the gap; rustc's LLVM is.
- Hash map: Dovy 359 M instructions against C's 192 M, 7.9 M first-level cache misses against 11.1 M, and the same time (1.11x of C in this run, 0.90x to 1.05x in the others). The probe loop is about four instructions an operation, so probing by groups would not change what an operation costs; the instructions are in the count checks, the hash and the ordered pairs.
- `--explain` said no loop was vectorized when the vectorized loop had no source line; it counts and lists those now.

Geometric means: C 1.43x, Rust 1.33x, Go 1.90x, Java 2.81x. Without sort and channels, where Dovy's library does different work from C's (a radix sort against `qsort`, fibers against threads), C takes 1.05x Dovy's time over the other eight.

## 2026-12-10, `dotAccumulate` with the target's instructions

Not a new run of the comparison: one new benchmark, `quantized-dot` (the dot product of two lists of a million `i8`, a thousand times, 64 bytes a step into 16 lanes of `i32`), measured alone on the same machine, best of three.

| build | Dovy | C |
|---|---|---|
| baseline (`dovy build --release`, `clang -O3`) | 0.207 s | 0.231 s |
| the machine's own (`--cpu native`, `-march=native`, AVX-512 VNNI) | 0.053 s | 0.068 s |

Before, `dotAccumulate` was only the method as written, one lane at a time through arrays: 8.3 s with `--cpu native`. Now the release backend computes it with `vpdpbusd`, `sdot` or multiply-and-add (27.5), and falls back to the written lanes when an accumulator is within 65536 of an end of `i32`, which keeps the overflow failure. `dovy bench-gate --filter quantized`: 0.91x of the reference, target 1.05x.

## 2026-12-10, the other checked sums

Not a run of the comparison either. The block scheme of `int-sum` now covers sums of terms (products, widening), `i32` sums, `sum()` and `sumOf`, and loops over indices (14.5). One program with a dot product of two `List<Int>` (`for i in 0..<n { s += xs[i] * ys[i] }`), `xs.sumOf { it * it }` and `s += Int(z)` over a `List<i32>`, 4000 elements, 75000 times, best of three on the same machine:

| build | before | now | C, wrapping |
|---|---|---|---|
| baseline | 0.432 s | 0.378 s | 0.299 s |
| `--cpu native` / `-march=native` (AVX-512) | 0.434 s | 0.187 s | 0.136 s |

At the baseline a 64-bit multiply has no vector instruction, so only the `i32` sum gains there. `--explain` also counts the loops vectorized in `main` when `main` was inlined into the program's entry (it said none).

## 2026-12-11, fifth run, with quantized-dot

`2026-12-11-languages-linux-x64.json`: the comparison again on the same machine type and toolchains, with the eleventh program, `quantized-dot`, now written in every language (size 200000 in the comparison, so that Python finishes). Dovy takes 0.039 s, C 0.045 s (1.14x), Rust 0.045 s (1.15x), Go 2.3x, Java 4.0x.

Geometric means: C 1.39x, Rust 1.34x, Go 1.93x, Java 3.02x, JavaScript 4.41x, PHP 18.3x, Python 44.5x. Against the fourth run the programs moved by a few percent either way (pipeline 0.98x to 0.93x of C, spectral norm 0.97x to 0.99x, hash map 1.11x to 1.00x, dispatch 1.05x to 1.07x), within the spread of the runs, which the report gives.

int-sum moved more: 0.301 s became 0.447 s while C went from 0.358 s to 0.321 s (0.84x to 0.72x). The compiler did not change it: the program built by the compiler of the fourth run takes the same time today (0.41 s to 0.49 s over five runs, against 0.39 s to 0.50 s) and runs the same number of instructions (2.813 G in callgrind for both; C: 1.766 G). The machine was restarted between the runs; the loop reads 16 MB a pass, so it is the one program here bound by memory, and its time follows the machine's. The instruction count is the figure to compare across runs for it.

## 2026-12-11, a string program

Not a run of the comparison. Two programs outside the suite were measured to look for weak spots. A permutation program (fannkuch, n = 10) takes 0.19 s against C's 0.24 s. A word-count program (a text of two million words built with `StringBuilder`, `split`, a `Map<String, Int>` of counts, `upper()` on every word) took 1.11 s against 0.19 s for C, which keeps pointers into one buffer and allocates nothing per word.

| change | time |
|---|---|
| before | 1.11 s |
| `upper()` and `lower()` on ASCII text without the Unicode tables (17.4) | 0.55 s |
| plain counts while the program has one thread (10.4) | 0.43 s |
| parameters lent on without a reference (10.4) | 0.41 s |

At 300000 words the program runs 452 M instructions, down from 490 M after the first change. What is left is the price of a string per word: one allocation and copy in `split`, one in `upper()`, and about eight count changes per word across the four loops.

## 2026-12-11, sixth run, with words and fannkuch

`2026-12-11-languages-linux-x64.json` (it replaces the fifth run's file of the same day, which is in the repository's history at 5c865f9): thirteen programs. The two new ones are in every language.

- `words` (500000 words): Dovy 0.101 s, C 0.049 s (0.49x), Rust 0.070 s (0.70x), Go 0.064 s (0.63x), Java 2.1x, PHP 1.4x, Python 2.7x. Peak memory 56 MiB against 27 for C and 31 for Rust. A loss, published as it is; before this day's work on strings the program took 5.8x C's time.
- `fannkuch` (n = 10): Dovy 0.178 s, C 0.229 s (1.29x), Rust 0.225 s (1.26x), Go 1.16x.

Geometric means: C 1.25x, Rust 1.26x, Go 1.67x, Java 2.74x, JavaScript 3.92x, PHP 14.7x, Python 35.3x. Over the eleven programs of the fifth run alone the means are within the runs' spread of that run; the drop from 1.39x and 1.34x is the string program. Hash map: 0.85x of C in this run, 1.00x in the fifth, with the same compiler output (medians 0.174 s and 0.161 s, spreads 7% and 12%). Channels: the best run is 0.049 s as before, but one of the five took 0.16 s (spread 131%).

## 2026-12-11, counting a chain over strings

Not a run of the comparison. `words.map { it.upper() }.filter { it.startsWith("KA") }.count` is now one loop that builds no list (28.5), and a search for one byte and the ASCII case mapping take one short pass each. The word-count program at two million words, best of five: 0.385 s became 0.305 s (C: 0.20 s).

## 2026-12-11, words measured again

`2026-12-11-languages-linux-x64.json` with `words` alone run again in every language (`compare.py --only words --merge`), the other twelve programs as in the sixth run: Dovy 0.076 s (was 0.101 s), C 0.047 s (0.62x), Rust 0.069 s (0.92x), Go 0.062 s (0.82x). Peak memory 31.8 MiB (was 55.7), Rust 31.0, C 27.4. Geometric means: C 1.28x, Rust 1.29x, Go 1.70x. Gate: 1.55x of the C reference at two million words, target 1.50x, still missed.

## 2026-12-11, words after the count changes

`words` alone run again in every language and merged into `2026-12-11-languages-linux-x64.json`: Dovy 0.070 s (was 0.076 s), C 0.046 s (0.66x), Rust 0.067 s (0.95x), Go 0.069 s (0.99x), peak memory 31.8 MiB. Since the run before: a chain over strings that ends in a list is one loop, `add` on a list variable moves a value just made into the list, and a loop's variable is lent to calls without a reference of its own (10.4, 27.4, 28.5). Geometric means: C 1.28x, Rust 1.29x, Go 1.73x. Gate at two million words: 1.53x, 1.51x and 1.47x of the C reference over three runs, at the limit of 1.50x.


## 2026-12-11, words after the map and release changes

`words` alone run again in every language and merged into `2026-12-11-languages-linux-x64.json`: Dovy 0.063 s (was 0.070 s), C 0.049 s (0.78x), Rust 0.067 s (1.06x), Go 0.063 s (1.00x), peak memory 31.9 MiB. The machine was noisier than for the run before (C was 0.046 s then); three runs gave C 0.75x, 0.78x and 0.84x of Dovy's time, and the middle one is published. Since the run before: a map replaces the value of a key it holds without counting the key, a string is freed at its last release without the destruction work list, ASCII case mapping reads eight bytes at a time, and `xs[i]` on a list parameter is lent (10.4, 10.12, 17.4, 28.3). Instructions at 300 000 words: 383 M to 324 M. Geometric means: C 1.30x, Rust 1.30x, Go 1.73x. Gate at two million words: 1.30x, 1.18x and 1.39x of the C reference over three runs, under the limit of 1.50x for the first time.

## 2026-12-11, two programs added: matmul and format

Probes outside the published set (sieve, mandelbrot, recursion, a matrix product on flat lists, text records) showed two gaps, which were closed and then added as benchmarks in all eight languages, merged into `2026-12-11-languages-linux-x64.json` (the other thirteen programs as before).

`matmul` (500 by 500, three flat lists): Dovy 0.047 s, C 0.052 s (1.10x), Rust 0.049 s (1.04x), Go 1.58x, Java 2.57x. Before the change it was 3 times C's time: the inner loop kept an index check per element and did not vectorize. An innermost loop whose indices are its variable plus a value that stays the same is now tested once and written twice (27.4).

`format` (a million lines `item-<i>:<n>` built, split, a field parsed): Dovy 0.105 s, C 0.077 s (0.73x), Rust 0.092 s (0.88x), Go 1.45x, PHP 1.50x, JavaScript 1.91x, Java 2.68x. Before: 2.2 times C. Integers are formatted by the runtime's own loop into the frame, and an interpolation joins its parts in one new string (17.4). What is left against C: a list and a string per field in `split`, where C reads the field in place.

Geometric means over fifteen programs: C 1.24x, Rust 1.25x, Go 1.70x. Gates: matmul 1.01x, format 1.46x (single limit 1.50x). The machine was noisy for this run (spreads of 20% to 50% between the five runs).

## 2026-12-11, one program added: stencil

A third round of probes (a grid as a list of lists, sorting strings, a list of values, closures) showed two more gaps. A five-point stencil over a `List<List<Int>>` took 20 times C's time, because every `grid[i][j]` counted the row up and down through a call, and `next[i][j] = v` did not compile. Sorting half a million strings took 3 times the time of C's `qsort`.

`stencil` (1500 by 1500 `f64`, twenty passes, two lists of rows) in all eight languages, merged into `2026-12-11-languages-linux-x64.json` (the other fifteen programs as before): Dovy 0.066 s, C 0.062 s (0.95x), Rust 0.156 s (2.38x), Go 0.136 s (2.08x), JavaScript 3.25x, Java 3.55x. Three runs gave C 0.79x, 0.81x (before the benchmark reserved its rows) and 0.95x. The inner loop executes as many instructions as C's; what is left is building the grid one `add` at a time. Gate: 0.96x.

What changed (4.3, 10.4, 27.4): a `mut fun` on a list that is an element of a list changes it where it is; a row read only to read one of its elements is lent; an innermost loop finds each row once and drops the index checks its first and last turn decide. `sorted()` on strings moves them within the list's block without counting any: the probe went from 0.47 s to about 0.12 s (C 0.18 s).

Geometric means over sixteen programs: C 1.22x, Rust 1.30x, Go 1.72x.

## 2026-12-11, format and words again after the short-string work

`format` and `words` alone run again in every language and merged into `2026-12-11-languages-linux-x64.json`. `format`: Dovy 0.088 s (was 0.105 s), C 0.071 s (0.81x, was 0.73x), Rust 0.105 s (1.20x, was 0.88x), Go 1.72x. `words`: Dovy 0.064 s, C 0.051 s (0.80x), Rust 0.079 s (1.23x), Go 0.072 s (1.11x). The runtime copies texts of up to sixteen bytes as two words, searches for one byte by words to the end of the text, frees a string at its last release without changing its count, and releases a list of strings without the destruction work list (10.4). `format` at 300 000 lines: 479 M instructions before, 425 M after, C 352 M. Gates: format 1.31x (was 1.46x), words 1.27x (single limit 1.50x).

Geometric means over sixteen programs: C 1.23x, Rust 1.34x, Go 1.75x.

## 2026-12-11, hashmap, words and format again after the map index and lent elements

`hashmap`, `words` and `format` alone run again in every language and merged into `2026-12-11-languages-linux-x64.json`. `hashmap`: Dovy 0.171 s, C 0.157 s (0.92x, was 0.85x), Rust 1.43x, Go 1.79x; a full run of all programs an hour earlier, not published because its spreads reached 60% on a busy host, had it at 0.163 s against C's 0.165 s. `format`: C 0.90x (was 0.81x), Rust 1.13x. `words`: C 0.78x, Rust 1.12x, Go 1.14x. The host was noisy for both runs (spreads of 20% to 50% on these three), so the figures are the best of five as always, and a figure within a tenth of 1.00x says level, not ahead or behind.

What changed (28.3, 10.4): a `Map`'s slot holds where its key's probing starts, so the index grows from its own slots without reading a key or computing a hash; probing starts from the top bits of the hash (1.5 probes per operation in this program where the low bits gave 1.9); a probe tests no bounds. An element of a function's own list given to a call is lent, and `s.chars()` is a value.

Looked at and left: `nbody` against Rust (rustc's LLVM 22 pairs the square roots and divisions of two planets in one instruction; clang 18 does not, for C either, so Dovy and C are level and both behind), `binary-trees` against Java (the same processor time, about 1.15 s; Java's collector runs on the other cores and takes 496 MiB where Dovy takes 34), `dot` (the same instructions as Rust, and times within the host's noise). `spectral-norm` against C (0.92x to 0.99x by the run): C computes its divisions two at a time, Dovy one at a time, because the overflow checks of `(i + j) * (i + j + 1)` stay in the loop.

Geometric means over sixteen programs: C 1.24x, Rust 1.35x, Go 1.76x.

## 2026-12-11, words, format and spectral-norm again after split in the runtime

`words`, `format` and `spectral-norm` alone run again in every language and merged into `2026-12-11-languages-linux-x64.json`. `words`: Dovy 0.062 s, C 0.050 s (0.81x, was 0.78x), Rust 1.11x, Go 1.21x. `format`: Dovy 0.080 s, C 0.072 s (0.90x, as before), Rust 1.23x, Go 1.73x. `spectral-norm`: C 1.08x, Rust 1.02x, with spreads of 7% to 31% in this run, so level as before.

What changed (17.4, 10.4, 27.4): `split` counts its pieces, makes its list once and fills it in the runtime; `StringBuilder.append` is written in place at its calls; a number formatted in the function's own memory for an interpolation is not released; a returned variable is moved even when a call took its address; a counting loop whose integers are shown small before it runs has no overflow checks. In instructions `words` went from 291 M to 254 M at 300 000 words (C 185 M) and `format` from 405 M to 375 M at 300 000 lines (C 352 M); the times moved less than that, within the spread of the runs.

Looked at and left: `spectral-norm` is not behind C. Both inner loops are scalar and wait on the divider (one division per element), so removing the overflow checks from Dovy's loop took a third of its instructions and none of its time. What `words` still pays against the C program, which copies two bytes with a fixed `memcpy` and keeps its words in one array: about 45 instructions for each `append`, two passes and an allocation for each `upper()`, and a hash and a comparison through the runtime for each map update.

Geometric means over sixteen programs: C 1.25x, Rust 1.36x, Go 1.80x.

## 2026-12-11, words and format again after quiet self-returning methods

`words` and `format` alone run again in every language, twice because the host was busy (spreads of 20% to 60%), and the second run merged into `2026-12-11-languages-linux-x64.json`. `format`: Dovy 0.063 s, C 0.073 s (1.17x, was 0.90x; 1.15x in the first run), Rust 1.43x, Go 2.12x. Timed by hand at 300 000 lines, best of nine and taking turns, Dovy and C are level (0.024 s and 0.024 to 0.027 s), so read the 1.17x as level or a little ahead. `words`: Dovy 0.059 s, C 0.047 s (0.80x, as before; 0.77x in the first run), Rust 1.19x, Go 1.26x.

What changed (10.4): a method that returns `self`, called as a statement, runs a version of itself that counts no reference for the result, which was a third of each `append`; short strings are compared by their two ends without a library call. `words` is at 230 M instructions for 300 000 words (291 M this morning, C 185 M).

Geometric means over sixteen programs: C 1.27x, Rust 1.38x, Go 1.83x.

## 2026-12-11, a regular expression benchmark

`regex` is new: a text of 200 000 pieces (addresses, dates, phone numbers, plain words; 5.4 MB), then every match of `[a-z0-9]+@[a-z0-9]+\.[a-z.]+`, of `([0-9]{4})-([0-9]{2})-([0-9]{2})` with its groups, and of `(lorem|dolor|amet) ([0-9]+)`. It ran alone in every language and was merged into `2026-12-11-languages-linux-x64.json`: Dovy 0.113 s, C 0.239 s (2.12x), Go 0.901 s (7.99x), Java 0.394 s (3.49x), JavaScript 0.189 s (1.68x), PHP 0.087 s (0.77x), Python 0.373 s (3.31x). C uses the POSIX expressions of its library (`regcomp`, with `REG_STARTEND`); there is no Rust program, since Rust's standard library has no regular expressions. Dovy keeps every match with its groups in a list (35 MiB at the peak, C 7.5 MiB, which keeps none). The gate against C, at 1 000 000 pieces: 0.46x.

What made it (17.4): a probe of the same kind had Dovy at 1.69 s where Python took 0.33 s and Go 0.49 s, because the matcher tried every place of the text with a list of group marks per thread. A search now reads the text once through an automaton over bytes that is built as the text asks (one state per set of places in the pattern, assertions read as holding), which says where a match may be and where nothing is under way; a short stretch between two such places is decided by steps with a table of tried places, a long one by the thread matcher, whose marks are in one flat list. 150 000 random patterns over random texts gave the same matches as the matcher before. PHP stays ahead: PCRE compiles a pattern to machine code. `hashmap` was run again twice in the same hour and stayed at 0.91x and 0.92x of C, so its number was left as it was.

Also since the last entry: reading and writing JSON (a probe, not a published program) went from 0.49 s to 0.34 s for 15.5 MB, by returning a string without escapes as one piece of the text.

Geometric means over seventeen programs: C 1.30x, Rust 1.38x (sixteen programs), Go 1.99x.

## 2026-12-12, nine languages, whole programs and build times

`2026-12-12-languages-linux-x64.json`, on the shared cloud machine with the toolchains installed there. New in this run: C# (.NET 10) as a ninth language in every program; a suite `apps` of three whole small programs (an interpreter, a ray tracer, a log report) with a mean of its own; the benchmark `append` (a text grown piece by piece, after `s += x` on a local string became linear: 200,000 appends from 32 s to 15 ms); and the time each program takes to build. Means against Dovy over the 21 programs: C 1.18x, Rust 1.24x, Go 1.87x, C# 2.37x, Java 2.79x, JavaScript 3.69x, PHP 12.7x, Python 29x. Over the 18 kernels: C 1.22x, Rust 1.30x. Over the three whole programs: C 0.97x, Rust 0.99x, Go 1.36x, Java 2.37x, C# 2.56x; Dovy wins the interpreter and the ray tracer and loses the log report (C 0.80x, Rust 0.84x), where each line is split into strings. Builds: Dovy takes about 0.25 s for a small program, C 0.24x of that, Go 0.39x, Rust 0.66x, Java 1.29x, C# 4.1x; a program with a regular expression or the log report takes 2 s in Dovy, which is the next thing to work on. Gates: append 1.07x, interpreter 0.88x, raytracer 0.84x, logs 1.44x (suite `apps` 1.02x).

## 2026-12-12 (afternoon), faster release builds, unchecked counts, three new programs

`2026-12-12-pm-languages-linux-x64.json` (and `.md`), a full run of every program in all nine languages on the shared cloud machine (.NET 10.0.116 installed there for C#), and `2026-12-12-gate-linux-x64.json`, the gates against C.

New programs: `knucleotide` (general: a DNA sequence's k-mers for seven lengths, counted in a map by their two-bit codes), `fft` (numeric: an iterative radix-2 transform of complex points held as two lists of `f64`, forward and back five times, with roots of unity from square roots only so that every language computes the same table) and `montecarlo` (numeric: points from a Lehmer generator inside a quarter circle and under a parabola). Each prints the same results in all nine languages, the floats bit for bit.

What changed in the compiler:

- Release builds of more than 1,500 MIR statements are split into parts compiled at once, one per core, and each part gets `available_externally` copies of the other parts' small functions, so it inlines what a whole build does (21.8). Without the copies the regex program ran at 1.8 times its time; with them every benchmark runs as before, within noise, with the same output. Builds: regex from 2.02 s to 0.66 s, logs from 2.03 s to 0.87 s, sort from 0.77 s to 0.41 s, the interpreter from 0.86 s to 0.43 s, words from 0.64 s to 0.47 s. Build time against Dovy's over the suite: C 0.28x, Go 0.45x, Rust 0.71x, Java 1.49x, C# 4.66x (this morning: 0.24x, 0.39x, 0.66x, 1.29x, 4.12x).
- A part above 8 MB of IR is compiled from IR straight to an object. clang 18's assembler took 60 s to read one 25 MB part of a cluster test, almost all of it on the DWARF range lists (`.debug_rnglists`, then `.debug_ranges` with DWARF 4, alike), which clang writes as an object in 11 s. The trace table goes in as module-level assembly to the same IR, compiled a second time. That cluster test's release code generation went from 565 s (whole) to 169 s (split) to 63 s (split, direct).
- A count that starts at a literal and grows by one at most once a turn of a `for` loop over a range or a list is not checked (27.4): it cannot pass `Int.max`, and its check kept a branch that C turns into a conditional add. `montecarlo` went from 1.42x of C's time to 0.97x; `run/bounded_counters.dovy` checks that the counts that could overflow still fail.

Means against Dovy over the 24 programs: C 1.18x, Rust 1.23x, Go 1.78x, C# 2.24x, Java 2.72x, JavaScript 3.49x, PHP 11.4x, Python 27.7x. Over the 21 kernels: C 1.21x, Rust 1.27x. Over the three whole programs: C 1.00x, Rust 1.02x, Go 1.50x. New programs: `knucleotide` C 1.03x, Rust 1.15x, C# 1.64x, Go 2.43x; `montecarlo` C 1.00x, Rust 1.00x, Go 0.98x; `fft` C 0.83x, Rust 0.86x, C# 0.94x, Go 1.04x: Dovy's butterfly keeps index and overflow checks the range analysis does not prove (`a = start + k`, `b = a + half`, `k * step`).

Gates: general 0.80x, apps 0.99x, numeric 0.99x (fft 0.95x, montecarlo 1.00x), SIMD 1.01x, autovec 1.10x (the checked `Int` sum, 1.20x, as before). The two SIMD dot products missed in the full run (1.33x and 1.06x) and met when run alone twice (0.69x and 1.01x, 0.82x and 1.06x); no change of this run touches their code, and the machine's spread on them reaches 80%. The regression check against yesterday's run flags `dot` (+16%) for the same reason: alone it gave 1.04x and 1.28x of C.

## 2026-12-13, a C sort written out instead of `qsort`

`2026-12-13-languages-linux-x64.json` (and `.md`): the run of 12 December afternoon with `sort` measured again in all nine languages; the other programs keep their figures.

An independent review of the benchmarks found that three programs carried C's mean: `sort` (the C reference called `qsort`, which calls a function through a pointer for every comparison), `channels` (threads with a mutex and a condition variable against fibers) and `regex` (POSIX expressions, a backtracking matcher). The C `sort` reference now sorts with stable merge sorts written for each record type, what a C programmer who cared for the time would write, and prints the same results. C went from 4.16x of Dovy's time to 2.60x. Dovy stays ahead because its standard sort is a radix sort when the key is an `Int`; that is a library's choice, not the compiler's. `channels` and `regex` keep their references, which are what C's own libraries offer, and `bench/README.md` now says what each of the three measures.

Means against Dovy: C 1.16x (was 1.18x), Rust 1.23x; over the kernels C 1.19x; over the three whole programs C 1.00x. The report now gives a second mean, without `sort`, `channels` and `regex` (marked `library` in the manifest, with what each compares): C 0.99x, Rust 1.14x, Go 1.58x, C# 1.99x, Java 2.43x.

Also since the last entry, in the compiler (no published figure changes: every published program starts no fiber or polls nowhere hot):

- A counted loop polls for preemption once every 1,024 turns in a program that starts fibers (11, 27.4). A saxpy loop beside one `async` ran at 2.2 times its time alone and was not vectorized; it now runs at the same time.
- A `while` loop that counts (`while j < n { ...; j += 1 }`) has its indices proven in range like a `for` loop over a range (27.4). A matrix product written with `while` took 119 ms against 37 ms with `for`; both take 40 ms.

## 2026-12-13, the kernel written the other ways (suite `forms`)

The same review measured the matrix product written as `while` loops, with an index helper and behind a value type at 2.5 to 5.4 times the plain loop, and a loop beside one `async` at 2.2 times. All four are fixed in the compiler (27.4: counted `while` loops, indices through helpers and value fields, preemption checks once every 1,024 turns), and each form is now a gate of its own in `bench/forms`, against the C reference of `matmul`, so that it cannot come back unseen. `dovy bench-gate --filter matmul`, size 800, on the shared cloud machine: plain 1.00x, `while` 0.98x, helper 0.95x, `Matrix` value 0.96x, with a fiber started 1.04x; suite mean 0.98x against a target of 1.10x.

Also: a `for` in a function generic over `Iterable`, made for a list, is the list's own loop (summing a million `Int` 200 times: 306 ms to 94 ms, the time of the function written for `List<Int>`).

## 2026-12-14, build times of the Dovy-written compiler

`2026-12-14-build-times-linux-x64.md`: the compiler written in Dovy (`dovyc`, built by itself) builds itself in 7.4 s against 9 s for the Rust compiler from cold (3.3 s with the Rust compiler's build cache), and the 31 benchmark programs in 3.45 s against 4.16 s in dev builds and 10.6 s against 10.7 s in release builds.

2026-12-15: `dovyc` builds the compiler in 5.0 to 5.2 s (was 7.4 s): import lookups go through a per-file index instead of scanning every import of the unit, and `ByteBuffer`/`Bytes` copy byte runs with `memcpy` instead of one byte at a time. The 31 benchmark programs: 3.7 s dev against 4.4 s for `dovy` on the same (noisier) run.
## 2026-12-14, Levenshtein, and Zig as a column

A new program, `general/levenshtein` (from the survey of newer languages, `docs/research/language-survey.md`): 600 pseudo-random words of 8 to 64 letters over four letters, the distance of all 179,700 pairs by the two-row Wagner-Fischer algorithm, with the rules of the Levenshtein benchmark of github.com/bddicken/languages. Zig is now a column of `compare.py` (`main.zig`, zig 0.17.1, `-O ReleaseFast -mcpu=baseline -lc`); this program is the first with a Zig version. Run alone, three timed runs (`2026-12-14-levenshtein-linux-x64.json`): C 0.252 s, Rust 0.477 s, Go 0.629 s, **Dovy 0.634 s (2.5x C)**, Java 0.804 s, Zig 0.944 s, JavaScript 2.1 s, PHP 11.5 s, Python 21.3 s; C# not run (no `dotnet` on the machine).

Why Dovy is behind C here. C keeps `curr[j - 1]`, the value it stored one turn earlier, in a register; Dovy's release build loads it back from memory, so every turn of the inner loop waits on a store-to-load forward on its critical path. Around it, each turn reloads the list's buffer pointer, checks `prev[j]` and `curr[j - 1]` against the count, and checks two additions for overflow. Rust pays the bounds checks too (1.9x C). Zig's ReleaseFast loop has no checks but LLVM unrolled it with branches in place of `cmov`, which the random letters mispredict. Written with the left cell in a local (`left = min(min(prev[j] + 1, left + 1), prev[j - 1] + cost)`), as `String.editDistance` does, Dovy's loop loses the memory round trip. The compiler work is a row of the roadmap (Ideas adopted from other languages): forward the stored element across loop turns, hoist the buffer of a list that the loop does not resize, and prove `j - 1` and `j` in range from `for j in 1..m` and a count of `m + 1`.

## 2026-12-14, eleven languages, latest toolchains, five new whole programs

`2026-12-14-languages-linux-x64.json`, on a shared 4-core cloud machine, median of five runs after a warm-up, every toolchain at its latest release: clang 23.1.7, rustc 1.100.1, Go 1.27.5, Zig 0.17.1, Mk 0.13.0 on LLVM 21.1.8, OpenJDK 27.0.1.1, .NET 11.0.100, Node.js 26.15.0, PHP 8.6.0, CPython 3.15.3. The whole run took 56 minutes. Mk joins as a column, with a program for every cross-language benchmark, and five whole programs that use many parts of a language at once join the apps suite, each written in all eleven languages: `json` (a hand-written writer and recursive-descent parser over 100,000 records), `graph` (Dijkstra from four sources over 300,000 nodes with each language's priority queue), `tasks` (500,000 lightweight tasks sending on a bounded channel), `mapreduce` (four OS threads, a hash map each, merged and sorted) and `inventory` (an order book over string-keyed maps, lists in a map, a set, removals and sorting). PHP 8.6 has a built-in `clamp()`, so the ray tracer's PHP helper was renamed.

Kernels: Dovy level with Mk (1.00x) and ahead of Zig 1.10x, C 1.18x, Rust 1.19x, Go 1.77x. Whole programs: behind C 0.47x, Zig 0.49x, Mk 0.57x, Rust 0.60x, Go 0.70x; ahead of C# 1.08x, Java 1.16x, JavaScript 1.39x. All thirty: Mk 0.86x, Zig 0.89x, C 0.93x, Rust 0.98x, Go 1.38x, C# 1.76x, Java 1.89x, JavaScript 2.96x, PHP 8.47x, Python 17.78x. The new programs show where Dovy is slow. `tasks`: 20.7 s against Go's 0.37 s and Java's 2.1 s, about 40 µs per `async` task, and the cost per task grows with their number (1.5 s for 50,000, 2.75 s for 100,000, 6.7 s for 200,000): spawning and finishing a task is the first thing to profile. `graph` (C 0.48x) and `inventory` (C 0.51x, Zig 0.38x): string-keyed maps, a priority queue of values and lists kept in maps (here behind a class, since a list inside a map cannot be changed in place) cost more under copy on write and reference counts than plain arrays. Level or close: `mapreduce` 0.98x of C, ray tracer, interpreter 0.95x, `json` 0.85x.

## 2026-12-15: the gates on programs built by the Dovy-written compiler

`dovy bench-gate` was run twice on a shared 4-core Linux x86-64 machine, over the 37 programs of the manifest: once with the Rust-written compiler and once with `--compiler dovyc`, the Dovy-written compiler built by itself ([table](2026-12-15-gate-dovyc-linux-x64.md), raw times in `2026-12-15-gate-linux-x64.json` and `2026-12-15-gate-dovyc-linux-x64.json`). A program runs as fast built by either: the geometric mean of the ratio of the two times is 0.96, inside the noise of the machine, and the verdicts are the same but for `simd-dot` at the edge of its target. Both runs miss the apps suite (2.1x against a target of 1.1x) because of four of the programs added on 14 December: `tasks` at about 70 times C, `graph` and `inventory` at about 2 times, and `levenshtein` at 1.9 times in the general suite.

## 2026-12-15: `tasks`, the queue of a lock

The first cost found in `tasks` (a million `async` tasks sending on one bounded channel) was the queue of the fibers waiting for the channel's lock: a fiber joined it by walking it to its end, under the scheduler's lock, so a queue of a hundred thousand fibers made every join a hundred thousand steps. With 200,000 tasks, one carrier thread took 1.4 s and four took 1.5 s or 8 to 13 s, depending on whether the queue grew; in the slow runs the scheduler's lock was held three quarters of the time. The first fiber of the queue now keeps the last one (`queue_last` in the runtime's fibers), and joining takes the same time whatever the queue's length. On the shared 4-core machine, a million tasks: 35 to 50 s before, about 15 s after on every run; the gate reads 27.9 times C (16.6 s against 0.59 s), from 62. Still far from the target of 1.5: a task takes the scheduler's lock about twenty times and switches fibers five times, and a parked fiber keeps 4.4 KB.
## 2026-12-14, the compiled languages with Zig (older toolchains; the eleven-language run above supersedes it)

Every program now has a Zig version but `regex` (Zig's standard library has no regular expressions). `compare.py --languages Rust,Go,Zig` ran Dovy, C, Rust, Go and Zig on every program, five timed runs each (`2026-12-14-compiled-linux-x64.json`; the interpreted and JIT languages were left out, as their full run takes about four hours on this machine). Geometric mean of time relative to Dovy: C 1.08x, Zig 1.09x, Rust 1.20x, Go 1.57x; without `sort` and `channels`: C 0.96x, Zig 0.96x, Rust 1.11x, Go 1.49x. Zig is ahead of Dovy where it formats into a buffer with no intermediate string: `format` 0.31x and `append` 0.42x of Dovy's time (`std.fmt.bufPrint`, `ArrayList.print`), `logs` 0.72x, `words` 0.79x, and on n-body (0.75x); Dovy is ahead on `binary-trees`, `sort`, `channels`, `matmul`, `stencil` and `quantized-dot`. The lesson for Dovy, a row of the roadmap: interpolation and `StringBuilder.append("$x...")` should format straight into the builder's buffer instead of building a `String` first.


## 2026-12-15: `tasks`, stacks and turns

Three more costs of `tasks`, found with the runtime's counters (`DOVY_RUNTIME_STATS=1`) and `strace -c`. Every task took a stack when it was made and kept it until it was awaited, so a million tasks touched a million stacks: five of the eight seconds of a run on one carrier were the system's, in page faults and in giving the memory back. The receiver, woken by the first item, queued behind every task not yet started; they filled the channel and parked, each on a stack of its own. And on several carriers a sender that found the channel's lock held, for the few instructions of another `send`, parked for it. A fiber now takes its stack when it first runs and gives it back as it ends; a fiber woken by another runs first, within the waker's time slice; a fiber looks again at a held lock a hundred times before it queues; and finished stacks are kept for a second before their memory goes back. A million tasks on the shared 4-core machine: 1.05 s on one carrier (8.3 s before), 1.5 to 2 s on two, 2.3 s on four in most runs and up to 8 s in some (15 s before). The gate, which runs on four carriers, reads 14 times C (8.4 s against 0.60 s), from 27.9. More carriers are still slower than one: in the slow runs the three carriers that send get ahead of the one that receives, the senders park on the full channel, and every park and wake takes the scheduler's single lock several times, which four carriers then fight over.

The same day, four takes of that lock went from each task: the one every switch made to say that the fiber it left is off its stack, the two of an `await` on a task already finished, the one at a fiber's end for failures of tasks it never had, and one of the two when it is joined. Four carriers: 1.6 to 1.8 s in the good runs (2.3 s), no change in the slow ones.

In the slow runs, fibers woken from the queue of the channel's lock found it taken again by a fiber that had just come, went to the back of the queue and parked a second time, 1.9 million times for a million tasks. A woken fiber now looks again a moment, as a fiber that comes does, before it queues again: over sixteen runs on four carriers the median is 2.0 s, thirteen are under 2.3 s and the slowest takes 7 s; the gate reads 6.3 times C (3.6 s against 0.57 s). What is left is the scheduler's single lock: in a slow run the receiver parks after nearly every item, and each park and wake holds that lock half a microsecond while four carriers ask for it.

## 2026-12-15: `levenshtein`, the swap of the rows

`levenshtein` missed its gate at 1.85 times C. A tenth of its instructions were reference counts: the swap of the two rows, `let swap = prev; prev = curr; curr = swap`, retained both lists and released both, once a row, because the rule that turns a last use into a move gave up on variables whose address is taken, and a list changed in place is one. A retain and the release of the same value now cancel when only moves between locals stand between them (`run/swap_moves`). 0.43 s to 0.34 s against C's 0.23 s: 1.48 times, inside the target of 1.5. What is left is in the inner loop, 22 instructions a cell against C's 13: the three overflow checks of the additions on values read from the lists, and the test that the inclusive range's counter is not the largest `Int`.

## 2026-12-15: `graph`, the priority queue

`graph` (Dijkstra from four sources over a million nodes) missed its gate at 2.3 times C. Nine tenths of its 36.6 billion instructions were `PriorityQueue`: a quarter of them reference counts, because each comparison copied the queue's order function before calling it, and each level of a sift swapped two elements with three writes. The queue now reads its order once per `push` and `pop`, has a loop of its own for the elements' own order, and moves the element through a hole, written once where it stops; the comparisons and the result are the same (`run/priority_order` checks it against sorting). 10.9 billion instructions, 4.4 s to 2.9 s here; the gate reads 1.27 times C (3.01 s against 2.36 s), inside the target of 1.5. What is left: a comparison under a given order is a call through a function value, 33 instructions a level against C's 12; the time is by now mostly cache misses, the same in both.

## 2026-12-15: `inventory`, one lookup for a write to a map or a set

`inventory` (three million orders over maps keyed by text and by number, a set of pairs and a list per customer) misses its gate at 1.68 times C. `Set.add` looked its element up and then called `map[element] = true`, which looked it up again before a third walk to the free slot; `Map.set` did the last two. Both now go through one search (`Map.put`): the empty slot it ends at takes the new entry, or the first slot of a removed entry met on the way. The program goes from 4.28 to 3.92 billion instructions (C: 3.21) and, in the quietest runs here, from about 1.8 s to 1.64 s (C: 1.05 s; the machine was busy and single runs spread from 1.4 to 2.5 s); the gate, on the larger size, did not move beyond its noise and still misses.

What is left is not instructions. With an 8 MiB last cache the simulator counts 18.6 million misses against C's 11.4 million. A sale reads, each from the one before, the index of the customers' map, its entry, the `Buyer` object, the head of its list and the element's place: five lines of memory against two in the C program, which keeps a growable array per customer in a plain array indexed by the customer's number. Huge pages for blocks of 4 MiB and more and for the chunks of small blocks were tried and removed: no difference over twenty-four runs taken in turn.

## 2026-12-15: `tasks`, the queues leave the scheduler's lock

After the four changes above `tasks` took 1.05 s on one carrier and, on four, 1.4 to 2 s in most runs and 4 to 7 s in the others. The statistics of a slow run showed 8 million takes of the scheduler's lock for a million tasks, 4 million of them from two places: a method of the channel that returns while fibers wait on it, and a fiber that waits on a condition. In a fast run the channel is never full; in a slow one it stays full, every sender parks (with a stack each, 200,000 to 370,000 at once) and each item wakes one, all through the one lock.

The queues of an object's lock now change under a lock picked by the object's address, and a carrier's ready queue under a lock of its own; a carrier of the pool takes the scheduler's lock only to look for work, to sleep or to wake a sleeping carrier. A slow run takes the scheduler's lock 3 million times (start, end and join of each task), held 0.7 s in all against 4.3 s. Over fourteen runs of each build taken in turn on four carriers, with the machine busy: median 1.62 s against 1.96 s, slow runs 3 of 14 (about 5.1 s) against 6 of 14 (4.1 to 7.4 s). One carrier is unchanged (1.1 s).

The slow runs are not gone. They are no longer waiting for the scheduler's lock (0.2 s of waits in a run of 5 s); samples of the threads show them giving stacks to tasks that park at once on the full channel or behind its lock, and waking parked senders one by one, twice for each item when the sender woken by another sender's return finds the channel full again. Four rules were tried against them and removed, none with a difference over twelve runs of each taken in turn: a fiber that holds an object lock keeps its turn when its slice ends; a fiber that has woken 32 others to the front of its carrier's queue lets them run (worse: 2.2 to 5 s in every run); the fiber that wakes another waits for it to be off its carrier and then moves it to its own; a fiber woken when a method returns stays on its own carrier. Spinning longer for an object's lock before queueing is much worse (1,000 turns: 6 to 7 s; 10,000: 25 to 33 s): the holder is running on another carrier whose thread the system has taken off its processor.

## 2026-12-15: the gates at the end of the day

`dovy bench-gate` was run again over the 37 programs on main 259b1255, on the same shared machine ([table](2026-12-15-pm-gate-linux-x64.md)). `levenshtein` meets its target (1.47x), `tasks` is at 3.06x where the morning's run had about 65x, `inventory` at 1.68x, and `graph` at 1.64x in the run and 1.38x measured alone after it, the difference being the C reference's time. The apps suite is at 1.35x against 1.1x (2.1x in the morning); the other five suites meet their targets.

## 2026-12-15: `tasks`, a task starts and ends without the scheduler's lock

After the queues, a million tasks still took the scheduler's lock 3 million times: once to start each task, once as it ended, once when it was joined. A task now joins its creator's list of tasks and the list of live fibers under a short lock of each, enters its carrier's queue under the queue's lock, and at its end meets the fiber that awaits it under a lock picked by its address; the fiber that ends switches straight to its carrier's next ready fiber. The statistics of a run show about 3,000 takes of the scheduler's lock, held 44 ms in all.

The times move less than the count: 14 interleaved runs on four carriers of the shared machine gave a median of 1.70 s against 1.80 s, with the slow runs between 2.4 and 5.3 s against 2.5 and 6.4 s, and the gate reads 2.88 times C (1.65 s against 0.57 s), as before. The scheduler's lock is no longer where the time goes. What is left is the single receiver against three carriers of senders: counters put in the runtime for the measurement show, in a slow run, 700,000 senders parking on the full channel and 1.2 million wakes of a sender that finds the channel full again, since a task that has just started takes the place the receiver freed before the woken sender runs. Two changes were measured against that and not kept: a few stacks kept on each carrier for the tasks that start there (tasks start faster, the channel fills sooner, every run becomes a slow one), and queueing the woken sender first on its own carrier (far fewer stacks in use, the same parks and the same times). Test `run/await_end`.

## 2026-12-15: `tasks`, the waiting senders are woken a few at a time

The slow runs of `tasks` (3 to 5 s, a third of the runs) are gone. A program that stamps the time every 50,000 receives showed two steady states and no stall: a fast run receives 50,000 items in about 55 ms from start to end, a slow one in 200 to 280 ms. In the slow state the channel is full; each `receive` that returned woke one more parked sender, onto the receiver's carrier, and thousands of them then ran there one after the other, each finding the channel full again (a task that had just started on another carrier had taken the place) and parking again, while the receiver waited behind them: 3.3 million switches for a million items.

Of the fibers waiting on one condition of an object, no more than there are carriers are now on their way to check it; the others stay where they are until one of those has looked. 14 interleaved runs on four carriers: 1.19 to 2.05 s, median 1.51 s, against 1.13 to 5.44 s with 4 runs over 3 s; on three carriers 1.1 to 1.9 s against 1.2 to 6.8 s. The gate reads 2.68 times C (1.38 s against 0.51 s). For scale, the Go program of the same benchmark takes 0.9 to 1.3 s for the million tasks on this machine: the C reference starts no task, it shares the numbers among four threads.

The change is not particular to `tasks`. One fiber sending a million numbers to 64 fibers that receive them from a channel of 64 took 3.5 to 4.3 s and takes 0.9 to 1.3 s. With eight receivers and a long job for each item the time is the same as before (0.32 s); a limit of one fiber at a time made that case a third slower and was not kept. Tests `run/condition_turns`, and the existing `run/many_waiters` and `run/wait_cancel`.

A refinement the same day: after a fiber woken from a ring finds its condition false, the ring wakes one fiber at a time until one finds it true. One sender and 64 receivers over a million items take 0.27 to 1.0 s (median about 0.45 s) against 0.9 to 1.3 s; `tasks` and the case with long jobs are unchanged.

## 2026-12-15, comparison across eleven languages, afternoon

`2026-12-15-languages-linux-x64.json`, on a shared 4-core cloud machine with every toolchain at its latest release, installed by `bench/toolchains/setup.sh` (Mk moved to 0.13.2), at commit 87f1e5b. Over all programs Dovy is ahead of Zig (1.04x), C (1.09x) and Rust (1.15x) and level with Mk (1.00x); on the 14 December run all four were ahead of it. Most of the change is `tasks` (20.7 s to 1.04 s, the scheduler's work of 15 December), with `graph` (1.02 s to 0.63 s) and `inventory` (2.22 s to 1.40 s). Also in this run: a loop over `text.split(sep)` goes over the pieces without building their list, and `sb.append(s.slice(a, b))` copies the bytes without a string between (`logs` 0.29 s to 0.26 s). The search for one byte from a position in the last eight bytes of a text could return a false match (an `indexOf` or a split loop then saw a wrong piece), found by the split loop and fixed (`run/find_from_tail`). Left on the whole programs: `format` (Zig 0.30x), `json` (Mk 0.56x), `graph` (Mk 0.58x) and `inventory` (C 0.57x).

## 2026-12-15, comparison across eleven languages, evening

`2026-12-15-languages-linux-x64.json` again, replacing the afternoon run, same machine and toolchains, after short strings became inline (a `String` of at most 7 bytes held in its first word, with no block and no count, 2.3) and the priority queue's sift-down took Floyd's path. Over all programs Dovy is ahead of every language: Mk 1.01x, Zig 1.06x, C 1.07x, Rust 1.17x. `words` 0.051 s to 0.042 s, `json` 0.326 s to 0.307 s, `graph` 0.632 s to 0.588 s, `tasks` 1.04 s to 0.74 s. The afternoon run had no build times (they are a separate pass, `--builds`, which was not run, and dovy.cc's Build time view was empty): this run has them, and `compare.py --json` now times the builds itself after the timed runs.

## 2026-12-31, twelve languages, each at its best

`2026-12-31-languages-linux-x64.json`, Dovy 0.5.7 (93d5296e5), on a shared 4-core cloud machine with every toolchain at its latest release. New since 15 December: Blood; a program written for speed in every language where it helps; one processor for everything compiled ahead of time (x86-64-v3); runs that take turns; and five whole programs (`parcels`, Richards, DeltaBlue, Havlak and CD).

Over all 38 programs C takes 0.95 of Dovy's time, Rust 1.00, Zig 1.01, Mk 1.07, Blood 1.20, Go 1.36. On the whole programs C takes 0.79, Rust 0.89 and Zig 0.88. On 0.5.6 the same Dovy programs take 1.25 times as long ([every program](2026-12-31-dovy-0.5.6-vs-0.5.7-linux-x64.md)).

- **How it was measured.** One run of all programs on d282e4d27. One commit came after it, a repair of `raytracer`. It changes the machine code of `raytracer` and `parcels` only, so these two were measured again in all languages. `mapreduce` was too, in 31 rounds instead of 9: its times jump between two values in every language, and 9 rounds didn't settle them.
- **What made 0.5.7 faster:** references counted in place, linked structures that no longer wake the cycle collector again and again, fields of values written in place, slices read without a copy, and small blocks freed faster.
- **What holds Dovy back:** the test whether a list is shared (`richards`), counted references (`parcels`, `havlak`), and maps that hold lists (`inventory`).

The [web service](2026-12-31-web-linux-x64.md) over PostgreSQL was measured on d282e4d27: on one core Dovy answers 186,000 plain JSON requests a second, sixth of the twelve, and is first on 20 queries a request.

## 2027-01-01, 0.5.8

The twelve languages again (`2027-01-01-languages-linux-x64.json`), on commit `2c691d099`: the code of 0.5.8 before its version number was written (that compiler named itself 0.5.7, and the report was given the release's number once the release was seen to give the same code for all 42 programs), which has the speed work after 0.5.7 (lists one place alone holds, objects dropped in place, cheaper tasks and a new channel, loops proven in range once, texts of up to seven bytes as one number, every empty list with a block). Nine rounds in turn, 31 for `mapreduce`, in one piece on the shared cloud machine. Time relative to Dovy over the 38 programs: C 1.07, Rust 1.14, Zig 1.16, Mk 1.21, Blood 1.34, Go 1.51; without `regex`, `sort` and `channels` C 0.99, Zig 1.07, Rust 1.08. Kernels: C 1.13. Whole programs: C 0.97, Rust 1.10, Zig 1.09; on 31 December they were 0.79, 0.89 and 0.88. Still behind C: `parcels` 0.69, `richards` 0.74, `binary-trees` 0.74, `inventory` 0.81. Nine programs that looked slower than 0.5.7 across two machines were timed with both versions in the same rounds (`2027-01-02-speed-full-against-0.5.7-linux-x64.md`): none is more than 3% slower, and the release builds are 1.1% smaller together.
