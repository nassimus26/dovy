# Test suites of 0.5.7: where they stopped

State of 31 December 2026, 12:50 Paris time. All runs on this side are stopped. Nothing here changes the code: this lane runs the suites and reports, the lanes that own the code repair it.

## In short

- The code tested is commit **5e66db811**. It is in `main`. No fault is known in it.
- `main` has moved since. Two commits after it change the compiler: **b1224ab47** (a shared class that adds a `var` to a shared class without one) and **0b8e088da** (clauses over fields whose types have a condition). Together they touch `crates/dovy_mir/src/lower.rs`, `crates/dovy_mir/src/lower/task.rs`, `compiler/src/lower/lower.dovy` and `compiler/src/lower/borrow.dovy`, and add two test programs. **This lane has run nothing on them.**
- Start with the list "Left", from the top.

## Left

1. **On the newest `main`** (0b8e088da or later), because of the two compiler commits, in this order:
   1. build without warnings and format (`bld.sh`, 4 min);
   2. `selfhost_lower`, `selfhost_mir`, `selfhost_llvm` (15 min);
   3. dev conformance, 8 shards, and release conformance, 24 shards, both with the leak check;
   4. mixed builds with the verifier, at least the programs with shared classes, tasks and contracts;
   5. the slow `selfhost.*` tests, `selfhost_unit`, `selfhost_test`, `selfhost_cluster`;
   6. the packages of Dovy-DB, Dovy-Cache and Dovy-Stream, which use shared classes and tasks;
   7. a new build of the compiler written in Dovy, and the programs built with it.
2. **The interpreter over all programs**: stopped on 5e66db811 after a few minutes, no result. Last right on 93d5296e5; the library of maps and sets changed since.
3. **Damaged programs given to the compiler** (`robustness.mutated_programs`), 4 seeds of 770: stopped on 5e66db811, no result. Last right on 93d5296e5 with the seeds 6101 to 6104.
4. **Release shards 12 to 23 of 24 on 5e66db811**: another lane had them. 12 to 16 were reported right, this lane has no word on 17 to 23. Running all 24 on the newest `main` replaces them.
5. **Windows, macOS, Arm**: this lane never ran them. Look at the newest runs under Actions on GitHub before you start any, the minutes are limited.

## Done

On 5e66db811, all right:

| What | Result |
|---|---|
| Build with `-D warnings`, `cargo fmt --check` | right |
| Release conformance, shards 0 to 11 of 24, leak check | right |
| Dev conformance, all 8 shards, leak check | right |
| Mixed builds, all 24 shards, with the verifier and the leak check (run by another lane) | right |
| All 28 suites that compare the two compilers (17 `selfhost_*`, 11 `selfhost.*`) | right |
| Short suites: recordings, debugger, WebAssembly, boards, packages, Python, incremental checks, others | right |
| WebGPU kernels, with node 22 | right |
| Packages: 24 of `db/`, the cache, the broker with librdkafka 2.3 and 2.16, 40 others | right |
| Drivers on real PostgreSQL, MySQL, MariaDB, MongoDB and Kafka | right |
| 1,093 programs built with the compiler written in Dovy, one third in release, leak check | right; 12 more left out, they import C |
| Release archives made on Alpine, started on an empty image, images with a real Kafka client | right |
| Upgrades from 0.5.6 and kills under load: cache 6 runs, broker 3, Dovy-DB there and back | nothing lost, nothing twice |
| Dovy-DB with one, two and three full disks | right |
| Crash runs of Dovy-DB with nodes killed and power cuts, seeds from 8100 | 68, all right |
| 46 benchmarks beside 0.5.6 | 0.84 of its time (geometric mean); none more than 5% slower when repeated |

On 93d5296e5, an earlier commit: the interpreter (874 of 1,105 programs run, the others use what it doesn't have) and the damaged programs, right.

The tables are in `test-suites/results-5e66db811/`. How to read them:

- `results.tsv` has 9 rows FAIL and `dp.tsv` 3. All 12 came from a full disk ("No space left on device" in 11 of the logs, the twelfth stopped at the same time at the same step). Each has a later row `ok` for the same name, with no change of the code.
- `packages2.txt` shows `p_ui_shell-linux` with 2 failures: that run had no screen. With `xvfb-run` all 29 pass.
- From `packages1.txt` two rows are taken out: the script named two folders that are not in this version.
- `ab.log` shows `set` 19% slower with 7 runs. With 31 runs in turns it was level (193.8 ms and 194.0).

## The machine

4 cores, 16 GB of memory, Ubuntu 24.04, rustc 1.100.1, clang 18, root (the scripts mount overlays with `unshare -m`). Also: librdkafka-dev, libkrb5-dev, xvfb, node 26 for the suites and node 22 for WebGPU, a Chromium.

The scripts expect these places. To use others, replace `/home/user` in all of them:

```
/home/user/runner       the files of test-suites/, and bin/node (a link to node 26)
/home/user/ter          a worktree of the commit to test
/home/user/logs         results
/home/user/dy           the compiler written in Dovy, and rt/ (see below)
/home/user/r056         the published 0.5.6 (dovy-linux-x64/dovy)
/home/user/db56, dc56, ds56   the published servers of 0.5.6
/home/user/db57, dc57, ds57   the servers of your build
```

Limits that cost us time:

- **Disk.** Keep 5 GB free. With less, tests fail with texts that don't always name the disk. `build.the_database_packages_pass_their_tests` alone takes 2.6 GB: run it by itself. Runs that were killed leave folders in `/tmp` (`r????????`, `one*`, `tst*`): remove your own ones once nothing mounts them. `~/.dovy/cache/scripts` and `~/.cache/go-build` grow and can be cleared when no test runs.
- **Memory.** The release build of the compiler written in Dovy needs 6 GB, the one of `db/stress` 5 GB. Beside two release shards they are killed.
- **Verifier.** `DOVY_VERIFY_MIR=1` makes conformance about 15 times slower. The scripts set it to 0, except with `VER=1`.
- **Same flags on every cargo call** (`DOVY_RUNTIME_TARGETS`, `RUSTFLAGS`), or cargo builds everything again under the running tests.
- Benchmarks only on a quiet machine, both versions in turns. Repeat with 25 to 31 runs before you call anything slower: the noise reaches 13%, for `set` more.

## Commands

`run.py` keeps its results in `LOGS/results.tsv`, tied to the commit. Started again, it skips what passed. Use a new folder for each commit.

```sh
cd /home/user; R="python3 runner/run.py /home/user/ter /home/user/logs/NEW"
export CI=1 NO_COLOR=1 DOVY_RUNTIME_TARGETS=wasm32-unknown-unknown,wasm32-wasip2 DOVY_CHROME=/path/to/chromium

bash runner/bld.sh                                              # format and build, 4 min
W=3 $R '^conformance\.r.*run_as_specified'                      # release, 24 shards: 9 to 16 min each, 3 at once
W=2 $R '^conformance\.p.*run_as_specified'                      # dev, 8 shards: 3 to 4 min each, 2 at once
W=2 $R '^selfhost_(lower|llvm|mir)'                             # 15 min
W=3 $R '^selfhost_'                                             # 35 min
W=3 $R '^selfhost\.'                                            # 11 tests, the longest 40 min
DOVY_SCRIPT_SUITE=all W=1 $R '^(?!conformance\.(programs_run|release|mixed)|selfhost|interp|postgres|mongo|db_url|models_sql|robustness\.mutated|gpu\.kernels_compile_to_wgsl)'   # short suites, 1 h 30
VER=1 W=2 $R '^conformance\.m.*run_as_specified'                # mixed builds, 8 shards of more than 2 h each
```

Shards: `DOVY_CONFORMANCE_SHARD=3/24`. Single programs: `DOVY_CONFORMANCE_ONLY=name,name`.

The interpreter (about an hour, 3 programs at once with `CI=1`) and the damaged programs run directly, since the first goes past the limit of `run.py` on a busy machine:

```sh
B=/home/user/ter/target/release/build
CI=1 sh runner/one.sh /home/user/ter $B/dovy_cli/*/out/interp-???????????????? the_interpreter_runs_the_conformance_suite logs/interp.log
for s in 8101 8102 8103 8104; do DOVY_FUZZ_SEED=$s DOVY_FUZZ_ITERATIONS=770 \
  sh runner/one.sh /home/user/ter $B/dovy_mir/*/out/robustness-???????????????? mutated_programs_never_break_the_front_end logs/mut$s.log; done
```

If a pattern matches two builds, take the newest. Look at the line `1 passed`: a wrong test name also ends with status 0, with `0 passed`.

Packages and servers:

```sh
sh runner/databases.sh; sh runner/packages.sh                   # 25 min and 10 min
sh runner/stream2.sh /home/user/ter /home/user/logs/packages    # needs librdkafka 2.16.0 in /home/user/rdk216
xvfb-run -a python3 runner/tst.py /home/user/ter logs/packages shell_linux ui/shell-linux
bash runner/servers.sh start > /tmp/servers.out 2>&1            # never pipe it, it would hang
sh runner/srv.sh /home/user/ter logs/servers; bash runner/servers.sh stop
```

`servers.sh` starts servers that you set up once in `/tmp/srv` and `/tmp/mysql8/x`; its first lines name the ports, `init.sql` the user. It is meant as a help, not as an installer.

Programs built with the compiler written in Dovy: first put `hello.dovy` and `digest.dovy` in `/home/user/dy/rt` and build both there with `dovy build`, which leaves the runtime in `rt/.dovy-build` (again when `crates/dovy_runtime` changes). Then:

```sh
bash runner/dvc.sh                                              # builds dovyc, 13 min, alone
python3 runner/dp.py /home/user/ter /home/user/dy /home/user/logs/NEW 2 third   # 1 h 20
```

Benchmarks: `python3 runner/ab.py /home/user/ter OLD_DOVY NEW_DOVY 7 OUT [names]` (6 min; `<<<` marks more than 5%).

Archives, upgrades, kills, crash runs:

- `alpine/run.sh NAME tools/packaging/build-musl.sh dist` with the sources in `/home/user/musl/src` and `clang`, `clang++`, `perl` of `alpine/` in `/home/user/musl/bin`. 40 min, 3 GB of disk with the image. Then `smoke.sh` and `images57.sh`. Behind a proxy, pass its variables and certificate to the container.
- `roll_stream.py OLD NEW 60 PORT [KILL]`; `roll_all.py`, `roll_kill.py --bin NEW`, `roll_up.py --bin NEW --old-bin OLD`, each with `--fsync everysec` and `always`. They need the Python packages confluent-kafka and redis.
- `unshare -m python3 db/stress/rolling_upgrade.py --old runner/n56 --new runner/n57 --and-back` (psycopg2) and `unshare -m python3 db/stress/full_disk.py DOVY_DB 0`, `1,2`, `0,1,2` (psycopg).
- `sh runner/bst.sh /home/user/chaos57 "" --release` (8 min), then `unshare -m python3 runner/chaos.py OUT 2 1500 /home/user/chaos57 churn,power,mid,cut12 FIRST_SEED`.

## Failures that are none

- `gpu.kernels_compile_to_wgsl_and_run_on_webgpu_as_on_the_cpu` needs node 22, not 26.
- `robustness.mutated_programs` has a limit of 600 s: on a busy machine run it in seeds of 770.
- `tls_between` passes its limit of 300 ms under heavy load, with 0.5.6 too.
- `db/core`, `columns_test.dovy:444` has a limit of 5 s and fails on a very busy machine, and with it `selfhost_test`.
- `a_small_program_stays_small` depends on the versions of the tools.
- `incremental.incremental_check_equals_a_check_from_scratch` takes 30 to 85 min. It isn't stuck.
- `interp` wants at least 78 programs run. In 12 parts each part "fails" with that text only; use 6 parts at most.
- `cache/tests/rolling_restart.py` can't start its own cluster (a node leaves itself out of its seeds). `roll_all.py` is the same test, repaired.

## When something fails

Repeat only that test, alone. Then run it on the published 0.5.6 beside it, to see whether it is new. Report the commit, the exact command and the first lines of the text.
