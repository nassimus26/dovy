# Lane 4: the library (BigInt, Zstandard, YAML, XML)

Base: `perf-base`, 5e66db811. Branch: `lane4-library`. All four subjects of the brief were worked on, in its order.

## In short

- **BigInt:** `gcd` was 18 to 32 times slower than Go and is 1.1 to 1.9 times slower now. Powers modulo a number are level with Go (1.0 to 1.1). Sums and differences take about half the time they took at 1,000 digits, and 40% of it from 3,000 on. From 100 digits on, products are 1.1 to 2.0 times slower than Go and quotients 1.1 to 2.0 times: better than before, but not closed.
- **Zstandard on short data:** 1,000 bytes are written in 12.8 us instead of 20.6. libzstd takes 18.4 us when it makes its context for each frame, as Dovy does, and 5.0 us when it keeps one. The frames are the same bytes as before.
- **YAML and XML:** measured for the first time, then parsed 3.7 to 4.2 times (YAML) and 5.0 to 6.9 times (XML) as fast. Dovy reads both faster than libyaml, libxml2 and Go.
- **Compiler (both):** a clause such as `at + 8 <= xs.count` is one comparison instead of about twelve instructions.

## What changed

**`std/math/bigint.dovy`**

- `gcd` and `modInverse` (checked, but not timed) follow Lehmer: the leading 18 digits decide many of Euclid's steps at once. Before, each step was a full division.
- Sums and differences go four limbs at a time.
- Products and powers modulo a number: the multipliers stay in registers. They were read from memory again for each product, and those reads were the limit. A power takes four digits at a step, in one list, without an allocation for each product.
- Long division: no division of integers inside a step, and it works from the top down, so that the next digit need not wait.
- The lengths at which one method takes over from another were measured again. At 10,000 digits the transform was used where Karatsuba's method takes less than half its time.
- Quotients and remainders of numbers of up to 18 digits are worked out as `Int`.

**`std/compress/zstd.dovy`, `unzstd.dovy`**

- The hash of five bytes is one product; the way it was written made LLVM read each word in four parts.
- Tables are made for the symbols that come, in lists of known size.

**`std/yaml/yaml.dovy`, `std/xml/xml.dovy`**

- Both read positions in the text and make a string only for what is kept. Before, YAML made a list of characters for each line and value, and XML a list of bytes for nearly each comparison.
- One bug is gone: YAML lost the first characters of an item when a no-break or ideographic space came after its dash (`- <U+3000>null and more` gave `ll and more`).

**`crates/dovy_hir/src/check/contract.rs`, `compiler/src/check/contract.dovy`**

- A clause that compares two places and a constant puts the constant on the side that has room for it, such as a count, which is never negative. It is still exact up to the ends of `Int`; no check was removed.

**`bench/library/`** is new: the four programs, their Go and C counterparts and `run.py`.

No new `unsafe` in std.

## Figures

Machine: 4 virtual cores of an Intel Xeon at 2.10 GHz (family 6, model 207), Linux 6.18, a shared cloud machine. Everything built for x86-64-v3; Go 1.27.5, clang 18.1.3, libzstd 1.5.5, libyaml 0.2.5, libxml2 2.9.14, yaml.v3 3.0.1. Median of 15 rounds in turns, after one that is not counted (`bench/library/run.py --rounds 15`). Times are nanoseconds unless said otherwise.

### BigInt

| Operation | Digits | Before | After | Go | After / Go |
|---|---:|---:|---:|---:|---:|
| gcd | 77 | 26,991 | 1,668 | 1,468 | 1.1 |
| gcd | 308 | 169,236 | 10,249 | 6,437 | 1.6 |
| gcd | 616 | 477,612 | 28,977 | 14,902 | 1.9 |
| modPow | 77 | 70,420 | 33,480 | 32,662 | 1.0 |
| modPow | 308 | 1,034,153 | 556,140 | 508,772 | 1.1 |
| modPow | 616 | 5,649,508 | 3,556,668 | 3,377,161 | 1.1 |
| add | 100 | 37 | 27 | 83 | 0.3 |
| add | 1,000 | 182 | 94 | 135 | 0.7 |
| add | 10,000 | 1,563 | 614 | 1,429 | 0.4 |
| mul | 18 | 49 | 55 | 59 | 0.9 |
| mul | 100 | 207 | 210 | 170 | 1.2 |
| mul | 300 | 585 | 508 | 248 | 2.0 |
| mul | 1,000 | 2,634 | 2,215 | 2,093 | 1.1 |
| mul | 3,000 | 20,212 | 13,338 | 11,436 | 1.2 |
| mul | 10,000 | 273,964 | 128,803 | 72,459 | 1.8 |
| mul | 30,000 | 582,694 | 598,161 | 421,232 | 1.4 |
| div (2n by n) | 9 | 132 | 21 | 46 | 0.5 |
| div | 18 | 238 | 253 | 87 | 2.9 |
| div | 100 | 595 | 556 | 422 | 1.3 |
| div | 1,000 | 13,550 | 6,331 | 5,742 | 1.1 |
| div | 3,000 | 57,928 | 48,024 | 24,219 | 2.0 |
| div | 30,000 | 1,885,950 | 1,432,043 | 871,963 | 1.6 |
| div by 7 | 1,000 | 986 | 1,030 | 647 | 1.6 |
| times 7 | 1,000 | 250 | 280 | 120 | 2.3 |
| parse | 1,000 | 1,657 | 1,564 | 7,057 | 0.2 |
| show | 1,000 | 1,929 | 1,935 | 7,352 | 0.3 |
| factorial of 2,000 | | 1,223,752 | 1,351,996 | 1,115,173 | 1.2 |
| 20,000th Fibonacci number | | 7,480,730 | 3,357,249 | 7,754,709 | 0.4 |
| 1,000 digits of pi | | 48,164,751 | 44,829,758 | 38,599,912 | 1.2 |

- **Go's figures move from run to run** more than Dovy's (its garbage collector): in the run before this one it took 1,598 for `mul` 1,000 (ratio 1.4) and 3,910 for `div` 1,000 (1.7). Read those two ratios as 1.1 to 1.4 and 1.1 to 1.7.
- **Slower in this program:** "times 7" from 300 digits on (8 to 12%) and the factorial (10%). The same operations in programs of their own are 27 to 33% ("times 7", 13 sizes, 15 rounds) and 10% (factorial) *faster*, and so are both, by 24 to 35%, when any one group of operations is taken out of this program (5 rounds). The loop is the same machine code each time, so where the code lands decides; I did not find out more.
- Sums of 9 digits take 25 instead of 15 here. I did not look into that.

### Zstandard, records in JSON

`kept` is libzstd at level 1 with one context for all frames; Dovy has no way to ask for that.

| Bytes | Write before | Write after | libzstd, level 1 | level 3 | kept |
|---:|---:|---:|---:|---:|---:|
| 100 | 10,394 | 6,874 | 17,559 | 18,062 | 3,454 |
| 300 | 11,752 | 7,068 | 16,978 | 17,166 | 3,687 |
| 1,000 | 20,573 | 12,793 | 18,408 | 18,710 | 4,992 |
| 3,000 | 34,964 | 24,231 | 22,712 | 23,085 | 8,781 |
| 10,000 | 74,412 | 52,333 | 37,267 | 39,950 | 21,068 |
| 100,000 | 609,566 | 448,081 | 204,058 | 228,720 | 188,353 |
| 1,000,000 | 5,823,699 | 4,548,652 | 2,170,956 | 2,688,748 | 2,144,144 |

Reading did not change: 1,000 bytes in 5,735, against 15,270 for libzstd and 2,526 with a kept context.

### YAML and XML

10 orders are 2.8 KB of YAML and 4.0 KB of XML; 2,000 orders are 602 KB and 770 KB.

| | Orders | Before | After | Go | C |
|---|---:|---:|---:|---:|---:|
| YAML, parse | 10 | 160,636 | 38,238 | 344,542 | 93,217 |
| YAML, parse | 2,000 | 30.6 ms | 8.4 ms | 63.8 ms | 18.3 ms |
| YAML, decode | 2,000 | 33.3 ms | 10.9 ms | 61.2 ms | |
| YAML, encode | 2,000 | 13.0 ms | 7.0 ms | 67.3 ms | |
| XML, parse | 10 | 160,518 | 23,190 | 137,572 | 58,907 |
| XML, parse | 2,000 | 34.0 ms | 6.8 ms | 32.8 ms | 10.1 ms |
| XML, decode | 2,000 | 34.9 ms | 8.3 ms | 33.3 ms | |
| XML, encode | 2,000 | 5.5 ms | 4.3 ms | 7.9 ms | |

### The other benchmarks

The 65 programs of `bench/general`, `numeric`, `apps`, `collections`, `autovec` and `forms` were built with both compilers. All have the same machine instructions, only addresses of data differ, so none can be slower and none was timed. `bench/web`, `jobs`, `ai`, `cache` and `stream` were not built or measured.

## Tests run

- **Conformance, dev and release:** the 237 programs that import a package I changed or state a `requires` or an `ensures`, 474 runs, all as expected. Six runs needed what my own runner did not give them at first (a command line, a `dovy` on the path) and passed with it. After the last change to `BigInt`, the 15 programs that use `BigInt` or `Decimal` ran again, 30 runs. New: `bigint_large`, `contract_moved`, `compress_zstd_short`, `yaml_lines`, `xml_text_pieces`; the expected figures of the first two come from Python.
- **Against other implementations:** more than 80,000 random `BigInt` operations against Python over the whole work, 18,000 of them on the final code, and 11,880 divisions with the hardest leading limbs on it.
- **Old against new, on random and damaged input:** 6,000 Zstandard frames, the same bytes; 210,000 XML documents, all the same, errors included; 210,000 YAML documents, 24 differ, all by the bug described above.
- **Both compilers, equal output:** `selfhost` (11 tests), `selfhost_lower` (4) and `selfhost_llvm` (3, with the compiler compiling itself).
- `dovy_hir`: its 47 unit tests (`incremental_check_equals_a_check_from_scratch` was still running when this was written). `dovy_cli`: `facts`, `costs`, `emitted`, `config_files`, `snapshots`. Clippy on `dovy_hir`.
- **A test of the repository was wrong and is repaired:** `selfhost_llvm` took warnings that a program writes itself for the compiler's. It takes every 20th conformance program, and the new ones moved its choice to `config_renamed`, which showed it; the base's compilers give that program the same, right output.
- **Not run:** the rest of the conformance suite (863 of 1,110 programs), the other suites of `dovy_cli`, and anything on Arm, Windows, macOS or in the browser.

## Gaps that are kept, and what they cost and give

- **BigInt counts in base 10^9.** A 64-bit place holds 9 digits, where Go's binary words hold 19, so a product takes about four times as many small products, which vectors make up for only in part. That is most of what is left in products, quotients and "times 7". It gives exact decimals and text in linear time: parsing and showing are 1.2 to 3 times as fast as Go at 9 digits, 4 times at 1,000, and 17 to 47 times at 30,000. I tried 10^18 with 128-bit products in C first: slower than today's vectors at 1,000 digits (about 3.6 us against 2.6), so I did not add the new operation to the compilers.
- **Zstandard makes its tables for each frame.** Next to a kept context that costs about 8 us at 1,000 bytes. It gives a function without state that any fiber may call.
- **Zstandard looks for more matches in long data** (it notes every second place inside a match, libzstd's fast levels only a few): writing 1 MB takes 1.7 to 2.1 times as long, for frames 0.3% smaller than level 1 and 1.7% smaller than level 3.
- **YAML and XML read less than the C libraries do:** no anchors, tags or several documents in YAML; no DTDs, no namespaces as such and no other encodings in XML. Part of Dovy's lead over them comes from that. Dovy also refuses YAML keys given twice, which the libyaml program does not look for.

## What is left

- BigInt: division by 2 limbs (18 digits, 2.9 times Go), products of 100 to 400 digits (up to 2 times), "times 7" and division by a small number (1.6 to 2.3 times), and the transform from 20,000 digits on, which did not change.
- Zstandard: a writer that keeps its tables from frame to frame would close most of the gap to a kept context. It is a new public function, so I left it to the owner. Long data is still 1.7 to 2.1 times slower than libzstd.
- XML `decode` builds the path of each field even when nothing fails.
