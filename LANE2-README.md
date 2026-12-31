# Lane 2: text and data

Branch `lane2-text`, on `perf-base` (5e66db811). Every "before" figure is that base, built and timed on the same machine as the rest.

## Result

`format` and `append` are now level with C, the faster of C and Rust. `logs` is within about 5% of C. `json` is about a fifth slower than C and faster than Rust; the rest of its gap is work that Dovy does on purpose and the C program leaves out.

Median (minimum) in ms, 21 runs for `json` and `logs`, 31 for `format` and `append`, languages in turns, each at its best form and the size of `bench/compare.py`:

| Program | C | Rust | Dovy before | Dovy now | Now / before | Now / best of C and Rust |
|---|---|---|---|---|---|---|
| json | 164.6 (149.2) | 221.5 (204.2) | 212.7 (201.9) | 198.7 (187.5) | 0.93 | 1.21 (1.26) |
| logs | 122.5 (118.2) | 135.2 (131.1) | 142.2 (134.0) | 129.7 (122.5) | 0.91 | 1.06 (1.04) |
| format | 28.8 (28.2) | 53.8 (51.5) | 41.7 (39.4) | 27.7 (26.9) | 0.67 | 0.96 (0.95) |
| append | 27.6 (26.7) | 62.0 (60.0) | 62.3 (61.3) | 26.0 (24.4) | 0.42 | 0.94 (0.91) |

The same programs again half an hour later, 21 runs, while the host was busier. The medians rose by 5 to 45%; the minima give the same picture:

| Program | C | Rust | Dovy before | Dovy now | Now / best of C and Rust |
|---|---|---|---|---|---|
| json | 177.7 (159.7) | 261.1 (219.9) | 283.4 (216.1) | 247.6 (200.5) | 1.39 (1.26) |
| logs | 157.6 (125.0) | 173.7 (135.9) | 167.4 (136.8) | 149.9 (130.3) | 0.95 (1.04) |
| format | 33.7 (29.3) | 62.9 (53.9) | 57.9 (41.8) | 40.7 (28.1) | 1.21 (0.96) |
| append | 32.4 (27.5) | 74.0 (61.7) | 81.3 (62.4) | 33.5 (25.6) | 1.04 (0.93) |

The plain forms (`main.dovy`), 15 runs, and the instructions each runs (cachegrind):

| Program | Before | Now | Change | Instructions before | Now |
|---|---|---|---|---|---|
| json | 257.3 (247.0) | 241.4 (231.4) | -6% | 2,464 M | 2,327 M |
| logs | 235.7 (226.1) | 207.0 (201.3) | -12% | 2,570 M | 2,419 M |
| format | 75.1 (71.8) | 74.2 (72.5) | level | 1,121 M | 1,096 M |
| append | 72.1 (67.0) | 66.1 (63.2) | -8% | 854 M | 761 M |

Instructions of the best forms: json 1,945 M to 1,821 M (C 967 M), logs 1,434 M to 1,386 M (C 827 M), format 531 M to 347 M (C 182 M), append 561 M to 253 M (C 214 M).

**Machine.** A shared cloud machine: 4 virtual cores of an Intel Xeon at 2.10 GHz, 15 GB, Linux 6.18. clang 18.1.3 and rustc 1.100.1 with the flags of `bench/compare.py` (x86-64-v3). These are not the machine and compilers of the published report, so compare the figures here only with each other. The processor's counters are not available in it: instructions come from cachegrind.

## What changed

In both compilers, with equal output, and in the runtime. No benchmark source was touched and no check was removed.

From the first part of the lane:

- Texts are given to the runtime where they are, with no copy made for the call.
- An `Int` appended to a `StringBuilder` or `ByteBuffer` is written straight into its room.
- Two short texts are joined in registers; texts of up to 32 bytes are copied with no call.
- `build()` of a builder of 64 KiB or more gives its memory to the text.

From this part:

- **A result nothing reads counts nothing.** A method that returns `self` had a version without the count, used only where the call was a whole statement. It is now used also at the end of a `match` arm, an `if` branch, a block, a loop's body and a function without a result.
- **A builder named by a `let` or a parameter is used as it is** when `append("$a,$b")` is split into its parts. It was held a second time in a temporary, a retain and a release for each call.
- **`append(s.slice(a, b))`** takes the end as a number. It went through an optional in memory, and the call was not inlined.
- **Short literals stay in registers.** The first part stored a literal as one vector, so one chosen by a `match` was taken apart for every byte of `json`'s text. It is now a copy from the program's data, which LLVM splits where it can and which is one store where it cannot.
- **Texts held in their own word** are joined with one store each.
- **The rare cases of an appended number** (nine digits or more, a full buffer) are out of the way of the common one.

Problems found in the first part, and repaired:

- **Vectors were taken apart.** Any result of up to 64 bytes was copied word by word, `Simd` values too: `levenshtein` ran 78% longer, `spectral-norm` 25%, `simd-clamp` 13%. The earlier session found the same and pushed its fix first; that one is kept.
- **A name that did not exist.** Where `dovyc` names constants by their contents (its quick builds), a literal's address was written under another name. No test had caught it. It was found by reading, and no program was run that shows it.

## What is left of each gap

- **format, append:** nothing against C or Rust. Dovy still checks for overflow and tests that a buffer has one holder.
- **logs, about 5%:** no single cause; the profile is flat. The program copies the strings it keeps (each route's key and host), makes short strings for the hours and minutes, and checks each index and sum. C keeps pointers into the text.
- **json, about 20 to 25% against C:** C keeps views of the text and never frees its tree. Dovy copies each string it keeps, so that a value may outlive the text it came from, and frees everything. To see what that costs, `best.c` was changed, outside the repository, to copy its strings and free the parsed tree: **242 ms (216)** where Dovy takes 199 (188) and the C as published 165 (149). For the same work Dovy is ahead of C.
- **json, checks:** the loop over a string's bytes tests the index and the overflow of `i += 1`, two never-taken branches per byte. LLVM would drop the second if it knew that a text's length is never negative. Not done: it is worth one or two percent at most.
- **Plain forms:** they make a string for each piece and each split field, which the best forms avoid. `format`'s plain form did not gain.

## The other programs

All 69 Dovy programs of `bench/manifest.toml` and `bench/whole.toml` (best and plain forms) were timed, base against branch in turns, up to 9 runs, and the ones that looked slower again with 13 to 40 runs. Every output is equal to the base's.

- **Faster, beside the four:** `inventory`, 11 to 17% in each of three sweeps, both forms. Nothing here aimed at it. `map` and `set` were faster in some sweeps and level in others.
- **`levenshtein`, plain form: 11% slower, and only by where its loop landed.** Its inner loop has the same instructions as before. Built with other code in front of it, in six variants, base and branch both take 415 to 420 ms where the loop starts on a 64-byte line and 372 to 384 ms elsewhere; in one variant the base is the slow one. This breaks the 3% rule in the letter. The compiler does not control it today, and any change to a program may move it either way.
- **None of the others is more than 3% slower.** The first sweeps also flagged `matmul` (its variants), `fft`, `spawn`, `concurrent-map`, `richards`, `switch`, `simd-dot`, `hashmap` and `tls-handshake`. Repeated, their minima or medians were level, or their instruction counts were within 0.5%.

`parcels.rs` was not built here (it needs `tokio`); it is not one of this lane's programs.

## Tests

| Test | Result |
|---|---|
| Conformance, dev, all 1,108 programs, leak check on, on the final code | pass |
| Conformance, release, all 1,108 programs, leak check on | pass, before the last rebase (below) |
| Conformance, dev and release, text, builder, match and `Simd` programs, on the final code | pass |
| `selfhost_lower` (4) and `selfhost_llvm` (3), on the final code | pass |
| `selfhost_mir` (5) | pass, before the last rebase |
| `selfhost_unit` (29), on the final code | pass |
| `emitted`, `explain`, `costs`, `dot`, `spread`, `walk`, `print_lines`, `snapshots`, `differential`, `headers`, `lints`, `cache`, `facts`, `size`, `svd`, `fix`, `recorded_runs` | pass |
| `interp` (the reference interpreter over the suite) | **not finished**: stopped with the lane while on `sync_close_waits.dovy`. It runs the programs one by one and reports failures only at its end, so it gives no result. It had been on that program for about 18 minutes: slow or stuck, not known, and the base was not tried on it (the base is as slow on `outside_input.dovy`, over 9 minutes) |
| `crates/dovy_runtime_web` for `wasm32-unknown-unknown` | compiles |

**The last rebase.** The earlier session pushed five commits while the release suite ran. This part was rebased on them; what they add to the code is the vector fix above, literals stored two words at once for texts only, and `build()` split in two. The release suite and `selfhost_mir` were not run again in full after it.

**To do before a merge:** `dovy interpret` on `sync_close_waits.dovy`, base against branch; `interp` in full (about two hours), and the release conformance suite and `selfhost_mir` again on the final code.

Not run: the other suites of `dovy_cli` (servers, databases, GPU, mobile, other languages' bindings, web), other platforms, and CI.

New programs: `run/append_numbers_in_place`, `run/builder_large_texts` (first part) and `run/builder_result_dropped`. Chapter 27 of the specification describes the new behaviour.
