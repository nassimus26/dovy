# How the languages are compared

The same programs in twelve languages: Dovy, C, Rust, Go, Zig, Mk, Blood, Java, C#, JavaScript (Node.js), PHP and Python. [`compare.py`](compare.py) builds and runs them all and writes the report, losses included. `toolchains/setup.sh` installs the versions the report names.

## Every language at its best

Each program is written twice where that makes it faster:

- `main.*` (`reference.c`, `Main.java`, `Program.cs`): the plain form, as `main.dovy` has it.
- `best.*`: what a good programmer of that language would write when speed matters.

The best form is measured for every language, so nobody is compared at half its strength. Dovy's plain form has a column of its own, "Dovy, plain": it shows what a program gets without any care for speed. Where a best form brought nothing, there is none, and the plain one is measured.

## The rules

1. **The same algorithm, the same work, the same output.** A program whose output differs from Dovy's is not timed.
2. **The language and its standard library, no packages.** C has no maps, channels or typed sort, so its programs carry their own. (`apps/parcels` is the exception for Rust: it uses `tokio`, because the standard library has no async runtime, and `rustc-hash`.)
3. **The same processor for all.** Everything compiled ahead of time is built for x86-64-v3 (AVX2). Java, C#, JavaScript and PHP compile while they run and use what the processor has, AVX-512 included. No build is guided by a profile.
4. **What one language may do, all may do:** vectors, fused multiply-add, tables made once, several turns of a loop at a time, nodes in one block, views instead of copies, a cheap hash. A language that lacks the feature goes without, and the table below says so.
5. **One thread,** except in `channels`, `tasks` and `mapreduce`.
6. **Runs take turns.** Each round runs every language once, so a slow minute of the machine falls on all. The time is the median of nine, from start to exit, after one run that is not counted. A program that takes more than 3 seconds in a language runs three times there. The report shows how far the runs spread.

## What the best programs use

| Program | What every best form does | Who can't, or does otherwise |
|---|---|---|
| nbody | four planets in the lanes of a vector, the sun apart | Java, JavaScript, PHP and Python: numbers one at a time |
| spectral-norm, matmul, stencil | several terms or rows at a time | Java and Python: plain loops where it brought nothing |
| dot, simd-dot, quantized-dot | several vectors of sums | JavaScript: four plain sums; PHP: one; Python: `math.sumprod` |
| fft | the factors of each pass in a table read in order; vectors | Java and JavaScript: the tables only |
| levenshtein | two rows, both passes over a row in vectors | JavaScript: plain passes; PHP: its built-in `levenshtein()`; Python: plain loops |
| binary-trees | nodes in one block or list, named by position | PHP and Python: a tuple or an object for each node |
| dispatch | the kinds in one closed type, held inline | Java and JavaScript: an array for each field |
| hashmap, knucleotide | the standard map, made for its size where that helps, with a cheap hash | Go in `hashmap`, Java: no size given, as it brought nothing; Java: boxed keys |
| words, format, append | views and buffers of bytes, numbers written in place | JavaScript and Python: strings |
| sort | the standard sort; C: a radix sort in the program | Dovy's own sort is a radix sort for `Int` keys |
| pipeline | one loop; Dovy, Rust: `map`, `filter` and `fold`, which the compiler joins | |
| channels | the language's channel; C: a ring without a lock | JavaScript, PHP, Python: one thread |
| richards, deltablue, havlak, cd, parcels | one form for most languages, written for speed from the start; tasks, packets and nodes by number, pointer or reference, whichever is best there | Dovy: `richards` has a second form, with a list for each field of the packets and tasks |
| logs, json, inventory | fields and strings read in place, one buffer for the keys | Go, Java, C# and Dovy copy the strings they keep |
| mapreduce | four threads, each with a map | PHP: four processes; JavaScript: workers |

`main.*` is measured for the others: regex, fannkuch, montecarlo, interpreter, raytracer, graph and tasks, where no language needed a second form or only one or two did.

## What to read with care

- **Three programs measure a library more than a compiler:** `sort`, `channels` and `regex` (C's POSIX expressions; Rust's and Zig's standard libraries have none).
- **Overflow is checked in Dovy and Blood** and not in C, Rust, Go, Zig, Mk, Java and C# as built here.
- **Python runs with its just-in-time compiler on,** PHP with its tracing one.
- **Nobody of the other languages' projects has read these programs.** A second reader who was given only the sources looked for places where a rival was held back, and what they found was repaired. If you can make one faster within the rules, send it: it will be measured and published.
- **`inventory` in C** has a plain form (`reference.c`) that finds a customer by index, without a map. The one measured, `best.c`, has a map as every other language does.
- **The web service** has a runner, rules and libraries of its own: [web/README.md](web/README.md).
