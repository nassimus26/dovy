# 27. Performance goals and benchmark gates

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked** and **normative**. A release that misses a target of this chapter is not a release.

## 27.1 The rule

Dovy's lead domains are AI, mathematics and web services. In each of them, a Dovy program written in the plain, readable style of this specification must run at least as fast as the same program in the fastest widely used language of that domain, and faster than the most used virtual-machine and interpreted languages in their best production configuration. If it does not, the language has failed at its purpose, and the gap is treated as a release-blocking defect, not as a known limitation.

Three consequences shape the rest of the specification:

- **Readable code is the fast code.** The targets are measured on idiomatic programs, not on hand-tuned ones. A feature whose idiomatic use is slow is redesigned until it is not.
- **No second language for speed.** Hot paths, numeric kernels and GPU kernels are written in Dovy. Vendor-tuned libraries are called directly, at their native speed, with no runtime or interpreter in between.
- **Measured, not claimed.** Every target below is checked by the benchmark gates of 27.9 on every release, and the results are published, including the losses.

## 27.2 Targets

"Reference" means the fastest widely used implementation of the same benchmark program in C, C++ or Rust, compiled with the best stable compiler and flags. "Managed stacks" means the most used virtual-machine and interpreted languages of the domain, run in their best production configuration: latest stable runtime, tuned collector, warmed up, with their fastest native libraries.

| Area | Metric | Target |
|---|---|---|
| Scalar code | Geometric mean over the general suite, release build | Within 1.1x of reference; no single benchmark worse than 1.5x |
| Whole small programs | Geometric mean over the apps suite (an interpreter, a ray tracer, a log report), release build | Within 1.1x of reference; no single benchmark worse than 1.5x |
| Numeric loops over value types | Geometric mean over the numeric suite | Parity with reference (within 1.05x) |
| SIMD | `Simd<T, N>` code against reference code using intrinsics | Parity (within 1.05x) |
| Auto-vectorized loops | Plain loops of 14.5 against the same loops in reference | Parity (within 1.05x) |
| CPU tensors | Matrix products, convolutions, reductions | At least 95% of the fastest BLAS-based library on the same machine |
| CPU tensors | Chains of element-wise operations | At least 2x faster than eager tensor libraries, through fusion (27.6) |
| GPU | Matrix products, convolutions, attention | At least 95% of the vendor library (cuBLAS, cuDNN, Metal Performance Shaders, rocBLAS) |
| GPU | Kernels written with `@Kernel` | Within 1.15x of the same kernel hand-written in CUDA C++ or Metal Shading Language |
| Training | Step time on the reference models of 27.9 | At least equal to the leading eager frameworks on the same GPU; lower host overhead per step |
| Training | Peak memory of a training step on the reference models of 27.9, same batch size and precision | At most 70% of the leading eager frameworks without checkpointing; the largest batch that fits on the same device at least 1.4x theirs |
| Inference | Latency of the reference models, batch 1, CPU and GPU | Lower than the leading frameworks' eager mode; at least equal to their compiled mode |
| Web | Plaintext, JSON, single query, multiple queries, fortunes, updates | Within 10% of the fastest framework in C, C++ or Rust on every test; at least 3x the throughput of managed stacks |
| Web | p99 latency at 75% of peak load | At most the reference; at most a third of managed stacks |
| Web | Memory of an idle service; per open connection | Under 10 MB; under 4 KB |
| Startup | A web service to its first served request | Under 10 ms native; under 5 ms for a WebAssembly module on an edge runtime |
| Memory | Peak resident memory against managed stacks on the same workload | 2x to 5x lower |
| Concurrency | Fiber spawn; context switch; committed memory of an idle fiber | Under 200 ns; under 50 ns; 4 KB |
| Data | JSON parsing and writing with `@Derive(Json)` | At least the fastest reference library that produces typed structures |
| Builds | Dev-build incremental rebuild of a 100,000-line project | Under 1 s |

The targets apply on every tier-1 native target. On WebAssembly the scalar, numeric and SIMD targets apply against reference code compiled to the same WebAssembly target.

## 27.3 The release backend

- **LLVM at full optimization** for release builds, as in [chapter 23](23-targets-and-execution.md). Cranelift is used only where build speed matters more than peak speed: dev builds, the REPL and hot reload. Tensor graphs and GPU kernels go through MLIR in every build ([21.8](21-implementation.md#218-three-backends-one-behaviour)).
- **Whole-program optimization by default.** A release build sees every package from source and optimizes across them, with link-time optimization over the bound C libraries where their bitcode is available.
- **Monomorphization.** Generic code is specialized per type in release builds. `dyn` and trait objects are devirtualized when the compiler can see every implementation, which closed hierarchies and whole-program builds make common. Implemented for calls through a trait type: when the method tables of that trait type in the program name at most four functions for the member, the release build compares the table's address with each and calls the match directly, where it is inlined; any other address goes through the table.
- **Checks proven away.** Integer arithmetic is checked for overflow (chapter 2), and a release build removes each check it can prove never fails. It gives the optimizer what the language guarantees and machine code does not show: a list's count is between 0 and 2^56, and a local that only ever receives values that are not negative (a loop counter, a count, checked sums and products of such) is not negative. Sums of loop indices then need no check.
- **Profile-guided optimization.** `--pgo profile.data` uses a recorded profile. `--pgo auto` runs the project's own benchmarks ([chapter 19](19-testing.md)) to record one, so every project gets PGO with no extra step. Recordings from production, taken by `dovy profile` or the always-on flight recorder ([20.9](20-debugging.md#209-profiling)), are accepted as well.
- **Post-link layout.** `--layout-opt` reorders functions and blocks of the final binary using the profile.
- **CPU selection.** `--cpu native`, named baselines such as `x86-64-v3` and `armv9`, and `@MultiVersion` for functions that choose their instruction set at startup.

**Status:** release builds compile with LLVM at full optimization within each program, with stack traces identical to dev builds ([21.8](21-implementation.md#the-backend-interface)). `--explain` is described in 27.4. PGO works with recordings: `--pgo record` builds a program that writes a profile each time it runs (into `target/pgo` in a project, `<name>.pgo` beside a single file), and `--pgo <path>` (that directory, a `.profraw` or a `.profdata`) merges the recording with `llvm-profdata` and optimizes with it. A function changed since the recording is optimized without its profile, with a warning. `--pgo auto` waits for `dovy bench`, and recordings from `dovy profile` and the flight recorder for those tools. Whole-program optimization across bound C libraries, post-link layout and CPU selection come later in Phase 2, step 1.

## 27.4 Checks that cost nothing in hot loops

Safety is not traded for speed. The compiler removes the cost instead, and reports what it could not remove.

- **Bounds checks** are removed when the index is provably in range: loops over `0..<x.count`, `for x in list`, ranges checked by `require`, slices of known length. A check that remains in a loop is hoisted before the loop when possible.
- **Indices that run with the loop.** In an innermost `for j in a..<b` loop, an index that is `j`, `e + j`, `j + e` or `j - e`, where `e` is made of literals and of variables the loop does not assign with `+`, `-` and `*`, is in range in every turn exactly when it is in its first and last: `c[i * n + j] = c[i * n + j] + x * b[k * n + j]` for a matrix kept in one list. The compiler tests that once, before the loop, for every such `list[index]` the body reads or writes on lists the body only uses through their elements and `count`, and writes the loop twice: without those index checks and without overflow checks on those indices, which is the loop the optimizer vectorizes, and as written. When the test does not hold (an index would leave the list, or `e` itself would leave `Int`) the loop as written runs, so the failure comes at the same turn after the same effects. The test computes `e` without failing, and counts as held only when `e` and everything it is made from stay below 2^52 either way (`run/loop_index_proven.dovy`; a 300 by 300 matrix product went from 3 times C's time to C's). Rows of a list of lists count as such lists: in `next[i][j] = (grid[i - 1][j] + grid[i + 1][j] + grid[i][j - 1] + grid[i][j + 1] + grid[i][j]) / 5`, with `i` fixed for the loop over `j`, each row `grid[e]` is found once before the loop, after testing without failing that `e` is in range and that the loop has a turn to run. A list of lists the body only reads lends its rows for the loop. One it writes must be named in the body only as `rows[e][..]`, so that no other list can come to share a row during the loop; the rows are then made their blocks' only users before the loop, as the first write would have, and written in place (`run/element_lists.dovy`; a five-point stencil over a 1000 by 1000 grid of `Int` went from not compiling to 1.3 times C's time, and reading such a grid from 20 times C's time to under 2). The same holds for the loop written `while j < n { ...; j += 1 }`, with `n` a literal or a variable: when `j` is an `Int` variable that only that last statement changes, the body does not assign `n` and has no `continue`, it is the loop `for j in j..<n` on `j` itself, which keeps the value the loop as written leaves in it, at a `break` too (`run/counted_while.dovy`). The index and the list need not be written in the loop itself. An index may be the call of a function whose body is one expression of the same kind, `fun at(n: Int, i: Int, j: Int): Int { return i * n + j }`, or of such a method of a value, and may read a field of a value the loop does not change (`i * m.n + j`). The list may be a field of such a value, `m.cells[i * m.n + j]`, or be read by a function or a method of a value whose body is that one read, `m.get(i, j)` with `fun get(i: Int, j: Int): f64 { return cells[i * n + j] }`: the call is then the read itself. These lists are only read through such forms, and a helper is looked through when each argument is the loop's variable plus a steady value or a value the loop does not change, so that calling it does nothing but compute its result; helpers may call helpers, three deep, and a steady value holds at most sixteen terms. A matrix product whose elements are read through `at`, through a `Matrix` value's fields or through its `get` took 2.1 to 2.7 times the time of the one written in place, and now takes the same time (`run/index_helpers.dovy`).
- **`for` in generic code.** In `fun total<C: Iterable<Int>>(xs: C): Int`, `for x in xs` is written with the cursor that `iterator()` gives, a call of `next()` for each element ([28.2](28-collections-and-streams.md)). Functions are made for each type they are used with, and in the one made for a `List` that loop is the loop over the list itself: the same elements in the same order, those of the list as it was when the loop started, with no cursor and no call. Summing a million `Int` through such a function took 2.7 times the time of the function written for `List<Int>`, and now takes the same (`run/generic_for.dovy`). Other collections, and a value of type `any Iterable<T>`, go through their cursor as before.
- **Overflow checks** are removed by range analysis and hoisted out of loops the same way. The explicit wrapping and saturating operations of `math` have no checks.
- **Loops whose integers stay small.** In `while j < n { sum += weight(i, j) * v[j]; j += 1 }` with `fun weight(i: Int, j: Int): f64 = f64((i + j) * (i + j + 1) / 2 + i + 1)`, every integer is made of the loop's variable, of variables the loop does not change and of literals, with `+`, `-`, `*` and division or remainder by a literal above zero. When those variables are all at least 0 and below a power of two that the expressions themselves decide (2^29 here), no operation of any turn can leave `Int`. The compiler tests that once before the loop, with one comparison for each variable and for the loop's end, and writes the loop twice: one copy whose integer operations are not checked, and the loop as written, which runs when the test does not hold and fails where the program says. The loop is `while j < end { ...; j += 1 }` with `end` a variable, a literal or a list's `count`; its statements are `let`s and assignments to `f64` variables; its expressions are those integers, `f64` arithmetic and conversions, elements of lists of `f64`, and calls of functions of `Int` and `f64` whose whole body is such an expression of their parameters, which the unchecked copy writes in place (`run/small_loops.dovy`; a loop summing such weights went from 0.15 s to 0.11 s, and when a division sets the pace, as in spectral-norm, the time stays the same).
- **Ranges of a list's elements.** A function that fills a local `List<Int>` itself knows what is in it: a list that starts as a literal, that only `add`, `xs[i] = v` and a literal assigned whole change, and that is otherwise read by `for` and by methods that cannot change it. Its elements lie in the range of the values added, computed from intervals over the function's own `Int` variables (a remainder by a constant, a loop's bounds, sums and products of those). Arithmetic on the elements that cannot leave `Int` for that range is not checked. A list passed `inout`, captured by a lambda that changes it, changed by another method, or received from a call has no such range, and its elements are checked as before.
- **Counts.** `var inside = 0` and then `inside += 1` in a `for` loop over `0..<n` or over a list: when a variable starts at a literal `c` from 0 up, changes only by one `+= 1` in the body of one such loop (in no loop nested in it), is not captured, not `inout` and not passed `inout`, and is declared in the loop nest the loop is in, it grows by one at most once a turn, and a range starting at a literal of at least `c` (or a list) has at most `Int.max - c` turns. Its add is not checked: the check could never fail, and while it was there it kept a branch the optimizer could otherwise turn into a conditional add. In the `montecarlo` benchmark, where two such counts sit in `if`s that random points take a third and three quarters of the time, the loop went from 1.42x the C reference's time to 0.97x (`run/bounded_counters.dovy`).
- **Reference counting** never touches value types that hold no class references, so loops over `List<f64>`, `List<Point>` or a `Tensor` do no counting at all. For classes, borrow inference makes parameters and loop variables borrowed, increments and decrements of the same object cancel, and an object confined to one fiber uses a non-atomic count. Atomic counts are used only for objects shared across fibers.
- **Text grown in a loop.** `s += x` and `s = s + x` on a String variable of the function alone (not captured, not `inout`) do not copy `s` each time. When nothing else holds the string's block and the block has room after its bytes, `x` is copied there and the new value is the same block with a greater length; otherwise the new block is made with room for as much again. A string that shared the old value keeps reading the bytes it held, which nothing changes. A loop of `n` appends therefore copies each byte a bounded number of times: 200,000 appends of a short piece went from 32 s to 15 ms. `StringBuilder` stays the tool for text built by several functions (`run/string_append.dovy`, benchmark `append`).
- **Preemption checks.** A fiber can be suspended at a loop's turn ([11](11-concurrency.md)). A program that starts no fiber has no such checks at all. In one that does, a counted loop (`for i in a..<b`, `for x in list`) makes its check once every 1,024 turns and not at each turn: the turns between two checks form an inner loop with nothing in it but the body, which the vectorizer treats like the loop of a program without fibers. `while` loops and inclusive ranges keep one check per turn.
- **Reuse.** A value or object that is dropped and rebuilt with the same shape reuses its memory in place, so functional updates in a loop do not allocate.
- **Cycle collection** runs per fiber, off the hot path, and never over value types.
- **One lookup per update.** `counts[word] = (counts[word] ?? 0) + 1` reads and writes the same entry. When the map is named by a plain name, the key is a name or a literal, and the right side reads the map only as that same `map[key]`, through operators, names, literals and other indexing, the compiler checks it as `counts.update(word) { old -> (old ?? 0) + 1 }`, which finds the entry once. The meaning is unchanged: the old value is read before the new one is computed, and a failure while computing it leaves the map as it was.
- **No copy for a read during a write.** Copy on write copies a collection that something else still holds. A value that is held only to be read during a call, such as `self` while `xs[i] = width(xs.count)` computes its right side, is not kept past what it is read for when the call cannot change anything the caller holds, so the write that follows finds the list unique and does not copy it.

`dovy build --release --explain` writes a report, per function, of every check and reference-count operation that remains inside a loop, every loop that was not vectorized with the reason, and every allocation in a loop. The lint `perf-hot-loop` turns each of these into a warning in functions marked `@Hot` or listed by the profile.

**Status:** `--explain` writes `<name>.explain.txt` beside the executable, by file and line with the source's function names: each call inlined or not inlined (with the reason and the cost against the limit), and each loop or block vectorized, unrolled or not (with the vectorizer's reason). It reads LLVM's optimization record, so a dev build reports on its `@Optimize` functions, and a dev build with none says how to get a report. The report also lists, by line, every check (overflow, index, division, conversion and the others), reference-count operation (retain, release, weak) and allocation (objects, list growth, new strings) that the optimizer left inside a loop, with the library function it came from when it was inlined, and counts them at the top. They are read from the optimized module: a block is in a loop when it is on a cycle of its function, and a check counts when the branch to its failure is. `@Hot` makes each of them in the function's loops, and in the loops of functions inlined into it, a `perf-hot-loop` warning in release builds; with `--pgo`, so does every loop nest that ran at least as often as the profile's hot threshold (the count covering 99% of the run). The module is optimized to IR and then compiled with the optimizer off when it is read, which gives the same machine code as one step. Profiles now name a module's internal functions after the module rather than the build's scratch directory, so their counts reach the build that uses them (before, only public functions had any).

## 27.5 SIMD: portable vectors, first class from the first release

`Simd<T, N>` is a stable part of the standard library from the first release that has an LLVM backend. It has no incubation or experimental stage. It is portable: the same code compiles to SSE, AVX2 and AVX-512 on x64, to NEON and SVE on arm64, and to `simd128` on WebAssembly.

```kotlin dovy
import math.simd.{Simd, Mask}

fun dot(a: List<f32>, b: List<f32>): f32 {
    require(a.count == b.count)
    var acc = Simd<f32, auto>.splat(0.0)
    for (x, y) in a.lanes(acc).zip(b.lanes(acc)) {     // full vectors, then a masked tail
        acc = x.fma(y, acc)
    }
    acc.sum()
}

fun clampAll(xs: inout List<f32>, lo: f32, hi: f32) {
    for (i, v) in xs.lanes(Simd<f32, auto>.splat(0.0)).indexed() {
        xs.storePartial(i, v.max(Simd.splat(lo)).min(Simd.splat(hi)))
    }
}
```

- **Types.** `Simd<T, N>` for any numeric `T`, `f16` and `bf16` included, and power-of-two `N`, and `Mask<N>` for lane conditions. Half-precision lanes use the native instructions where the target has them (AVX-512 FP16, Armv8.2 FP16, BF16 dot products) and widen to `f32` otherwise. `N = auto` picks the widest efficient width of the target, including the scalable widths of SVE. It depends on the target and `--cpu` only, never on the build mode, so a program's results (the order of a reduction's additions follows the lane count) are the same in dev and release builds.
- **Operators.** The arithmetic, bitwise and comparison operators of [chapter 14](14-numerics-and-ai.md) apply lane by lane. A comparison returns a `Mask`, and `mask.select(a, b)` chooses lanes.
- **Operations.** `load`, `store`, masked `loadPartial` and `storePartial`, `gather`, `scatter`, `shuffle`, `fma`, `min`, `max`, `abs`, `sqrt`, conversions between lane types, widening dot products of 8-bit integers into 32-bit lanes (`dotAccumulate`, on VNNI, SDOT and `simd128` relaxed dot products) for quantized vectors, and reductions `sum`, `product`, `reduceMin`, `reduceMax`, and `any` and `all` on masks.
- **`fma` is fused.** `x.fma(y, acc)` computes `x * y + acc` in each lane with a single rounding, the fusedMultiplyAdd of IEEE 754, on every target and in every build mode, so its result does not depend on the machine: a target without a fused instruction computes it in software. A multiply and an add written separately are never fused by the compiler, since that would change their results. Reductions run in lane order, so `sum` gives the same bits everywhere.
- **Iteration.** `list.lanes(like)` yields vectors as wide as `like`: full vectors and then one masked tail, so loops need no separate scalar tail. In the tail, the inactive lanes hold the operation's identity and never touch memory: a masked load reads nothing beyond the list and gives zero, a masked store writes nothing, an arithmetic operation cannot fail or trap in an inactive lane, and a reduction skips inactive lanes (`sum` adds 0, `product` multiplies by 1, `min` and `max` ignore them, `any` sees false, `all` sees true). A loop over `lanes` therefore gives the result of the scalar loop over the same elements, up to the order of floating-point additions, which is fixed by the lane count. Like every `for` loop over a list, it sees the list as it was when it started; when the body changes the list only by storing at the lanes it is at, `xs.storePartial(i, ...)` as in `clampAll`, the lanes still to come are the same either way, so the compiler reads the list itself and the store copies nothing.
- **Mathematics.** `math` functions such as `exp`, `log`, `sin` and `tanh` accept `Simd` values and use vectorized implementations.
- **Auto-vectorization** stays the default for plain loops (14.5). `Simd` is for code the compiler cannot vectorize on its own, and `--explain` says when that is the case.

**Status:** `Simd<T, N>` and `Mask<N>` are implemented in dev, release and mixed builds and in the reference interpreter, for any integer or floating-point lane type, `f16` and `bf16` included, and a power-of-two `N` up to 64. Implemented: `Simd.splat`, `Simd.of(array)`, `Simd.load` and the masked `Simd.loadPartial`, `list.store` and the masked `list.storePartial`; the operators `+`, `-`, `*`, `/`, `%` and unary `-` through the operator traits, and on integer lanes `&`, `|`, `^`, `~`, and `<<` and `>>` by an `Int` count, checked against the lane's width (`run/simd_bits.dovy`; on float lanes they are compile errors); `fma`, `min`, `max`, `abs`; the reductions `sum`, `product`, `reduceMin` and `reduceMax`, in lane order; the comparisons `lt`, `le`, `gt`, `ge`, `eq` and `ne`, giving a `Mask`, with `<`, `<=`, `>` and `>=` written as operators through the prelude's `Compare` trait (`run/simd_compare.dovy`); and on masks `Mask.firstN(n)` for a tail, `select`, `any`, `all`, `trueCount`, `&`, `|`, `^` and `~`. Each operation is written out lane by lane in straight-line code over fixed offsets, with no index checks, and release builds turn it into the target's vector instructions (on x64, packed SSE `mulps`, `addps`, `minps` and `maxps` for the dot product and clamp of the conformance test `simd.dovy`). Lanes keep the meaning of the scalar operation: integer lanes fail on overflow. `fma` is fused on `f32` and `f64` lanes in every build mode and in the reference interpreter: MIR has a fused multiply-add (`Fma`), which LLVM emits as `llvm.fma` (one `vfmadd` where the target has it, the C library's `fma` otherwise), Cranelift as its `fma` instruction, and the interpreter as `mul_add` (`run/simd_fma.dovy`). On `f16` and `bf16` lanes it is still a multiply then an add, rounded twice, a recorded deviation ([25.10](25-semantics.md#2510-conformance-suite)). The types are in the prelude until the standard library's packages exist, so `import math.simd` is not needed yet. MIR has a vector type (`Vec(lane, n)`): a view of a `Simd`'s lanes in memory, never a local, assigned whole from vectors of the same type or a splat. Splats, loads and copies of every lane type but the halves, and float `+`, `-`, `*`, `/`, unary `-` and `fma`, are lowered to it; integer arithmetic stays lane by lane, because each lane is checked for overflow. The release backend emits LLVM vectors (`<4 x double>`), so a `Simd` held across a loop stays in a vector register instead of becoming one scalar per lane; Cranelift and the reference interpreter work on it lane by lane, and the MIR verifier checks that a vector operation cannot fail and proves it lane by lane. The `Simd` dot product went from 1.28x its C reference to 0.88x to 1.00x. `list.lanes(like)` iterates over a list by vectors, with `zip` and `indexed` (`run/simd_lanes.dovy`), as fast as the hand-written loop over `loadPartial`; its tail is zero past the end of the list, so a reduction of the tail still sees those lanes (a recorded deviation). `store` and `storePartial` check the range once and write one vector, and an `indexed()` loop whose body changes its list only by storing at its own `i` (with no lambda capturing the list's variable) reads the list in place instead of copying it at the first store (`run/simd_live_lanes.dovy`): the `clampAll` above, the benchmark `simd-clamp`, went from 6.5x its C reference to 0.79x. `N = auto` fills 16 bytes (SSE, NEON), 32 where `--cpu` names a processor with AVX2 (`x86-64-v3`, `native` on such a machine), and 64 where it names one that runs AVX-512 at full clock (`x86-64-v4`, Zen 4 and later, Intel from Sapphire Rapids; earlier AVX-512 processors such as `skylake-avx512` keep 32): `Simd<f32, auto>` has 4, 8 or 16 lanes, `Simd<f64, auto>` 2, 4 or 8; a generic lane type cannot be `auto`. A static member is called with the type's arguments written, `Simd<f32, auto>.splat(0.0)` (`run/simd_auto.dovy`). A scalar on the right of `+`, `-`, `*` and `/` applies to every lane, `v * 2.0`, through a second implementation of each operator trait (`Mul<T, Simd<T, N>>`, [4.7](04-type-members.md#47-extending-a-type); `run/simd_scalar.dovy`). A scalar on the left, `2.0 * v`, works through the prelude's `extend<T, N: Int> T : Mul<Simd<T, N>, Simd<T, N>>` and its `+`, `-` and `/` counterparts, a number literal taking the lane type (`run/extend_traits.dovy`). `Simd.gather(list, indices)`, `list.scatter(indices, v)` (lane order, so the last of two equal indices wins; every index is checked before anything is written), `v.shuffle(order)` with an `Array<Int, N>` of lanes, `v.convert<U>()`, which converts each lane as `U(x)` does and fails when a lane loses its value, and `acc.dotAccumulate(a, b)` on `Simd<i32, N>` with two `Simd<i8, 4N>` are implemented (`run/simd_gather.dovy`; an index outside the list or the vector fails). `dotAccumulate` is computed with the target's instructions in a release build: one `vpdpbusd` where the processor chosen with `--cpu` has VNNI (128, 256 or 512 bits), `sdot` on Arm processors that have it, and elsewhere 16-bit products added in pairs, which the baseline targets compile to their multiply-and-add instructions. The result is the lanes' sums exactly: `vpdpbusd` multiplies unsigned bytes by signed ones, so 128 is added to each byte of `a` and 128 times the sum of the bytes of `b` taken off each lane; and when a lane of the accumulator is within 65536 of an end of `i32`, the most four products add up to, the lanes are computed one by one as the method is written, which fails if a sum leaves `i32` (`run/simd_dot_exact.dovy`, and the same program built with `--cpu native` in the compiler's tests). The quantized dot product of the suite (`quantized-dot`, 64 bytes a step) takes 0.91x of the time of C's loop at the baseline, and with `--cpu native` on a processor with AVX-512 VNNI 0.78x of C's built with `-march=native`; written lane by lane it took about 150 times that. The `simd128` relaxed dot product comes with the WebAssembly target. A byte vector of the wrong width fails when called instead of at compile time, until the type system can state `M = 4N`. Still to come: SVE's scalable widths for `auto` (Arm targets take 16 bytes), and fused `fma` on half-precision lanes; `sqrt` and the other `math` functions, which come with the `math` package; and the benchmark gate of 27.1.

## 27.6 Tensors

`Tensor<T>` is part of 1.0, in the `tensor` package described in [chapter 14](14-numerics-and-ai.md#147-native-tensors).

- **One type for CPU and GPU.** A tensor lives on a device: `Tensor.zeros([1024, 1024], on = gpu)`. Operations run where their operands are; moving data is explicit with `x.to(device)`.
- **Fusion.** Chains of element-wise operations and reductions are fused into one loop on the CPU and one kernel on the GPU, with no temporaries. The fusion is done at compile time where the expression is visible, by the MLIR backend ([21.8](21-implementation.md#how-the-mlir-path-works)). For a graph built dynamically, a small planner at run time composes precompiled kernels on the CPU, so the shipped program generates no machine code; on a GPU, the fused kernel is compiled by the vendor's driver, as GPU code always is ([23.1](23-targets-and-execution.md#where-compilation-at-run-time-does-appear)).
- **Horizontal fusion.** Independent operations of the same kind in one step, such as the small heads of a multi-task model or the per-layer updates of an optimizer, are batched into one kernel when their shapes allow it, so many small operations cost one launch.
- **Ragged tensors.** `RaggedTensor<T>` ([14.7](14-numerics-and-ai.md#147-native-tensors)) is fused like a dense tensor, and attention over it skips the padding a dense batch would carry.
- **Vendor libraries for the heavy operations.** Matrix products, convolutions and attention call the best library for the device: an optimized BLAS on the CPU, cuBLAS and cuDNN on NVIDIA, rocBLAS and MIOpen on AMD, Metal Performance Shaders on Apple, and oneDNN where it is faster. They run at the library's own speed: buffers are passed directly, with no copies and no wrapper runtime.
- **Zero-copy exchange.** Tensors share memory with other frameworks through DLPack and the buffer protocol, on the CPU and on the GPU.

## 27.7 GPU programming

GPU support is first class. Kernels are written in Dovy, read like ordinary Dovy, and are compiled by the same compiler.

```kotlin dovy
import gpu.{Device, GpuSlice, Kernel, thread}

@Kernel
fun saxpy(a: f32, x: GpuSlice<f32>, y: inout GpuSlice<f32>) {
    let i = thread.global.x
    if i < x.count { y[i] = a * x[i] + y[i] }
}

fun main(): Result<Unit> {
    let dev = Device.best()?                         // CUDA, ROCm, Metal, Vulkan or WebGPU
    let x = dev.upload(xs)?
    var y = dev.upload(ys)?
    saxpy.launch(on = dev, threads = xs.count)(2.0, x, &y)?
    print(y.download()?.take(4))
    Ok(())
}
```

- **One kernel language, every vendor.** A `@Kernel` function is compiled through MLIR ([21.8](21-implementation.md#how-the-mlir-path-works)), and LLVM's GPU code generators where they are the last step, to PTX for CUDA, to AMDGPU code for ROCm and to SPIR-V for Vulkan. For Metal and WebGPU, the SPIR-V is translated to Metal Shading Language and to WGSL at build time. The kernel is embedded in the binary for every enabled backend, and `Device.best()` chooses at run time.
- **What a kernel may use.** Value types, `Simd`, `Array`, `math` functions, `GpuSlice` and shared memory through `gpu.shared<T>(n)`. Allocation, class references, fibers and I/O are compile errors inside a kernel, so a kernel can never hide a slow path.
- **Control.** `thread`, `block` and `grid` indices, `gpu.sync()`, atomics, warp and subgroup operations, tensor-core matrix operations where the device has them, and streams for overlapping copies and kernels.
- **Launch graphs.** `dev.capture { step(batch) }` records the kernels, copies and collectives of a block once and returns a `LaunchGraph` that `graph.replay(...)` runs again with one call, through CUDA graphs, Metal indirect command buffers or Vulkan secondary command buffers, and as a recorded sequence elsewhere. A replay may change the contents of buffers but not their shapes; a block whose shapes change is captured once per shape.
- **Libraries.** The `gpu` package binds the vendor libraries of 27.6 and NCCL for multi-GPU collectives. Any other GPU library is bound through the C interop of [chapter 15](15-interop.md), and its device buffers are usable as `GpuSlice` directly.
- **Debugging and profiling.** Kernels carry debug information; `dovy profile` shows kernel times next to CPU time and exports to the vendor profilers.

| Backend | Platforms | Status |
|---|---|---|
| CUDA | Linux and Windows, x64 and arm64 | Tier 1 |
| Metal | macOS arm64 | Tier 1 |
| Vulkan compute | Linux and Windows | Tier 1 |
| WebGPU | `wasm32-web` | Tier 1 |
| ROCm | Linux x64 | Tier 2 |

## 27.8 Automatic differentiation

`@Differentiable` is part of 1.0. The compiler differentiates functions as a source transformation on its intermediate representation, before optimization, so the derivative is optimized together with the original code and runs as compiled code, with no tape interpreter.

```kotlin dovy
import math.diff.{valueAndGrad}

@Differentiable
fun loss(w: Tensor<f32>, b: Tensor<f32>, x: Tensor<f32>, y: Tensor<f32>): f32 {
    let pred = (x @ w + b).relu()
    ((pred - y) ** 2).mean()
}

let (l, (dw, db)) = valueAndGrad(loss, wrt = (0, 1))(w, b, batch.x, batch.y)
w -= rate * dw
b -= rate * db
```

- **Modes.** Reverse mode with `grad`, `valueAndGrad` and `vjp`; forward mode with `jvp`.
- **Reusable pullbacks.** `vjp(f)(x)` returns the value and a pullback. The pullback keeps what the backward pass needs and can be called several times with different cotangents without running the forward pass again, which gives per-task gradients over shared layers from one forward pass (gradient surgery, GradNorm). `jacobian(losses, wrt = ...)` gives the gradient of each of several outputs at once, batched into one backward pass where the compiler can.
- **What it differentiates.** Scalars, `Simd`, value types made of differentiable fields, and tensors on any device; through `if`, `match`, loops, recursion and calls to other differentiable functions.
- **Custom derivatives.** `@Derivative(of = f)` supplies a derivative by hand, for numerical stability or to call a fused vendor kernel.
- **Memory.** Because the backward pass is compiled, not recorded on a tape, the compiler knows the whole training step and plans its memory ahead of time:
  - **Only what the backward pass reads is kept.** Each forward value is kept only if some derivative needs it, and freed at its last use in the backward pass; values a derivative can recompute cheaply (activations of element-wise operations, normalization statistics) are recomputed instead of stored.
  - **Checkpointing under a budget.** Given a memory budget for the step (`@MemoryBudget`, or the `memory` package's budget of 17.10), the compiler picks which activations to store and which to recompute so the step fits, minimizing the added compute; `@Checkpoint` forces it for a call.
  - **One plan for the step.** Tensors whose lifetimes do not overlap share storage, from an arena laid out once per input shape, so a step allocates nothing and memory does not fragment.
  - **In place where it is safe.** An update is done in place when the compiler can prove no one else holds the tensor (reference count 1, 10.3), in the forward pass, the backward pass and the optimizer.
  - **The optimizer inside the backward pass.** A parameter's update is applied as soon as its gradient is complete, and the gradient freed, so the gradients of the whole model never exist at once.
  - **No gradient that is not used.** Gradients are computed only for the values asked for: frozen parameters and inputs cost nothing in the backward pass.
  - **Fused backward kernels.** The derivative of a fused chain of operations is itself fused, so intermediate gradients stay in registers instead of memory.
- **Training library.** The `ml` package provides layers, losses, optimizers, data loading on fibers, mixed precision, distributed data parallelism over NCCL, and model files in safetensors and ONNX.

**Status:** reverse mode is compiled for `@Differentiable` functions of `f64` or `f32` parameters, or `Tensor`s of them (and `Int` parameters, constants with no gradient, left out of the gradients' tuple), returning one of those types, whose bodies are `let`s, `var`s with their assignments (`=`, `+=`, `-=`, `*=`, `/=`), `for` and `while` loops, nested, and a `return` of `+ - * /`, unary `-`, `if` expressions on scalars (the forward pass keeps the branch taken and the pullback goes back through it alone), the elementary functions of `math.diff` (`exp`, `log`, `sqrt`, `tanh`, and `sin` and `cos` called through the package) the tensor operations `@`, `matmul`, `.t`, `sum` and `mean` (of everything or along an axis, kept or not), `softmax`, `max` and `min` (of everything or along an axis; the adjoint is shared equally by the elements that reached the extreme), `item()`, `relu`, `exp`, `log`, `tanh`, `sqrt` and `neg`, the methods that only move elements, `reshaped`, `transposed`, `slice` and `contiguous` (their arguments constants or forward values; the adjoint is moved back the other way, a slice's placed into zeros of the input's shape), the methods that read at indices, `row`, `rows`, `at`, `picked` and `concatenated` (the adjoint goes back to where each element was read), and those that write at indices (scatter), `rowsAdded(indices, src)`, `rowsReplaced(indices, src)`, `placedAt(index, value)`, `replacedAt(index, value)`, `addedRows(indices, shape)` and `placedPicks(indices, shape)`, whose indices are constants or forward values (the adjoint of what was written is read back at the indices; a replaced element gets none, and of two writes to one row only the last; `run/autodiff_scatter`), and other `@Differentiable` functions, of this package or imported (importing one imports its derivatives). Tensors on a mesh of devices (29.10) are differentiated too: a parameter may be a `ShardedTensor` or a `PerDevice` (its gradient is one too, on the same devices) or a `Mesh` (a constant), and the mesh's operations are written `x.op(...).must()`, `must` (imported from `cluster`) failing on a `MeshError` since a derivative has no `Result` to give. `mesh.shard` goes back as `gather` and `gather` as a new shard; `mesh.replicate` as the sum of the devices' adjoints; `add`, `sub`, `mul`, `scaled`, `relu`, `exp`, `tanh` and `sum` of shards on the shards; `matmul` of row shards by a right side sent to every device gives each shard `dy @ wᵀ` and the right side the sum over the devices of `xᵀ @ dy`, each product computed where its shards are; and the collectives go back as their transposes, `allGather` as `reduceScatter` and the other way, `allReduce` as itself, `broadcast(from)` as a sum to device `from` (`reducedTo`). Their gradients equal those of the same computation on plain tensors (`run/autodiff_mesh`). Mesh operations are differentiated in loops too, a `var` holding a `ShardedTensor` carried from one iteration to the next, and in forward mode, where each tangent is the same operation run on the mesh beside its value; not yet inside branches, and the function returns a scalar or a `Tensor`. Package `ml` gives its layers and losses as such functions too (`linear`, `gelu`, `sigmoid`, `layerNorm`, `attention`, `mseLoss`, `crossEntropyLoss`, over `Tensor<f32>`, weights in PyTorch's `[out, in]` layout), so a model written with them needs no backward pass of its own; their compiled gradients equal the layer classes' hand-written ones (`run/ml_functional`). `@Derivative(of = f) fun g(...)` supplies `f`'s derivative by hand: `g` takes `f`'s parameters and returns `f`'s value with its pullback, and calls to `f` inside `@Differentiable` functions go through it; `ml.conv2d` and `ml.maxPool2d` are differentiated this way. `jacobian(f)`, for a function of one differentiable parameter, runs the pullback once per element of the result, seeded by the basis, and gives every partial derivative in a tensor of the result's shape followed by the parameter's (the gradient for a scalar result). Forward mode is compiled too: `jvp(f)` takes `f`'s parameters and a tangent for each differentiable one and gives the value with the derivative along them in one pass, each value carried with its tangent (variables keep their names beside `__d` tangents, so loops and `if`s are copied as written); it goes through everything reverse mode does except `max`, `min` and functions whose derivative is supplied by hand. `SGD` and `Adam` take such gradients with `stepWith(grads)`, so a model written with the functions trains with the same optimizers as the layer classes. A call whose arguments are all constants (a function of no parameters giving the training data, say) is a constant: it is called once in the forward pass and gets no adjoint, so the function it calls need not be differentiable. A tensor's adjoint is a tensor of its shape; an operand that was broadcast (a bias added to every row) gets its adjoint summed back to its own shape, and a scalar combined with a tensor the sum over every element. A `for` loop keeps the values of each iteration in lists; the pullback walks the iterations backwards, handing the adjoint of each `var` the loop changes from one iteration to the one before (a recurrent layer run in a loop is differentiated this way); an `if` expression inside a loop keeps the branch each iteration took, and its pullback goes back through that branch alone. A loop inside a loop keeps its lists for each iteration of the outer one, and the outer pullback hands them to the inner one; a `while` loop counts its iterations, its condition reading the `var`s as they are before each one. `grad` and `valueAndGrad` need a scalar result; a function returning a tensor has `vjp`, whose pullback takes the seed. The front end writes `f__vjp`, `f__grad` and `f__valueAndGrad` as Dovy after the file and replaces `vjp(f)`, `grad(f)` and `valueAndGrad(f)` by them in place; the pullback is a closure over the forward values it reads, callable several times. Of the memory plan above, two parts are done. The pullback keeps only what the backward pass reads: each adjoint starts at its first contribution rather than at zeros of its value's shape, and a value whose shape alone the pullback reads has that shape kept in a `let` of its own, so the forward values no derivative reads are freed when the forward pass ends. And no gradient that is not used: `grad(f, wrt = (0, 2))`, `valueAndGrad(f, wrt = ...)` and `vjp(f, wrt = ...)` give the gradients of the parameters at those positions only (one gradient, or a tuple in their order), from a pullback written for them, with every statement leading only to other adjoints left out, so the other parameters cost nothing in the backward pass; `wrt` lists parameters with a gradient, and is taken for the functions of the calling package only yet (`run/autodiff_wrt`, `errors/autodiff_wrt`). The optimizer inside the backward pass is done too: `valueAndStep(f, optimizer)(params...)` (with `wrt` to leave inputs out) gives `f`'s value after one training step in which `optimizer`, a prelude `ParameterUpdater<Tensor<T>>` (`begin()` once per step, `update(index, grad)` once per parameter, by its position among those trained), is handed each parameter's gradient right after the pullback statement that completes it, before the backward pass goes on, so the gradients of the whole model never exist at once; the pullback reads the parameter values it was given, so an update does not change the rest of the step. `ml`'s `SGD` and `Adam` are `ParameterUpdater`s, and their `step()` is `begin` then `update` for each parameter. Every parameter trained must be a `Tensor` and the result a scalar (`run/autodiff_step`, `errors/autodiff_step`). `@Checkpoint` is compiled on functions: a call to a `@Differentiable` function marked so, outside loops and branches, keeps only its result in the forward pass, and the backward pass runs the function again (through its `__vjp`) for the pullback, so what it computes inside is not held between the passes; inside a loop or a branch such a call keeps what it computes, as without the annotation (`run/autodiff_checkpoint`, `errors/autodiff_checkpoint`). Updates in place: a tensor's `scaledAdd(k, other, j)` (`self * k + other * j`) and `scaleBy(k)` are `mut` methods that write into its own buffer, which is not copied when no one else holds it (10.3) and is copied first when someone does, so other holders keep their values; a view that is not contiguous is written as a new contiguous tensor. `ml`'s `SGD` and `Adam` update the parameters, velocities and moments this way, so a step makes no new tensor for them (`run/tensor_in_place`). `@MemoryBudget(bytes = n)` on a `@Differentiable` function bounds what its forward pass keeps for the backward pass in the pullbacks of the `@Differentiable` functions it calls (outside loops and branches): the calls are taken in order, each pullback kept while the results of the calls kept so far, counted in bytes of their elements, fit within `n`, and the backward pass runs the other calls again for their pullbacks, as for `@Checkpoint`; the gradients are the same whatever the budget (`run/autodiff_budget`). Not yet: mesh operations inside branches, tensor-valued `if`s, loops inside branches, `break` and `continue`, the other tensor methods, `Simd` and value types, branches of more than one expression, forward mode through `max`, `min` and supplied derivatives, and the rest of the memory planning above: values freed at their last use inside the backward pass, a budget counted on everything a pullback keeps rather than on the calls' results, chosen to minimize the added compute rather than in order, `@Checkpoint` and `@MemoryBudget` inside loops, `@Checkpoint` on single calls, the `memory` package's budget as the step's, one storage plan per step, the compiler writing the backward pass's own sums in place, and fused backward kernels.

## 27.9 Benchmark gates

Every release, including each eight-week release of [chapter 26](26-evolution.md), passes these gates. A release that fails one does not ship until it is fixed or the project owner records a decision in the [decision log](decisions.md).

- **The suite.** `bench/` in the compiler repository holds the benchmark programs, their reference implementations and the comparison programs for managed stacks. It covers:
  - the forms suite: kernels of the other suites written the other ways programs write them (`while` loops, an index helper, a value type with its own accessors, a program that has started a fiber), each against the reference of the kernel itself, so that a form the compiler treats worse than the plain one is a miss and not a surprise;
  - the general suite: classic benchmark programs (n-body, spectral norm, fannkuch, binary trees, regex, k-nucleotide and similar), plus string, collection and allocation workloads;
  - the numeric suite: loops over value types, SIMD kernels, linear algebra, FFT, Monte Carlo;
  - the tensor and GPU suite: matrix products, convolutions, attention, fused element-wise chains;
  - the AI suite: training steps and inference latency for a multilayer perceptron, a convolutional image classifier and a small transformer language model;
  - the web suite: the six standard web framework tests (plaintext, JSON, single query, multiple queries, fortunes, updates), p99 latency at fixed load, memory, connection scaling and startup;
  - the runtime suite: fiber spawn, context switch, channels, JSON, TLS handshakes;
  - the collections and streams suite: the operations and pipelines of [chapter 28](28-collections-and-streams.md#2811-performance-requirements).
- **Fair comparisons.** Comparison programs are idiomatic, use each language's fastest maintained libraries, run on its latest stable release with tuned settings and warm-up, and are open to review by those languages' communities.
- **Machines.** Dedicated, unshared hardware: Linux x64, Linux arm64, macOS arm64 and Windows x64, one NVIDIA GPU, one AMD GPU and an Apple GPU. Each figure is the median of repeated runs with its variance reported. A tier-1 target with no machine of its own in this list is gated on correctness only, and the published results say so.
- **The manifest.** Each benchmark has an entry in `bench/manifest.toml`, versioned with the compiler, and a gate is defined by that entry and nothing else:

  | Field | Fixes |
  |---|---|
  | `workload` | The program, its input data by content hash, and the problem size |
  | `metric`, `unit` | What is measured: wall time, throughput, p99 latency, peak memory, startup; cold or warm is stated for each |
  | `precision` | Float width and the accepted error for numeric and tensor results; a faster wrong answer fails |
  | `targets` | The machines the entry runs on, with their CPU governor, core pinning and SMT setting |
  | `baseline` | The reference implementation and comparison programs with pinned versions and flags. Versions move forward only in a commit that changes the manifest, once per release cycle |
  | `runs` | Warm-up count and repetitions, at least 10 |
  | `tolerance` | The threshold for this entry when it differs from gate 2 |
  | `exception` | A link to the decision-log row that allows a miss, with its expiry release |

- **A regression, exactly.** A benchmark has regressed when the medians differ by more than the tolerance *and* the difference is significant at 1% by a Mann-Whitney test over the runs. A result inside the tolerance or within noise is not a regression. Correctness of the output is checked first and separately: a benchmark whose result is wrong fails whatever its speed.
- **Gates.**
  1. Every target of 27.2 that is in force for the phase is met.
  2. No regression against the previous release over 2% on a suite's geometric mean or over 5% on a single benchmark.
  3. Compile-time and binary-size budgets hold, so speed is not bought with slow builds.
- **Continuous runs.** The suite runs on every merge to the main branch. A change that regresses a benchmark beyond the thresholds is reverted or fixed before more work lands on top of it.
- **Publication.** Results are published with every release on the project site, with the programs, the machines and the raw data, including the benchmarks Dovy loses.

**Status on 2026-12-12.** The suite and its runner exist: `bench/manifest.toml` defines each gate with the fields above, and `dovy bench-gate` builds each program in a release build and its C reference with the manifest's flags, checks that both print the same results within the entry's precision, alternates warm-up and timed runs, and applies the targets of 27.2 and the regression thresholds of gate 2 (medians, Mann-Whitney at 1%) against a run saved with `--save`. A run on a machine that is not in the manifest's list is reported, not gated; the test suite runs every benchmark at small sizes to check its results. The latest run, on a shared 4-core cloud machine rather than a gate machine (`bench/results/2026-12-12-gate-linux-x64.json`), with k-nucleotide, an FFT and a Monte Carlo loop new in it:

| Benchmark | Suite | Time against the C reference | Target |
|---|---|---|---|
| n-body | general | 0.83x | met |
| spectral norm | general | 1.27x | met (single 1.50x) |
| binary trees | general | 0.73x | met |
| hash map | general | 1.27x | met (single 1.50x) |
| words (strings) | general | 1.24x | met (single 1.50x) |
| regex (three patterns over a text) | general | 0.49x | met |
| fannkuch | general | 0.83x | met |
| matrix product (flat lists) | general | 0.99x | met |
| stencil (grid as a list of rows) | general | 1.02x | met |
| format (text records) | general | 0.95x | met |
| append (a text grown with `+=`) | general | 0.99x | met |
| sort | general | 0.38x | met |
| dynamic dispatch | general | 0.93x | met |
| stream pipeline | general | 1.02x | met |
| channels | general | 0.16x | met |
| k-nucleotide (k-mers counted in a map) | general | 1.26x | met (single 1.50x) |
| matrix product, loops written `while` | forms | 0.98x | met (13 December) |
| matrix product, indices through a helper function | forms | 0.95x | met (13 December) |
| matrix product, a `Matrix` value with its own `get` | forms | 0.96x | met (13 December) |
| matrix product, in a program that has started a fiber | forms | 1.04x | met (13 December) |
| interpreter (a script read, parsed and run) | apps | 0.90x | met |
| raytracer (spheres, shadows, mirrors) | apps | 0.86x | met |
| logs (a server log split, summed and sorted) | apps | 1.27x | met (single 1.50x) |
| dot product | numeric | 1.02x | met; 1.04x and 1.28x in two runs alone |
| FFT (radix 2, 2^20 points) | numeric | 0.95x | met |
| Monte Carlo (points in a quarter circle) | numeric | 1.00x | met |
| `Simd` dot product | SIMD | 1.33x | **missed** in this run; 0.69x and 1.01x in two runs alone |
| quantized dot product | SIMD | 1.06x | **missed** by a hair; 0.82x and 1.06x alone |
| `clampAll` | SIMD | 0.74x | met |
| saxpy | autovec | 1.01x | met |
| checked `Int` sum | autovec | 1.20x | **missed** (1.05x) |
| **General suite, geometric mean** | | **0.80x** | met (1.10x) |
| **Apps suite, geometric mean** | | **0.99x** | met (1.10x) |
| **Numeric suite, geometric mean** | | **0.99x** | met (1.05x) |
| **SIMD suite, geometric mean** | | **1.01x** | met (1.05x) |
| **Autovec suite, geometric mean** | | **1.10x** | **missed** (1.05x) |

The gate that fails for certain is the checked `Int` sum, and with it the autovec suite's mean. Its C reference adds without a check; Dovy's sum keeps the overflow failure and pays one add and one or a vector for it ([14.5](14-numerics-and-ai.md)), 1.6 times the instructions, and no cheaper exact test was found (`bench/results/HISTORY.md`). Against C with the same checks Dovy is 1.2x to 2x faster. Under this chapter's rule it is the project owner's to settle: a decision-log exception for this entry, or a reference with the same checks. The two SIMD dot products are short streaming loops whose times on this shared machine move by a third from one run to the next (the `Simd` dot product gave 1.33x, 0.69x and 1.01x within the hour, with the same code: no change of this run touched it); a dedicated gate machine will settle them. The FFT meets its target in the gate (2^20 points, 0.95x) but takes about 1.2 times C's time at the comparison's 2^18 points, where the index and overflow checks of its butterfly, which the range analysis does not yet prove, weigh more than memory. Not yet in place: the rest of each suite (JSON, which needs a library for C and Rust, and the runtime and collections suites), the managed-stack comparisons inside the gate (a separate cross-language comparison is in `bench/results/2026-12-12-pm-languages-linux-x64.md`), compile-time and binary-size budgets, the dedicated machines and runs on every merge. This table is replaced, not extended, at each measurement; the earlier measurements and the changes that produced them are in `bench/results/HISTORY.md`.

Targets come into force with the phase that builds what they measure ([roadmap](roadmap.md)): scalar, numeric, SIMD, startup, memory, concurrency, data and web targets from Phase 2; CPU tensors, CUDA and Metal, training and inference from Phase 7, and every GPU backend at 1.0.

## 27.10 Web and I/O

- **Native I/O on each system.** `io_uring` on Linux, with registered buffers and multishot accept and receive; `kqueue` on macOS; IOCP on Windows; the host's event loop on WebAssembly. `epoll` is the fallback for older Linux kernels.
- **Zero copy.** `Bytes` is a reference-counted slice, so the request body, headers and path are views into the receive buffer, not copies. Static files are sent with `sendfile` or `splice`, and responses are written with vectored writes.
- **The HTTP stack.** The parser works in place over the buffer and uses SIMD to find delimiters. Routes from `@Controller` are compiled into a matching tree at build time. `@Derive(Json)` generates a parser and writer for each type at compile time, with no reflection and no intermediate tree.
- **Scheduling.** Each core runs its own accept loop with `SO_REUSEPORT` where available, and a connection's fiber stays on the core that accepted it unless work stealing moves it. No allocation happens per request in the steady state of the plaintext and JSON tests.
- **Databases.** Drivers pipeline queries and use binary protocols; `@Query` statements are prepared once at startup.

## 27.11 What is written where

| Concern | Chapter |
|---|---|
| Backends and build modes | [21](21-implementation.md), [23](23-targets-and-execution.md) |
| Reference counting and layout | [10](10-memory.md) |
| Fibers and the scheduler | [11](11-concurrency.md), [21](21-implementation.md#217-runtime) |
| Numeric types, tensors, AD summary | [14](14-numerics-and-ai.md) |
| Collections, pipeline fusion, streams | [28](28-collections-and-streams.md) |
| Benchmarks in user projects | [19](19-testing.md) |
| Floating-point rules and `@FastMath` | [25](25-semantics.md#259-floating-point) |

---

This document is licensed under [CC BY-NC-SA 4.0](../LICENSE-DOCS), like the documentation.
