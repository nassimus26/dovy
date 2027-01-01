# Lane 10: objects and memory

Branch `lane10-objects`, from `speed-joined` at `b2f15321f`.

## For the 0.5.7 release (1 January 2027)

### The segmentation fault of ui/d3d12 under Wine: found and repaired

**Cause.** Not a wrong lowering and not a drop: a stack probe that takes steps of 64 KB, which Wine does not carry.

- A task's stack on Windows starts with 64 KB of memory and 68 KB of guard pages under it (`stack_reserve` in `crates/dovy_runtime/src/sys.rs`). The system gives more memory when a guard page is touched.
- Development builds for Windows (the Cranelift backend, and `compiler/src/codegen/native.dovy` in the compiler in Dovy) touched one address every 64 KB of a large frame. That is enough where the system keeps the 68 KB of guard pages under the page last touched, as the runtime asks with `SetThreadStackGuarantee`. Wine 9.0 keeps one page there.
- Dovy-UI got `RecordPage` in `ui/core/src/arena.dovy` (commit `b9f9a1d5`): an object with an `Array<Record, 1024>`. Its constructor has a frame of 115,024 bytes in a development build. Its second step of 64 KB lands below every guard page, in addresses that have no memory: the fault. gdb shows it at the probe of `Array.filled$$Record_1024`, called from the constructor of `RecordPage`, on a stack of which 64 KB had memory.
- The test named in the CI run ("text on the GPU") is not the one that dies. Four tests run at once; run one at a time (`--jobs 1`), seven pass and the first that dies is "frames drawn again only where they changed". Three tests die when run alone: that one, "frames are recorded while the GPU draws the one before" and "a list that scrolls by whole pixels". Each opens a `Window`, which makes an `Arena`.

**How often, and where.** Wine 9.0 (Ubuntu 24.04), Xvfb, `dovy test --target windows-x64-gnu` in `ui/d3d12`:

| Compiler and sources | Result |
|---|---|
| `release-0.5.7` at `d4acf1b4c` | dies 5 runs of 5 |
| `origin/main` at `d69003825` | dies 3 of 3 (`--jobs 1`: 7 pass, then the fault) |
| `9c25cef8c`, before the speed work | 10 of 10 tests pass, 3 runs of 3 |
| `release-0.5.7` at `d4acf1b4c` with the repair | 11 of 11 tests pass, 5 runs of 5 |

`9c25cef8c` has the same stacks and the same probe; what it lacks is the frame: its largest frame in the test program is under 20 KB. So the fault came with the Dovy-UI change, not with a join of the speed work, and any program whose development build has a frame over about 130 KB in a task would have died under Wine before it too.

**Repair**, commit `cb768afb` on `lane10-objects`, one commit of its own, which applies to `release-0.5.7` as it is (it was written and tested there): both compilers touch every page (4 KB) of a frame larger than one, in development builds for Windows. Release builds already did (LLVM's probe). The cost is one load for each 4 KB of a frame over 4 KB, in development builds for Windows only.

Tested: the new test `frames_larger_than_the_guard_pages_run_in_tasks_on_other_targets` in `crates/dovy_cli/tests/cross.rs` fails without the change and passes with it, under Wine (run it with `env -u TMPDIR`, or the test says "not run": Wine fails to start here when `TMPDIR` is set). The same small program built by the compiler in Dovy for Windows dies without the change and runs with it. `programs_build_for_other_targets` passes under Wine.

**Not tested:** real Windows, which nothing here can run. There the 64 KB steps should have been enough already, so the repair changes only how many addresses are touched. Windows on ARM64: the same change is made for it in both compilers (the Cranelift setting is one for all of Windows; `compiler/src/codegen/nativea64.dovy` in a second commit), and the compiler in Dovy builds with it, but no ARM64 Windows program was run.

### The two GPU tests that fail on linux-x64: both are faults of the tests, repaired

Repair: commit `8cd91789` on `lane10-objects`, one commit of its own that touches only `tests/gpu/metal/standin.cpp` and `crates/dovy_cli/tests/gpu.rs`. It was written and tested on `release-0.5.7` at `d906f5e8f` (there it is `d5d7f233`, not pushed: I push to `lane10-objects` only) and cherry-picks onto the release as it is. It is not with the list work.

1. **`kernels_of_a_vendor_file_are_launched_by_name`: the stand-in's fault, not the runtime's.** `tests/gpu/metal/standin.cpp` gave a kernel's one `uint3` parameter the position of its block, whatever its attribute. That is right for the library's own kernels, which all ask for `[[threadgroup_position_in_grid]]`. `tests/gpu/modules/axpy.metal` is the first that asks for `[[thread_position_in_grid]]`, so with 2 blocks of 2, positions 0 and 1 ran twice and 2 and 3 never: `[15, 30, 30, 40]` for `[12.5, 25, 37.5, 50]`, as guessed. Reproduced here, same numbers. The stand-in now reads the attribute: the thread in the grid, the thread in its block, or the block.
2. **`replicas_on_several_devices_train_as_one`: the test's fault; no kernel fails to compile.** The CI log of the same run says, for other tests, `skipped (ptx): no LLVM with the NVPTX target` and `skipped (amdgpu): llc with the AMDGPU target, ld.lld or clang is missing`: the runner's LLVM has neither target, so no kernel has a `.ptx` or `.hsaco` there. The other tests skip that under the names `ptx` and `amdgpu`, which CI does not require. These two new tests skipped it under `clang`, which CI requires (clang is there; it builds the stand-ins), so the skip was a failure. They now use `ptx` and `amdgpu`. The first test has the same line after its Metal part and would have failed there next. On this machine (LLVM 18 with both targets) all 72 kernels of `ml_device_replicas` have code for both.

Tested on `release-0.5.7` at `d906f5e8f` with the repair: the whole of `crates/dovy_cli/tests/gpu.rs`, 29 of 29 pass with `DOVY_GPU_REQUIRED=clang`. With `llc` hidden and CI's own list (`vulkan,webgpu,clang,naga`), the two tests say `skipped (amdgpu)` and pass. **Not tested:** CI's runner itself, and the Vulkan and WebGPU checks of the file, which skip here (no `spirv-val`, no Vulkan headers).

### Release-build conformance on `release-0.5.7`, parts 0 to 29 of 60

Tested commit: `2ce8342ea` (the head when the run was asked for; `d4acf1b4c` came later and fails the same program). `DOVY_CONFORMANCE=required DOVY_CONFORMANCE_SHARD=i/60`, `release_builds_run_as_specified`.

**Failures first: one program, in part 17. 29 of 30 parts pass.**

- `library_random.dovy` prints `archives 373625033` and `bytes 613821121 50d5…f1c3` where `library_random.out` has `archives 657408664` and `bytes 473570867 50d5…f1c3`. It fails in development builds too, and still at `d4acf1b4c`. **Cause: the expected output is old, not the compiler.** The compression library was reworked on this branch (`6d3c0e4a` "Join the zlib work of speed-next", `c4ee9349` "a new block starts where its codes save more bits than they take"): `gzip` and `zlib` now give a few bytes less (16,118 for 16,123 on the first input), so the SHA-256 of the packed bytes, which the program sums, is another one. All 36 packed inputs unpack to the same data, and every error message is as before. The compiler of `lane10-objects` (`04ed2b0`, without the zlib work) gives the old sums. To do, by whoever owns the zlib work or lane 13: make `library_random.out` anew with the two lines above. The file says its sums "are those of the first, plain form of these functions", so its owner should confirm that packed bytes may change.

**Passed: the 29 other parts**, 0 to 16 and 18 to 29. The run is complete.

A mistake of mine on the way, so that the logs are not misread: after parts 0 to 9 had passed I removed the work tree the run was using. Parts 10 to 29 then failed at once for lack of files, not for any fault of the code; I put the tree back at the same commit and ran them again. The results above are from that second run.

Goal: creating, holding and freeing small objects and small lists costs less in compiled Dovy, in both compilers and the runtime, with every guarantee kept.

## 1. Where the instructions go, before any change

Compiler `b2f15321f`, both compilers built in release. Linux x86-64, 4 cores, clang 18.1.3 for C and for Dovy's builds, everything for x86-64-v3. Instructions are counted by `valgrind --tool=callgrind`, at the sizes of `lane10/sizes.txt` (those of `bench/compare.py` cut by about 8). The outputs of `parcels`, `richards`, `binary-trees`, `cd`, `deltablue`, `havlak` and `graph` agree with C (`bench/compare.py --quick`); `list` is not one of that runner's programs, its output is compared by `lane10/ir.py`.

Millions of instructions:

| Program | C | Dovy | Dovy / C |
|---|---|---|---|
| parcels | 484 | 1,158 | 2.39 |
| richards (best form, a list for each field) | 754 | 2,886 | 3.83 |
| richards, plain form (objects) | 754 | 3,579 | 4.75 |
| deltablue | 405 | 1,116 | 2.76 |
| havlak | 513 | 916 | 1.79 |
| cd | 737 | 1,250 | 1.70 |
| binary-trees (best form, nodes in a list) | 265 | 561 | 2.12 |
| binary-trees, plain form (an object a node), against C's nodes in one block | 265 | 655 | 2.47 |
| list | 67 | 92 | 1.37 |
| graph | 96 | 167 | 1.74 |

Share of Dovy's instructions that each kind of work takes:

| Program | Blocks made | Blocks freed, objects taken apart | Counting of holders | "Is this list shared" | "Is it the empty list" |
|---|---|---|---|---|---|
| parcels | 1.5% | 5.4% | not measured | not measured | 2.6% |
| richards | 0.0% | 0.0% | 0% | 23.0% | 11.4% |
| richards, plain | 0.0% | 0.0% | 11.5% | 0.5% | 0.3% |
| deltablue | 2.5% | 3.3% | 2.1% | 14.5% | 0% |
| havlak | 5.1% | 9.1% | 6.3% | 6.9% | 0% |
| cd | 1.9% | 2.4% | 0% | 4.3% | 0% |
| binary-trees | 0.0% | 0.2% | 0.5% | 4.6% | 0% |
| binary-trees, plain | 11.8% | 46.1% | (in the column before) | 0% | 0% |
| list | 0% | 0% | 1.4% | 10.9% | 0% |
| graph | 1.6% | 0% | 2.8% | 18.8% | 11.9% |

How each column was measured:

- **Blocks made:** blocks that generated code takes from the pool in place (counted exactly, at 12 instructions each: the pool's address, the head of its list, the count, the two header words), plus the runtime's functions that make or grow blocks (`dovy_rt_list_reserve` is nearly all of it). `lane10/shares.py`.
- **Blocks freed:** blocks given back in place (8 instructions each), the program's own `drop$$` functions, which walk an object's fields, and the runtime's functions that free (`free_alone`, `destroy_one`, `release_rest`, `dovy_rt_release`, `dovy_rt_release_into`).
- **Counting of holders:** the program built with no counting and no freeing at all (`norc` of `lane10/abl/clang`), less the freeing of the column before. An upper bound; a program built so is not one anybody may ship.
- **"Is this list shared":** the program built as if no list were ever shared (`nocow`). An upper bound of what the test and the branch cost, and of what LLVM can do once they are gone.
- **"Is it the empty list":** built as if a list read or written by index were never the empty one (`nonull`).

`parcels` under `norc` and `nocow` prints another result (it counts on blocks being freed), so those two columns are empty for it.

What the table says:

1. **Making and freeing blocks is not where most of the gap is.** Only `binary-trees` in its plain form (58%), `havlak` (14%), `parcels` (7%), `deltablue` (6%) and `cd` (4%) spend a visible share there. The pool's quick path is already written into the generated code: 12 instructions to make a block, 8 to free one.
2. **The two tests on lists are the largest share this lane can reach:** 34% of `richards`, 31% of `graph`, 15% of `deltablue`, 11% of `list`, 7% of `havlak`.
3. **Taking an object apart field by field** is 38% of plain `binary-trees` (`drop$$Node`, 39 instructions a node).
4. What is left of `richards` after both tests (2.5 times C) is index checks on numbers read from lists, and calls: lane 12.

## 2. What was done

Five steps, each in both compilers, in this order on the branch:

1. **Joined `compilers-after-057`** (`a4c3b5f`, not this lane's work): lists that one variable, field or `inout` parameter alone has skip the shared test and the empty-list test; a short function that calls itself has the call written in place once. It was not in `speed-joined`.
2. **Drop functions destroy in place** (`5ef5789`). A drop function that holds the only reference to a list, or to an element whose class is known exactly, releases the elements by a direct call and frees the block, where it called the runtime, which put the block on a work list (about 300 instructions an object on that way). Only where the compiler's marks say what letting go runs, so the checks of effects (a `close()` that parks under a lock) answer as before; a value a `with` set is left to the runtime. Test `lists_dropped_in_place`.
3. **A list lent as it is stays its variable's alone** (`1bc247d`). Giving a list, not `inout`, to a function used to end "one variable alone has it" for the whole function. It now stays when the function keeps nothing of the list, changes nothing others see, and the other arguments change nothing either. A function that calls itself can be such a function. Test `lists_lent`, which also has the cases that must keep each holder's own list (kept by the function, changed while lent, changed by another argument).
4. **The first block of a list comes from the pool** (`c1a61ef`). The first `add` to a list with no block, or to the shared empty one, called `dovy_rt_list_reserve`. Release builds take the block from the thread's pool in a helper written into the program (`dovy.list.grow`), out of line.
5. **Joined `speed-joined`** at `1f4f095a` (`ccce154`), no conflict.

## 3. Before and after

Millions of instructions (callgrind), sizes of `lane10/sizes.txt`. "Start" is `b2f15321f`; "after step 1" is the join alone; "now" is step 4; after the join of step 5 the seven programs counted again (richards plain, deltablue, havlak, cd, both binary-trees, json) are unchanged.

| Program | C | Start | After step 1 | Now | Now / start | Now / C |
|---|---|---|---|---|---|---|
| richards | 754 | 2,886 | 1,842 | 1,842 | 0.64 | 2.44 |
| richards, plain | 754 | 3,579 | 3,579 | 3,579 | 1.00 | 4.75 |
| deltablue | 405 | 1,116 | 917 | 913 | 0.82 | 2.26 |
| havlak | 513 | 916 | 870 | 796 | 0.87 | 1.55 |
| cd | 737 | 1,250 | 1,248 | 1,245 | 1.00 | 1.69 |
| binary-trees | 265 | 561 | 482 | 407 | 0.73 | 1.54 |
| binary-trees, plain | 265 | 655 | 633 | 633 | 0.97 | 2.39 |
| list | 67 | 92 | 79 | 79 | 0.86 | 1.18 |
| graph | 96 | 167 | 122 | 121 | 0.72 | 1.26 |
| json | 122 | 230 | 230 | 224 | 0.97 | 1.84 |
| regex | 474 | 98 | 99 | 96 | 0.98 | 0.20 |

What this lane's own three changes give, against step 1: havlak 0.915, binary-trees 0.845, json 0.974, regex 0.968, deltablue 0.995, cd 0.998, graph 0.996.

**No program is slower.** All 45 programs of `lane10/sizes.txt` were counted before and after. Two move by more than 1% without a cause in the code: `parcels` and `set`. The same `parcels` binary gives 1,105 to 1,237 million from one run to the next (it hashes addresses), so its figures say nothing at this scale and it is left out of the table; `set` moved by +3.9%, +1.1% and -1.5% in three counts of builds that differ in nothing it runs.

**Times.** At the start, median of 7 runs, Dovy / C in ms: binary-trees 321 / 274, graph 466 / 410, parcels 722 / 376, richards 1,189 / 636, deltablue 513 / 469, havlak 412 / 303, cd 489 / 399 (a build overlapped the end of that run). **Not measured again after the changes:** the machine ran the test suites until the end of the session, and times taken beside them say nothing. The after-figures above are instructions only.

## 4. What was tested, and what was not

On this branch at `04ed2b0` (all five steps):

- `selfhost_lower` 4 of 4 and `selfhost_llvm` 3 of 3: the compiler in Dovy lowers and writes the same LLVM IR as the Rust one, the new helper included.
- Release-build conformance, with `DOVY_CONFORMANCE=required`: shards 0 to 19 of 24 passed. **Shards 20 to 23 did not run**: the session was cut.
- Development-build conformance, 24 of 24 shards with the leak check, on steps 1 to 3, **before** step 5. Not run again after the join.
- `lists_dropped_in_place` and `lists_lent`: same output from the compiler of the start and the new one, development and release builds, `DOVY_CHECK_LEAKS=1`, no leak.
- The MIR of both compilers compared on `lists_alone`, `fields_alone`, `inout_list_grown`, `raft_large_entries`, `close_inside_close`, the two new programs and binary-trees: the same.
- **Not run:** the memory proof (`cargo test --release -p dovy_mir --lib every_conformance`); `mixed_builds_run_as_specified`; the times.

On `release-0.5.7` at `2ce8342ea`, which holds this branch, asked for by the merge session:

- Leak check, development and release builds, on `field_taken`, `lent_results`, `lists_lent`, `lists_dropped_in_place`: exit 0, expected output, no leak.
- `release_builds_run_as_specified`, parts 0 to 29 of 60: see the top of this file.

A fault found and fixed on the way: with step 2 the compiler in Dovy refused `openapi_import` and `raft_large_entries` ("holds the lock ... may park"), because the in-place release named the drop function of a value that a `with` holds, which the marks leave out on purpose. Step 2 now takes the in-place way only where a mark exists, and both compilers ask the marks.

## 5. Tried, does not pay

- **The first block written into each `add`** instead of out of line: 1% better on four programs, but `graph` 2.9% slower (the functions that add grow and are inlined less). Out of line gives 0.4 to 0.8% and slows nothing.
- **The plain case tested before the jump table in the inline release:** no program changes by 0.1%.
- **A quick exit in drop functions for an object whose fields are all empty** (a leaf): plain binary-trees 1.0% slower. LLVM keeps the frame on the short way too, so only the branches are added.
- **The runtime's slow release** (`dovy_rt_release` to `destroy_one`) looks like 8% of havlak, but that is the program's own drop functions running under it; the runtime's part is under 1%.
- **Not tried, on purpose:** freeing a list's block by a size class computed from its room. One block that does not follow the rule would be put on the wrong free list and handed out too small. It would save about 55 of the 63 instructions a list free costs (4.3% of havlak, 2.1% of cd).

## 6. What is left, and where Dovy does more than C

- **Lists of lists** (`rows[w].add(v)`): havlak 4.7%, cd 4.2% (the program built as if no list were shared). The outer list is made unique (`reserve(.., 0)` in `lower/element.rs`) and the inner `add` tests again; the "alone" rules cover only lists of numbers. Needs: fields whose rows never leave the outer list, and the alone forms for the row. The next step for this lane.
- **Counting of holders** is what C does not do at all. Built with no counting and no freeing (an upper bound, and it misses some forms): plain richards 11.5%, havlak 13.7%, json 10.6%, deltablue 6.5%. In plain richards a store of a reference costs 7 to 8 instructions for the new holder and 9 to 12 for the old one.
- **Plain binary-trees**, 2.39 times C: making a node is 12 instructions from the pool plus 5 to fill it, taking it apart 39 (`drop$$Node`), against about 40 for C's `malloc` and `free` together. The rest is in `check` and `make` (stack test, overflow tests, the test of a failed call): lane 12.
- **richards** (best form), 2.44 times C: nothing of objects is left in it; index and overflow checks, lane 12.
- **A list freed** costs 63 instructions (`dovy_rt_free_dead` 14, `pool::dealloc` 49, which looks the size class up by address).

## Tools

- `lane10/ir.py OUT TAG=path/to/dovy ...`: builds every program of `lane10/sizes.txt` with each compiler and with C, counts instructions, four at a time, prints the ratio to the first compiler and `BAD` where an output differs.
- `lane10/shares.py BINARY`: made, freed, `drop$$` and the runtime's parts, for one program.
- `lane10/abl/clang`: the stand-in for clang of the speed-causes lane (from `handoff/speed-causes/abl`), which switches one kind of check off in the IR to price it.
