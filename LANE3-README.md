# Lane 3: values in lists

Branch `lane3-list-values`, on top of `perf-base` (5e66db811).

## In short

- `cd`, with its source unchanged, takes 3.5% less time (750 to 725 ms). C takes 527 ms and Rust 507: **the gap is still about 1.4 times**.
- Three ways of writing a field of a value in a list still copied the whole value. They no longer do, and take a quarter to a tenth of the time.
- On `perf-base`, the plain form `xs[i].f = v` already wrote only the field. Copies are not what holds `cd` back.

## What changed

1. **A field is written where it is, in more forms** (`lower/element.rs`, `lower/element.dovy`):
   - an element of a row: `rows[i][j].seen += 1`;
   - several fields of one element: `var c = cells[i]`, `c.place += c.speed * dt`, `c.seen = i`, `cells[i] = c`;
   - a value made on the spot, `cells[i].at = At(x, y)`, or given by a function that cannot reach the list.
2. **LLVM is told that the storage a `mut fun` or an `inout` parameter changes can be read during the whole call** (`param_text` in `dovy_codegen_llvm`, `paramText` in `compiler/src/codegen/function.dovy`). A loop then reads the lists of `self` once, before it starts. This is what makes `cd` faster: the search in its tree read three list addresses again at every step.

Both are in both compilers. No check was removed, `std` and the benchmark programs were not touched, and there is no new `unsafe`.

## Figures

Linux x86-64 virtual machine, 4 cores, Intel Xeon at 2.10 GHz, clang 18.1.3, rustc 1.100.1; programs built for x86-64-v3 with `perf-base` and with this branch, and run in turns after one run that is not counted. This is not the machine of the published figures (584 and 451 ms), so only the ratios compare. It is shared, and single runs of one program differ by up to 2 times.

| Program | Before (ms) | After (ms) | After / before | Runs |
|---|---|---|---|---|
| `cd` (20), median | 749.9 | 725.1 | 0.965 | 41 |
| `cd` (20), minimum | 697.1 | 675.2 | 0.969 | 41 |
| `cells[i].seen += 1` (already in place) | 28.7 | 28.5 | 0.99 | 9 |
| `rows[i][j].seen += 1` | 189.8 | 47.1 | 0.25 | 9 |
| three fields of one element | 262.3 | 45.4 | 0.17 | 9 |
| `cells[i].at = At(x, y)` | 268.2 | 28.6 | 0.11 | 9 |

The last four are small programs written for this lane: 20 million writes to 1,000 values of 80 bytes that hold a text and a list. They are not in the repository.

`cd` in detail: the new build was faster in 34 of 41 rounds, and runs 9,711 million instructions instead of 9,947. Two earlier measurements of 21 runs gave 0.94 and 1.02; the 41 runs replace them. **The commit "LLVM knows that the storage…" says 6%: 3.5% is the right figure.** C (527) and Rust (507) were measured in the second of those, 21 runs.

## Other benchmark programs

All 69 programs of `bench/manifest.toml` and `bench/whole.toml` were built with both compilers. The machine code of 53 is byte for byte the same. The other 16 were timed, and their output is the same:

| Program | After / before, median | Runs |
|---|---|---|
| words | 0.99 | 25 |
| regex | 1.00 | 25 |
| interpreter | 0.99 | 25 |
| logs | 1.01 | 25 |
| set | 0.99 | 25 |
| havlak | 1.00 | 13 |
| graph | 1.00 | 13 |
| inventory, best form | 0.96 | 13 |
| inventory | 0.97 | 9 |
| map | 1.03 | 9 |
| hashmap, best form | 0.84 | 9 |
| knucleotide | 0.77 | 9 |
| knucleotide, best form | 0.95 | 9 |
| logs, best form | 0.95 | 9 |
| json_std | 0.88 | 9 |

The rows with 9 runs are too noisy to read as gains. A first round of 9 runs showed several programs more than 3% slower; those were measured again with more runs, and none is. `map`, at 1.029, was not repeated: it runs 0.1% fewer instructions than before. No program runs more than 0.5% more instructions (havlak's were not counted).

## Tests

| Test | Result |
|---|---|
| conformance, every program, dev, with the leak check | passes |
| conformance, every program, release, with the leak check | passes |
| `selfhost_lower`, `selfhost_mir`, `selfhost_llvm` (both compilers give the same code, and the Dovy one builds itself to a fixed point) | pass (4, 5 and 3 tests) |
| unit tests of `dovy_mir` (26, one of which proves the memory code of every conformance program) and `dovy_codegen_llvm` (13), `layouts` | pass |
| `robustness` of `dovy_mir` | two time limits exceeded, see below |

`tests/conformance/run/elements_changed_in_rows.dovy` is new. Its expected output was written by the compiler of `perf-base`. It covers lists and rows with other names, changes that fail halfway, the order of failures, and values that reach the list.

**`robustness`:** the default run of 3,000 mutated programs took 702 s with the machine fully loaded, over its limit of 600, and one input of `pathological_input_is_rejected_quickly` went over its 10 s in another loaded run. With the machine to itself, the second passes, in the same time as on `perf-base` (12 s each). For the first, 200 mutations take 40 s on `perf-base` and 41 on this branch, so 3,000 take about 600 s on this machine with or without this work. The full run was not repeated, and no input broke the compiler.

The two conformance runs, `selfhost_mir`, `selfhost_llvm` and the unit tests ran before the last change to the compiler, which only ends a search sooner. After it, `selfhost_lower` was run again, and the MIR of the conformance programs is being compared with that of the tested build (802 of 1106 done, all the same).

Not run: the mixed conformance suite, the other selfhost tests, macOS, Windows and Arm.

## What `cd` still loses, and why

Shares are from a profile of the new build (sampled processor clock).

- **A new tree for each motion, about 19% of the time** (growing lists, `NodeSoa.add`, freeing). The program makes a tree for each motion of each frame, and with `@Soa` a tree is six lists. C and Rust empty one tree and use it again. Written that way in Dovy, the program takes 8% less time (731 to 672 ms, 15 runs). The benchmark's source was left as it is. What it costs: those 8%. What it gives: a tree is an ordinary value, freed when its block ends.
- **Checks, kept on purpose.** Each read `nodes.x[at]` tests the index against that list's count. Each write also tests that nothing else holds the list, because lists are values and a copy must keep what it had. C tests neither; Rust tests the index, and its compiler rules out the second. Their cost here was not measured apart. What they give: an index out of range stops the program instead of reading other memory, and a change never shows through a copy.
- **The geometry (`draw`, 30%)** takes about 220 ms, against about 180 in C.

## Tried and not kept

**Keeping a branch in a search along links.** In `at = if before then nodes[at].left else nodes[at].right`, LLVM merges the two reads into one with a computed address when both fields are in one list. Each step then waits for the one before. A rule that keeps the branch took the `cd` program written with a plain `List<Node>` from 905 to 681 ms (7 runs). It was left out for two reasons:

- searches for random keys got slower at every size tried: 12% with 30 nodes, 15% with 1,000, 13% with 30,000, 11% with 1,000,000;
- it changes nothing in `cd` as it is written, which keeps each field in a list of its own (`@Soa`), where the branch stays by itself.

It is a choice for the owner: it favours keys that come in a pattern over keys that come at random.

## What is left

- `cd` is still about 1.4 times C and Rust. The largest part left is making and freeing small lists, which belongs to the team that has the freeing of objects.
- These still copy the element: a `mut fun` called on it (`t.hit(3)` between the read and the store), since the function may fail halfway; a value from a lambda; a value from a function that could reach the list, when the list is in an object, `self` or an `inout` parameter; and an element of a `Map`.
