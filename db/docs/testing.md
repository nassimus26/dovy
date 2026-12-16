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

- **A hot row** (`hotkey`): every client increments one row; at the end it holds exactly the number of acknowledged increments, at each level.
- **A long reader** (`longread`): one repeatable read transaction stays open for the whole run and reads every account again and again, while a 16 KiB memtable keeps flushes and compactions running. Every read gives the same balances.

Pass: no anomaly, no broken invariant, no unexpected error. Serialization failures, deadlocks and lock timeouts are counted, as a client retries them; they are not failures.

### Never lose data

- **Kill -9 loop** (`crash`): a `serve` child process takes SQL transfers from 32 connections and is killed with `SIGKILL` 25 times at random moments, then restarted on its directory. After each kill, every transfer the server acknowledged must be there.
- **PostgreSQL as a subscriber** (`pgsub --pg-port 5432`, not in `all`, since it needs a running PostgreSQL 16 or later): a publication with a filter and a computed column takes thousands of random inserts, updates and deletes, some moving rows in and out of the filter, while PostgreSQL's own `CREATE SUBSCRIPTION` copies and follows it; PostgreSQL's copy must end equal to the publication.
- **Debezium** (`debezium`, not in `all`, since it needs java and the runner in `db/stress/debezium` built with Maven): Debezium's PostgreSQL connector, embedded, captures a publication with a filter and a computed column while thousands of random changes run, and is killed and started again between rounds, going on from its stored offsets. The copy rebuilt from its events, by key, must end equal to the publication.
- **Cluster chaos** (`chaos`): a cluster of 3 to 6 nodes with a replication factor of 3 takes transfers from up to 32 writers while rounds of faults hit it: nodes join, crash and restart on their directories, are lost for good, or are cut off by a partition. At the end every acknowledged transfer, and only those, is in the history on every live node, and the accounts add up.
- **Whole-cluster power cut** (`chaos --power-cut`): after the rounds, every node stops at once, then all come back on their directories and ports. Nothing acknowledged may be missing.
- **Crashes in the middle of a range operation** (`chaos --mid-op-crashes`): a range split while the range's leader crashes, a replica move while the node it leaves or the node it goes to crashes. Nothing acknowledged may be missing, and every range must end with at least three replicas, all on live nodes.
- **Kills during flushes and compactions** (`crash --small`): the same kill -9 loop on a server with a 16 KiB memtable, so most kills land in a flush or a compaction.
- **Hot backups under load** (`backup`): full and incremental backups taken while transfers run, each restored at once. The restored accounts add up, and a row committed just before the backup began is in it.
- **Schema changes under load** (`ddl`): indexes created and dropped, constraints added and dropped, tables created and dropped, and both tables converted between row and column storage, while the bank runs over the wire. Every acknowledged transfer is still there.
- **Lost nodes**: when a node is lost for good, its ranges must be copied back to three replicas on the others within the grace period plus a minute.

The unit tests add a crash at every byte offset of the write-ahead log and damaged files on one node, and the simulations of `db/replica` and `db/cluster` add lost, delayed and duplicated messages and slow disks, replayable from a seed.

### Never corrupt data

- **Integrity pass** (`Session.checkIntegrity` in `db/sql`): for every table, rows have unique ids; every index has exactly one entry per row and each row's entry is where it should be; every unique key maps to its row and has no stray entries; not-null columns and check constraints hold. It runs at the end of every SQL workload and after every `kill -9` of the crash loop, before the server is restarted.
- **The same state everywhere**: at the end of a chaos run every live node must read the same accounts, the same transfer history and the same lists.

Pass: the integrity pass reports nothing and every node agrees.

### Never freeze

- **Clients that vanish** (`drops`): half the clients close their connection in the middle of a transaction, after any step, holding row locks or not. The others go on without waiting for ever, nothing a vanished client wrote commits, and at the end every row can be locked with `nowait`.

- **Progress watchdog**: every workload runs under a watchdog that fails the run when no operation has finished for 30 s (150 s for chaos runs, whose rounds stop nodes on purpose). It prints what each worker is waiting on: the lock table on one node, the transaction in flight and the state of every Raft group on a cluster.
- **Time limits in chaos**: a transaction, a split or a move on a node that is still running must end within 90 s (60 s for a split or a move), whatever fails around it. Only a client whose own node was stopped under it may give up, as a client whose server died.

### Never deadlock

- **Lock storms** (`locks`): 64 and 256 clients take row locks of the four strengths, table locks of the eight modes and advisory locks, up to five a transaction, in random order on few rows, so cycles form all the time. Every grant is checked against PostgreSQL's conflict tables while it is held; every cycle must be found and one of its transactions refused with `40P01`.
- Deadlocks found by the bank, append and SQL workloads are counted in their reports; the watchdog fails any run whose workers stop.

## Scenario map

Every scenario, and which of the five properties it checks (✓). A scenario checks a property when its run fails if that property breaks. Each scenario is a `dovydb_stress` command, given in the last column; the unit tests of each package cover the same ground on a smaller scale.

| Scenario | ACID | Data kept | Not corrupt | No freeze | No deadlock | Command |
|---|---|---|---|---|---|---|
| Bank transfers at the three isolation levels, 16 to 256 clients, auditors summing every account | ✓ | ✓ | ✓ | ✓ | ✓ | `bank` |
| Isolation checker over list appends (G0 to G2, lost updates, stale reads) | ✓ | ✓ |  | ✓ | ✓ | `append` |
| Lock storms: four row lock strengths, eight table lock modes, advisory locks, in random order |  |  |  | ✓ | ✓ | `locks` |
| A hot row incremented by every client, at each level | ✓ | ✓ |  | ✓ | ✓ | `hotkey` |
| One repeatable read open for the whole run, through flushes and compactions | ✓ |  | ✓ | ✓ |  | `longread` |
| SQL over the wire, 16 to 1,000 connections, and pgbench | ✓ | ✓ | ✓ | ✓ | ✓ | `sql` |
| Clients that vanish mid-transaction, holding row locks | ✓ | ✓ | ✓ | ✓ | ✓ | `drops` |
| Indexes, constraints, tables and storage changed under load | ✓ | ✓ | ✓ | ✓ | ✓ | `ddl` |
| Hot backups under load, full and incremental, each restored and checked | ✓ | ✓ | ✓ | ✓ |  | `backup` |
| kill -9 of the server, 100 times, also during flushes and compactions |  | ✓ | ✓ |  |  | `crash`, `crash --small` |
| kill -9 of either end of a replication between databases |  | ✓ | ✓ |  |  | `replicate` |
| Cluster: node joins, crashes and restarts, losses, partitions |  | ✓ | ✓ | ✓ |  | `chaos` |
| Cluster: isolation checker on every node while it churns | ✓ | ✓ |  | ✓ |  | `chaos --appenders N` |
| Cluster: crashes during range splits and replica moves |  | ✓ | ✓ | ✓ |  | `chaos --mid-op-crashes` |
| Cluster: power cut of every node at once |  | ✓ | ✓ |  |  | `chaos --power-cut` |
| Cluster: node clocks up to seconds apart, with the isolation checker | ✓ | ✓ | ✓ | ✓ |  | `chaos --clock-skew-ms 4000` |
| Cluster: a hot pair of rows on two ranges written in opposite orders from every node | ✓ | ✓ |  | ✓ | ✓ | `db/cluster` tests |
| A failing disk: random `EIO` on reads and writes, a full disk (`ENOSPC`), torn unsynced writes at each power loss |  | ✓ | ✓ | ✓ |  | `disk` |
| A slow disk (every call delayed) under the same faults |  | ✓ | ✓ | ✓ |  | `disk --latency-us 2000` |
| A database written by an earlier build opened, read whole and written by this one |  | ✓ | ✓ |  |  | `db/stress` upgrade test |
| ORM service layer: `@Transactional` transfers, rollbacks half way, `Nested` savepoints, `@Version` conflicts, vanishing clients | ✓ | ✓ | ✓ | ✓ | ✓ | `orm` |
| ORM service layer through kill -9 of the server |  | ✓ | ✓ |  |  | `orm-crash` |
| ORM service clients on a churning cluster | ✓ | ✓ | ✓ | ✓ |  | `chaos --orm-clients N` |
| ORM features: `@Version` save, bulk update, stale remove, soft delete, tenants, audit stamps | ✓ | ✓ | ✓ | ✓ | ✓ | `orm-features` |
| ORM `@History` chains and `asOf`, `@CachedRows` read-your-writes, `@Encrypted` fields never stored as text | ✓ | ✓ | ✓ | ✓ |  | `orm-history` |
| Crash at every byte of the log, torn and damaged files, flipped bits |  | ✓ | ✓ |  |  | `db/core` tests |
| Lost, delayed, duplicated and reordered messages, torn disk writes, replayed from a seed | ✓ | ✓ | ✓ |  |  | `db/replica`, `db/cluster` simulations |

Not covered yet, and planned:

- Rolling upgrades with nodes of two versions in one cluster. This needs two releases; until then every build must open a database written by an earlier one (the upgrade test).
- Soak runs of a day or more. A 300-round run (12 minutes, 52,879 operations, ORM clients, clocks 2 s apart) passes every check. It also shows resident memory growing with the work done: about 30 KB per transaction, all of it live objects in the allocator's small blocks. It grows faster with node restarts than with partitions or no faults. Stopped nodes are freed: their databases, Raft groups and logs are no longer counted. Part of the growth was each range's Raft log, which kept its last 10,000 entries in memory whatever their size: it is now bounded by size as well (4 MB of entries per range, `keepBytes`). Part was the runtime's cycle collector, whose per-fiber buffer of candidates held up to 10,000 dead objects in every long-lived fiber: it now drops dead and retaken candidates every 1,024. What holds the rest, shared byte strings of keys and values, is the open item. Open files stay flat. `chaos --faults none|restarts|partitions` runs one kind of fault at a time, and each progress line gives the small-block megabytes beside the resident ones.

## Results

Measured in a 4-core cloud container, release build, on 2026-12-16. Every run below passed every check.

![Bank transfers on one node: 341 to 844 transactions a second from 16 to 256 clients](../../site/img/dovy-db/stress-bank.svg)

![Over the PostgreSQL wire protocol: pgbench 93 to 618 transactions a second, SQL bank 355 to 477](../../site/img/dovy-db/stress-wire.svg)

![Faults survived with nothing acknowledged lost: 170 crashes and restarts, 151 partitions, 65 joins, 43 nodes lost, 50 crashes during a split, 25 during a move, 23 power cuts of every node, 25 kill -9](../../site/img/dovy-db/stress-chaos.svg)

The hardest run is 40 rounds of chaos with 32 writers, 16 isolation-checked appenders, crashes in the middle of splits and replica moves, and a power cut of every node. Before the fixes listed below, 6 of these 10 seeds lost data or stranded a range; now all 10 pass, each checking 18,000 to 41,000 transactions.

![40-round cluster chaos: all 10 seeds pass, checking 18k to 41k transactions each; seeds 61, 64, 69, 72, 74 and 75 failed before the fixes](../../site/img/dovy-db/stress-sweep.svg)

The 28 chaos runs above checked 110,278 acknowledged transfers on every live node, and the isolation checker read a history of 149,836 cluster transactions (77,820 committed appends) with no anomaly; crashes during a split or a move are also counted among the crashes.

![Long runs on one node: 10 minutes of bank transfers at serializable with 256 clients, 5 minutes of lock storms and of SQL over the wire, 3 minutes of isolation-checked appends](../../site/img/dovy-db/stress-long.svg)

The long runs above also passed with 1,000 SQL connections at serializable (about 30 transactions a second: most are refused with 40001, as they should be, and retried), with 100 kill -9 of the server on small memtables so that kills land in flushes and compactions (74,541 acknowledged operations, nothing lost), and with every edge scenario at 64 clients for a minute each.

Also passed: list-append with 128 clients for 30 s at each level (3,877, 3,764 and 2,970 transactions a second, no anomaly); lock storms at 36,764 lock operations a second with 64 clients and 14,687 with 256; 25 kills of the server with nothing acknowledged lost and the integrity pass clean after each.

## Bugs these runs found

Each was fixed with a regression test in the package where it lived:

- A storage transaction dropped while still open, by a caller that returned early on an error, was never ended. The engine kept its writes, its snapshot and its locks for as long as the database ran. A transaction now rolls back when its last reference goes.
- A transaction name reused after a node restarted let an old vote decide a new transaction, losing acknowledged commits: names now carry a nonce drawn at each start.
- A vote was matched to a log entry by its index alone, so a vote for an entry a new leader overwrote counted for the new one: votes carry a fingerprint of the entry.
- The ranges of a lost node were not always copied back: a restarted node was taken for the lost one, and a failed move was never tried again. A repair loop now runs on the coordinator.
- A node that had just joined froze: its Raft service blocked on a full channel while the applier copied a range. The applier now reads from an unbounded backlog.
- `select ... for update` that waited for a lock returned the row as it was before the wait, letting read committed overdraw an account: the row is read again once locked.
- Two sessions opening a table at the same time kept separate row-id counters and overwrote each other's inserts: one table object per schema.
- A lock wait that closed two cycles at once was never refused.
- A node that restarted after missing a range split ran the split's new half from an empty log on its old rows: it could lead that range, serve stale reads and write over rows the others had changed, losing acknowledged commits. A restarted node now runs only the ranges whose bounds it stores, and starts the new half when it applies the split itself.
- Rows inserted while `alter table ... set storage` rewrote their table were lost: the rewrite read the rows at its snapshot and the writer wrote into the table it replaced. Statements now take PostgreSQL's table locks (AccessShare to read, RowShare to lock rows, RowExclusive to write, Share to create an index, AccessExclusive to rewrite or drop), and a repeatable read or serializable writer whose snapshot is older than a schema change of its table fails with 40001.
- Lock waits were not first come first: a newcomer could take a lock while earlier waiters still waited, so under a hot row one client waited 60 s while the others went ahead. Waiters now queue in order as in PostgreSQL (a holder strengthening its lock goes first), the deadlock detector follows the queue, and the hot-row run fails if any client waits 30 s. The longest wait fell to 0.3 s and the rate went up by 60%.
- The fix above left a gap: a node that had missed a split and then caught up from a copy of the parent range never started the new range, so once another of its replicas was lost the range had no majority and stopped. A node now runs every range it is listed in: one whose state it lacks as a passive member, which votes but never stands for leader, and whose entries wait until it holds the range, by applying the split or by a copy from the range's leader.
- Two transactions updating one row of a column-stored table at read committed: the second, once the first committed, failed with a duplicate key, or wrote over the first with the row as it was before the wait. An update moves a row of a column table to a new id; the old id now points at the new one, and a writer that waited follows it, as PostgreSQL follows a row's update chain. `insert ... on conflict do update` on a column table changed nothing for the same reason.
- A replica move cut short by a crash, after adding the new replica and before taking the old one out, left the range with one replica too many for ever, and when the extra one was later lost there was no free node to move it to. A move now marks the replica it takes out in the same log entry that adds the new one, the repair loop finishes such moves, and a lost replica that no live node can replace just leaves.
- A range that moved away from a node and later came back to it reopened the node's old Raft log, with the members the range had back then, so the node could ask old members for votes before the leader reached it. A node a range leaves now erases its log of that range, and comes back from an empty one.
- Copying a range to a node (a new replica, or one behind a compacted log) also took the bounds of every range whose id starts with the same digits: the scan for range 1's bounds ran up to `Q/g/1\xff`, which holds `Q/g/1009350453`. The receiver dropped or overwrote those ranges' bounds, so a range could lose the writes of a whole span of keys, or keep a leader that could serve nothing. It showed in the 40-round chaos runs as accounts next to each other all short, and as ranges with no reachable leader. A range now takes exactly its own keys. A copy also keeps the rows of the other ranges the node holds.
- A node's view of the ranges, merged from what other nodes told it, could lack a range for a moment after a split. A scan then skipped that range's rows without an error, and a key lookup in it stopped the client. Scans now refresh the view until the ranges meet, else they fail with 40001, and a lookup goes to the nearest range, which answers that the key moved.
- A repair copying a range to a node that had not yet heard of the range (a split moments before) could retry for minutes and hold up every other repair. The node is told the layout first, and a copy gives up after 30 s until the next repair.
- A replica that could not reach its leader when told to copy past a compacted log went on applying later entries to its old state. It now stops serving the range and holds the entries until the copy arrives.
- `LIKE` ignored escape characters and rejected `ESCAPE`. Every ORM query derived from `StartingWith` or `Containing` failed on Dovy-DB. `LIKE` now takes PostgreSQL's default backslash escape and an `ESCAPE` clause.
- A failure inside an ORM `@Transactional` method left its transaction open, so the next call committed the failed call's writes.
- With `@History`, a save refused for a stale `@Version` still wrote a version of the row. Histories then held doubles and could end with no open version.
- A full disk was reported as a generic I/O error. It is now PostgreSQL's `53100` (no space left on device), and commits go through again as soon as there is room.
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
$B chaos --rounds 40 --writers 32 --appenders 16 --mid-op-crashes --power-cut --orm-clients 8 --clock-skew-ms 4000 --seed 75
$B disk --rounds 12 --write-errors-per-mille 50 --read-errors-per-mille 20 --full-every 2
$B orm --clients 64 --seconds 60; $B orm-crash --rounds 10; $B orm-features; $B orm-history
```

Every command prints one line per workload, `PASS` or `FAIL`, with its counters and latencies, and `--json FILE` appends it as JSON. Chaos runs depend on timing: a failing seed is run again several times, and a release is checked on a sweep of seeds.
