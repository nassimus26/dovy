# Lane 2: text and data

Base: `perf-base` at 5e66db811. All of it is general: no benchmark is recognised, no check was removed, and `std` has no new `unsafe`.

## Figures

Median of 21 runs in ms, old and new in turns after one run not counted. 4-core Intel Xeon at 2.30 GHz (shared cloud machine), Linux, 31 December 2026. `--release --cpu x86-64-v3`, the `best.*` forms at the sizes of `bench/compare.py`. clang 18.1.3 and rustc 1.100.1, so C and Rust are not the versions of the published report (clang 23, rustc 1.101).

| Program | Before | After | Change | C | Rust |
|---|---|---|---|---|---|
| append | 50.1 | 24.0 | -52% | 23.9 | 43.9 |
| format | 29.2 | 20.8 | -29% | 21.3 | 34.2 |
| logs | 103.1 | 92.7 | -10% | 88.1 | 99.7 |
| json | 163.8 | 153.7 | -6% | 128.6 | 198.0 |

`append` took 37 ms in the brief and 50 here before any change; the other three agree with the brief.

Peak memory (one run): logs 57 to 43 MiB, json 122 to 101 MiB. Other programs that gained: `json-std` -7.5%, plain `logs` -11%.

## What changed

1. **Two words written, then read at once.** The processor waits when 16 bytes are loaded just after they were stored as two halves. That was 47% of `ByteBuffer.addText`. A function that only gives its text to the runtime now reads it where the caller has it, and a literal, a `String` or an enum with a payload is stored whole (`codegen/lent`, `give`, `two_words`).
2. **Numbers appended in place.** `append("$n")` and `addText("$n")` write an `Int`'s digits in the buffer (`dovy_rt_append_int`). A buffer without room grows by no more than before.
3. **Short literals stay in registers** when appended, and `addText` tests its room once.
4. **Short texts** are joined without memory, and copies of up to 32 bytes need no call.
5. **Large texts are not copied.** `StringBuilder.build()` and `json.encode` hand over their memory from 64 KiB on, when nothing else holds it and it is at least half full. A builder used again afterwards copies the text back.

Changes to the compiler are in both compilers, with equal output.

## Tests

- Conformance, all 1,107 programs: pass in dev and in release. Run on 6f4bb0d39. After it only `std/json` and a test helper changed; the programs that use JSON were run again (see the last line of this list).
- Error diagnostics, cost reports, and the comparisons of the two compilers (lowering, MIR, verifier, LLVM IR, objects, programs built by dovyc): pass. clippy: no warning.
- New programs: `append_numbers_in_place`, `builder_large_texts`.
- The LLVM IR comparison failed once, while four suites ran together, and passed twice since, once alone. The message of that failure was lost, so its cause is not known.
- `selfhost_llvm` refused `config_renamed`, whose own warnings its helper took for the compiler's. The two new programs had moved it into the sample. The helper is corrected.
- The 57 programs that name JSON, in dev and release after the last change: pass.

## Other programs

All 69 programs of the manifests were compared, 9 runs each, on 8ce5675b0; those above 2% again with 21 or 31. Every output is the same. The last commit (`std/json`) was compared on six programs only.

- **`interpreter`: +2.9%, at the limit of 3%.** Four measurements of the final code gave +2.4%, +3.1%, +2.0% and +2.9%. The IR of its hot function is the same before and after; where LLVM puts it is not. Adding a line that prints at the end of the program moves the base itself by up to 9%. With such lines the new compiler was slower in each of four variants, by 1.6% to 13% (measured before the last change to `build()`), so luck is not a full explanation.
- The machine was noisy in the last sweep: programs whose machine code is identical moved by up to 8%. `hashmap` gave +14%, +9% and 0%; it is not settled.
- The sweep found regressions that were then repaired: `spectral-norm` +25%, `deltablue` +47%, `json-std` +4 to 7%.

## Gaps kept on purpose

- **json against C (25 ms).** C's strings are views of the text they were read from, and C never frees its trees. Dovy copies strings of 8 bytes or more and releases every tree. It gives: a short string does not keep a 10 MB document alive, the text may go away first, and memory comes back. The cost of each part was not measured alone; in the profile, releasing the trees is about 10% of the samples.
- **logs against C (5 ms).** Dovy makes each line's route key as a string; C writes it in an array of 96 bytes with no test of its length. Every read of a byte is checked.

## What is left

- `"${text.slice(a, b)}/:id"` still allocates the slice, then the joined text.
- Plain `format` and `append` (54 and 53 ms) did not gain: `split` and `+=` were not touched.
- Tried and dropped: positions of `slice` passed as plain numbers (within noise).
- Not measured: Arm, macOS, Windows; peak memory of the other programs. The WebAssembly runtime was compiled, not run. GitHub CI was not run: the one run a push started was cancelled, to spare its minutes.

## Branch

Pushed as `claude/lane2-text`. `lane2-text` refused the last push: another session added five commits to it after 8ce5675b0 (up to 1e33ee9bd). They are not in this branch and none of the results above covers them. The two merge without conflict.
