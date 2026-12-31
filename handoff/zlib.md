# Hand-over: zlib in Dovy, and the benchmark's programs against C

31 December 2026, 12:00 UTC. The helper programs are in the folder `zlib` beside this file.

## Where the work is

- Branch **`after-057-zlib-numeric`**, commit `0fcea5f605f19b6089edbf9d4ca5fc3ebff6b79b`, 16 commits beyond `main`. It joins two lines of work:
  - zlib: 14 commits, last `c9b3b21b8`, on `9ea963d2a`.
  - Counted loops: one commit, `3ffb56d1d`, on `c1ca1edb8`.
- It is for the version after 0.5.7. Nothing is half done.

## The goal

1. `std/compress` writes and reads zlib, gzip and DEFLATE in Dovy, with no `unsafe`, as fast as the best C library or faster, and as small.
2. No program of the benchmark behind C or Rust in time, unless Dovy does more there, such as a check. Then the check stays, and its cost and its gain are written down.

## Rules of the comparisons

- Each language uses its best form. No benchmark is changed to win.
- Time counts, not only instructions. The machine varies by 10%: run the programs in turn.
- Every optimisation of the compiler goes into both, `crates/` (Rust) and `compiler/` (Dovy), and both must write the same code.
- Dovy proves that the accesses in the hot loops are in range. It does not prove the zlib format, which is only tested. Never say more.

## Done: zlib

Silesia, 212 MB, one core, libdeflate 1.26 with a profile, the faster of GCC 16 and Clang 23. MB/s and size. Dovy without a profile. Measured at `c6b882cb0`, the commit before the last one of zlib.

| Level | Dovy | libdeflate |
|---|---|---|
| 1 | 312, 35.07% | 250, 34.68% |
| 3 | 171, 32.79% | 171, 33.11% |
| 5 | 120, 31.59% | 134, 32.16% |
| 6 | 118, 31.50% | 109, 31.85% |
| 9 | 61, 30.90% | 38, 31.48% |
| Unpacking | 981 | 925 |

Files of 4 kB: level 3 at 112 against 140, level 6 at 85 against 110, unpacking 421 against 549. Everything else, with the held-out files: `bench/results/2026-12-31-zlib-linux-x64.md` on the branch.

The last commit, `c9b3b21b8`, keeps every link as it is and holds it in range where it is read. MB/s before and after:

| | Level 3 | Level 6 | Level 9 |
|---|---|---|---|
| 4 kB files | 111, 114 | 84, 84 | 35, 39 |
| 32 kB files | 136, 144 | 109, 109 | 44, 57 |
| Silesia | 168, 167 | 113, 111 | 57, 57 |

How it works, by file of `std/compress`: `fast` packs levels 1 to 4, taking the first good match. `plan` is for levels 5 to 9: it finds matches, then chooses from the end backwards. `pack` ends a block where new codes save more bits than they take (`differs`), and writes. `huffman` makes codes and tables. `inflate` unpacks.

## Done: counted loops

`while j < end { ..; j += 4 }` that reads vectors of 4 is tested once before the loop, by its last turn, and then needs no index checks. Before, a list whose length is a multiple of 4 failed that test, and the slow copy of the loop ran. It applies to steps of 2, 4, 8 and so on. In `crates/dovy_mir/src/lower.rs` (`last_turn`) and `compiler/src/lower/affine.dovy` (`lastTurn`).

spectral-norm (2000): 803 to 594 million instructions (C 822), time unchanged at 80 ms (C 90), since divisions set its pace. A dot product of 1,000 doubles, repeated: 250 to 220 ms.

## Done: the other programs against C and Rust

Milliseconds, middle of the runs, x86-64-v3. "u" is user time alone.

| Program | Dovy | C | Rust | What it is |
|---|---|---|---|---|
| **Set** (2,000,000) | 434 | 202 | | the largest gap, not looked into here |
| **List** (20,000,000) | 297 | 242 | | not looked into here |
| pipeline (1,000,000) u | 33.6 | 28.0 | 29.5 | C writes out its ten fixed rounds and skips half of them. Without that C is 5% ahead: the overflow check |
| dispatch (1,000,000) u | 76 | 72 | 81 | the same loops; C fills its list without a jump, Dovy with a `match` |
| words (500,000) u | 23.7 | 21.9 | 26.6 | within the noise |
| knucleotide (1,000,000) | 111 | 119 | 108 | level; in user time 106 against 74 and 78: C has larger tables, and pays in page faults |
| raytracer (500) u | 60 | 71 | 59 | |
| sort (1,000,000) u | 52 | 44 | 53 | not looked into here |
| seq (100,000,000) | 154 | 162 | | |
| binary-trees (18), Clang 18 | 430 | 311 | 408 | not looked into here |
| nbody, montecarlo, mapreduce, saxpy, Clang 18 | level | | | |
| int-sum (2,000,000), Clang 18 | 316 | 304 | 305 | the overflow check |
| fannkuch, interpreter, Clang 18 | 175, 195 | 201, 213 | 194, 206 | ahead |
| regex, channels, Clang 18 | 72, 48 | 240, 234 | -, 68 | ahead |

Dovy and C are compiled with Clang 23 but where the table says 18. matmul and simd-clamp have no gap in time. pipeline and dispatch are not slower than in 0.5.6, measured side by side.

## Tested

- zlib, last commit: 306 files at levels 1 to 9 read back by zlib; random inputs both ways and broken streams (seeds 931 and 932); 15 compression programs in dev and release; the tests `costs` and `facts`; both compilers lower the compression programs alike.
- Counted loops: the new program `counted_while_wide`, 55 programs with loops and vectors in dev and release, `selfhost_llvm` 3 of 3, `selfhost_lower` 4 of 4, clippy on `dovy_mir`.
- Both together: built and tested in a tree that also held a commit of another lane.

## Not tested

- The exact commit `0fcea5f60` was not built.
- The full suites, Arm, macOS and Windows did not run.

## Next steps, in order

1. Build the branch, run the full suites on it, then Arm, macOS and Windows.
2. **Set**: find what the 2x consists of. Known: the set keeps insertion order, so a lookup reads an index and then the entry, one wait for memory more than C's table. An earlier lane found no contained way left. Ask the lane that has maps first.
3. **List**: the 20%. Look at the machine code of `bench/collections/list` first.
4. knucleotide: in `counts[key] = (counts[key] ?? 0) + 1` the read and the write already share one lookup, and it takes about 100 instructions. When a key is new, the capacity, the count and null are each tested twice. Another lane had taken this.
5. zlib at levels 3 to 5 on files of 32 kB, and the sizes at levels 1 and 2.
6. Name `run/counted_while_wide.dovy` in `spec/27-performance.md`, where `run/simd_loops_bounds.dovy` is named, and make the site pages again.

## Build and measure

```sh
git fetch origin after-057-zlib-numeric lanes-handoff
git checkout after-057-zlib-numeric
cargo build --release -p dovy_cli --bin dovy          # 3 minutes on 4 cores
```

A change in `std` needs no build of the compiler: set `DOVY_STD` to the folder `std`.

**The files and the C libraries.** They come from the benchmark of Rattle's zlib, in github.com/anthropics/rattle, folder `rattle/examples/zlib/benchmark`. Its `run.sh` first builds Rattle, which takes hours. Leave that out: download what `sources.txt` names, then run `unpack.sh`, `corpus.js` and `build.sh` as `run.sh` does. That gives `corpus` and `programs`.

**zlib**, with the helpers in `handoff/zlib` of the branch `lanes-handoff`:

```sh
(cd bench/zlib/dovy && DOVY_STD=$PWD/../../../std dovy build --release --cpu native -o /tmp/new .)
round_trip.py /tmp/new CORPUS                                # each level: 306 files, 0 faults
CORPUS=CORPUS S='held-out-4k/*' L='1 3 6 9' R=20 pack_time.py /tmp/old /tmp/new
(cd exchange && dovy build --release --cpu native -o /tmp/exchange .)
exchange/exchange.py 931 300 /tmp/exchange CORPUS/silesia/dickens CORPUS/canterbury/kennedy.xls
```

Beside the C libraries: `bench/zlib/compare.py` and `report.py`, explained in `bench/zlib/README.md`. `pack_time.py` reads each file between two calls, which costs Dovy up to 8 points at 4 kB.

**The other programs**: `bench/toolchains/setup.sh /opt` installs Clang 23 and the others. Then `bench/compare.py --only NAME`, or by hand `times.py 'dovy-program' 'c-program 1000000'`. Set `DOVY_CLANG` to the same clang as C's: 18 and 23 differ by up to 15%.

**Tests of a change in the compiler**:

```sh
DOVY_LOWER_ONLY=compress_ cargo test --release -p dovy_cli --test selfhost_lower functions_as
cargo test --release -p dovy_cli --test selfhost_llvm    # over 20 minutes on 4 cores
cargo test --release -p dovy_cli --test costs --test facts
```

## Traps

- An `ensures` or `requires` that the compiler can't prove runs as a check. In a small `@Inline` function of a hot loop that cost 10 to 20%. Look with `dovy check --costs NAME` and `--facts NAME`.
- `lower` and `higher` in `pack.dovy` must promise that the result is one of the two. Without it, `reached` in `plan.dovy` is checked in every step.
- Facts get lost in large functions. Small `@Inline` helpers with `ensures` bring them back.
- `list.__addCopies` and then `__addUnset` grows a list twice and copies it. Call `reserve` first.
- `zlib`, `gzip` and `deflate` keep their one parameter. The levels are in `zlibAt`, `gzipAt` and `deflateAt`: a default parameter broke `list.map(compress.gzip)`.
- A new file of `std` is listed in `crates/dovy_cli/src/stdlib.rs` and in `compiler/src/driver/stdlib.dovy`.
- Tests with `dovyc` need the runtime library of the same commit in `DOVY_RUNTIME_DIR`.
- The Clang 18 of the cloud image can't record a profile (`--pgo record`).
- The code was tuned on Silesia, Canterbury and the files of 4 and 32 kB. Only the whole held-out files are an independent check.

## Dead ends, measured

zlib, unpacking:

- a table of 10 bits instead of 11: 3 to 4% slower on 4 kB files
- no jump on whether a step has a match: 4% slower
- one step for everything, without jumps: 20% slower
- three steps a turn, runs filled from the distance table, copies from bytes just written: no gain

zlib, packing:

- one chain by three bytes: 40% slower
- a hash of 4 bytes at level 1
- noting every place inside a match: 0.2 points smaller for 10% of the speed
- turning codes round eight at a time: 1% at level 1, nothing elsewhere
- linking large files with two passes, one a table: no gain over one pass

What the gap on 4 kB files consists of is in the results file on the branch.

Other programs:

- pipeline: a higher unroll limit, and the way out for failures moved out of the loop: no change.
- Two comparisons instead of three in every `Simd.load`: spectral-norm 22% fewer instructions, levenshtein 7% more. Left out.
