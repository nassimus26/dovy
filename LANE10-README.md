# Lane 10: objects and memory

Branch `lane10-objects`, from `speed-joined` at `b2f15321f`.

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

## 2. Order of work

1. The work of `compilers-after-057` (five commits, lists that one place alone has) is not in `speed-joined`. It removes both list tests where the whole program shows that a list has one holder. Join it here first, test it, measure it.
2. Then freeing: an object graph taken apart without a call for each field (`drop$$`), `free_alone` and `destroy_one` for small lists.
3. Then `dovy_rt_list_reserve` for small lists (`deltablue`, `havlak`, `cd`).

## Tools

- `lane10/ir.py OUT TAG=path/to/dovy ...`: builds every program of `lane10/sizes.txt` with each compiler and with C, counts instructions, four at a time, prints the ratio to the first compiler and `BAD` where an output differs.
- `lane10/shares.py BINARY`: made, freed, `drop$$` and the runtime's parts, for one program.
- `lane10/abl/clang`: the stand-in for clang of the speed-causes lane (from `handoff/speed-causes/abl`), which switches one kind of check off in the IR to price it.
