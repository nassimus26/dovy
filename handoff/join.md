# Hand-over: joining the speed work after 0.5.7

State of 31 December 2026, 12:50 (Paris). Stopped on request; nothing runs any more.

## The goal

Make compiled Dovy programs as fast as possible in the version after 0.5.7: first level with C on whole programs, with every check and guarantee kept. Several lanes work on their own parts. This lane reviews each part, joins them on one branch, tests the sum and has it measured.

- Branch: `speed-next`, commit `47a3dec0c`
- Based on: `c1ca1edb8`, the code of 0.5.7, which is in `main`
- 0.5.7 is not released. The version after it is not merged into `main` without the owner's word.

## What is in `speed-next`

| Part | Last commit | What it does |
|---|---|---|
| Maps and text, parts 1 and 2 | `7fe9cd484` | Texts up to 7 bytes as one number, fewer polls, sorting by positions, list elements lent to calls, small values copied part by part |
| zlib | `c9b3b21b8` | Levels 1 to 4 new (`std/compress/fast.dovy`), other levels faster |
| Vectors and sorting | `1fe68dd5b` | Loops over a list's vectors change the list in place; the radix sort's loops say what their digits can be |
| Numeric loops | `3ffb56d1d` | `while j < end` with steps of 2, 4, 8 is tested once before the loop |
| Runtime | `657d6f916` | Cheaper tasks and freeing, a new `Channel`, a short lock for small shared classes in release builds |
| Web server | `aaefdebd0` | Less work for each request and query, TLS 1.3 records sealed in place |
| This lane | | Each function begins at a multiple of 64 bytes (`on_lines` in `crates/dovy_codegen_llvm/src/asm.rs`, `onLines` in `compiler/src/codegen/asm.dovy`) |

One repair was made while joining: when a shared class extends another, both must have the same kind of lock, or a release build hangs (`shorten` in `crates/dovy_mir/src/lockorder.rs`, `shortenLocks` in `compiler/src/mir/lockorder.dovy`, test `shared_small_family`). The runtime lane's own last commit, `424d75800`, only notes that fault: leave it out.

## What is not in it yet

"Conflicts" are what `git merge-tree` finds against `47a3dec0c`, without `tests/conformance/INVENTORY.md`, which is made anew anyway.

| Branch or commit | Commits | Conflicts | Note |
|---|---|---|---|
| `compilers-after-057` | 5 | `spec/decisions.md` | Compiled code, both compilers. Look at `b0503dffa` first: it repairs a wrong lending of a list in a loop |
| `after-057-dovy-db-one-row-writes` | 3 | none | Changes the scheduler (`fiber.rs`), as the runtime and web parts do: read them together |
| `build-at-once` | 1 | none | Several builds of one project at once. A fault of 0.5.7 too. Has no test yet |
| `53af10946` | 2 | none | Index checks of the priority queue. Take `f768a3397` once the suites ran on it; the last commit is a trial, do not join it |
| `bbe78dc25` | 1 | none | Counting in small maps, unfinished |
| `after-057-zlib-numeric` | 1 | none | Only a merge of two parts that are in already |
| `lane1-numbers` | 1 | `affine.dovy`, `lists.dovy`, `dovy_mir/src/lower.rs` | Meets the numeric part: the same loops |
| `lane2-text` | 5 | `codegen/function.dovy`, `dovy_codegen_llvm/src/lib.rs`, `dovy_runtime/src/lib.rs` | Meets maps and text: short texts in both |
| `lane3-list-values` | 3 | `dovy_mir/src/lower/inplace.rs` | Meets the vectors part |
| `lane4-library` | 2 | `std/compress/zstd.dovy` | BigInt, YAML, XML, small Zstandard frames |
| `lane5-modern-db-cache` | 25 | none | Dovy-DB and Dovy-Cache |
| `lane6-modern-stream-ui` | 14 | `compiler/src/mir/effects.dovy` | Dovy-Stream, Dovy-UI |

## What was tested

On `5e66db811`, the code of 0.5.7 but for its last repair, Linux x86-64: all conformance programs in development, release and mixed builds, the suites of the self-hosted compiler, all packages, drivers with real servers, upgrades from 0.5.6, killed nodes and full disks. No fault. The last repair (`b1224ab47`, shared classes that extend another) was tested with the 135 programs that have shared classes, not with the full suites. Not repeated either: the interpreter over all programs, and the mutated programs. macOS, Windows and Arm were not run by this lane.

On `speed-next`:

- With zlib, maps and text part 1, two vector commits and the 64-byte alignment: 1,106 programs in development builds right, vector programs right in release builds, random texts and sorts, 36,000 streams exchanged with zlib. The memory proof of all programs passes.
- With everything (`47a3dec0c`): **not tested as a whole.** The development run was stopped half way. The error program `shared_channel` failed: two of its messages were missing. `47a3dec0c` writes the types of `Channel`'s two fields and should cure that, but was not built.
- The runtime crate compiled for Windows, macOS and Arm Linux before the last three joins, which don't change it.

Figures with the first four parts only, 43 programs, against 0.5.7, best of 5: mean 0.993; tasks, words, logs and map take 6 to 9% less, inventory 4.5%, richards 4%, the others level. The whole sum was never measured.

## Next steps, in order

1. Build both compilers and run the error programs. `shared_channel` must show all its messages.
2. Find out why the missing types changed that program: how the check of what tasks may share treats a field whose type is not written. This belongs in both compilers (`shareable_in` in `crates/dovy_hir/src/lib.rs`, `compiler/src/check/fibers.dovy`). Do it before 0.5.7 is released.
3. Conformance: development builds, then release builds in 24 parts, then mixed builds with the memory proof.
4. `dovy_mir` (`every_conformance`), `dovy_codegen_llvm`, `selfhost_mir`, `selfhost_lower`, `selfhost_llvm`, `costs`, `facts`, `size`, clippy, formatting. Make the site's pages anew, as chapter 11 and `spec/decisions.md` changed.
5. Measure the sum against 0.5.7, C, Rust and Zig on the 38 programs of `bench/`.
6. Join the other branches, one at a time: first those without conflicts, then `compilers-after-057`, then lanes 1 to 4, then 5 and 6. Test the programs near each part after its merge, everything at the end.

## How to build and test

    # the Rust compiler; touch the files first, or an older runtime stays inside
    touch crates/*/src/lib.rs crates/dovy_cli/src/main.rs crates/*/build.rs
    cargo build --release -p dovy_cli

    # the self-hosted compiler, 6 to 7 minutes
    target/release/dovy build compiler --release -o dovyc

    # conformance; `i/n` takes every n-th program
    DOVY_CONFORMANCE=required cargo test --release -p dovy_cli --test conformance programs_run
    DOVY_CONFORMANCE_SHARD=0/24 cargo test --release -p dovy_cli --test conformance release_builds
    cargo test --release -p dovy_cli --test conformance errors_are
    cargo test --release -p dovy_mir --lib every_conformance

    # pages and inventory that are made from other files
    DOVY_BLESS=1 cargo test --release -p dovy_cli --test tutorials

One program with the search for memory left behind: `dovy build x.dovy --release -o x`, then `DOVY_CHECK_LEAKS=1 ./x`.

The runtime for other systems, in `crates/dovy_runtime`: `cargo check --target x86_64-pc-windows-msvc`, `aarch64-apple-darwin`, `aarch64-unknown-linux-gnu`.

## How to measure

`bench/manifest.toml` and `bench/whole.toml` list the programs with their sizes. Build each with the old and the new compiler, then run the two in turns, five times or more, and compare the best and the middle times, with nothing else running. Repeat every difference above 5% before you believe it. On a noisy machine count instructions too (`valgrind --tool=callgrind`); `hashmap`, `knucleotide` and `parcels` move by themselves.

## Traps

- `dovyc` reads the library, prelude and runtime from `DOVY_STD`, `DOVY_PRELUDE` and `DOVY_RUNTIME_DIR`; `dovy` has them inside. After a change of the runtime give `dovyc` the new `libdovy_runtime.a`.
- Don't edit the library or the compiler's sources while a suite runs: the tests read them.
- A full run of the development builds needs 5 GB in `/tmp`. A full disk shows as "linking failed".
- `INVENTORY.md` conflicts at nearly each merge: take either side and make it anew.
- Every change of generated code goes in both compilers, with a test in `tests/conformance/run`.
- The memory proof gives up on functions with many cases, such as a partial load of 8 lanes in a loop. Keep such test functions small, as `simd_lanes_in_place` and `simd_lanes_in_place_wide` are.
- `std/script/machine.dovy` repeats how the prelude's `Map` places its entries: change both.

## Dead ends

- Functions at 32 bytes instead of 64: `deltablue` became 50% slower. Without any alignment `deltablue` and `interpreter` move by 7 to 50% with no change of their code.
- One shared variable for all lanes in a partial load: the proof has as many cases as before.
- Two searches to remove a key from a map or a set: a quarter slower than one.
