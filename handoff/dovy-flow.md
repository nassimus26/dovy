# Dovy-Flow: where the work stopped (31 December 2026, 12:47 Paris)

## Goal

Finish Dovy-Flow, Dovy's jobs and flows, for 0.5.7. It is compared with
Airflow. Flows are written in Dovy or drawn in an editor, and several
instances share one database, with no leader.

## Where the code is

- All of Dovy-Flow is in `main` since 0b8e088da.
- One commit is not in `main`: 379264fe6, made on 0b8e088da. Take it with
  `git fetch origin 379264fe6049469e85c2b6533c1fd8340fb00dfb` and
  `git cherry-pick FETCH_HEAD`. It makes the crash tests work on macOS and
  Windows too, and adds `db/flow-check/ci.sh`.

| Part | Folder |
|---|---|
| Flows, queues, schedules (`dovyflow`) | `packages/flow` |
| Pages (`dovyflow_web`) | `packages/flow-web` |
| Editor (`dovyflow_studio`) | `packages/flow-studio` |
| Queue in Dovy-DB, in Dovy-Cache | `db/flow`, `cache/flow` |
| Crash tests | `db/flow-check` |
| Example service | `db/examples/flow-service` |
| Documentation | `packages/flow/docs` |

`packages/jobs`, `db/jobs` and `cache/jobs` are the old names. They give the
new packages, and jobs queued before go on.

## Tested, on Linux x64

On d282e4d27, the last private commit before the merge. After it, the
compiler and the prelude changed a little (`git diff d282e4d27 0b8e088da`
where that commit is at hand); these tests were not run again on 0b8e088da.

- Package tests, all pass: `packages/flow` 39, `flow-web` 7, `flow-studio` 22,
  `db/flow` 12, `cache/flow` 9, `db/flow-check` 2.
- Crash tests, all pass, on PostgreSQL, MySQL, SQLite, Dovy-DB, a PostgreSQL
  standby and a Dovy-DB cluster of three nodes. The full round, on an earlier
  commit, is in
  `bench/results/2026-12-30-dovy-flow-crash-tests-linux-x64.md`.
- With 379264fe6: `flow_kill.py` and `flow_stop.py` on SQLite, and
  `flow_takeover.py` on Dovy-DB pass, in short runs with the older build.
  `flow_pages.py` changed by one line and was not run again.

## Not tested

- macOS and Windows: nothing of Dovy-Flow. I started no GitHub run. Eleven
  runs of 0.5.7 were started by another lane at 11:34 UTC
  (<https://github.com/nassimus26/dovy/actions/runs/52957208265> is the
  first). Whether they include the flow packages is not known: look at the
  output of their `Probe` step.
- `db/flow-check/ci.sh`: only its syntax was checked.
- `db/flow-check` built with dovyc, the compiler written in Dovy. The five
  other packages passed with an older dovyc, not with today's.

## Left, in this order

1. **macOS and Windows**, Arm and x64 of each. `ci.sh` runs the six packages'
   tests, then the crash tests on SQLite, Dovy-DB and a PostgreSQL if there
   is one, and lists what failed. Try it on Linux first
   (`ONLY_CRASH=1 db/flow-check/ci.sh` leaves the package tests out). Then
   start it with the `probe` input of `.github/workflows/ci.yml`:

       gh workflow run ci.yml --ref BRANCH -f target=windows-x64 -f probe="db/flow-check/ci.sh"

   A new probe on the same branch cancels the one before, so use one branch
   for each system. GitHub runs 20 jobs at once, 5 of them on macOS.
2. **Repair** what fails there, and run only that again.
3. **dovyc**: build it from `main`, then run the tests of the six packages
   with it. `DOVY_RUNTIME_DIR` must name the `out` folder of
   `target/release/build/dovy_cli-*` that holds `libdovy_runtime.a`.
4. **Speed on a Dovy-DB cluster**, for a version after 0.5.7. Three nodes and
   three workers on one machine of 4 cores do about 8 steps a second. The
   nodes are busy (60 to 90 % of a core each), the workers are not (2 %). A
   step sends about 15 statements one after the other, each taking 30 to
   50 ms under this load. No single function of the node stands out. Ideas,
   none tried: several steps in one transaction, statements sent together
   (`Driver.pipeline`), fewer looks for work.
5. **What a user would still miss**: `packages/flow/docs/status.md` names
   ready-made connections to other services as not built.
6. **At the release only**, on the owner's word: publish `dovyflow`,
   `dovyflow_web`, `dovyflow_studio`, then `jobs` 0.2.0, then run
   `tools/packages_page.py`.

## Build and test

    cargo build --release -p dovy_cli --bin dovy
    export PATH="$PWD/target/release:$PATH" DOVY_STD="$PWD/std" DOVY_VERIFY_MIR=0
    (cd packages/flow && dovy test)
    cd db/flow-check && dovy build --release -o /tmp/flow-check
    python3 flow_kill.py /tmp/flow-check /tmp/new.db 60 3 1

Each script says at its top how it is called. `flow_takeover.py` needs
psycopg, or PyMySQL for MySQL. Every run needs a new, empty database.

## Traps

- The standard library is inside the `dovy` program: build it again after a
  change in `std`.
- SQLite needs no installation on Windows: the driver uses the system's own.
- Windows cannot hold a program still, so `flow_takeover.py` leaves those
  parts out there. `flow_stop.py` uses Ctrl-Break there.
- A MySQL transaction sees what was there at its first read, even after it
  waited for a lock. `Database.whole` therefore uses read committed. With
  the default, a limit of 5 let 6 steps run; `flow_limits.py` shows it.
- Dovy-DB in 0.5.7 may use the index of the first condition of a query, so
  the order of conditions in `flow_store.dovy` matters.
- An attempt lost with its process does not count as one of the step's
  attempts, up to 20 times. With `attempts = 1` a step never begins twice.
- Shell and Python steps are off until the program turns them on, and need a
  right of their own (`flow-commander`). Keep it so.

## What texts may say

- A step of a machine that died begins elsewhere after 4 to 5 seconds
  (`lease` is 5 s). Not 30.
- Never "a step never runs twice". A machine cut off alone for longer than
  5 s may still work on a step begun elsewhere. Its writes to the flow's
  database are refused; work outside it needs a key.
- Only the crash tests' own figures: 1,195 programs killed, 36 cut off, 80
  databases killed, nothing lost.
- Show both uses: small (inside one program, with SQLite) and companies
  (several instances, a replicated database).
- Compare only with Airflow itself, and don't say that nobody else has such
  an editor. With long steps the difference in speed is small: say so.
- "Reaches only what you allow" is true of Dovy scripts, not of shell or
  Python steps.
- Publish nothing and put nothing on the site without the owner's word.
