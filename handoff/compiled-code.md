# Compiled code: where the work stopped

Stopped on 31 December 2026, 11:50 UTC, at the owner's request. This page is enough to go on from; everything it names is on GitHub.

## Goal

Programs written in Dovy should run clearly faster than those of other languages, and at least level with C. This part of the work is the code the compiler produces: checks, loops, calls, counted references, the layout of values. Runtime, library, maps and texts belong to other lanes.

Rules from the owner:

- Every optimisation goes into **both** compilers (Rust in `crates/`, Dovy in `compiler/src/`), and both must write the same MIR and the same LLVM text.
- No safety check is removed to win. Where Dovy is slower because it covers more cases, that is fine: keep it, and write down what it costs and gives.
- Comparisons are honest: same algorithm, current compilers, each language in its best form.
- The work is for the version after 0.5.7. Do not push it to `main`. Commit messages carry `[skip ci]`.
- levenshtein, fft, stencil, json, logs, format, append, cd, BigInt, small Zstandard, YAML and XML had other lanes.

## Branch

`compilers-after-057`, commit `b0503dffa`, five commits on `5e66db811` (branch `perf-base`). They were also tried on `c1ca1edb8`, the last 0.5.7 head, which is two commits newer: no conflict.

| Commit | What it does | Gain |
|---|---|---|
| `2cd171c6d` | A list of numbers that only its field refers to is read and written without asking whether it is shared or has a block | Richards 1.21 to 0.88 s (C 0.62), DeltaBlue 7 to 11%, Havlak 9% |
| `c55597275` | The MIR verifier no longer refuses a list that a callee grows through `inout` (a false alarm) | none |
| `f60b9d302` | A release build compiles a short function's calls to itself in place, once | fib 0.166 to 0.126 s, ackermann 0.0207 to 0.0135, sum of a tree 0.119 to 0.102, building it 0.117 to 0.111 |
| `9a7ef309b` | The first commit for more lists: those in variables, those every caller gives to an `inout` parameter, those in generic values and in `std.collections`; also for `add`, `removeLast`, `clear`, and for elements that are values without references | stack and sieve 11%, `bench/collections/list` 6%, a heap of pairs 6%, graph 5%, BitSet 6%, inventory 2%; Deque and quicksort none |
| `b0503dffa` | Repair: an object that a list lets go of in a loop may run a `close()` that changes the list the loop is over | none |

**Take all five or none.** The first commit alone gives wrong results in two rare cases, repaired in the fourth (a value kept in a tuple is copied with the tuple) and the fifth.

Against C over 42 programs (processor time, geometric mean): 1.02, measured before the fourth commit. 0.5.7 measured the same way was about 1.10. Farthest behind then: tasks 3.1, parcels 1.9 to 2.0, append 1.56, format 1.39, Richards 1.3 to 1.4, Havlak 1.2 to 1.3, inventory 1.27, json 1.25, binary-trees 1.2 to 1.3. Ahead of C: raytracer 0.83, interpreter 0.87, graph 0.85.

## Where the code is

- `crates/dovy_mir/src/lower/alone.rs` and `compiler/src/lower/alone.dovy`: finds the lists that one place alone has. `find` reads the whole program once for fields and `inout` parameters; `local` (`ownsLocal`) looks at one variable of one function. What it does not understand counts as sharing.
- `list_alone` in `lower/list.rs`, `listAlone` in `lists.dovy`: puts `List.__getAlone`, `__setAlone`, `__addAlone` and the like in place of the usual operations.
- `Found::missed` (`missedOne`): a function that runs but was not read makes the lowering start again with every list shared.
- `unfolds` and `Form::Again` in `crates/dovy_codegen_llvm/src/lib.rs`; `llvm.dovy` and `wide.dovy` in `compiler/src/codegen/`: calls to itself, at most three, in functions of up to 100 statements.
- Tests: `tests/conformance/run/{fields_alone,lists_alone,calls_itself,inout_list_grown}.dovy`. Spec: 27.3 and 27.4, `spec/decisions.md`.

## Tested, and not

Tested at `9a7ef309b`: the whole suite in development builds; 159 of its programs in release builds (those with `inout`, `removeLast`, `clear` or collections); 300 random programs against the old compiler.

Tested at `b0503dffa`: `lists_alone` in both kinds of build, the MIR of both compilers on 45 programs, and, joined with `c1ca1edb8`, the `costs` and `explain` tests and the check of section names.

**Not run at `b0503dffa`:** the whole suite, `errors_are_reported_as_specified`, `selfhost_lower`, `selfhost_mir`, `selfhost_llvm`, clippy. `selfhost_mir` (its verifier tests) and `selfhost_llvm` passed at `f60b9d302`. The restart in `missed` was never forced in the Dovy compiler. The build time of a large program was not measured after the fourth commit.

Known difference: in parcels the two compilers number one trait differently (`vtable 1 0 1697` and `1738`). It was there before the fourth commit; the cause is not known.

Nothing is half written: no uncommitted code was left.

## Next steps, in order

1. Run what is missing above at `b0503dffa`, then join it.
2. Measure all 42 programs against C and 0.5.7 again.
3. Index checks that follow from the code around them: `parent = (i - 1) / 2` with `0 < i < count` in `std/collections/priority.dovy` (19% of graph's instructions), and those of Richards. Halves, differences and the smaller child of a bounded index should keep their bounds in a whole function. Only what is proved may go. Not begun.
4. One stack test for a group of calls compiled in place, not one per call (the test is 4.6% of binary-trees, 3.6% of interpreter, 2.1% of Richards), and no status test after a call that cannot fail. Not begun. Stack overflow must be reported as today, with the same stack traces.
5. binary-trees and inventory, then rarely run functions compiled for size.

Gaps kept on purpose: index and overflow checks (Richards; prices and routes in parcels); in Havlak a loop that adds to the row it walks keeps the row as it was; in parcels Dovy's texts own their bytes where C points into the file.

## Build and measure

```
cargo build --release -p dovy_cli --bin dovy            # the Rust compiler, 2 to 3 minutes here
DOVY_PRELUDE=$PWD/crates/dovy_hir/src DOVY_STD=$PWD/std \
  path/to/dovy build compiler -o dovyc                  # the Dovy compiler, 35 to 70 s; with --release 5 minutes and 8 GB
cargo test --release -p dovy_cli --test conformance --no-run
DOVY_CONFORMANCE_SHARD=0/24 path/to/conformance --exact programs_run_as_specified    # from crates/dovy_cli; parts 0 to 23, three at once
```

`DOVY_CONFORMANCE_ONLY=name,name` runs programs by the start of their names; `release_builds_run_as_specified` is the same suite in release builds.

Tools in `compiled-code/tools/` (Python 3, a call without arguments fails, the first lines say the order):

- `mir_same.py DOVY DOVYC FILES` and `llvm_same.py DOVY DOVYC FILES`: the text of both compilers compared. Absolute paths; `mir_same.py ... conf` takes the whole suite; set `DOVY_TREE` to the checkout.
- `random_same.py OLD NEW FILES`: runs programs with an old and a new compiler, in both kinds of build. `random-programs.tar.gz` has 400.
- `BENCH=checkout/bench OUT=dir bench_build.py DOVY TAG [names]`, then `OUT=dir bench_run.py ROUNDS TAG,TAG [names]`: builds and times the 42 programs, C first. The programs, in every language, are at commit `11c519151` (`git fetch origin 11c519151cb4b48c0c1f4f5f19fbc9efbcebd6a6`).

`compiled-code/examples/` has the small programs behind the figures (`fib`, `big` for stack and sieve, `io2` for `inout` lists, `co` for collections).

Measure with everything else stopped, builds in turn, the least of several rounds. The figures here are with clang 18.1.3; name the clang with every figure. Differences under 5% were noise here: count instructions with valgrind's callgrind for those.

## Traps

- One program that shares a list in many ways hides mistakes: a type that is shared once is left alone everywhere. Test each way in a program of its own.
- Any change in `lower/` needs its twin in the other compiler, with temporaries in the same order.
- `selfhost_llvm` compares 1 program in 8: compare more with the tools.
- Don't edit the sources a selfhost test runs from: it reads them while it runs.
- Code written in place costs build time and size. After a new one, measure the build and `size` of `cluster_clock_drift`.
- The list without elements is one constant block that nothing may write to (64-bit only).

## Tried and left out

- `compiled-code/left-out/result-in-place.patch`: results made directly in the caller's place. Fewer stalls, no gain on 42 programs.
- `compiled-code/left-out/managed-alone.patch` (on `9a7ef309b`): the fourth commit for elements with references, such as texts and objects. No clear gain, measured on a noisy machine, and more risk.
- No poll at the entry of small functions: no gain.
- Earlier: `dereferenceable` on objects, `List.swap` in place, functions that own their arguments, prefetch of the pool's next block, one unsigned comparison for every index.
