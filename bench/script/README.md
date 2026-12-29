# Scripts against CPython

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

## Results

29 December 2026, a 4-core Linux x86-64 cloud machine, CPython 3.13.18, `dovy` with the in-process interpreter for the whole language. Times for `bench(n)` at the full size.

| Program | n | CPython 3.13 | Stage 1 (compact) | x CPython | Full engine, in process | x CPython |
|---|---|---|---|---|---|---|
| loop | 3,000,000 | 79.0 ms | 137.5 ms | 1.7x | 31.4 ms | 0.4x |
| while | 3,000,000 | 104.1 ms | 239.1 ms | 2.3x | 32.4 ms | 0.3x |
| calls | fib(30) | 69.0 ms | 893.4 ms | 13.0x | 40.0 ms | 0.6x |
| lists | 300,000 | 21.4 ms | 63.7 ms | 3.0x | 15.2 ms | 0.7x |
| maps | 200,000 | 21.9 ms | 77.4 ms | 3.5x | 41.8 ms | 1.9x |

Load: about 260 ms, of which the interpreter's code takes 15.

Earlier, with an interpreter for functions of numbers only:

20 December 2026, same machine, CPython 3.13.18, `dovy` from main plus the in-process interpreter. Times for `bench(n)` at the full size; `lists` and `maps` are not covered by the in-process interpreter yet, so the `fast` column runs them in the worker at the full size.

| Program | n | CPython 3.13 | Stage 1 (compact) | x CPython | Full engine, in process | x CPython |
|---|---|---|---|---|---|---|
| loop | 3,000,000 | 77.5 ms | 152.5 ms | 2.0x | 74.0 ms | 1.0x |
| while | 3,000,000 | 100.5 ms | 294.2 ms | 2.9x | 72.0 ms | 0.7x |
| calls | fib(30) | 67.2 ms | 742.7 ms | 11.1x | 102.8 ms | 1.5x |
| lists | 300,000 | 19.9 ms | 64.9 ms | 3.3x | 211.2 ms (worker) | 10.6x |
| maps | 200,000 | 19.0 ms | 82.5 ms | 4.3x | 2905.3 ms (worker) | 153x |

Load: stage 1 0.1 ms; the full engine about 150 ms, and about 5 ms with `ScriptHost(diskCache = dir)` once the script was checked by an earlier run (worker start included).

Earlier, 19 December:

19 December 2026, a shared 4-core Linux x86-64 cloud machine, CPython 3.13.18, `dovy` built in release from main plus the full engine. Times are for `bench(n)`; the ratio is the engine's time over CPython's for the same work.

| Program | n | CPython 3.13 | Stage 1 (compact) | x CPython | Full engine | x CPython |
|---|---|---|---|---|---|---|
| loop | 3,000,000 | 82.9 ms | 158.6 ms | 1.9x | 37.5 ms for n/10 | 4.5x |
| while | 3,000,000 | 103.5 ms | 320.3 ms | 3.1x | 40.2 ms for n/10 | 3.9x |
| calls | fib(30) | 68.3 ms | 785.4 ms | 11.5x | 33.6 ms for fib(22) | 23.1x |
| lists | 300,000 | 20.6 ms | 61.3 ms | 3.0x | 21.8 ms for n/10 | 10.6x |
| maps | 200,000 | 19.4 ms | 72.3 ms | 3.7x | 279.5 ms for n/10 | 144x |

Load: stage 1 0.1 ms, the full engine 140 to 150 ms (the compiler checks the prelude with the script and lowers it; a call then costs about 1 ms of start-up in the worker).

Before and after: stage 1's code (`vm.dovy`, `interp.dovy`) did not change with the full engine, and its numbers here are this machine's run of the same programs; the figures of 18 December, on another run (`HANDOFF.md`), were 1x, 1.5x, 12x, 3x and 4 to 6x. The full engine is new: it gives scripts the whole language and the compiler's messages, not speed; the reference interpreter checks every memory access, and its maps model the runtime's hashing in full. The target of 31.9 left is loading in under 20 ms, which waits for the front end written in Dovy, in the host's process.
