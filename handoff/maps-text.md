# Maps, texts, sorting, `parcels` and `inventory`: where this lane stopped

State: 31 December 2026, 11:50 UTC. The lane is stopped and nobody works on it.

## Goal

Make Dovy faster where maps, texts and sorting decide the time, measured by
the benchmark programs `inventory`, `parcels`, `hashmap`, `words` and
`knucleotide`. The work is for the version after 0.5.7.

The owner's rules for it:

- A gap is fine where Dovy does something better or covers more cases. Write
  down what such a gap costs and gives, and work on the other gaps.
- No cheating in benchmarks. Safety checks stay unless they are proved needless.
- A change of what the compiler writes goes into both compilers (`crates/` in
  Rust, `compiler/` in Dovy), and both must give the same output.

## Where the code is

- Branch `claude/project-thread-t7mny9`, head `bbe78dc25`, ten commits.
- Base: `9ea963d2a`, which is in `main`. On 31 December the branch merged into
  `main` (`3ac64c8be`) without conflict. That merge was not built or tested.
- Not in `main`. The first nine commits, up to `7fe9cd484`, are finished and
  can be joined. The tenth, `bbe78dc25`, is a trial: leave it out until it is
  tested.

## What is done

| Commit | Change |
|---|---|
| `bff140284` | Texts of up to 7 bytes are joined, hashed and compared as one number (runtime) |
| `9a86d997d` | A text is copied as its two words, so that no load waits for the stores just before it |
| `405869b1f` | Short functions that are on no cycle of calls don't poll at their entry; loops still do |
| `b9bae7dd6` | `compare` of two texts is one runtime call, eight bytes at a time |
| `09fde71de` | Elements that hold references are sorted by their positions, whatever their size |
| `43f205a8d` | Test `short_texts` |
| `b7601f60b` | An element of a list in a field that never changes is lent to a call, not counted |
| `2e996d655` | `list.lazy()` gives `map` and `filter` the elements where they are |
| `7fe9cd484` | A value of 9 to 48 bytes with padding is copied part by part |

Figures against 0.5.7 (clang 23, x86-64-v3, 4-core cloud machine). The first
five rows were measured after the sixth commit, the last two after the ninth:

| | Before | After |
|---|---|---|
| `inventory` | 1,635 ms | 1,376 ms |
| `parcels` without its `track` step | 615 ms | 554 ms |
| `words` | 31 ms | 28 ms |
| 40,000 texts, `sortedWith` | 28.5 ms | 12.7 ms |
| 40,000 objects sorted by name | 23 ms | 15.5 ms |
| Sort step of `parcels` | 65 ms | 47 ms |
| Lazy `map` over 200,000 elements of 96 bytes | 20 ms | 4.5 ms |

No benchmark program we compared got slower. For the ninth commit that was
checked by counting instructions, because the machine was uneven that day.

## What is half done

Commit `bbe78dc25`, only in `crates/dovy_hir/src/prelude.dovy`. It is about
`counts[key] = (counts[key] ?? 0) + 1` on a map with number keys. The compilers
already write that as one lookup, `Map.__updateAlone`. The trial leaves out the
second test of the bounds:

- in `locateNumber`, which reads the entry that the index names;
- in `__updateAlone`, which reads and stores the entry `locate` just found.

Why it should be safe: a slot of the index only ever names an entry that
exists, and hashing or comparing a number runs no code of the program. Check
this reasoning before you keep the change.

Result with `k = 6` seven times: 624 to 552 million instructions. The smallest
table (`k = 1`) went from 41 to 36 ms, the others stayed within the noise.

Where `knucleotide` stands: in total it is about level with C. With tables of 4
to 4,096 entries Dovy takes about 40 ms and C 12 to 18. With tables of up to a
million entries Dovy is level or better.

## What is tested, and what isn't

Tested on commits one to nine, on Linux x86-64:

- all 1,107 conformance programs in dev builds. Seven differ only because my
  script gives no input or arguments: `fs_stdin`, `inject_config`, `main_args`,
  `main_ok`, `read_line`, `script`, `term_output`;
- 195 conformance programs in release builds with the leak check;
- the messages of the 334 error programs;
- `selfhost_lower` (4 tests) and `selfhost_llvm` (3): the compilers agree;
- `costs`, `size`, `spread`, `facts`, unit tests of `dovy_mir` and the LLVM
  backend, and 3,000 damaged programs (`robustness`).

Not run: the full release suite, Windows, macOS, Arm. The tenth commit has no
tests at all.

## Next steps, in order

1. Bring the branch up to date with `main` and join the first nine commits.
2. Finish the trial or drop it: conformance programs with maps and sets, the
   error programs (their texts name prelude functions), `selfhost_lower`,
   `selfhost_llvm`. Then `hashmap`, `inventory` and `knucleotide`.
3. `Set`: another lane measured it at about twice C's time. I have not looked
   at it. `Set` is a `Map` whose values take no room, so start from what `add`
   and `contains` do beyond `Map.put` and `find`.
4. `List`: another lane measured it about 20% behind C. I have not looked at it
   either. Find first which operation it is.
5. `parcels`: measure again once the new `Channel` of the runtime lane is
   joined. By that lane's measure the `track` step goes from 195 to 110 ms.
   Then look at `parse` (46 ms, Rust 20) and at the index step (117, Rust 88),
   where the cycle collector takes 11 ms.
6. Sorting plain values with a comparison: merging from both ends, in blocks
   of 16,384, gave 13% in a trial.

## How to build and measure

    cargo build --release -p dovy_cli --bin dovy
    python3 bench/compare.py --only inventory,parcels --dovy target/release/dovy --runs 9

- `bench/toolchains/setup.sh` installs the other languages. Name the clang with
  every figure: clang 18 and clang 23 give different results. Ours are from 23.
- `parcels` prints the time of each step, in microseconds, on its error output.
- When the machine is uneven, compare instructions instead of times:
  `valgrind --tool=callgrind --callgrind-out-file=/dev/null PROGRAM`.
- A prelude change can be tried in seconds without building the Rust compiler.
  Copy every `*.dovy` of `crates/dovy_hir/src` to a folder, change it there, and
  build a program with an existing `dovyc`:

      DOVY_PRELUDE=FOLDER DOVY_STD=std DOVY_RUNTIME_DIR=DIR_OF_libdovy_runtime.a \
        dovyc build --release main.dovy -o main

  Use a fresh output folder for each variant: `.dovy-build` keeps old objects.
- Conformance: run each `tests/conformance/run/NAME.dovy` and compare with
  `NAME.out`. Add `--release` and `DOVY_CHECK_LEAKS=1` for the second pass, and
  allow 900 s per program there. Some need more than 100.
- Compilers: `cargo test --release -p dovy_cli --test selfhost_lower` (2 to 4
  minutes) and `--test selfhost_llvm` (about 16).

## Traps

- After a change of the lowering, port every case to the Dovy compiler.
  `selfhost_lower` finds a missing one; `selfhost_llvm` takes samples and may not.
- In a type's layout, `DbgTy::Bytes` is a list, which is one pointer, not two words.
- `unsafe { list.getUnchecked(i) }` given to a lambda counts the element. For
  elements with references `list[i]` is lent, and faster.
- Copying every 16-byte value as two words made `graph` 11% slower: texts only.
- A call such as `5.hash()` on a concrete type in the prelude makes the lock
  check think that any `hash` of the program may run. Call it through a function
  with a type parameter.
- `track` in `parcels` varied from 230 to 550 ms between runs. Leave it out of a
  comparison, or take 25 runs.
- Don't pause the `robustness` test: it has a limit of 600 s of wall time.
- `rustfmt` on `dovy_runtime/src/lib.rs` also reformats `fiber.rs`. Use
  `--config skip_children=true`.
- The radix sort in the prelude (`__radix...`) was changed by another lane, on
  a commit that this branch does not have. Look for it before touching that code.

## Dead ends

- A stable sort that splits around a pivot: 94 ns per element against 98 for the
  merge, and twice as slow on sorted lists.
- Large memory pages, and an index only half full: no gain.
- Merging without jumps: 25% faster on plain values, slower on objects.

## Gaps kept, with their reason

- Maps keep insertion order, so a lookup reads the index and then the entry:
  one more wait for memory than C's table. This is most of what is left in
  `inventory`.
- Texts own their bytes, where C points into the input. It costs copies in
  `parcels`; no text can outlive its bytes.
- A function called through a function value gets its own copy of a large value
  (96 bytes per call in the pricing step), so the value can't change under it.
- The grouping step of `parcels` (62 ms, Rust 28) mostly waits for memory:
  accounts are shared objects and each order owns its texts.

## A fault found, not repaired

`f64.compare` is not the total order that chapter 25.9 of the specification
asks for: NaN and -0.0 compare as equal to anything near them, so a list that
holds NaN is not sorted. See `compare_intrinsic` in
`crates/dovy_mir/src/lower/eq.rs`, and its twin in `compiler/src/lower/eq.dovy`.
