# Testing

A database is trusted for what it never does. This page lists the five things Dovy-DB must never do, and for each one the scenarios that try to make it happen, the checker that would catch it and what counts as a pass. Every scenario is a workload of `db/stress` (the package `dovydb_stress`), run by its tests on every change and run long and at scale before a release. The unit tests of each package (`db/core`, `db/sql`, `db/server`, `db/replica`, `db/cluster`) come first; this page is about the load, fault and isolation runs above them.

## The five properties

| Never | Means | Checked by |
|---|---|---|
| Break ACID | No anomaly its isolation level forbids, no partial transaction, no stale read after an acknowledgement | The isolation checker over a list-append history; the bank invariants under concurrent auditors |
| Lose data | Every acknowledged commit survives a crash, a power cut of every node, the loss of a node, a partition | Every acknowledged transfer and append is looked up on every live node at the end |
| Corrupt data | Every index, unique key and constraint agrees with its rows; every node holds the same state | The integrity pass; the final state compared node by node |
| Freeze | No worker waits for ever: a client of a running node always gets an answer | The progress watchdog on every workload; time limits on every operation of the chaos runs |
| Deadlock | A lock cycle is always found and broken, never left hanging | Lock storms against PostgreSQL's conflict tables; the watchdog; deadlock counts in every report |

### Never break ACID

- **Bank transfers** (`bank`): clients move money between accounts while auditors sum every account at one snapshot. The total never changes, no account goes negative and every audit sees a whole number of transfers. Run at serializable, repeatable read, and read committed with `select ... for update`, from 16 to 256 clients.
- **Isolation checker** (`append`): an Elle-style list-append history. Each transaction reads and appends to a few lists; the checker rebuilds the version order of every key and the dependency graph of the committed transactions, then looks for the anomalies the level forbids: G0, G1a (aborted read), G1b (intermediate read), G1c, G-single (lost update), G2 (write skew) at serializable, stale reads (a transaction that began after an acknowledgement must see it), lost appends, duplicate and garbage elements. Run at the three levels with 128 clients.
- **Isolation on a cluster**: the same checker over appends running on every node of a cluster while it is churned (below). A transaction whose commit got no answer, because its node died, counts as committed if any of its appends shows up anywhere and as aborted otherwise; if only some of its appends show up, that is a broken atomicity and fails the run. Every live node must also read the same final lists.
- **SQL over the wire** (`sql`): the bank workload as SQL statements over the PostgreSQL wire protocol, at read committed and serializable, with 16 and 128 connections, plus PostgreSQL's own `pgbench` (TPC-B like) against the server, whose balance sums must match the history table's at the end.

Pass: no anomaly, no broken invariant, no unexpected error. Serialization failures, deadlocks and lock timeouts are counted, as a client retries them; they are not failures.

### Never lose data

- **Kill -9 loop** (`crash`): a `serve` child process takes SQL transfers from 32 connections and is killed with `SIGKILL` 25 times at random moments, then restarted on its directory. After each kill, every transfer the server acknowledged must be there.
- **PostgreSQL as a subscriber** (`pgsub --pg-port 5432`, not in `all`, since it needs a running PostgreSQL 16 or later): a publication with a filter and a computed column takes thousands of random inserts, updates and deletes, some moving rows in and out of the filter, while PostgreSQL's own `CREATE SUBSCRIPTION` copies and follows it; PostgreSQL's copy must end equal to the publication.
- **Debezium** (`debezium`, not in `all`, since it needs java and the runner in `db/stress/debezium` built with Maven): Debezium's PostgreSQL connector, embedded, captures a publication with a filter and a computed column while thousands of random changes run, and is killed and started again between rounds, going on from its stored offsets. The copy rebuilt from its events, by key, must end equal to the publication.
- **Cluster chaos** (`chaos`): a cluster of 3 to 6 nodes with a replication factor of 3 takes transfers from up to 32 writers while rounds of faults hit it: nodes join, crash and restart on their directories, are lost for good, or are cut off by a partition. At the end every acknowledged transfer, and only those, is in the history on every live node, and the accounts add up.
- **Whole-cluster power cut** (`chaos --power-cut`): after the rounds, every node stops at once, then all come back on their directories and ports. Nothing acknowledged may be missing.
- **Crashes in the middle of a range operation** (`chaos --mid-op-crashes`): a range split while the range's leader crashes, a replica move while the node it leaves or the node it goes to crashes. Nothing acknowledged may be missing, and every range must end with at least three replicas, all on live nodes.
- **Lost nodes**: when a node is lost for good, its ranges must be copied back to three replicas on the others within the grace period plus a minute.

The unit tests add a crash at every byte offset of the write-ahead log and damaged files on one node, and the simulations of `db/replica` and `db/cluster` add lost, delayed and duplicated messages and slow disks, replayable from a seed.

### Never corrupt data

- **Integrity pass** (`Session.checkIntegrity` in `db/sql`): for every table, rows have unique ids; every index has exactly one entry per row and each row's entry is where it should be; every unique key maps to its row and has no stray entries; not-null columns and check constraints hold. It runs at the end of every SQL workload and after every `kill -9` of the crash loop, before the server is restarted.
- **The same state everywhere**: at the end of a chaos run every live node must read the same accounts, the same transfer history and the same lists.

Pass: the integrity pass reports nothing and every node agrees.

### Never freeze

- **Progress watchdog**: every workload runs under a watchdog that fails the run when no operation has finished for 30 s (150 s for chaos runs, whose rounds stop nodes on purpose). It prints what each worker is waiting on: the lock table on one node, the transaction in flight and the state of every Raft group on a cluster.
- **Time limits in chaos**: a transaction, a split or a move on a node that is still running must end within 90 s (60 s for a split or a move), whatever fails around it. Only a client whose own node was stopped under it may give up, as a client whose server died.

### Never deadlock

- **Lock storms** (`locks`): 64 and 256 clients take row locks of the four strengths, table locks of the eight modes and advisory locks, up to five a transaction, in random order on few rows, so cycles form all the time. Every grant is checked against PostgreSQL's conflict tables while it is held; every cycle must be found and one of its transactions refused with `40P01`.
- Deadlocks found by the bank, append and SQL workloads are counted in their reports; the watchdog fails any run whose workers stop.

## Results

Measured in a 4-core cloud container, release build, on 2026-12-16. Every run below passed every check.

![Bank transfers on one node: 341 to 844 transactions a second from 16 to 256 clients](../../site/img/dovy-db/stress-bank.svg)

![Over the PostgreSQL wire protocol: pgbench 93 to 618 transactions a second, SQL bank 355 to 477](../../site/img/dovy-db/stress-wire.svg)

![Faults survived with nothing acknowledged lost: 170 crashes and restarts, 151 partitions, 65 joins, 43 nodes lost, 50 crashes during a split, 25 during a move, 23 power cuts of every node, 25 kill -9](../../site/img/dovy-db/stress-chaos.svg)

The 28 chaos runs above checked 110,278 acknowledged transfers on every live node, and the isolation checker read a history of 149,836 cluster transactions (77,820 committed appends) with no anomaly; crashes during a split or a move are also counted among the crashes.

Also passed: list-append with 128 clients for 30 s at each level (3,877, 3,764 and 2,970 transactions a second, no anomaly); lock storms at 36,764 lock operations a second with 64 clients and 14,687 with 256; 25 kills of the server with nothing acknowledged lost and the integrity pass clean after each.

## Bugs these runs found

Each was fixed with a regression test in the package where it lived:

- A transaction name reused after a node restarted let an old vote decide a new transaction, losing acknowledged commits: names now carry a nonce drawn at each start.
- A vote was matched to a log entry by its index alone, so a vote for an entry a new leader overwrote counted for the new one: votes carry a fingerprint of the entry.
- The ranges of a lost node were not always copied back: a restarted node was taken for the lost one, and a failed move was never tried again. A repair loop now runs on the coordinator.
- A node that had just joined froze: its Raft service blocked on a full channel while the applier copied a range. The applier now reads from an unbounded backlog.
- `select ... for update` that waited for a lock returned the row as it was before the wait, letting read committed overdraw an account: the row is read again once locked.
- Two sessions opening a table at the same time kept separate row-id counters and overwrote each other's inserts: one table object per schema.
- A lock wait that closed two cycles at once was never refused.
- A node that restarted after missing a range split ran the split's new half from an empty log on its old rows: it could lead that range, serve stale reads and write over rows the others had changed, losing acknowledged commits. A restarted node now runs only the ranges whose bounds it stores, and starts the new half when it applies the split itself.
- After every node of a cluster lost power at once, none could come back, as each waited for a seed that was also down: `ClusterConfig(startAlone = true)` starts a node anyway and keeps asking its seeds.

## Running the tests

```sh
dovy test -p dovydb_stress              # every workload, short, about 3 minutes
dovy build --release -p dovydb_stress
B=db/stress/target/release/dovydb_stress
$B bank --level ser --clients 256 --seconds 60
$B append --level rr --clients 128 --seconds 30
$B locks --clients 256 --seconds 60
$B sql --level rc --clients 128 --seconds 60
$B crash --rounds 25
$B chaos --rounds 20 --writers 32 --appenders 8 --mid-op-crashes --power-cut --seed 41
```

Every command prints one line per workload, `PASS` or `FAIL`, with its counters and latencies, and `--json FILE` appends it as JSON. Chaos runs depend on timing: a failing seed is run again several times, and a release is checked on a sweep of seeds.
