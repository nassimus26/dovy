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

Each in both compilers, in this order on the branch:

1. **Joined `compilers-after-057`** (`a4c3b5f`, not this lane's work): lists that one variable, field or `inout` parameter alone has skip the shared test and the empty-list test. It was not in `speed-joined`.
2. **Drop functions destroy in place** (`5ef5789`). A drop function that holds the only reference to a list, or to an element whose class is known exactly, releases the elements by a direct call and frees the block, where it called the runtime, which put the block on a work list. Only where the compiler's marks say what letting go runs; a value a `with` set is left to the runtime. Test `lists_dropped_in_place`.
3. **A list lent as it is stays its variable's alone** (`1bc247d`). Test `lists_lent`.
4. **The first block of a list comes from the pool** (`c1a61ef`), in a helper written into the program (`dovy.list.grow`), out of line.
5. **Joined `speed-joined`** at `1f4f095a` (`ccce154`), and again at `9f8d6a0d` (`df72c79d`), which brings the other account's work on counting (an object taken out of a field, results lent by functions).
6. **A list of lists that one field alone has is changed where it is** (`f74c6456`). `rows[w].add(v)` and `rows[w][i] = v` made the list of the rows unique before each change, a call of the runtime. Where nothing but the field refers to that list, the test is left out; the row itself is tested as before, so a row read out of the list is its reader's own. Test `rows_alone`.
7. **A value that holds lists, lent to a function that only reads it, keeps them its alone** (`0c2cdb9f`). Giving a value to a parameter counted as a copy, which ended "alone" for every list of its type and of the values in it: in cd one call `collide(map, ...)` did that to the lists of the whole tree. A parameter is never changed and what the function does with it is looked at in its own body, so the value is only lent; the call is refused where another argument or the receiver changes the variable, or a lambda takes it. Test `values_lent`.

Also on the branch, for the 0.5.7 release (see the top): the stack probe of development builds for Windows (`cb768afb`, `d3edf95f`) and the two GPU tests (`8cd91789`).

## 3. Before and after

Millions of instructions (callgrind), sizes of `lane10/sizes.txt`. "Start" is `b2f15321f`; "now" is `0c2cdb9f`.

| Program | C | Start | Now | Now / start | Now / C |
|---|---|---|---|---|---|
| richards | 754 | 2,886 | 1,742 | 0.60 | 2.31 |
| richards, plain | 754 | 3,579 | 2,310 | 0.65 | 3.06 |
| deltablue | 405 | 1,116 | 896 | 0.80 | 2.22 |
| havlak | 513 | 916 | 684 | 0.75 | 1.33 |
| cd | 737 | 1,250 | 1,102 | 0.88 | 1.50 |
| binary-trees | 265 | 561 | 399 | 0.71 | 1.50 |
| binary-trees, plain | 265 | 655 | 630 | 0.96 | 2.38 |
| list | 67 | 92 | 79 | 0.86 | 1.18 |
| graph | 96 | 167 | 121 | 0.72 | 1.25 |
| json | 122 | 230 | 217 | 0.94 | 1.79 |
| hashmap | 13 | 36 | 32 | 0.91 | 2.59 |
| knucleotide | 28 | 103 | 91 | 0.88 | 3.23 |
| map | 326 | 186 | 171 | 0.92 | 0.52 |
| regex | 474 | 98 | 92 | 0.94 | 0.19 |

**Whose work is what.** The joins bring much of this. Counted one step at a time:

| Step | Program | Before | After | |
|---|---|---|---|---|
| join of step 1 | richards | 2,886 | 1,842 | -36% |
| join of step 1 | deltablue, graph | 1,116, 167 | 917, 122 | -18%, -27% |
| this lane, steps 2 to 4 | binary-trees | 482 | 407 | -15.5% |
| this lane, steps 2 to 4 | havlak | 870 | 796 | -8.5% |
| this lane, steps 2 to 4 | json, regex | 230, 99 | 224, 96 | -2.6%, -3.2% |
| this lane, step 6 | havlak | 796 | 780 | -2.0% |
| second join of step 5 | richards, plain | 3,579 | 2,310 | -35% |
| second join of step 5 | havlak | 780 | 684 | -12% |
| this lane, step 7 | cd | 1,197 | 1,102 | -7.9% |

**No program is slower.** All 45 programs of `lane10/sizes.txt` were counted at the start and now: 25 are more than 1% faster, none is more than 1% slower. `parcels` is left out of the tables: the same binary gives 1,098 to 1,237 million from one run to the next (it hashes addresses), and once 1,529 while the machine was full.

**Times**, measured at the end on a quiet machine (4 cores, load about 1): `bench/compare.py --runs 7`, median of 7 runs in ms, with the spread of the runs. "Start" is the compiler of `b2f15321f`, "now" the one of `f2f6e229`, both on the same programs in the same run, taking turns.

| Program | Start | Now | C | Now / start | Now / C |
|---|---|---|---|---|---|
| richards | 1,168 (4%) | 857 (9%) | 617 (23%) | 0.73 | 1.39 |
| parcels | 708 (10%) | 531 (5%) | 372 (13%) | 0.75 | 1.43 |
| havlak | 390 (5%) | 313 (5%) | 296 (6%) | 0.80 | 1.06 |
| graph | 400 (10%) | 339 (18%) | 322 (17%) | 0.85 | 1.05 |
| deltablue | 474 (3%) | 419 (13%) | 442 (3%) | 0.88 | 0.95 |
| binary-trees | 320 (5%) | 302 (5%) | 271 (5%) | 0.94 | 1.11 |
| json | 133 (4%) | 127 (5%) | 117 (2%) | 0.95 | 1.09 |
| cd | 481 (4%) | 461 (5%) | 391 (3%) | 0.96 | 1.18 |

The plain programs, now only (the start compiler was not timed on them): richards 1,117, binary-trees 568, json 151. Where the spread is as large as the difference (graph and deltablue against C, binary-trees, json and cd against the start) the time says nothing, and the instruction counts above are the measure. In time Dovy is nearer to C than in instructions: C's instructions here are more costly each (richards: 2.31 times the instructions, 1.39 times the time).

## 4. What was tested, and what was not

On the branch at `df72c79d` (steps 1 to 6, with the second join):

- Development-build conformance: 24 of 24 shards, with the leak check.
- The memory proof (`cargo test --release -p dovy_mir --lib every_conformance`): passes.
- Release-build conformance: shards 0 to 6 of 24 passed, then I stopped the run to free the machine for the release's clock hang. On the branch before the second join (`04ed2b0`), shards 0 to 19 had passed.

On the branch at `0c2cdb9f` (step 7 added):

- `selfhost_lower` 4 of 4 and `selfhost_llvm` 3 of 3: the compiler in Dovy writes the same MIR and LLVM IR as the Rust one.
- The MIR of both compilers compared on `values_lent`, `rows_alone`, `lists_lent`, `lists_alone`, `fields_alone`, cd and havlak: the same.
- Step 6: the 84 conformance programs with lists of lists; step 7: the 275 with values that hold lists. Each in development and release builds with `DOVY_CHECK_LEAKS=1`: same output as expected and no leak (three `script_*` programs need `dovy` on the path and differ the same way with the compiler before the change).
- Full runs at `031a498a` (step 7 and its inventory line): development conformance 24 of 24 shards, the memory proof passes, release conformance 24 of 24 shards.
- `mixed_builds_run_as_specified` at the same commit: 24 of 24 shards.
- On the joined head (`f2f6e229`, `speed-joined` at `61e3eac7`; the run was at `863a3fd9`): development conformance 24 of 24 shards, the memory proof passes, `selfhost_lower` 4 of 4, and this lane's nine test programs give the same output with no leak. **Release conformance and the mixed builds were running on it when this was written; their last full pass is the one above, before the join.** The join changes nothing in the lowering.

A fault found and fixed on the way: with step 2 the compiler in Dovy refused `openapi_import` and `raft_large_entries` ("holds the lock ... may park"), because the in-place release named the drop function of a value that a `with` holds, which the marks leave out on purpose. Step 2 takes the in-place way only where a mark exists.

## 5. Tried, does not pay

- **The first block written into each `add`** instead of out of line: 1% better on four programs, but `graph` 2.9% slower (the functions that add grow and are inlined less). Out of line gives 0.4 to 0.8% and slows nothing.
- **The plain case tested before the jump table in the inline release:** no program changes by 0.1%.
- **A quick exit in drop functions for an object whose fields are all empty** (a leaf): plain binary-trees 1.0% slower. LLVM keeps the frame on the short way too, so only the branches are added.
- **The runtime's slow release** (`dovy_rt_release` to `destroy_one`) looks like 8% of havlak, but that is the program's own drop functions running under it; the runtime's part is under 1%.
- **Not tried, on purpose:** freeing a list's block by a size class computed from its room. One block that does not follow the rule would be put on the wrong free list and handed out too small. It would save about 55 of the 63 instructions a list free costs (4.3% of havlak, 2.1% of cd).

## 6. What is left, and where Dovy does more than C

Measured on `0c2cdb9f` by building with no counting and no freeing (an upper bound: it also leaves out the freeing that C does), and with no shared-list test:

| Program | Counting and freeing | Shared-list tests |
|---|---|---|
| binary-trees, plain | 37% | 0 |
| havlak | 16% | 2.9% |
| richards, plain | 11% | 1.0% |
| json | 9% | 3.1% |
| deltablue | 7% | 0.7% |
| cd | 2.6% | 0.4% (5.3% before step 7) |

- **Plain richards, 3.06 times C.** The walk `last = last.link` in `append` no longer counts (the other account's work). What is left in `append` is 160 of its 245 million instructions, a fixed cost each call: the old link of the packet let go, the packet counted for the link that takes it, and the result counted for the caller, which puts it into the field the argument came from. Removing it needs "the result is one of the parameters" to reach the caller. Not started: it is next to the other account's work on lent results, and should be agreed with it first.
- **havlak, 1.33 times C. Here Dovy does more than C.** The MIR of `findLoops` has one counted row left: `for other in others[pool[at]]` holds its row while it runs, because the loop changes `others[w]`, which the compiler cannot show to be another row (the program knows it is; C just reads on). `for v in back[w]` is already lent, with no counting. The rest of the 16% is freeing, which C does too: `pool::dealloc` and `dovy_rt_free_dead` are 5% of the program.
- **Shared-list tests are at their end.** After step 7 all that are left cost 3% in havlak and json, and under 1% elsewhere. In havlak they are the rows themselves (`rows[w].add(v)`): the row is tested for a second holder, rightly, because a row can be read out. Leaving that out needs "no row of this field is ever held elsewhere", a rule as delicate as step 6 for 3% at most. **Not built.**
- **parcels, 1.43 times C in time, is not an object program.** 31% of its instructions are in `plan`, arithmetic over a list of values with index and overflow tests; most of the rest reads and writes text. Lane 12.
- **Plain binary-trees, 2.38 times C:** making a node is 12 instructions from the pool plus 5 to fill it, taking it apart 39 (`drop$$Node`), against about 40 for C's `malloc` and `free` together. The rest is in `check` and `make` (stack test, overflow tests, the test of a failed call): lane 12.
- **A list freed** costs 63 instructions (`dovy_rt_free_dead` 14, `pool::dealloc` 49, which looks the size class up by address). Giving the size from the compiler would save the look-up, about 15 of the 63: under 1% of havlak, the program that frees most lists. **Not built: does not pay.**

## Tools

- `lane10/ir.py OUT TAG=path/to/dovy ...`: builds every program of `lane10/sizes.txt` with each compiler and with C, counts instructions, four at a time, prints the ratio to the first compiler and `BAD` where an output differs.
- `lane10/shares.py BINARY`: made, freed, `drop$$` and the runtime's parts, for one program.
- `lane10/abl/clang`: the stand-in for clang of the speed-causes lane (from `handoff/speed-causes/abl`), which switches one kind of check off in the IR to price it.
