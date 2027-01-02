# 27. Performance goals and benchmark gates

[Back to the index](../SPEC.md)

Everything in this chapter is **Locked** and **normative**. A release that misses a target in force does not ship, unless the project owner has recorded the miss in the [decision log](decisions.md) as an exception with its expiry ([27.9](#279-benchmark-gates)). A target comes into force with the phase that builds what it measures.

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
- **Monomorphization.** Generic code is specialized per type in release builds. `dyn` and trait objects are devirtualized when the compiler can see every implementation, which closed hierarchies and whole-program builds make common. Implemented for calls through a trait type: when the method tables of that trait type in the program name at most four functions for the member, the release build compares the table's address with each and calls the match directly, where it is inlined; any other address goes through the table. A value of a function type is called the same way when the program makes at most two functions of that type, such as the order given to a `PriorityQueue`: `run/known_values.dovy`.
- **Inlining.** A release build writes a small function into its callers, so that its checks and copies are optimized with the code around the call. To leave room for the code of failed checks, a function is taken up to nearly twice the size LLVM allows by default. `--explain` names each call that was not inlined, and why; `@NoInline` keeps a function apart. A short function that calls itself, such as one that walks a tree, has those calls written in place once, so that it does two levels of the work each time it runs.
- **Checks proven away.** Integer arithmetic is checked for overflow (chapter 2), and a release build removes each check it can prove never fails. It gives the optimizer what the language guarantees and machine code does not show: a list's count is between 0 and 2^56, a text's length is not negative, and a local that only ever receives values that are not negative (a loop counter, a count, checked sums and products of such) is not negative. Sums of loop indices then need no check.
- **Profile-guided optimization.** `--pgo profile.data` uses a recorded profile. `--pgo auto` runs the project's own benchmarks ([chapter 19](19-testing.md)) to record one, so every project gets PGO with no extra step. Recordings from production, taken by `dovy profile` or the always-on flight recorder ([20.9](20-debugging.md#209-profiling)), are accepted as well.
- **Post-link layout.** `--layout-opt` reorders functions and blocks of the final binary using the profile.
- **CPU selection.** `--cpu native`, named baselines such as `x86-64-v3` and `armv9`, and `@MultiVersion` for functions that choose their instruction set at startup.

**Status:** release builds compile with LLVM at full optimization within each program, with stack traces identical to dev builds ([21.8](21-implementation.md#the-backend-interface)). `--explain` is described in 27.4. PGO works with recordings: `--pgo record` builds a program that writes a profile each time it runs (into `target/pgo` in a project, `<name>.pgo` beside a single file), and `--pgo <path>` (that directory, a `.profraw` or a `.profdata`) merges the recording with `llvm-profdata` and optimizes with it. A function changed since the recording is optimized without its profile, with a warning. `--pgo auto` waits for `dovy bench`, and recordings from `dovy profile` and the flight recorder for those tools. Whole-program optimization across bound C libraries, post-link layout and CPU selection come later in Phase 3, step 1.

## 27.4 Checks that cost nothing in hot loops

Safety is not traded for speed. The compiler removes the cost instead, and reports what it could not remove.

- **Bounds checks** are removed when the index is provably in range: `for x in list`, loops over `0..<x.count` and the loops described next. A check that remains in a loop is hoisted before the loop when possible. A range checked by `require` or by an `if` is not yet known to the compiler itself: in a release build LLVM usually removes the check that follows it, and a dev build keeps it. [Chapter 32](32-facts.md) makes such a test a proof in every build.
- **Indices that move with the loop.** In an innermost loop, an index such as `j`, `e + j` or `i * n + j` (with `e`, `i`, `n` unchanged by the loop) is in range on every turn exactly when it is in range on the first and last. The compiler tests that once before the loop and runs a copy without index or overflow checks, which the optimizer can vectorize; when the test fails, the loop runs as written, so a failure happens at the same turn with the same effects. This covers:
  - lists of lists, such as `grid[i][j]` in a stencil (a list the loop writes must be named only as `rows[e][..]`, so no other list can share a row);
  - `while j < n { ...; j += 1 }` loops, treated as `for j in j..<n`;
  - vectors: `Simd.load(xs, i)` and `xs.store(i, v)`, also in `while i + 4 <= n { ...; i += 4 }`, with another width or step, or `xs.count` for `n` (`run/simd_loops_proved.dovy`), and in `while i < n` and `while i <= n` with any step (`run/simd_loops_bounds.dovy`);
  - the lists such a `while` writes, as those of a `for` (`run/loops_without_turns.dovy`);
  - a multiple of the variable, such as `i * width + c` down a column, `k * step` or `n - 1 - j`, whose first and last value are both tested;
  - an index that a `let` of the body names, `let a = start + k` and then `xs[a]`;
  - a list passed `inout`, which no other code reaches while the function runs (`run/loops_by_multiples.dovy`);
  - indices and reads hidden behind small helpers, such as `fun at(i: Int, j: Int): Int = i * n + j` or a `get(i, j)` method, looked through up to three calls deep.

  A 300 by 300 matrix product runs at C's speed, as does one written through such helpers.
- **What that test asks.** Only what is not known already: of two indices of one list the further one is tested, and none against zero where the function's own `Int` variables cannot make it negative (a loop's bounds, the count of a list, sums and products of those).
- **Short loops inside a loop.** Where the bound and the indices of every loop inside `for v in ..` follow `v` or do not change while it runs, as in the rows of a table or the passes of a transform, the last index of all of them is tested once, before the loop over `v`, and in the copy for which it holds the inner loops have no test of their own. Of lists that trade places in that loop, each must be as long as the longest index of any. When the test fails, the loop runs as written. A transform of 262,144 points takes 0.85 of the time it took (`run/loops_in_loops.dovy`).
- **Wide vectors where the processor has them.** A release build for x86-64 without `--cpu` runs on every such processor, whose vectors hold two `f64`. A function with a loop inside another one that computes floats and stores them, and calls nothing in that inner loop, is compiled a second time for processors with AVX2, whose vectors hold four. The program asks the processor once, when it starts, and each call goes to the code that fits. The results are the same bit for bit, since the two do the same operations, and a failure has the same stack trace. A 500 by 500 matrix product takes 0.75 of the time it took. Three more kinds of loop make a function be compiled twice: a loop that computes `Simd` values of 32 bytes or more or uses `fma`, a loop that calls `dotAccumulate` on 32 bytes or more (`run/simd_dot_loops.dovy`), and an innermost loop with wrapping products of `i32` or `u32`, such as the sum of products of a quantized model. With `--cpu`, everything is compiled once, for the processor named (`run/loops_compiled_twice.dovy`). `DOVY_VECTORS=base` in the program's environment takes the copy for every processor, to compare the two.
- **Loops by steps.** `for x in (a..<b).step(k)` is a loop that counts by `k`: no cursor is made and no turn asks one for the next integer. The bounds and the step are computed once, in the order they are written, and a step that is not positive fails as before (`run/loops_by_steps.dovy`).
- **`for` in generic code.** In `fun total<C: Iterable<Int>>(xs: C): Int`, `for x in xs` is written with the cursor that `iterator()` gives, a call of `next()` for each element ([28.2](28-collections-and-streams.md)). Functions are made for each type they are used with, and in the one made for a `List` that loop is the loop over the list itself: the same elements in the same order, those of the list as it was when the loop started, with no cursor and no call. Summing a million `Int` through such a function took 2.7 times the time of the function written for `List<Int>`, and now takes the same (`run/generic_for.dovy`). Other collections, and a value of type `any Iterable<T>`, go through their cursor as before.
- **Overflow checks** are removed in the loops described below, by a test made once before the loop, and where a list's elements or a counter have a known range. There is no range analysis of a whole function yet ([32.16](32-facts.md#3216-what-is-built)). The explicit wrapping and saturating operations of `math` have no checks.
- **Loops whose integers stay small.** When every integer in a loop is built from the loop variable, unchanged variables and literals with `+`, `-`, `*` and division by a positive literal, the compiler computes a bound under which no operation can overflow. It tests the inputs against that bound once before the loop and runs a copy without overflow checks; otherwise the loop runs as written. Calls to small functions of `Int` and `f64` are inlined into the unchecked copy.
- **Ranges of a list's elements.** A function that fills a local `List<Int>` itself knows what is in it: a list that starts as a literal, that only `add`, `xs[i] = v` and a literal assigned whole change, and that is otherwise read by `for` and by methods that cannot change it. Its elements lie in the range of the values added, computed from intervals over the function's own `Int` variables (a remainder by a constant, a loop's bounds, sums and products of those). Arithmetic on the elements that cannot leave `Int` for that range is not checked. A list passed `inout`, captured by a lambda that changes it, changed by another method, or received from a call has no such range, and its elements are checked as before.
- **Counts.** `var inside = 0` and then `inside += 1` in a `for` loop over `0..<n` or over a list: when a variable starts at a literal `c` from 0 up, changes only by one `+= 1` in the body of one such loop (in no loop nested in it), is not captured, not `inout` and not passed `inout`, and is declared in the loop nest the loop is in, it grows by one at most once a turn, and a range starting at a literal of at least `c` (or a list) has at most `Int.max - c` turns. Its add is not checked: the check could never fail, and while it was there it kept a branch the optimizer could otherwise turn into a conditional add. In the `montecarlo` benchmark, where two such counts sit in `if`s that random points take a third and three quarters of the time, the loop went from 1.42x the C reference's time to 0.97x (`run/bounded_counters.dovy`).
- **Reference counting** never touches value types that hold no class references, so loops over `List<f64>`, `List<Point>` or a `Tensor` do no counting at all. For classes, borrow inference makes parameters and loop variables borrowed, increments and decrements of the same object cancel, and an object confined to one fiber uses a non-atomic count. Atomic counts are used only for objects shared across fibers.
- **Walking a tree or a linked list.** `var node = tree.root` and then `node = node.left` in a loop counts none of the nodes it passes, also when the function then links a new node to the last one, `node.left = added`: that assignment comes after the last use of what `node` was read from (`run/links_written_last.dovy`). `let t = a; a = b; b = t` moves the two references without counting them (`run/swapped_variables.dovy`).
- **Taking the first of a queue.** `let job = first` and then `first = job.next` count nothing: the reference the field had goes to `job` when the field is written. Between the two there may be tests and reads of fields, but no call and nothing that can fail; where a branch leaves before the field is written, the count is made on that way only (`run/field_taken.dovy`).
- **Lists that trade places.** A list is made its block's only user before a loop that writes it, and each write needs no test of that. Where the loop also makes two such lists trade places, `let t = prev; prev = curr; curr = t`, as a table filled row by row does, both are made so once, before the outer loop, and the loops inside don't ask again. The lists must be named only to read, write and `swap` their elements and to trade (`run/lists_trading_places.dovy`). `xs.swap(i, j)` in a loop that writes `xs` in place is two tests of an index, two reads and two writes.
- **Lists of numbers written in the program.** `const T: List<Int> = [3, 1, 4]`, or such a list in a `let` or as the argument of a function, is part of the program's constant data: reading it makes nothing, so `T[i]` in a loop costs one load. The first change of a variable that holds it makes a copy, as for any shared list (`run/fixed_lists.dovy`).
- **Empty lists.** Every empty list has a block in memory: one constant block, which all of them share and nothing changes. Reading an element or the count of a list therefore never tests first whether the list has a block; the check of the index is one comparison with the count (`run/empty_lists_shared.dovy`). On targets with 32-bit addresses an empty list has no block, and that test stays.
- **A list that a loop goes through.** `for x in list` and `for x in rows[i]` count no reference to the list or the row while the loop leaves the variable that has it as it is: a local variable that no lambda captures, `self` in a `mut fun`, an `inout` parameter, or a field of a value in one of these. The loop may read the list (`list[j]`, `list.contains(x)`) and change other variables and other fields. A loop that changes the list goes through it as it was when it started, as any `for` does (`run/rows_walked.dovy`, `run/loops_over_kept_lists.dovy`).
- **A list that a loop fills with numbers.** `for i in 0..<n { xs.add(i) }`, and the same loop over a list, make room once for all the elements and write them without a check, several at a time. The body only adds, once to each list, and what it adds is a number that cannot fail to be computed: a literal, a variable, a field, `+`, `-`, `*` and `/` on floating-point numbers, or arithmetic on `Int` that the ranges of the function's own variables keep inside `Int`, such as `f64((i * 31 + j * 17) % 10)` in loops up to a constant (`run/lists_filled_with_sums.dovy`). Other loops add one element after another (`run/lists_filled_by_loops.dovy`).
- **Elements with their places.** `for (i, x) in xs.indexed()` over a list walks the list itself and counts the places; the list of pairs that `indexed()` gives is not made (`run/for_indexed.dovy`).
- **What a `match` reads.** `match e { ... }` counts no reference to `e` when `e` is a parameter that nothing reassigns, the variable of a loop over a list, or an element or field that something else keeps while the arms run. An arm may replace the variable, element or field the value came from: what its pattern named stays as it was (`run/match_kept.dovy`).
- **Bytes of a text read in a loop.** Where the bytes of a `String` are depends on its length ([2.3](02-types.md)), and `s.byteAt(i)` finds that out. For a parameter or a `let` that a loop reads this way, it is found once, before the loop; each read is then the check of the index and one load (`run/bytes_in_loops.dovy`).
- **Numbers read from bytes.** `bytes.readI64(at)`, `buffer.addU32(n)` and the others of a fixed size are one test of the range and one load or store of the whole number, with one instruction more for the other byte order.
- **Values given to a function.** A value that fits in no register is given by its address. A function that only reads it reads it where it is: the caller copies it first only where something else could change it before the function returns, such as an element of a list or a field of an object (`run/values_given_stay.dovy`).
- **Mathematical functions.** `x.floor()`, `x.sin()`, `x.exp()` and the others of `f64` and `f32` are direct calls of the C library's, and a loop computes one that does not change once.
- **Results of two words.** A function that gives a `String`, or a value of the same size such as a point of two `f64`, writes it with one store of 16 bytes. The code that keeps it in a field or a list reads it whole without waiting for two smaller stores, which takes half the time (`run/results_of_two_words.dovy`).
- **Counting in a map.** `counts[k] = (counts[k] ?? 0) + 1`, and `counts.update(k) { ... }` whose function only computes with numbers, look for the key once, also when it is new. A function that calls others may change the map, so its result is stored after another look (`run/map_updates_of_numbers.dovy`).
- **Adding to what a map holds.** `groups.update(k) { var l = it ?? []; l.add(x); l }` adds to the list of `k` where it is. The map holds the list too, so the change would copy it; since the function only takes the value, adds to it and gives it back, the list leaves its entry for that time and goes back to it. The same holds for a set, a map or a text, and for the three statements `var l = groups[k] ?? []`, `l.add(x)`, `groups[k] = l`. The values added are computed first, so a failure leaves the map as it was. A function that does anything else with the value works on a copy (`run/map_values_moved.dovy`).
- **One field of an element.** `tasks[i].waiting = true` and `tasks[i].sent += 1`, on a list whose elements are values, write that field in the list; the rest of the element is neither copied nor counted. So does the longer form that calls a method of a collection in the element, `var t = tasks[i]`, `t.queue.add(x)`, `tasks[i] = t`, when `t` is not used after it: the queue grows where it is. A list that something else holds too is copied first, as for any change, and a change that fails leaves the element as it was (`run/elements_changed_in_place.dovy`). An element of a row, `rows[i][j].seen += 1`, is written the same way, and so is a field given a value made on the spot, `cells[i].at = At(x, y)`, or what a function gives when the list is in a variable of the function that writes, where the one called cannot reach it. Several changes in a row, `var c = cells[i]`, `c.place += c.speed * dt`, `c.seen = i`, `cells[i] = c`, are made in the list when only the first of them can fail: a sum of `Int` that may overflow after another field was written takes the element out and stores it again (`run/elements_changed_in_rows.dovy`).
- **The storage a `mut fun` changes.** `self` in a `mut fun` on a value, and an `inout` parameter, are there from the call's start to its end. A loop in such a function reads the lists that they hold once, before it starts, when nothing in it writes to them.
- **Lists made at each turn of a loop.** A `var` of a loop's body that starts as an empty list, or as a value made of empty lists such as an `@Soa` type's, takes the block that the turn before used, emptied, when the elements hold no reference. The turns then share one allocation, which has the room that they needed. A turn that ends while something else still holds the list leaves it there and the next one starts with a new block, so no list ever changes under another holder. A block with room for more than 64 KB is given back at the end of its turn, and the others when the loop ends: a loop holds at most that much for each such list. A list that a turn stores elsewhere or gives back moves there, as before (`run/lists_kept_between_turns.dovy`).
- **Values given along with an `inout` argument.** `walk(m, &seen)` gives the address of `m` when `m` is a `let` or a parameter, which nothing can change during the call. A variable that could change is copied first.
- **Functions that give what they find.** `fun get(at: Int): Node = nodes[at]`, a method that only finds an object that `self` or an argument keeps, counts no reference to it when the caller reads it at once, or keeps it in a variable while the list and the fields it was found through stay as they are. A walk through such calls, `node = nodes.get(node.left)`, counts none of the nodes it passes (`run/functions_that_lend.dovy`). The function may do other work first, keep what it found in a `let`, and change fields, as long as nothing it runs assigns a field on the way to what it gives: `fun wait(): Task { let task = tasks[identity]; task.waiting = true; return task }` lends its result as `get` does. A member of a trait called on an `any Trait` lends its result when every type of the program that implements the trait does: the method tables then hold the versions that count nothing, and a caller that stores the result counts it itself. A scheduler's loop, `next = task.work.run(self, packet)`, then counts no task (`run/lent_results.dovy`).
- **The least of several, from one turn to the next.** In a loop such as an edit distance's, `row[j] = min(min(above[j] + 1, row[j - 1] + 1), above[j - 1] + cost)`, the number written in the turn before is compared last, so a turn waits for one comparison of it. The parts are still computed in the order they are written, and a sum that does not fit fails in the same place (`run/least_of_three.dovy`).
- **Text grown in a loop.** `s += x` and `s = s + x` on a String variable of the function alone (not captured, not `inout`) do not copy `s` each time. When nothing else holds the string's block and the block has room after its bytes, `x` is copied there and the new value is the same block with a greater length; otherwise the new block is made with room for as much again. A string that shared the old value keeps reading the bytes it held, which nothing changes. A loop of `n` appends therefore copies each byte a bounded number of times: 200,000 appends of a short piece went from 32 s to 15 ms. `StringBuilder` stays the tool for text built by several functions (`run/string_append.dovy`, benchmark `append`).
- **Text appended in parts.** `sb.append("$name: $n")` on a `StringBuilder`, `addText` on a `ByteBuffer`, and `s += "$x,"` on a String variable of the function alone append each part where it goes, with no string made of them first; an integer's digits need no block either. Every value is still worked out before the first part is appended, so one that fails leaves the text as it was. A value that is neither a string nor an integer makes its own text first (`run/append_parts.dovy`); a float's digits are found once, in a small buffer, and copied (`run/float_text.dovy`). An `Int` is written straight into the room of the text (`run/append_numbers_in_place.dovy`), and `sb.append(s.slice(a, b))` copies the bytes from where they are.
- **The text of a large builder.** `build()` of a `StringBuilder` that holds 64 KiB or more gives the builder's memory to the text, with no copy into a new block, when the text fills at least about half of it. A later `append` copies it back (`run/builder_large_texts.dovy`).
- **`self` returned and not read.** Where nothing reads the result of a method whose every `return` gives `self`, the call counts no reference for it: as a statement, and at the end of an arm, a branch, a block or a loop's body whose own value nothing reads (`run/builder_result_dropped.dovy`).
- **Preemption checks.** A fiber can be suspended at a loop's turn ([11](11-concurrency.md)). A program that starts no fiber has no such checks at all. In one that does, a counted loop (`for i in a..<b`, `for x in list`) makes its check once every 1,024 turns and not at each turn: the turns between two checks form an inner loop with nothing in it but the body, which the vectorizer treats like the loop of a program without fibers. `while` loops and inclusive ranges keep one check per turn.
- **Reuse.** A value or object that is dropped and rebuilt with the same shape reuses its memory in place, so functional updates in a loop do not allocate.
- **Cycle collection** runs per fiber, off the hot path, and never over value types.
- **One lookup per update.** `counts[word] = (counts[word] ?? 0) + 1` reads and writes the same entry. When the map is named by a plain name, the key is a name or a literal, and the right side reads the map only as that same `map[key]`, through operators, names, literals and other indexing, the compiler checks it as `counts.update(word) { old -> (old ?? 0) + 1 }`, which finds the entry once. The meaning is unchanged: the old value is read before the new one is computed, and a failure while computing it leaves the map as it was.
- **No copy for a read during a write.** Copy on write copies a collection that something else still holds. A value that is held only to be read during a call, such as `self` while `xs[i] = width(xs.count)` computes its right side, is not kept past what it is read for when the call cannot change anything the caller holds, so the write that follows finds the list unique and does not copy it.
- **No test for a list that only one place has.** A write `xs[i] = v` first asks whether something else holds the list, and so do `add`, `removeLast` and `clear`. The compiler reads the program for the lists where nothing ever does: a list made for its variable or its field, and only used there through `[]`, `count`, `add` and the like, with no other variable and no lambda that takes it. An `inout` parameter counts too when every call gives it such a list. These lists are changed where they are, without a question. It holds for elements without references (numbers, `Bool`s, `Char`s, and values made of them), for the fields of a class, for those of a value that no code copies, and so for a `PriorityQueue<Int>` or a `Deque<Int>` in a variable.

`dovy build --release --explain` writes a report, per function, of every check and reference-count operation that remains inside a loop, every loop that was not vectorized with the reason, and every allocation in a loop. The lint `perf-hot-loop` turns each of these into a warning in functions marked `@Hot` or listed by the profile.

**Status:** `--explain` writes `<name>.explain.txt` beside the executable. For each file and line it lists:

- each call inlined or not, with the reason and its cost against the limit;
- each loop vectorized, unrolled or not, with the vectorizer's reason;
- every check (overflow, index, division, conversion), reference-count operation and allocation left inside a loop, with a count at the top.

`@Hot` turns each of those inside a function's loops into a `perf-hot-loop` warning in release builds; with `--pgo`, so does every loop nest the profile shows as hot.

## 27.5 SIMD: portable vectors, first class from the first release

`Simd<T, N>` is a stable part of the standard library from the first release that has an LLVM backend. It has no incubation or experimental stage. It is portable: the same code compiles to SSE, AVX2 and AVX-512 on x64, to NEON and SVE on arm64, and to `simd128` on WebAssembly.

```kotlin dovy
import dovy.math.simd.{Simd, Mask}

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
- **Operations.** `load`, `store`, masked `loadPartial` and `storePartial`, `gather`, `scatter`, `shuffle`, `fma`, `min`, `max`, `abs`, `sqrt`, lane-wise `wrappingAdd`, `wrappingSub` and `wrappingMul` (integer lanes wrap instead of failing, as `Int.wrappingAdd` does), conversions between lane types, widening dot products of 8-bit integers into 32-bit lanes (`dotAccumulate`, on VNNI, SDOT and `simd128` relaxed dot products) for quantized vectors, and reductions `sum`, `product`, `reduceMin`, `reduceMax`, and `any` and `all` on masks.
- **`fma` is fused.** `x.fma(y, acc)` computes `x * y + acc` in each lane with a single rounding, the fusedMultiplyAdd of IEEE 754, on every target and in every build mode, so its result does not depend on the machine: a target without a fused instruction computes it in software. A multiply and an add written separately are never fused by the compiler, since that would change their results. Reductions run in lane order, so `sum` gives the same bits on every target for a given `N`; with `N = auto` the width, and with it the order, follows the target, as said above.
- **Iteration.** `list.lanes(like)` yields vectors as wide as `like`: full vectors and then one masked tail, so loops need no separate scalar tail. In the tail, the inactive lanes hold the operation's identity and never touch memory: a masked load reads nothing beyond the list and gives zero, a masked store writes nothing, an arithmetic operation cannot fail or trap in an inactive lane, and a reduction skips inactive lanes (`sum` adds 0, `product` multiplies by 1, `min` and `max` ignore them, `any` sees false, `all` sees true). A loop over `lanes` therefore gives the result of the scalar loop over the same elements, up to the order of floating-point additions, which is fixed by the lane count. Like every `for` loop over a list, it sees the list as it was when it started; when the body changes the list only by storing at the lanes it is at, `xs.storePartial(i, ...)` as in `clampAll`, the lanes still to come are the same either way, so the compiler reads the list itself and the store copies nothing.
- **Mathematics.** `math` functions such as `exp`, `log`, `sin` and `tanh` accept `Simd` values and use vectorized implementations.
- **Auto-vectorization** stays the default for plain loops (14.5). `Simd` is for code the compiler cannot vectorize on its own, and `--explain` says when that is the case.

**Status.** `Simd<T, N>` and `Mask<N>` work in every build mode and in the reference interpreter, for any integer or floating-point lane type (`f16` and `bf16` included) and any power-of-two `N` up to 64.

- **Done:** loads and stores (masked too), `gather`, `scatter`, `shuffle`, `convert` and `bits`; arithmetic, bitwise and shift operators; comparisons giving a `Mask`; `fma` (fused on `f32` and `f64`), `min`, `max`, `abs`, `sqrt`; reductions; wrapping integer arithmetic; scalars on either side (`v * 2.0`, `2.0 * v`); `list.lanes(like)` iteration; `N = auto` (16, 32 or 64 bytes depending on `--cpu`); and `dotAccumulate` for quantized dot products, compiled to VNNI or `sdot` where the build names a processor that has them, and else on x86-64 to `pmaddwd`, 16 bytes at once, or 32 where the processor has AVX2.
- **Vector registers:** release builds keep a `Simd` in a vector register across loops; integer lanes stay checked for overflow lane by lane.
- **Wavefront kernels:** `text.localAlignmentScore` (Smith-Waterman), `text.globalAlignmentScore` (Needleman-Wunsch) and `math.dtw` fill their tables a diagonal at a time, three to five times faster than row by row.
- **Recognised algorithms:** a function that is exactly the textbook two-row edit distance runs as the bit-parallel Myers–Hyyrö algorithm, with the same result. `@AsWritten` turns this off.
- **Not yet:** SVE's scalable widths for `auto`, fused `fma` on half-precision lanes, the vectorized `math` functions, and the benchmark gate of 27.1.

## 27.6 Tensors

`Tensor<T>` is part of 1.0, in the `tensor` package described in [chapter 14](14-numerics-and-ai.md#147-native-tensors).

- **Explicit transfers.** `Tensor<T>` holds host data. For `Tensor<f32>`, `x.to(dev)` produces a `DeviceTensor` and `toCpu()` returns a host tensor. Mixed host and device operands are a compile error. See [27.7](#tensors-on-a-device).
- **Fusion.** Chains of element-wise operations and reductions are fused into one loop on the CPU and one kernel on the GPU, with no temporaries. The fusion is done at compile time where the expression is visible, by the MLIR backend ([21.8](21-implementation.md#how-the-mlir-path-works)). For a graph built dynamically, a small planner at run time composes precompiled kernels on the CPU, so the shipped program generates no machine code; on a GPU, the fused kernel is compiled by the vendor's driver, as GPU code always is ([23.1](23-targets-and-execution.md#where-compilation-at-run-time-does-appear)).
  - **Status.** A function marked `@Fused` is fused on the CPU. Its parameters are tensors of one shape and scalars of their element type (`f32` or `f64`). It returns one tensor, or a tuple of them, all computed by the one loop (horizontal fusion: what they share is computed once). Its body is `let`s and its result, made of `+`, `-`, `*`, `/`, number literals and the methods `exp`, `log`, `log1p`, `tanh`, `sqrt`, `sin`, `cos`, `abs`, `relu` and `neg`. A result may end in `sum()` or `mean()` of all its elements, added up in the same loop, in the lanes and the order of `tensor`'s own `sum()`, so the bits are the same; the result is a tensor of no dimension, and nothing else in the function is computed from it. On tensors of 16,384 `f32`s, a mean squared error takes half the time of the operations one by one. `sum` and `mean` may be along an axis, written as a number (with `keep`), the same one for every sum of the function. The tensors may instead all be ragged, with the same rows: what is computed by element is then ragged, and a result may end in `rowSums()` or `rowMeans()`. These add in `tensor`'s order too. On one x86-64 machine, the squared differences of two 256 by 1,024 `f32` tensors added up by rows or by columns take about a third and a quarter of the time of the operations one by one, and those of ragged tensors less than half. The compiler reads it as a `dovy.tensor` graph and lowers it to one `linalg.generic`, which `mlir-opt`, `mlir-translate` and clang compile into an object linked with the program. The function calls that kernel on the tensors' buffers, after making views contiguous. A tensor of another shape is a failure. Without MLIR's tools, when building for another machine, and in the interpreter, the function runs the same operations as a loop written in Dovy. Both compute `exp` and `tanh` of `f32` by the polynomials `tensor` uses on vector lanes (so a fused function gives the bits of the same operations on tensors), and `log` and `log1p` of `f32` by polynomials within 1 and 3 ulp, and `sin` and `cos` of `f32` within 1 ulp, the same operations in the same order, so the kernel's loop runs on vector lanes (from 2^28 on, `sin` and `cos` are the C library's, and a call that meets such an argument runs the loop); they call the C library's functions for the others, so the kernel and the loop give the same bytes. Not yet: horizontal fusion of separate functions.
  - **Chains found by the compiler.** Nothing needs to be marked for a chain written in one expression, such as `(a * b + k).tanh() - a`. Once a program is checked, the compiler finds each expression of two to twelve element-wise operations on `Tensor<f32>` or `DeviceTensor` values, and calls in its place one function it writes for that chain; equal chains share it. On the CPU, the function runs the operations one after the other on a block of 4,096 elements, then on the next block, in parallel over long tensors; on a device, it is one `@Kernel`, launched once. No tensor is made in between. The operations are `+`, `-`, `*`, `/` between tensors and with a number on either side, `-x`, `relu`, `exp`, `tanh`, `gelu`, `geluExact`, `silu` and `sqrt`; and on a device also `sigmoid`, `log`, `square`, `abs`, `maximum`, `minimum` and the gradients `reluBackward` to `siluBackward`. What the chain computes is the same, bit for bit, as the operations one by one, except on Vulkan, whose drivers may join the operations of a kernel and move the last bits. Its operands are worked out in the order written. The function runs the operations one by one when the shapes differ (broadcasting), and on the CPU for views that are not contiguous and for short tensors (under 1,024 elements, or 65,536 for two operations), where a loop over blocks gains nothing. An intermediate result with a name of its own (`let y = a * b`), or an operand that calls a function after the first operation, ends a chain there. An editor's checks and the cells of a notebook see the program as written. Not yet: `f64` tensors, a chain that ends in a reduction.
  - **Across functions.** A function that is one such expression is no end to a chain. Where its call is an operand of an operation, or is given the result of one, its operations take the place of the call: with `fun affine(x: Tensor<f32>, a: f32, b: f32): Tensor<f32> = x * a + b`, the expression `affine(x, 2.0, 1.0).tanh()` is one chain of three operations. The function's body is one expression (a `return` counts) of the operations above, of its parameters, of numbers and of calls of other such functions. It has no type parameters, no `inout`, `lazy` or variadic parameter, no condition and no annotation, and every argument is written at the call. An argument that is computed is still computed once, so a function that reads its parameter twice stays a call unless the argument is a variable, a field or a number; and arguments that do more than compute stay in the order written (`run/tensor_helpers`).
  - **Graphs built at run time.** `tensor.deferred(x)` gives a `Deferred`, whose operators and methods are those of a chain and compute nothing: they record the graph, whatever loops and conditions of the program build it. `value()` computes it, in one pass over blocks of the tensors that stay in the cache, with the loops the chains above run, so the results are those of the operations one by one, bit for bit. What is read twice is computed once, and a `value()` already worked out is kept. A graph is cut into passes of at most 48 operations, 26 tensors and 26 numbers, and a shape that broadcasts is worked out before the pass that reads it. This is for tensors on the CPU (`run/tensor_deferred`); on a device, whose kernels are compiled with the program, a graph built at run time runs its operations one by one.
- **Horizontal fusion.** Independent operations of the same kind in one step, such as the small heads of a multi-task model or the per-layer updates of an optimizer, are batched into one kernel when their shapes allow it, so many small operations cost one launch.
- **Ragged tensors.** `RaggedTensor<T>` ([14.7](14-numerics-and-ai.md#147-native-tensors)) is fused like a dense tensor, and attention over it skips the padding a dense batch would carry.
- **Vendor libraries for the heavy operations.** Matrix products, convolutions and attention call the best library for the device: an optimized BLAS on the CPU, cuBLAS and cuDNN on NVIDIA, rocBLAS and MIOpen on AMD, Metal Performance Shaders on Apple, and oneDNN where it is faster. They run at the library's own speed: buffers are passed directly, with no copies and no wrapper runtime. On the CPU, Dovy's own kernels work out every product unless the variable `DOVY_BLAS` names a CBLAS library when the program starts: `accelerate` on macOS (Apple silicon's matrix unit is reached only through it), or a file with `cblas_sgemm`. Products of `f32` matrices of a million multiply-adds or more then go to it, bias included; smaller ones, batches of small ones, dot products and products with a fused activation stay with the kernels. The library sums in its own order, on its own threads: last digits differ from the kernels', whose results are the same on any number of threads. One that is missing or gives a wrong small product at the start is refused with a line on standard error.
- **Zero-copy exchange.** Tensors share memory with other frameworks through DLPack and the buffer protocol, on the CPU and on the GPU.

## 27.7 GPU programming

GPU support is first class. Kernels are written in Dovy, read like ordinary Dovy, and are compiled by the same compiler.

```kotlin dovy
import dovy.ai.gpu.{Device, GpuSlice, Thread}

@Kernel
fun saxpy(thread: Thread, a: f32, x: GpuSlice<f32>, y: GpuSlice<f32>) {
    let i = thread.global.x
    if i < x.count { y[i] = a * x[i] + y[i] }
}

fun main(): Result<Unit> {
    let dev = Device.best()?                         // CUDA when the machine has it, else the CPU
    let x = dev.upload(xs)?
    let y = dev.upload(ys)?
    launchSaxpy(2.0, x.slice, y.slice, on = dev, threads = xs.count)?
    print(y.download()?.take(4))
    Ok(Unit)
}
```

- **A kernel and its launcher.** The first parameter of a `@Kernel` function is the `gpu.Thread` it runs as: its `global`, `local` and `block` positions and the `blockSize` and `gridSize` of the launch, each a `Dim3`. The others are plain values: numbers, `@Layout(C)` value types and `GpuSlice<T>`, a view of device memory that a kernel reads and writes through. Next to the kernel the compiler declares `launchSaxpy(a, x, y, on: Device, threads: Int, block: Int = 0): Result<Unit, GpuError>`, of the kernel's visibility, which runs `threads` threads in blocks of `block` (256 when 0). On `Device.cpu()` it calls the kernel once per thread; a kernel that fails (an index out of range, an overflow) gives an `Err` naming the first thread that failed, on every backend. A kernel cannot be generic, returns nothing and takes no `inout`, `lazy`, variadic or default parameter.
- **One kernel language, every vendor.** A `@Kernel` function is compiled through MLIR ([21.8](21-implementation.md#how-the-mlir-path-works)), and LLVM's GPU code generators where they are the last step, to PTX for CUDA, to AMDGPU code for ROCm and to SPIR-V for Vulkan. For Metal and WebGPU, the SPIR-V is translated to Metal Shading Language and to WGSL at build time. The kernel is embedded in the binary for every enabled backend, and `Device.best()` chooses at run time.
- **What a kernel may use.** Numbers, value types of C layout, `GpuSlice`, the functions it calls, loops, branches and the mathematical functions of `f32` and `f64` (`exp`, `log`, `tanh`, `pow`, `erf`, `atan2`, `floor` and the others the C library has, but `gamma` and `lnGamma`); the block's shared memory, `thread.shared<T>(n)`, a `GpuSlice` that every thread of the block sees (`n` a constant on a GPU), and its barrier, `thread.sync()`; later `Simd` and `Array`. On the CPU, a kernel that calls `thread.sync()` in its own body runs each block's threads together as fibers that meet at each call, and one that calls `thread.shared` runs block by block with the block's arrays (zeroed there, unset on a GPU); `sync` reached only through a function the kernel calls fails on the CPU with a message saying so, since the launcher sees only the kernel's body. On CUDA the arrays are in shared memory and `sync` is `bar.sync`; on Metal they are `threadgroup` arrays and `sync` is `threadgroup_barrier`. Launch a multiple of the block size when a kernel syncs: a thread past the launch's count returns at once, before any barrier. The `gpu` package's own kernels are written this way: `gpu.matmul(a, b, c, m, k, n, on = device)` (row-major `f32` matrices, tiles of 16 by 16 in shared memory, the same sums in the same order as the plain loop; from 2^20 multiply-adds, on a device that has one, the vendor's library, whose sums are the same to rounding), `gpu.softmaxRows(x, y, rows, cols, on = device)` and `gpu.layerNormRows(x, gamma, beta, y, rows, cols, eps, on = device)`, a block per row; each checks its slices' lengths and gives a `GpuError` when they are short. `gpu.attention(q, k, v, out, lse, batchHeads, seqQ, seqK, dim, causal, on = device)` is fused scaled-dot-product attention (`softmax(q kᵀ / sqrt(dim)) v` per head, head sizes up to `gpu.ATTENTION_MAX_DIM`, 128, query `i` seeing the keys up to `i + seqK - seqQ` when `causal`), which never keeps the scores and gives each query's log-sum-exp in `lse`; `gpu.attentionBackward(q, k, v, out, lse, dOut, dq, dk, dv, batchHeads, seqQ, seqK, dim, causal, on = device)` gives its gradients from them. On CUDA the mathematical functions are the compiler's own, written in plain arithmetic from fdlibm's algorithms: within 4 ulp of the C library for `f64` (16 for `pow`; `floor`, `ceil`, `round`, `trunc` and `abs` exact) and 2 ulp for `f32`, whose `exp`, `log`, `tanh`, `erf` and roundings compute in `f32` (most cards do `f64` at a 32nd or a 64th of its speed) and whose others in `f64`, rounded once. On Metal they are its `precise` functions, whose bounds Metal's specification gives, with `expm1`, `log1p`, `cbrt`, `erf` and `erfc`, which Metal lacks, written from them. Another C function in a kernel is a compile error that names it. Strings, lists, class references, allocation, fibers, recursion, function values and I/O are compile errors inside a kernel or any function it calls, told where they are used, so a kernel can never hide a slow path. Metal has no `f64`, so a kernel that uses it has no Metal form and runs on CUDA and the CPU.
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

Today the build compiles each kernel to PTX (for `sm_70` and later) through LLVM's NVPTX code generator, to AMD code objects through LLVM's AMDGPU code generator and `ld.lld`, one for each of `gfx906`, `gfx908`, `gfx90a`, `gfx942`, `gfx1030` and `gfx1100` (the same LLVM IR as the PTX's, with AMD's thread and block registers, the block's size read from the launch's dispatch packet, and its barrier), and to Metal Shading Language, and embeds them all in the binary; `Device.openCuda()` loads the CUDA driver at run time and launches the PTX, `Device.openRocm()` loads HIP (`libamdhip64`) and launches the first code object that loads on the GPU, `Device.best()` tries CUDA, then ROCm, then Metal, then the CPU, and `Device.cpu()` runs the launcher's loop. `DOVY_EMIT_KERNELS=dir` writes each kernel's LLVM IR, PTX, AMD IR and code objects and Metal source to `dir`. The ROCm launch is tested with a stand-in HIP that checks each code object and runs the kernel's host form, not on an AMD GPU. The build also writes each kernel as WGSL for WebGPU (`name.wgsl` with `DOVY_EMIT_KERNELS`): WGSL has no pointers into buffers, no 64-bit integers and no `f64`, so the kernel runs over a model of memory as words (the device's storage buffer, holding every slice of the launch, the block's shared memory and the thread's own, an address saying which), with every integer in an `i32`: 8, 16 and 32-bit ones exactly, a 64-bit one only within 32 bits, an operation whose result does not fit failing the thread as a check does. A kernel in `f64`, or calling `thread.sync()` (WGSL allows a barrier only where every thread of the block reaches it together), has no WebGPU form and says why. The WGSL runs on WebGPU in headless Chromium with the CPU's results (`tests/gpu.rs`); it is not embedded yet, since a program reaches WebGPU only from a page, through the WebAssembly target. For Vulkan, the build translates that WGSL to SPIR-V with naga and embeds it, written for blocks of 64 threads, a launch writing its own size over the entry point's `LocalSize`; `spirv-val` accepts it. `Device.openVulkan()` opens the first Vulkan device through the loader (`libvulkan.so.1`), loaded when called: its memory is one heap mapped into the program (64 MB, `DOVY_VULKAN_HEAP` megabytes up to 256), a `GpuBuffer` a piece of it, read and written in place, and a launch gives the kernel each slice's offset in it. The launchers run there as on CUDA, with the CPU's results (`tests/gpu.rs`, on lavapipe); a kernel with no Vulkan form says why at its launch. Since its integers hold 32 bits, `Device.best()` does not choose Vulkan. With `DOVY_KERNELS=mlir` the build takes the kernels to CUDA and ROCm through MLIR instead, in the `dovy.kernel` dialect ([21.8](21-implementation.md)), with the same checks and results; `DOVY_EMIT_KERNELS` then also writes that form (`name.kernel.mlir`) and what it is lowered to. The controls above beyond `Thread` are not built yet.

### Tensors on a device

`gpu.tensor.DeviceTensor` is a tensor of `f32` in a device's memory, a type of its own next to `Tensor`:

```kotlin dovy
import dovy.ai.gpu.{Device}
import dovy.ai.gpu.tensor.{to}
import dovy.ai.tensor.{Tensor, randn}

fun main(): Result<Unit> {
    let dev = Device.best()?
    let x: Tensor<f32> = randn([64, 32], seed = 1)
    let w: Tensor<f32> = randn([32, 8], seed = 2)
    let y = (x.to(dev) @ w.to(dev)).relu()       // kernels; nothing comes back
    print(y.toCpu().shape)                       // waits, then copies
    Ok(Unit)
}
```

**Why a type and not a field of `Tensor`.** A device in `Tensor` would put a test of where the elements are before every CPU operation, whose cost on small tensors is counted in nanoseconds, and would bring every kernel into every program that uses a tensor. With its own type the CPU's paths keep their speed and their bits, a program that never says `to` compiles no kernel, and mixing the two is a compile error where PyTorch fails at run time.

- **Where the elements are.** A `gpu.GpuBuffer<f32>`, row-major without gaps, from an offset, so `reshaped` and `rows(from, until)` share memory; `transposed` copies, and the products with a transposed operand (`matmulTransposed`, `transposedMatmul`) read it in place. `slice` gives the elements as a `GpuSlice` for a kernel of the program's own. A tensor is never changed after it is made, but through the functions of `gpu.tensor` that say what they write to (`copyTo`, `linearGradients`, `adamStep`), which layers and optimizers use.
- **Nothing comes back.** `x.to(dev)`, `toCpu()`, `toList()`, `item()` and a loss's `value` are the only copies. An operation returns once its kernels are queued, and those five wait.
- **Queued launches.** `dev.queued()` is the same device with launches that do not wait: they run in the order they were launched, and a kernel that fails is told by the next `synchronize`, `download`, `read` or `write`, with its name and its first failing thread. A launch on the device itself waits, as before. The CPU and Vulkan run each queued launch at once.
- **A device is its own.** What a device keeps, its queue, its freed buffers, its compiled pipelines, the failures not told yet and which product kernels it has proved right on, belongs to that `Device` and its queued view, not to the program. Several can be open at once, on one GPU too. A `Device` and its tensors stay with the fiber that made them, which the compiler checks; trainings in several fibers open one each, and give the same bits as each would alone. Two models in one fiber can share one. A tensor of one device is not an operand on another.
- **Memory is used again.** `dev.scratch<T>(n)` gives a buffer holding anything, from the block a freed one of about its size left; a training step after the first asks the driver for nothing. Since launches run in order, a block still read by a queued kernel can be given to a later one; `uploadScratch` takes one no queued kernel uses. `releaseMemory()` gives what is kept back. `dev.counts` says how many kernels were launched, how many blocks were asked of the driver and how often the program waited: a step of a training loop under way does the first only.
- **Mixed precision.** `dev.useMixedPrecision()` lets work that allows it read its inputs as `bf16` and sum in `f32`, as automatic mixed precision does in PyTorch; tensors, weights, gradients and the optimizer's state stay `f32`, and `dev.mixedPrecision` says whether it is on. For now that is the convolutions on the matrix hardware of an Apple GPU's cores (an M5's), forward, input gradient and weight gradient: the copy of the input in lines and the weights are written in `bf16`, the products read them and add in `f32`; and the matrix products on that hardware that are large enough to pay for it, whose two inputs are first copied in `bf16`: on an M5 Pro, square ones from just above 256 by 256, and in general from about ten million multiply-adds and 64 for each element copied, more for matrices too large for the GPU's cache. They are used once they have given the `f32` kernels' results to within 1%, as the root of the mean of the squares; `gpu.tensor.mixedRefusal(dev)` says why not where they are not, `DOVY_METAL_MIXED=0` turns them off, and `DOVY_METAL_MIXED=always` takes `bf16` for every product, to time it. `bf16` keeps the range of `f32`, so no loss scaling is needed. Off by default. `dev.useMixedPrecision(kept = true)` also keeps in `bf16`, in half the memory, what the layers of `ml.device` keep for their backward pass: a layer's input, the output an activation reads on the way back, the normalized rows of a norm, the queries, keys and values of an attention and its weights where they are kept (the fused kernels' two sums for each query stay `f32`). Kernels in 32-bit integers, which every backend runs, round each number to the nearest `bf16`, two to a word, on the way forward, and give the `f32` tensor back when the backward pass reads it, for as long as that layer's kernels need it; a tensor two neighbouring layers keep has one copy. The gradients are those of `f32` to well within 1%, and a transformer of six blocks takes 27% less memory for a step, its parameters and their gradients, in `f32`, counted. `dev.keepsBf16` says whether it is on, and a layer of your own keeps its tensors through `DeviceBuilder.keeper` (`keeper.keep(x)`, then `.get()`). The layers that do so are `Linear`, `Conv2d`, `MultiHeadAttention`, `GroupedQueryAttention`, `LayerNorm`, `RMSNorm` and the activations but the softmaxes and `PReLU`; the others keep `f32` (`run/ml_device_kept`).
- **Operations.** `+ - * /` with a number, a tensor of the same shape or one that repeats along the axes before and after its own; `@`, batched or by one matrix; `relu`, `gelu`, `geluExact`, `tanh`, `sigmoid`, `silu`, `exp`, `log`, `sqrt`, `square`, `abs`, `maximum`, `minimum`, `scaledAdd`; `sum`, `mean`, `sumOfSquares`; `softmax` (scaled, causal); `embedded`; and the functions `linear` (product, bias and activation in one kernel), `layerNorm`, `attention`, `conv2d`, `maxPool2d`, `dropout` and `crossEntropy`; `scan`, a recurrent cell (GRU, LSTM, `tanh` or `relu`) over a sequence; `channelNorm` (over the batch, a sample's groups or its channels, with running statistics), `rmsNorm` and `localResponseNorm`; `convNd`, of one to three dimensions with dilation, groups and transposition; `DevicePlanes`, for whatever reads a few elements of each plane at places the shape gives (poolings, paddings, resizings); `curved` (the other activations), `sloped`, `gated` and `softmaxAlong`; `bags` and `limitRows` over a table; and `joinHeads` with `rotaryAngles`, for heads that share keys; `attentionOver`, of queries over other positions. For a program that keeps a tape of its own: `sliced`, `padded` and `joined` along an axis, `gathered` rows and `picked` elements by index, `whereRows` and `maskedRows`, `sumBackward` and `summedTo` (a sum spread back, a repeated operand's gradient), `weightedSum`, `elementLoss` (mean squared, absolute, Huber, smooth L1 and binary cross-entropy, weighted by element or row), `crossEntropyRows`, `gruCell` and `lstmCell` (one step, rows masked), and `depthwise`; their gradients are new tensors or, by `addSliced`, `addGathered`, `addPicked` and `addTo`, added to one already held. A mask added to the scores (padding, a window, a bias for each head) goes through the fused kernels too, which keep each query's largest score and the logarithm of its sum apart, so that a masked score of -1e9 costs no precision. Each has its backward form, named after it.
- **Kernels.** Every operation has a portable form without `thread.sync()`, which all backends run. The matrix product, the cross-entropy and the layer norm of long rows, and attention have one in tiles as well, for CUDA, ROCm and Metal; on Apple GPUs the product is one written in Metal's language for `simdgroup_matrix`, chosen once it has compiled and given the portable kernel's results on small products (`productsOn(dev)` says what products run on, and why not on these; `productPath(m, k, n, dev)` what one product does). `Device.kernelTimes()` gives what each kernel cost there under `DOVY_METAL_PROFILE=1`. On an M5 and later GPUs products run on the matrix hardware of the cores, through `matmul2d` of Metal's tensor operations in a kernel of ours that finishes bias, activation and sum in registers (`DOVY_METAL_TENSOR=0` turns it off), except the largest transposed ones. On other Apple GPUs a product from 32768 multiply-adds (`DOVY_METAL_MPS_WORK`) goes to Metal Performance Shaders, once that has given the right results on small products (`DOVY_METAL_MPS=0` turns it off), and its bias and activation to a kernel after it. A kernel in tiles that Metal's compiler refuses gives way to the portable one, with one message on standard error that says why and where the source is, and on CUDA and ROCm products go through cuBLAS and rocBLAS where they are installed (`Device.multiply`, which is Metal Performance Shaders on Metal; `DOVY_CUBLAS_LIBRARY` and `DOVY_ROCBLAS_LIBRARY` name them), loaded when first asked for; attention is there `gpu.attentionOf`, the fused kernels above over heads that lie side by side in `[batch, positions, 3 * size]`, so it moves no head. On Apple GPUs attention is products and a softmax instead, faster there, and keeps its weights for the way back (`DOVY_METAL_FUSED_ATTENTION=1` takes the fused kernels). Layer norm and softmax give each row a SIMD group there (`DOVY_METAL_ROWS=0` turns this off), and convolutions, pooling, group norm and `permute` have kernels in 32-bit arithmetic (`DOVY_METAL_WINDOWS=0`); on an M5 `conv2d` and its ways back are products on the matrix hardware of the cores over one padded copy of the input, each used once it has given the portable kernels' results on the device. In these kernels a product and the sum it is added to round once (`gpu.mulAdd`), and inner loops read `slice.peek(i)`, an `unsafe` function that does not check its index and is called in `unsafe` blocks of the package, the operation having checked the sizes; so results are the CPU's to rounding, not to the bit.

`Device.openMetal()` opens the default GPU of a Mac with Apple silicon, and `Device.best()` chooses it there: Metal's messages go through the Objective-C runtime, loaded when called, each kernel's source is compiled at its first launch without fast mathematics, buffers are shared with the program, and launches are encoded one after the other until the program waits. A kernel in `f64` has no Metal form and gives an `Err` at its launch.

**A sequence stays there.** `scan` keeps everything a sequence needs in tensors of all its steps, whose rows each step reads and writes by a stride. The input's part of the gates is one product over the whole sequence and so is each weight's gradient; a step is two kernels, the state's part of the gates and the gates, all in one. Reading a sequence from its end is the same with the steps in the other order, so two directions share one output and nothing is turned round.

**Vulkan and checks.** WGSL has no way to leave a kernel but a `return`, which drivers turn into a branch around all that follows: a long line of checks, one for each index and each sum, nested deeper than Mesa's CPU driver takes. A check outside a loop only marks the thread as failed; a load after it reads the first word and a store writes nothing, and the thread leaves at its end or before a loop.

**Status.** Built: all of the above (`run/gpu_tensor`, on the CPU device; `tests/gpu.rs` runs the same program on Vulkan, with lavapipe; through the CUDA driver's functions and through HIP's on a stand-in that takes the PTX and the AMD code objects and runs the kernels' host form; and through Metal's messages on a stand-in for its framework that compiles the kernels' Metal source as C++ and runs it on the CPU). Not run yet on a real GPU of any vendor. Left: `bf16` and integers, tensor cores in kernels, fusing a chain of elementwise operations into one kernel, and Vulkan launches that do not wait.

### Backend-specific operations

Portable code is the default: a tensor operation or a `@Kernel` runs on every backend. When one platform has something faster or something no other has, code can use it directly, and the rest of the program stays portable.

- **Per-backend packages.** `gpu.cuda`, `gpu.rocm`, `gpu.metal`, `gpu.vulkan` and `gpu.webgpu` each expose what only that backend has. CUDA: cuBLASLt with epilogues (bias, GELU, FP8 scaling), cuDNN's fused graphs, CUTLASS-style tensor-core operations (`mma`, `wgmma`), the tensor memory accelerator (`tma.load`), thread-block clusters and distributed shared memory, NCCL, NVSHMEM, CUDA graphs, streams with priorities, unified and pinned memory, MIG and MPS queries. ROCm: rocBLAS, hipBLASLt, MIOpen, rocWMMA matrix cores, RCCL. Metal: Metal Performance Shaders and MPSGraph, `simdgroup_matrix` operations, unified memory without copies, and the Neural Engine through Core ML for inference. Vulkan: cooperative matrices, subgroup operations, push constants. WebGPU: subgroups and `f16` where the browser has them.
- **Asking what a device has.** `dev.backend` (`Cuda`, `Rocm`, `Metal`, `Vulkan`, `WebGpu`, `Cpu`), `dev.cuda?.computeCapability` (`sm_90`), `dev.has(Feature.TensorCores)`, `Feature.Fp8`, `Feature.Bf16`, `Feature.Tma`, `Feature.UnifiedMemory`, `Feature.SubgroupMatrix`. `dev.cuda` is null on any other device, so the compiler makes code check before it uses CUDA-only calls.
- **Variants of one kernel.** A `@Kernel` may have variants for a backend or a capability; the launch picks the most specific one the device supports, and the portable one otherwise:

```kotlin
@Kernel
fun matmul(thread: Thread, a: GpuSlice<bf16>, b: GpuSlice<bf16>, c: GpuSlice<f32>, n: Int) { /* portable tiles */ }

@Kernel(variantOf = matmul, on = Cuda, minCapability = sm_90)
fun matmulHopper(thread: Thread, a: GpuSlice<bf16>, b: GpuSlice<bf16>, c: GpuSlice<f32>, n: Int) {
    let tile = cuda.tma.load(a, ...)            // CUDA-only calls are allowed here
    cuda.wgmma(tile, ...)
}

@Kernel(variantOf = matmul, on = Metal)
fun matmulApple(thread: Thread, a: GpuSlice<bf16>, b: GpuSlice<bf16>, c: GpuSlice<f32>, n: Int) {
    metal.simdgroupMatrixMultiply(...)
}
```

  Inside a variant, that backend's intrinsics are in scope; outside one, using them is a compile error, so portable code can never call a CUDA instruction by accident. Every variant is tested against the portable kernel's results.
- **Custom tensor operations with dispatch.** `@Op` declares a tensor operation once, with its shape rule and its derivative, and registers implementations per backend (a `@Kernel`, a vendor library call, or plain tensor code as the fallback). Layers call the operation; the dispatcher picks the implementation for the tensors' device. This is how `ml` reaches FlashAttention-style fused attention on CUDA, MPSGraph on Apple and the portable kernel elsewhere, and how a user adds their own fused operation, as `torch.library` and custom CUDA extensions do in PyTorch, with no C++ and no separate build:

```kotlin
@Op
fun fusedRmsNorm(x: Tensor<bf16>, weight: Tensor<bf16>, eps: f32): Tensor<bf16>
    = rmsNormReference(x, weight, eps)          // fallback, and the reference in tests

@Op.impl(fusedRmsNorm, on = Cuda) fun rmsNormCuda(...) = rmsNormKernel.launch(...)
@Op.impl(fusedRmsNorm, on = Metal) fun rmsNormMetal(...) = metal.mpsGraph { ... }
@Op.grad(fusedRmsNorm) fun rmsNormBack(...) = ...
```

- **Existing vendor code.** A `.cubin`, `.ptx`, `.hsaco` or `.metallib` loads with `device.load(path)`, as do a `.fatbin` and a `.metal` source, and `module.launch(name, args, blocks, block)` runs one of its kernels on the buffers, and in the order, of the device's Dovy ones: `args.value(v)` passes a scalar, `args.buffer(slice)` an address and `args.slice(slice)` an address and its count. Nothing checks these arguments against the kernel. CUDA C++, HIP or Metal Shading Language sources compile at build time through `[gpu] sources` in `dovy.toml`, and the program loads them with `device.built(name)` (below). Libraries such as FlashAttention, xFormers or Triton-generated kernels are usable this way until Dovy kernels match them.
- **Builds and tests.** A program built for a target without a backend leaves that backend's variants out. `dovy test --device cuda,metal,cpu` runs the same tests once on each device present: `Device.best()` opens the one named, as it does in any program with `DOVY_DEVICE` set to a backend (`metal`), one of its GPUs (`cuda:1`) or a `DeviceInfo.id`. A device that is missing is told as skipped, never as passed, and a run in which every one is missing fails. Under `--device`, a launch of a kernel with variants runs the portable kernel first and then each variant the device can run, from the same contents, and gives an `Err` that names the first element that differs: ``variant `x` of kernel `y` on Cuda: xs[0] is 4, and the portable kernel gives 3 (4 of 4 elements differ)``. Floating-point numbers may be off by a thousandth of their size, or of the mean size in their slice; anything else must be the same bit for bit. `DOVY_COMPARE_VARIANTS` sets another tolerance, or `0` to leave it out, and `dev.compareVariants(within = 1e-3)` asks for it in any program. Each launch then waits for the device and copies its slices, so it is for tests.

**Sources built with the program.** `[gpu]` in `dovy.toml` lists kernels already written for one vendor:

```toml
[gpu]
sources = ["kernels/axpy.cu", "kernels/axpy.hip", "kernels/axpy.metal"]
include = ["kernels/include"]          # where `#include "..."` looks, after the file's own folder
cuda = "sm_70"                         # the oldest CUDA capability to compile for; this is the default
rocm = ["gfx90a", "gfx1100"]           # the AMD GPUs; six of them unless given
```

`dev.built("shop.axpy")?` is the module of the files named `axpy` of the package `shop`, in the form the device takes: PTX from the `.cu` file on CUDA, a code object for its architecture from the `.hip` file on ROCm, the `.metal` source on Metal. `module.launch` then runs its kernels as those of `device.load`. A `.cu` file is compiled by `nvcc` (`DOVY_NVCC`, `CUDA_HOME`, `CUDA_PATH` or the `PATH`), and without it by `clang`, which also compiles `.hip` files: with neither toolkit installed it has the words of the language (`__global__`, `threadIdx`, `__shared__`, the barriers and the mathematics), not the vendor's libraries. A `.metal` file is one source, which Metal's compiler reads on the Mac that runs the program and checks at build time on a Mac; it includes nothing of the package. An error in a source fails the build with the compiler's message. Where no compiler for a file is installed the program is still built, and `built` gives an `Err` that says what was missing, so a machine without the toolkit can build the rest. Sources are compiled only for a program that calls `built`, and again when one of them, or a header beside them, changes.

**What each package has today.** A block's threads run in groups that read each other's values without shared memory, and each backend has its own instructions for it. They are functions marked `@BackendOnly`, called by the package's name from a variant of a kernel:

| Package | The group | Functions |
|---|---|---|
| `gpu.cuda` | A warp of 32 threads | `lane`, `laneCount`, `warp`, `shuffle`, `shuffleXor`, `any`, `all`, `ballot`, `countIf`, `sum`, `max`, `min`, `clock` |
| `gpu.rocm` | A wave of 64 or 32 threads, by the GPU | `lane`, `laneCount`, `readLane`, `readFirst`, `any`, `all`, `ballot`, `countIf`, `sum`, `max`, `min`, `clock` |
| `gpu.metal` | A SIMD group | `lane`, `laneCount`, `simdgroup`, `simdgroupCount`, `isFirst`, `sum`, `product`, `max`, `min`, `prefixSum`, `shuffle`, `readFirst`, `any`, `all`, `countIf` |
| `gpu.vulkan`, `gpu.webgpu` | A subgroup, where the device has them | `lane`, `laneCount`, `isFirst`, `sum`, `product`, `max`, `min`, `prefixSum`, `shuffle`, `readFirst`, `any`, `all`, `countIf` |

Numbers are `f32`, conditions `Bool`, lanes and counts `Int`. The compiler writes the GPU's instruction in place of the call (`shfl.sync`, `vote.sync`, `v_readlane`, `simd_sum`, `subgroupAdd`); `sum`, `max` and `min` of `gpu.cuda` are five exchanges over a whole warp, and those of `gpu.rocm` a loop over the lanes that call. A kernel that calls one of them has code for that backend and no other. `tests/gpu/groups.dovy` compares them with the portable kernel: on an Apple GPU and on a software Vulkan driver as they are, and for CUDA and ROCm on threads of the building machine that stand for a warp or a wave, the instructions being those LLVM writes. No NVIDIA or AMD GPU has run them yet.

**Status.** Partly built, roadmap step 5.4, *Backend-specific operations*. Built: `dev.backend` with every backend named, `dev.has(Feature...)`, `dev.cuda?.computeCapability` (read from the CUDA driver), `Device.planned(backend, capability)`, a device that answers what it has and runs nothing, for choosing code and testing that choice on a machine without the device, and dispatch as a library, `gpu.Op`: a reference implementation, implementations per backend and per minimum capability, the most specific one the device has chosen at each call, a registered derivative, and `verify`, which compares each implementation the device can run with the reference (`run/gpu_devices`). `Device.cuda()` is now `Device.openCuda()`, the property `cuda` taking its name. The annotations are built in both compilers: `@Kernel(variantOf = "matmul", on = "Cuda", minCapability = "sm_90")`, whose base kernel's launcher picks the most specific variant for the device (`run/gpu_kernel_variants`), every variant but one for the CPU compiled for GPUs as any kernel is, so that Metal runs a variant for Metal (`tests/gpu/variants`, where two packages also have kernels of one name on one device; no variant has run on a CUDA, ROCm or Vulkan device yet); `@Op` with `@OpImpl(of = "name", on = "Cuda")` and `@OpGrad(of = "name")` in place of `@Op.impl` and `@Op.grad`, a dotted annotation name meaning a package, the compiler declaring `nameOn(..., on)` and `nameOp()`, a `gpu.Op` (`run/gpu_ops`); and `@BackendOnly(on = "Cuda")` for what only one backend runs, whose call from anything but code of that backend is a compile error (`errors/gpu_kernel_variants`, `errors/gpu_ops`). Their arguments are strings, not bare names. Also built: `device.load`, run on an Apple GPU from a `.metal` source (`tests/gpu/modules`; a `.metallib` loads there, and none of its kernels has been launched yet; the CUDA and ROCm files have run on stand-ins only), `dovy test --device` with its comparison of variants (`run/gpu_variants_compared`), and `[gpu] sources` in both compilers (`tests/gpu/sources`, compiled by `clang` and run on stand-ins for CUDA and ROCm and for Metal; `nvcc` and a GPU have not run it yet). The per-backend packages are built for what a group of threads has (above). Left in them: the tensor cores and the tensor memory accelerator, cooperative and `simdgroup` matrices, and the fused graphs of the vendors' libraries.

## 27.8 Automatic differentiation

`@Differentiable` is part of 1.0. The compiler differentiates functions as a source transformation on its intermediate representation, before optimization, so the derivative is optimized together with the original code and runs as compiled code, with no tape interpreter.

```kotlin dovy
import dovy.math.diff.{valueAndGrad}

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

**Status.** Reverse mode and forward mode are compiled.

- **Functions:** `@Differentiable` functions of `f32`, `f64` or `Tensor` parameters (`Int` parameters are constants), or of value types whose fields are those or such value types, returning `f32`, `f64` or a `Tensor`. The gradient of a value parameter is a value of its type; in the body, a value parameter is read through its fields or passed whole (or one of its value fields, or `T(...)` with every field by position) to another such function (`run/autodiff_values.dovy`). Forward mode takes a tangent of the value's type, `jacobian` by a value gives a value whose fields are the jacobians by each field (a tensor result needs every field to be a tensor), and `valueAndStep` gives the optimizer the value's tensors in the order of its fields (`run/autodiff_values_forward.dovy`). A `List<Tensor<f64>>` or `List<Tensor<f32>>` parameter has a list of the same length as its gradient; in the body it is looped over (`for w in ws`), read by index (`ws[i]`) or passed whole to another such function (`run/autodiff_lists.dovy`).
- **Bodies:** `let`s, `var`s and their assignments, nested `for` and `while` loops, `if` expressions and statements, with loops, `var`s, mesh operations and further `if`s inside their branches, and `break` and `continue` anywhere in a loop's `if` statements (`run/autodiff_branch_loops.dovy`, `run/autodiff_mesh_branches.dovy`). A branch holding a loop, or making tensors on a mesh from a `Mesh`, is compiled as a loop that runs once or not at all; a `continue` inside a branch skips the rest of its iteration through a flag of the iteration's own.
- **Operations:** the elementary functions of `math.diff` (`exp`, `log`, `sqrt`, `tanh`, `erf`, `abs`, `sin`, `cos`), the same functions and `asinh` and `log1p` called as methods of a scalar (`x.erf()`), `min`, `max` and `clamp` of scalars, matrix products (batched too: over the last two axes, each adjoint summed back over the batch axes its operand was broadcast along, vectors on either side as `@` takes them; `run/autodiff_batched_matmul`), reductions, `softmax`, `max`, `min`, activations (`relu`, `tanh`, `gelu`, `geluExact`), `exp`, `log`, `log1p`, `sqrt`, `sin`, `cos`, `asinh`, `erf` and `abs` of tensors, element by element, the selecting operations (`clamp(low, high)`, `atLeast(k)`, `atMost(k)`, `maximum(other)`, `minimum(other)`, `masked(mask)`, `unmasked(mask)` and `select(mask, a, b)`, with PyTorch's subgradients: 1 on a clamp's bounds, 0 for `abs` at 0, a tie of `maximum` or `minimum` to the receiver), masks (`above`, `below`, `greater`, `less`, `sign`, `step`, `inside`) as constants, a scalar on either side of a tensor operator (`f32(1) - x`), tensors made from constants inside the function (`zeros<f32>([b, n])`), reshapes, transposes, slices, indexing and scatter-style writes, and calls to other `@Differentiable` functions (imported ones too).
- **Clusters:** `ShardedTensor` and `PerDevice` parameters, the mesh's operations and the collectives, with gradients equal to the same computation on plain tensors.
- **API:** `grad`, `valueAndGrad`, `vjp`, `jvp`, `jacobian`, `wrt` to choose the gradients, `valueAndStep` for a training step, and `@Derivative(of = f)` for a hand-written derivative. Package `ml`'s layers and losses are differentiable functions.
- **Memory (done):** the pullback keeps only what derivatives read; unused gradients are not computed; the optimizer runs inside the backward pass; `@Checkpoint` and `@MemoryBudget` recompute instead of storing; sums into gradients happen in place; the pullbacks of `relu`, `tanh` and `sqrt` are fused kernels.
- **Not yet:** a `return` inside a branch; `break` and `continue` inside an `if` expression; an `if` expression giving a tensor on a mesh none of whose kind it names; `Simd`; forward mode, `jacobian` and `valueAndStep` of functions of `List<Tensor>` parameters; value types as results; forward mode through `max`, `min` and hand-written derivatives; freeing values at their last use inside the backward pass; and fused kernels beyond the elementwise activations.

### Training on a device

`ml.device.onDevice(model, dev)` copies the parameters of an `ml` model to a device and gives a `DeviceModel`, which computes there what the model computes on the CPU. The layers keep one definition of their options, names and initialization; the device has its own form of each, a `DeviceLayer` over `DeviceTensor`s with the same `forward`, `backward` and `backwardParameters`.

```kotlin
let net = onDevice(model, Device.best()?)?
let opt = DeviceAdam(net.parameters(), rate = 0.001, weightDecay = 0.01, maxNorm = 1.0)
for (x, labels) in batches {
    let loss = crossEntropy(net.forwardFrom(x), DeviceIds(labels, [labels.count], net.device))
    net.backwardParameters(loss.grad)
    opt.step()                       // no copy back: loss.value would wait
}
net.pull()                           // the trained parameters, back in `model`
```

- **One block for the parameters, one for their gradients.** An optimizer's step is one kernel over all of them, with the gradients' clipping (`maxNorm`, whose norm stays on the device) in it. The first `backward` after a step writes over the gradients and the next ones add to them, so none is spent on zeroing.
- **Fused layers.** The sum of a residual connection is made by the last kernel inside it, forward and backward. A `Linear` or a `Conv2d` and the `ReLU`, `Tanh` or `Sigmoid` after it are one kernel. A `Linear` and the `GELU` after it are one kernel that writes both, the second pass needing what the GELU was given; a layer norm's two gradients are one sum. A convolution of up to 256 weights a filter reads its input where it is; a larger one, and the gradient of any filters, is a matrix product over the unfolded input. The three projections of `MultiHeadAttention` lie side by side, so one product gives queries, keys and values and one the gradient of their input.
- **Embeddings.** The rows a batch reads are sorted by id on the CPU, where the ids come from, so each row's gradient is summed by one thread, in order, with no atomic operation: the same result at every run.
- **What has a form.** Every layer of `ml` that has a `forward`, with its options, but these: `FakeQuantize` and `QATLinear` (training for int8), `Embedding(sparse = true)`, whose gradient is for the CPU's `SparseAdam`, and a `Hooked` with functions, which watch tensors on the CPU. `Dropout` draws other masks than the CPU's. A model with one of these is an `Err`, never a silent copy to the CPU; `custom` gives a form for a layer of the program's own.
- **Layers of several inputs, models of several parts.** A layer that is not called with one tensor keeps its calls in its form: `DeviceDecoder.decode(target, memory, targetMask, memoryMask)`, `DeviceEncoder.encode(x, mask)`, `DeviceBilinear.forward2`, `DeviceSelfAttention.attend(queries, memory, mask)`, and `DeviceRecurrent.run(x, start, startCells, lengths)` with `lastStates` and `lastCells`; each has its way back (`decodeBackward`, `runBackward`...). `lengths` does what `runPacked` does on the CPU: a sequence past its end keeps its state and gives zeros. `net.part("decoder")` finds a form in an `ml.ModuleDict` or an `ml.ModuleList` by the name its parameters have in a checkpoint, and `net.root` is the form of the model itself.
- **Families.** A pooling, a padding, a normalization by channel or a convolution says what it computes as data (`Layer.asPlan`, a `LayerPlan`), and the device has one form for each family. A layer of the program's own that gives a plan has that form without `custom`.
- **State.** Running statistics (`BatchNorm2d` and the others) live on the device as buffers: a training step moves them there, `train(false)` uses them, and `pull` and `push` copy them with the parameters.
- **Checkpoints.** `net.save(path)` writes the file `ml.save` writes and `net.load(path)` reads one: a model trained on a device loads on the CPU, or the other way, with nothing to convert.
- **The same results.** `run/ml_device_layers` compares each layer with the CPU's, one by one: output, input's gradient, two steps of gradient descent, running statistics and evaluation, within 1e-5. `run/ml_device` trains a perceptron, a convolutional network and a transformer on the CPU and on a device from the same parameters: the losses agree within 2e-4 and the parameters within 2e-5 after six steps of AdamW.

### Training on several GPUs

`Device.all()` lists the GPUs `Device.best()` may choose, and `Device.list(backend)` those of one backend, Vulkan's too: a `DeviceInfo` each, with its `backend`, its `index` as the driver counts, its `name` and an `id` that is the same at every run (CUDA's and HIP's UUID, Metal's registry number). Listing opens none. `info.open()`, `Device.openAt(backend, index)` and `Device.openId(id)` open one, and `openCuda`, `openRocm`, `openMetal` and `openVulkan` take an index, 0 by default. Each open device has a queue and memory of its own, two on one GPU as well, so independent trainings take a device each. `x.moved(dev)` copies a `DeviceTensor` to another device, and `copyTo(out, x)` writes one over another wherever they are: between two GPUs of one driver the bytes go from one to the other, else through the program's memory.

`ml.device.replicasOn` trains one model on several devices:

```kotlin
let devices = Device.all().map { it.open()? }
let team = replicasOn(model, devices) { ps -> DeviceAdam(ps, rate = 0.001) }?
for (x, labels) in batches {
    let loss = team.step(labels.count) { r ->
        let made = crossEntropy(r.net.forwardFrom(r.share(x)), DeviceIds(r.shareOf(labels), [r.rows], r.net.device))
        r.net.backwardParameters(made.grad)
        made.value
    }?
}
team.pull()                          // the trained parameters, back in `model`
```

- **The step of one device.** Each replica takes its share of the rows, computes its mean loss and its gradients, and `step` averages the gradients with the shares' weights: the parameters that follow, and the loss `step` gives, are those of one device on the whole batch, but for rounding. The limit on the norm (`maxNorm`) is on the averaged gradients.
- **The same bits.** A device adds up one span of the gradients, in the order of the replicas, and the others copy its sum, so every element is added up once and the replicas never drift apart. Each device sends and receives what a ring would.
- **The vendor's collectives.** On several GPUs of NVIDIA or AMD, the sum goes through NCCL or RCCL when the library is installed (`libnccl.so.2`, `librccl.so.1`, or the file that `DOVY_NCCL_LIBRARY` or `DOVY_RCCL_LIBRARY` names): `team.through` says which, `"copies"` being the exchange above. Every replica is given the same bits either way; the last digits may differ from those of the copies, since the library chooses the order of its sums. `Device.joined(devices)` gives a program of its own the same group, as a `gpu.DeviceGroup`. The CUDA devices of a program share the driver's primary context with such libraries.
- **What layers keep.** Running statistics are averaged with the gradients. `Dropout` draws other numbers on each replica, and a layer of the program's own reads `DeviceBuilder.replica` for its seed.
- **A failure moves none.** Every device has finished, and told its failures, before any replica takes the step: `step` then gives the `Err`, and the parameters are those before it.
- **One fiber.** The program queues each device's work in turn, and the devices compute at once. Reading `made.value` inside the block waits for that device, so a program that wants all of them busy reads the loss now and then, not at every step, and gives `0.0` for the others.

`run/ml_device_replicas` checks one, two and three replicas against one device, on the CPU, on Metal and Vulkan, and on a stand-in for a machine with two and three CUDA or ROCm GPUs that refuses a kernel given another GPU's memory, and that stands for NCCL and RCCL too. Neither library, and no machine with two GPUs, has run it yet.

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

**Missed gates.**

- **Checked `Int` sum** (and so the autovec suite's mean): C's reference adds without checking, while Dovy keeps the overflow check. Against C with the same checks, Dovy is 1.2 to 2 times faster. The owner settled it on 15 December: the gate keeps its plain C reference and the miss is a recorded exception ([decision log](decisions.md)).
- **SIMD dot products:** their times on the shared machine vary by a third between runs; a dedicated gate machine will settle them.
- **FFT:** it meets its target at 2^20 points, but takes about 1.2 times C's time at 2^18 points, where index and overflow checks the range analysis cannot yet prove weigh more.

**Not yet in place:** the rest of each suite (JSON, runtime, collections), compile-time and binary-size budgets, dedicated machines, and runs on every merge. This table is replaced at each measurement; earlier ones are in `bench/results/HISTORY.md`.

**The runtime and collections suites, 15 December 2026**, on the same kind of shared 4-core machine, each against its C reference: fiber spawn 0.22x (met), context switch through a channel 1.40x (met as a single benchmark, under 1.50x), JSON encoded and decoded with the standard library 3.5x of a hand-written C writer and reader (**missed**), TLS 1.3 handshakes against OpenSSL 0.77x (met); `List` 1.20x (**missed**, target 1.10x), `Map` 0.61x (met), `Set` 1.96x (**missed**), a `Seq` pipeline 1.09x (met; 44x before a chain made and run in one expression became one loop, and as fast as the hand-written Dovy loop, so its C reference checks overflow as the Dovy loop does) and `ConcurrentMap` reads and writes 16x of a C table under a reader-writer lock (**missed**). The `int-sum` and `fft` entries keep their checks by decisions of the same day. The misses, `mir(instance)`, the dedicated machines and the runs on every merge are Phase 7's performance row ([roadmap](roadmap.md)). Measured again on 26 December on an Apple Silicon Mac in use, not a gate machine (`bench/results/2026-12-26-collections-macos-arm64.md`): JSON 0.54x, `List` 1.14x to 1.19x, `Map` 0.32x, `Set` 1.52x, and `ConcurrentMap` 4.39x of a C table under a reader-writer lock, 3 to 5 times a plain `Map`.

Targets come into force with the phase that builds what they measure ([roadmap](roadmap.md)): scalar, numeric, SIMD, startup, memory, concurrency, data and web targets from Phase 3; CPU tensors, CUDA and Metal, training and inference from Phase 5, and every GPU backend at 1.0.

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

This document is licensed under [CC BY-NC-ND 4.0](../LICENSE-DOCS), like the documentation.
