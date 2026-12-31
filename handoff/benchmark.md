# Hand-over: the comparison with other languages

State of 31 December 2026, 12:50 Paris. Dovy against C, Rust, Go, Zig, Mk, Blood, Java, C#, JavaScript, PHP and Python. The work for 0.5.7 is finished; the next version is not measured yet.

## Where everything is

- **Commit:** `bb9602e49`, on the branch that ends in `project-thread-xcqt2t`. All of it is in `main` too, as one commit (`9ef4201cb`). Work from `main`.
- **Programs and runner:** `bench/compare.py`, `bench/manifest.toml` (names, sizes), `bench/general`, `bench/apps` and the other folders the manifest names. **Rules:** `bench/METHOD.md`. **Page with the figures:** `bench/README.md`. **Charts:** `bench/chart.py`, `assets/bench`.
- **Web service:** `bench/web`, with its own runner `web.py` and README.
- **Results** in `bench/results`: `2026-12-31-languages-linux-x64.{json,md}`, `2026-12-31-web-linux-x64.md`, `2026-12-31-dovy-0.5.6-vs-0.5.7-linux-x64.md`; the story of each run in `HISTORY.md`.

## Final figures of 0.5.7

Compiler at 93d5296e5. A later commit, 09df99c20, gives all 69 benchmark programs the same machine code; commits after that one were not checked. Time relative to Dovy, geometric mean of 38 programs; below 1 means faster than Dovy.

| | C | Rust | Zig | Mk | Blood | Go | C# | Java | JavaScript | PHP | Python | Dovy 0.5.6 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| All 38 | 0.95 | 1.00 | 1.01 | 1.07 | 1.20 | 1.36 | 1.70 | 2.48 | 3.38 | 7.00 | 20.90 | 1.25 |
| 25 kernels | 1.04 | 1.07 | 1.08 | 1.06 | 1.21 | 1.40 | 1.66 | 2.65 | 3.64 | 6.69 | 25.15 | 1.13 |
| 13 whole programs | 0.79 | 0.89 | 0.88 | 1.11 | 1.18 | 1.28 | 1.80 | 2.17 | 2.91 | 7.65 | 14.65 | 1.49 |

- Without `regex`, `sort` and `channels`, which measure libraries: C 0.87, Zig 0.94, Rust 0.95.
- **True to say:** "level with Rust and Zig, C still ahead". **Not true:** "faster than C". The home page still says it; the owner decides on that text.
- **Web service, one core, requests a second** (Dovy, C, Rust, Go): JSON 186,298, 280,316, 272,884, 221,667. One query 80,617, 102,913, 95,892, 29,096. 20 queries 26,570, 23,297, 14,813, 15,328 (Dovy first of twelve). 20 updates 8,075, 9,672, 6,690, 8,089.
- **Release builds:** Rust takes 5.1 times Dovy's time, C 0.22.

Where Dovy is farthest behind, in milliseconds:

| Program | Dovy | C | Rust | Best of the others |
|---|---|---|---|---|
| parcels | 761 | 333 | 433 | C |
| richards | 1,199 | 631 | 678 | C |
| tasks | 449 | 231 | 612 | C (it starts no tasks: four threads share the numbers) |
| inventory | 1,423 | 955 | 985 | Zig, 809 |
| format | 30 | 21 | 35 | Zig, 19 |
| append | 37 | 24 | 44 | C |
| deltablue | 503 | 465 | 355 | Rust |
| json | 167 | 126 | 201 | C |
| havlak | 425 | 326 | 379 | Mk, 324 |
| cd | 584 | 551 | 451 | Rust |
| fft | 73 | 61 | 62 | C |
| pipeline | 33 | 26 | 27 | C and Mk |
| stencil | 45 (38 in a longer run) | 37 | 36 | Rust |

Slower than 0.5.6, over 41 rounds: `dispatch` 6 %, `sort` 5 %, `pipeline` 3 %. The first and the last run the same number of instructions as before.

## The rules

The owner's words: "do not cheat , all the others code must use the best of the others lang, as for the dovy".

1. Same algorithm, same work, same output. A program with another output is not timed.
2. `main.*` is the plain form, `best.*` the fast one where it brings something. The best form is measured for every language; Dovy's plain form has a column of its own.
3. What Dovy gets, every language that has the feature gets. If you write a faster Dovy program, look whether the others can do the same, and do it there too.
4. All compiled languages are built for x86-64-v3, and each at its newest release.
5. Losses are published.
6. If a program is measured again, it is measured again in all languages, and the new figure counts whichever way it goes.
7. If a rival is faster because it covers fewer cases (no overflow check, for example), that is fine: Dovy keeps the check. Write down what it costs.

## How to run it

Linux x86-64, 4 cores, nothing else running. Never measure beside a build.

```sh
bench/toolchains/setup.sh /opt              # all toolchains, once
. /opt/bench-env.sh                         # in every shell, before any Dovy build too
cargo build --release                       # the compiler: target/release/dovy

export MSBUILDDISABLENODEREUSE=1 UseSharedCompilation=false
python3 bench/compare.py --quick --no-builds --dovy target/release/dovy \
    --json /tmp/q.json --out /tmp/q.md      # do all outputs agree? a few minutes

python3 bench/compare.py --runs 9 --no-builds --dovy target/release/dovy --commit ID \
    --dovy-before /path/to/0.5.7/dovy --before-name "Dovy 0.5.7" \
    --json /tmp/run.json --out /tmp/run.md  # 72 minutes

python3 bench/compare.py --builds /tmp/run.json --dovy target/release/dovy \
    --json /tmp/run.json --out /tmp/run.md  # build times, 25 to 35 minutes

BENCH_DOVY=$PWD/target/release/dovy python3 bench/web/web.py    # 45 minutes
python3 bench/chart.py /tmp/run.json --out assets/bench
```

- `--only a,b` takes some programs, `--languages Dovy,C` some languages, `--merge OLD.json` keeps the others of an earlier run, `--render JSON` writes the report again.
- `--dovy-before` runs an older compiler in the same rounds. For the published files we took that column out of the JSON and gave it a page of its own.
- The tables in `bench/README.md` are written by hand from the report.
- **After a small change of the compiler**, build every program with the old and the new one and compare the machine code (`objcopy -O binary --only-section=.text`). Only programs that differ need a new measurement.

## What to measure next

The branch `speed-next` (`47a3dec0c` when this was written) stands on 0.5.7 and holds the speed work after it. **It was not measured by us at all.** Reading its commits, these figures should move:

- short texts, comparing and copying texts, sorts: `words`, `format`, `append`, `json`, `logs`, `sort`
- cheaper tasks, channels and short locks: `tasks`, `channels`
- vector loops with fewer checks, loops with steps of 2, 4, 8: `levenshtein`, `fft`, `stencil`
- functions that begin at a cache line: small shifts in any kernel, `dispatch` and `pipeline` among them
- the web server and one database query: all of `bench/web`

Steps:

1. Build `speed-next` and 0.5.7 (`main`) and check the outputs with `--quick`.
2. A run with `--languages Dovy,C` and 0.5.7 as `--dovy-before`. Repeat what is over 3 % slower with `--runs 41`, and report it to whoever wrote the change.
3. Only on the last commit of the version: the full run in twelve languages, the web service, the build times, all in one go.
4. New results files with the day's date, `bench/README.md`, charts, an entry in `HISTORY.md`. The site changes only with a release.

## Traps

- **Clang.** Without `bench-env.sh` a Dovy build takes the system's clang, and some programs become twice as slow. `dovy build` doesn't build again when only clang changed.
- **The machine.** A cloud machine can restart in the middle of a run, sometimes on a slower one. Look at `uptime -s` before and after, and never mix the halves.
- **`mapreduce` jumps** between two times (0.19 and 0.36 s) in every language. Nine rounds are too few: take 31, in all languages. `cd` and `graph` spread by 16 to 22 %.
- **A change of 3 to 6 % in a kernel** can be the place of its code in memory. Count the instructions (`valgrind --tool=callgrind`) before you look for a cause.
- **Java:** a `JAVA_TOOL_OPTIONS` set by the cloud machine must be unset for the measurements, but Maven may need it to build `bench/web/java`. Build first, then measure with `web.py --no-build`.
- **The web program** takes the PostgreSQL driver from the same checkout (`db-drivers/postgres`). To compare two versions, build it inside a checkout of each. `Pool(size = 4, pipelining = 32)` needs driver 0.3; with 0.5.6 write `size = 32`.
- **The load generator** (`wrk`, one core) is the limit for C on `/json`, and PostgreSQL for the updates. A server below 1.00 core was not the limit.
- **Blood** links through clang (the wrapper is made by `setup.sh`) and refuses a build cache inside a git checkout; `compare.py` puts it elsewhere.
- **Zig** may not download packages through a proxy: unpack them, then `zig fetch DIRECTORY`.
- **JavaScript:** a sum must start at `-0`, not `0`, or V8 makes it ten times slower. **Go:** set `GOEXPERIMENT=simd` only for programs that import it; a size for its map made `hashmap` slower. **Java:** its vector module loses on such short runs.
- **.NET** needs `DOTNET_ReadyToRun=0` and inline socket completions in the web service (three times faster); `web.py` sets them.
- **Forms already tried and slower:** `richards` with whole values in one list, `cd` with its tree as a plain `List<Node>` instead of `@Soa`, `parcels` with a `Pool` instead of plain links.
