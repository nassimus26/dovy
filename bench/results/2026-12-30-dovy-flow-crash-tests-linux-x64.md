# Dovy-Flow while its programs and databases are killed

30 December 2026, Linux x64, one machine with 4 processor cores and 15 GB. Release builds, PostgreSQL 16, MySQL 8.0, SQLite and Dovy-DB. The programs of the tests count these figures themselves; the totals are sums of the tables.

**1,195 programs killed, 36 cut off from the network, 80 databases killed. Every run ended as it should. Nothing was lost, and no work written with `commit` was done twice.**

## At random

| Test | Database | Rounds | Runs of flows | Programs killed or cut off | Databases killed | Attempts lost with their program |
|---|---|---|---|---|---|---|
| Killed at random | SQLite | 3 | 3,981 | 85 | 0 | 83 |
| Killed at random | PostgreSQL 16 | 3 | 4,025 | 185 | 0 | 215 |
| Killed at random | MySQL 8.0 | 3 | 4,059 | 185 | 0 | 152 |
| Killed at random | Dovy-DB | 3 | 2,217 | 180 | 50 | 146 |
| Cut off from the network, clocks wrong by 5 s | PostgreSQL 16 | 3 | 1,968 | 8 | 0 | 13 |
| Cut off from the network, clocks wrong by 5 s | MySQL 8.0 | 3 | 2,024 | 10 | 0 | 9 |
| Cut off from the network, clocks wrong by 5 s | Dovy-DB | 3 | 2,161 | 18 | 0 | 13 |
| Database loses a machine | PostgreSQL 16, a standby | 3 | 957 | 8 | 18 | 0 |
| Database loses a machine | Dovy-DB, 3 nodes | 1 | 1,777 | 69 | 12 | 22 |

Three programs serve the flows. After each round it is checked that:

- every run ended, with the right result, though a third of the attempts of some steps fail on purpose;
- each item is saved once, each event is heard once, each date of a schedule has one run;
- a run keeps the version it began with while new versions are published;
- no more steps ran at once than their limit allows, over all programs.

## How soon another program goes on

20 programs killed on each database, with the settings that `Flows` has by itself, steps of 3 seconds.

| Database | Steps begun again elsewhere | Shortest | In the middle | Longest |
|---|---|---|---|---|
| PostgreSQL 16 | 66 | 3.6 s | 4.6 s | 5.0 s |
| MySQL 8.0 | 51 | 3.6 s | 4.1 s | 5.1 s |
| Dovy-DB | 54 | 3.7 s | 4.7 s | 5.1 s |

Then nobody died, and no step was begun twice: with twice as much to do as the processors can for 30 s, with the database standing still for 2 s and for 8 s, and with a program standing still for 2 s.

## Other tests

| Test | Result |
|---|---|
| The only program killed, and away for 5 s | The runs wait, then all end: 3 databases, 3.5 s, 5.9 s and 2.1 s after it was back |
| A program asked to stop, 18 times | It ends within 0.2 s, and no attempt is lost |
| The pages and the editor through 3 programs, one killed before each request | 420 killed; one sign-in, 60 flows drawn, tried and published, 180 runs asked for and ended |
| A limit shared by programs on MySQL, others taking the last places | Holds |

## What the tests found

Repaired before these figures, in 5 rounds before them and earlier ones:

- On MySQL, a program cut off just before the end of a transaction kept its rows locked for hours.
- On MySQL, a limit of 5 let 6 steps run at once for a moment.
- A step whose program died three times in a row failed as if it had failed by itself.

## Again, with the last changes of 0.5.7

The same tests with the seeds 4 and 5, after Dovy-DB's reads through an index became faster on a cluster: 561 programs killed, 29 cut off, 78 databases killed. All pass. The two rounds in which a cluster loses its nodes took 72 and 145 s, against 226 to 341 s in four rounds before.

## What was not tried

- Several real machines: the "machines" are network namespaces of one, so the network between them is fast.
- macOS and Windows.
- The switch of PostgreSQL to its standby is done by the test, not by a tool for it. MySQL with a standby was not tried.
- Speed on a Dovy-DB cluster with a processor for each node. Here three nodes and three programs share 4 cores, and do about 8 steps a second.

## Run it

```bash
cd products/db/flow-check && dovy build --release -o flow-check
(cd ../node && dovy build --release -o dovy-db)
python3 flow_kill.py ./flow-check DATABASE 400 3 SEED       # dovydb: 200 runs
sudo python3 flow_cut.py ./flow-check DATABASE 200 SEED 5
python3 flow_failover.py ./flow-check ../node/dovy-db 30 SEED
python3 flow_failover.py ./flow-check postgres 60 SEED
python3 flow_takeover.py ./flow-check DATABASE 20 30
python3 flow_stop.py ./flow-check DATABASE SECOND 100 5
python3 flow_limits.py ./flow-check HOST PORT USER
(cd ../examples/flow-service/service && dovy build --release -o flow-service)
python3 flow_pages.py ../examples/flow-service/service/flow-service DATABASE 60 3 SEED
```

`DATABASE` is new and empty: `postgres://...`, `mysql://...`, a SQLite file, or `dovydb`. The seeds were 1, 2 and 3. The head of each script says more.
