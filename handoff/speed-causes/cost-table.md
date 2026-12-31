# Speed causes across programs, after 0.5.7

Base: `next-version/0.5.7/joined-c1ca1edb8.bundle`. Private.

## 1. Loops over a list's vectors that store them back (commit 466ad2e1)

`speed-causes-on-c1ca1edb8.bundle` (branch `lam`, three commits on c1ca1edb8: 466ad2e1, 7165a2b3 and 1fe68dd5), also as patches.

`for (i, v) in xs.lanes(like).indexed() { xs.storePartial(i, ...) }` (27.5) and
loops that use `Simd.loadPartial` and `storePartial` on a list are now loops
that write the list in place (14.5, lower/inplace.rs): the list is made unique
and its count read once before the loop; a full vector is read and written at
the block; a vector that crosses an end of the list goes lane by lane as before.
Both compilers: inplace.rs, simd.rs, uses.rs (`lent`), lists.dovy, simd.dovy,
function.dovy (one field).

Figures (clang 23.1.7, x86-64-v3, instructions by callgrind, sizes cut by 8):
simd-clamp 127.3 to 71.0 million (C 57.3; C/Dovy 0.45 to 0.80). The loop went
from 17 instructions a turn to 6. The other 38 programs: within 0.3%, but for
hashmap and knucleotide, whose counts move by themselves (random hash key).

Tests: new program tests/conformance/run/simd_lanes_in_place.dovy (tail, empty
list, list shorter than a vector, start before the list and past its end, a
second holder of the list that must keep its elements), same output from the
base compiler and the new one, dev and release. `selfhost_lower` 4 of 4
(with DOVY_LOWER_ONLY=simd, which includes the new program), `selfhost_llvm`
3 of 3. The conformance suites were not run: left to the join.

Nothing checked is given up: the range of each vector is still tested, in two
comparisons in place of three (a count is never negative).

## 1b. The range test of vectors in in-place loops (commit 7165a2b3)

In a loop that writes a list in place the count is read before the loop.
`Simd.load(xs, i)` and `xs.store(i, v)` there tested `0 <= i`, `count >= N` and
`i <= count - N` each turn; now `0 <= i` and `i <= count - N`, the bound
computed once (a count is never negative, so with fewer than N elements the
bound is below every `i` that passed the first test). Found by "Speed up
compiled Dovy code" in zlib's `stepsOf`. Only simd.rs and simd.dovy.

39 programs with both commits: simd-clamp -44.2%, levenshtein -0.9%, the rest
within 0.3% (hashmap, knucleotide, parcels move by themselves). Failures
checked by hand, dev and release, old and new compiler: a list shorter than a
vector, a start past the end, a negative start, an empty list all still fail
with "index out of range" at the same line. `selfhost_lower` 4 of 4
(DOVY_LOWER_ONLY=simd), `selfhost_llvm` 3 of 3 on 7165a2b3. zlib's own
figures not measured (its branch is on 9ea963d2a): asked of its thread.

Not in: the same two-comparison test for EVERY `Simd.load` gives spectral-norm
-21.9% but levenshtein +7.0% (LLVM reloads four constants from the stack in
its second loop). The call is `lanes_inside` in `load` of simd.rs.

zlib's `ensures 1 <= result` on `lower(higher(back, 1), most)`: no compiler
change. `lower` must also promise `result == a or result == b`; then the
condition is proved (`dovy check --costs`: "check always" to "no cost").

## 1c. The library's radix sort (commit 1fe68dd5)

Only crates/dovy_hir/src/prelude.dovy (`__radixOffsets`, `__radixPass`,
`__radixPassBy`, `__radixPlace`, the packed passes, the one-pass case of
`__radixBy`; new `__radixBase` and `__radixShift`). Counting cost 20
instructions per key and pass, moving 22: a multiplication and an addition
tested for overflow, a shift tested to be below 64, the index tested for its
sign and its bound, the count tested before `+ 1`. Now a table's start is kept
to its low 20 bits and joined to the digit by `|`, a shift is kept to its low
six bits, counts and positions use `wrappingAdd` (each stays below the number
of elements), and counting goes digit by digit. Every index is still checked:
counting is 11 instructions, moving 18 to 21.

sort (1,000,000 records and numbers): 288 to 213 million instructions (C 140);
time 64 to 60 ms (C 50), 15 runs each. All 39 programs with the three commits:
sort -22.9% at the small size, simd-clamp -44.2%, levenshtein -0.9%, the rest
within 0.3%.

Tests: new tests/conformance/run/sort_radix_ranges.dovy (ten ranges against a
sort by comparison: one digit, several, all 64 bits, negatives, both ends of
`Int`, equal keys, 300,000 keys of seven values), same output old and new, dev
and release. The 80 conformance programs that sort or use vectors pass in dev
and release (DOVY_CONFORMANCE_ONLY). `selfhost_llvm` 3 of 3 on 1fe68dd5.
"Speed up Dovy's maps and text" part 1 does not touch these functions.

binary-trees (time 0.78 of C): nothing built. Per node it is the tests on the
`inout` pool (shared, null), the stack-room test, the status after each call,
and 16-byte nodes against C's 8 (twice the cache misses): the first is with
"Speed up compiled Dovy code" together with calls unfolded in place, the
others are guarantees or the benchmark's choice of `Int` fields.

## 2. Priced, and who has it

Share of instructions that go when the thing is switched off (stand-in clang):

| program | index checks | overflow checks | "list shared?" | all three and counts |
|---|---|---|---|---|
| binary-trees | 3.4% | 6.9% | 4.6% | 17.3% |
| graph | 19.4% | 0 | 13.5% | 36.6% |
| list | 4.3% | 5.4% | 17.7% | 25.8% |
| pipeline | 0 | 27.1% | 2.2% | 29.3% |
| spectral-norm | 10.5% | 20.6% | 0 | 31.0% |
| stencil | 1.1% | 0.9% | 8.3% | 7.8% |
| simd-clamp (before) | 0 | 0 | 20.2% | 25.2% |

- Local lists that nothing else can hold (`var xs = []`, only added to, read,
  popped, returned): 4 of the 20 instructions of each `add`, 4 of the 9 of each
  `removeLast`. Taken by "Speed up compiled Dovy code" as an extension of its
  field analysis (alone.rs).
- spectral-norm: `Simd.load(v, j)` under `while j < whole`, `whole = n - n % 4`,
  keeps a range check that stops unrolling. Proved, it is 22% (123 to 96
  million, C 84). Given to "Write zlib in Dovy and benchmark it".
- pipeline: the 27% are overflow checks on `it * round + 1` and `a + b`, which
  C does not make. Kept: they are what stops a wrong sum.

## 3. Does not pay

- Room reserved before a loop that adds once a turn: list -0.6%, simd-clamp
  -0.7%. Large blocks already grow by remapping pages.
- matmul, saxpy, simd-dot at small sizes look 0.5 to 0.7 of C only because
  valgrind counts realloc's `rep movsb` per byte; their inner loops equal C's.
- Lambda environments on the heap: already kept in the frame on this base
  (commit 3cdd20a3), nothing left to do.
- Start of a program: 355,000 instructions against C's 259,000.

## 4. Memory: cache misses are not a general cause

Cachegrind's model, Dovy against C, 38 programs (`lab/miss.sh`): first-level
data misses are within 10% of C's on 21 programs and below C's on deltablue and
interpreter. Above: sort 2.3 times, binary-trees 2.1, hashmap 2.1, pipeline 2.1
(198,000 against 96,000: the list built before the chain), cd 1.8, knucleotide
and logs 1.6, json 1.5, havlak 1.4. Each of these has an owner. So what Dovy
loses to C is instructions executed, not the layout of its data.

## 5. Also looked at

- graph: the time is in `PriorityQueue<Item>`, a field list of values nothing
  else holds: index check with the count read again, shared test and null test
  in both sift loops, 36.6% together. Sent to "Speed up compiled Dovy code" as a
  case for its field analysis (values without references, not only numbers).
  The comparison lambda is already called directly.
- binary-trees (best form, nodes in a list): 50 instructions a node made, 35 a
  node visited; the list tests above, and at each call the frame pointer, the
  stack test and the test of the returned status.
- int-sum: 19 instructions for 16 elements against C's 7, because the sum is
  checked for overflow inside the vectors. Kept: that is the guarantee.

## 6. Calls in small functions that call themselves

The test at entry that the stack still has room (`test $0x7f0000, %ebp; je`,
two instructions) is all that a call costs beyond C's: switched off it is
binary-trees -4.6%, interpreter -3.6%, richards -2.1%, raytracer -0.4%, and 0
on nbody, fannkuch, dispatch. It is what turns a runaway recursion into an
error message where C crashes. Kept, with this cost written down.

## 7. Havlak's loops over rows

On c1ca1edb8 `for target in outs[block]`, `for from in ins[blocks[w]]` and
`for v in back[w]` count no reference (rules `fixed_element` and
`element_of_kept`). `for other in others[pool[at]]` keeps its row and must: its
body adds to `others[w]`, which can be the row it walks. Left against C
(instructions, size 250): findLoops, sortEdges and prepare 572 million against
329, visit 136 against 71 (checks and shared tests on the Finder's field
lists, with "Speed up compiled Dovy code"), freeing about 130 (runtime lane).
