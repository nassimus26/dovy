# Scripts against CPython and Lua

The speed of the `script` package's two interpreters (chapter 31.9 of the specification) on five small programs, each written in Dovy (`programs/*.dovy`, which both interpreters run unchanged) and in Python (`programs/*.py`):

- `loop`: a `for` loop over a range, summing `i % 7`
- `while`: the same with `while` and a counter
- `calls`: recursive Fibonacci, all function calls
- `lists`: a list built element by element, then summed
- `maps`: a map of `Int` keys filled, then read back

`src/main.dovy` loads one program in one engine and times the load (parse, check and compile) apart from one call of `bench(n)`, best of three. `run.py` runs CPython on the same `bench(n)` and prints the table:

```text
cd bench/script
cargo build --release -p dovy_cli --bin dovy     # std is embedded in dovy: rebuild after a change to std/script
PATH=$PWD/../../target/release:$PATH python3.13 run.py --full
```

`fast` is the full engine with its in-process interpreter (the default of `ScriptHost`); `--full` adds the full engine with every call in its worker (`inProcess = false`).

The full engine in its worker is the compiler's reference MIR interpreter: it runs a tenth of the work (and `fib(22)` for `calls`), scaled back for the ratio.

`targets.py` checks every target of 31.9: these programs against CPython and Lua 5.5 (`pip install lupa`), how long a script of 200 lines takes to load, a call each way, and the size added to a program. It ends with 1 when a target is missed that its list `MISSED` does not name:

```text
PATH=$PWD/../../target/release:$PATH python3.13 targets.py
```

## Results

29 December 2026, a shared 4-core Linux x86-64 cloud machine, CPython 3.13.18 and Lua 5.5. Times for `bench(n)` at the full size.

| Program | n | CPython 3.13 | Compact engine | x CPython | Full engine, in process | x CPython | x Lua |
|---|---|---|---|---|---|---|---|
| loop | 3,000,000 | 95.2 ms | 132.1 ms | 1.4x | 12.8 ms | 0.1x | 0.8x |
| while | 3,000,000 | 174.3 ms | 268.9 ms | 1.5x | 12.5 ms | 0.1x | 0.5x |
| calls | fib(30) | 110.7 ms | 1163.4 ms | 10.5x | 35.0 ms | 0.3x | 0.9 to 1.0x |
| lists | 300,000 | 34.3 ms | 109.0 ms | 3.2x | 10.0 ms | 0.3x | 1.0x |
| maps | 200,000 | 23.1 ms | 114.4 ms | 4.9x | 11.8 ms | 0.5x | 3.2x |

With every call in the worker (`inProcess = false`), the full engine takes 3 to 21 times CPython's time, and 150 times on `maps`.

| Measure | Now | Target |
|---|---|---|
| Load, compact engine | 0.9 ms | 20 ms |
| Load, full engine | 150 ms (50 ms for a small script) | 20 ms, in version 0.7 |
| Load, from the disk cache | 1.5 ms (0.3 ms for a small script) | 1 ms |
| A host's call into a script | 0.7 µs | 1 µs |
| A script's call into the host, over a direct call | 0.17 to 0.19 µs | 0.2 µs |
| Size added to a program | 4.1 MB | 4 MB |

What is left: the compiler reads the declarations of the prelude with every script it loads for the first time, which a prelude checked when Dovy is built will save; a map in Lua whose keys are 0, 1, 2 and on is an array, and here a map without an index, which takes about 3 times as long. With other whole numbers as keys a map takes 1.2 to 1.3 times Lua's time.
