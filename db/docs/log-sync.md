# How the log is synced

A commit is on disk when the write-ahead log is synced after its record. A sync often takes a millisecond or more, and a read from memory takes microseconds. So the engine does not wait for syncs: one fiber runs the engine, and a second one writes and syncs the log. This page is the design, for those who change it. What a transaction may count on is in the [transactions guide](transactions.md#durability).

## The rules

1. **A commit is answered once it is durable.** Only commits that ask for no sync (`commitWithoutSync`, `applyWrites(sync = false)`, `runStep(sync = false)`) are answered before.
2. **No reader is told of a commit that a crash can lose**, except those that asked for no sync. If a read showed a value and the machine then lost it, the reader may have acted on something that never happened.
3. **Reads and new commits go on while a sync runs.**

## Three clocks

The engine (`Db`, `db/core/src/db.dovy`) numbers commits in the order of the log and keeps three of those numbers:

| Clock | The newest commit that |
|---|---|
| `clock` | is applied: its record is in the log or on its way there, and its keys are in the memtable |
| `durable` | a finished sync covers |
| `visible` | a new snapshot includes |

A commit after `visible` is *hidden*. The hidden commits are always the last ones, because a snapshot is every commit up to a number. This gives the order of events:

1. The engine keeps the record of a commit in memory and applies the commit. `clock` moves, and the commit is hidden. Its answer is put aside.
2. When no sync runs, the engine hands the records it kept to the syncing fiber and notes `clock`: the sync covers every commit up to there. Then it goes on with the next call. The fiber writes the records at the end of the segment, all at once, and syncs it.
3. The records of commits that come meanwhile are kept in memory. They wait for the next sync, which takes them all. This is the group commit: the slower the disk, the larger the groups. They are not only kept: the engine puts them where the fiber finds the next sync, and adds the commits that follow until the fiber takes it. So the fiber starts the next sync right after the one that ends, without waiting for the engine, and the disk has no pause while there is work. A next sync that holds 256 KB takes no more commits. When a sync fails, the fiber does not go on by itself, and the engine takes the waiting records back.
4. When a sync ends, `durable` and `visible` move to the number noted. Then the engine sends the answers, gives the commits to the change feeds and wakes the workers of the queues that got jobs.

The engine does not write to the log itself while a sync runs, because the system makes a write to a file wait while that file is synced. Our first version did, and reads still waited for most of each sync.

A commit that asks for no sync is visible at once when nothing is hidden. Otherwise it becomes visible with the hidden commit before it. A replica applies all its entries this way, so on a replicated database or a cluster nothing is hidden, except during the sync that comes before the Raft log is trimmed. If a sync runs when such a commit comes, its record is written when the sync ends, some milliseconds later. Until then a killed process loses it, and not only a machine that loses its power.

The fiber runs on a thread of its own, where the write and the sync are made in place. Each database of a program has such a thread. A sync that other threads must start and report costs two hand-offs, which is more than a fast disk takes.

**Room ahead.** A sync of a file that has grown makes the disk write twice: the bytes, then the file's new size. So a small write that goes past the end of the file adds 256 KB of zeros behind its records, and the writes that follow fall on bytes that are there already. Recovery takes zeros after the last record for the end of the log, as it does with `directLog`. A write of 64 KB or more adds none, and neither does one for which the disk has no space. A segment may so be up to 256 KB larger than its records.

## What each reader sees

| Reader | Sees | Waits for a sync |
|---|---|---|
| A snapshot (`RepeatableRead`, `Serializable`, `beginAt`) | commits up to `visible` when it began | no |
| `ReadCommitted` | commits up to `visible` at each read | only in the second case below |
| Any transaction, reading the keys of queues (`J/`) or counters (`A/`) | their newest version | when a hidden commit wrote such keys |
| A step (`Store.runStep`) | every commit, hidden ones too | always, before it is answered |
| Change feeds, `slots`, `lastCommit` | commits up to `visible` | no |

Whoever waits, the engine does not: it computes the answer, puts it aside with the number of the commit it depends on, and sends it when that commit is visible.

- **Steps** read, change and write with nothing in between, and take no row locks. The next step must build on the last one, or increments would be lost. That is safe because a step's own commit comes after those it read: it cannot be durable without them. A step that wrote nothing is answered when all it could have read is durable.
- **Queues and counters** keep one version of each key, so there is no older version to give. A transaction gets the newest one, once it is durable.
- **`ReadCommitted`** relies on row locks: lock a row, read it, write it. A transaction keeps its locks until it is durable, so whoever gets the lock next sees its writes. Steps and `applyWrites` take no locks. While one of their commits is hidden, `ReadCommitted` reads the newest commits, and the answer waits for them. Otherwise a transaction could overwrite a value it never saw.
- **`Serializable` and `RepeatableRead`** need nothing more: a hidden commit is one that came after the snapshot, and the usual check at commit refuses the transaction (`40001`).

## The other users of the log

- **The file.** A `File` belongs to one fiber, so the syncing fiber opens the segment for itself. Only one of the two uses the segment at a time: before the engine writes to it, closes it or starts another, it takes back the next sync, if the fiber has not started it, and waits for the end of the one that runs (`joinSync`). Before a segment is put away, the fiber closes its own file (`letGo`). `Wal.size` counts the records kept in memory and `Wal.written` does not.
- **A change feed that starts** reads the segment from the disk, so the records kept in memory are written first. A hidden commit goes to the feeds when it becomes visible, but one made while there was no feed kept nothing to send. When there is such a commit, the feed that starts makes every commit durable first and reads it from the segment.
- **A flush** waits for the running sync, syncs what is left itself, and only then names its table in the manifest. It keeps the versions that snapshots at `visible` need, not those at `clock`. When it ends, every commit is durable. A flush that runs beside the commits does the same before it starts the new segment, and leaves only the writing of the table to its fiber.
- **`rotateLog`, a backup and closing the database** make every commit durable first, in the same way, and the waiting answers are sent. A backup so holds every commit answered before it began.
- **The keys of encrypted objects and the prefixes whose history is kept** are used by readers of any snapshot. A commit that changes them is synced at once, before the engine runs anything else.

These are rare, and the engine does wait in them.

## When the disk fails

When the fiber cannot write the records, nothing is lost: the engine still has them, and writes them again at the same place.

When the sync fails, it is different. After a failed sync, Linux may mark the lost pages as clean, and the next sync then succeeds without having written them. So the engine never syncs that segment again to save its commits. It writes the memtable, which has all of them, as a table, and starts a new segment. If that works, the commits are durable and are answered as usual.

If it does not work, the commits not yet durable are *in doubt*. Their clients get the error `08007`: the outcome is unknown, as when a connection breaks during a commit. Until a flush succeeds:

- snapshots still work, and stop before the commits in doubt;
- a `ReadCommitted` transaction reads the commits before them too, but cannot commit writes (`40001`), because it may hold the lock of a row that one of them wrote;
- reads that would need those commits fail with the same error;
- nothing is written after them: each transaction that begins, and each commit, first tries the flush again.

When the disk works again, the commits in doubt become visible with that flush, and work goes on without a restart.

`dovy-db` waits this way only for a full disk. When the disk returns errors, the server ends with a message and exit code 1, so that a supervisor can start it again. A program of yours gets the same from `db.failure()`, which waits and then says why.

When a database opens, it writes the log it found over itself and syncs it before it shows a commit: after a kill or a failed sync, what it reads may be only in memory.

## Tested

`db/core/src/logsync_test.dovy`:

- the clocks step by step, with syncs driven by hand: at each isolation level, for change feeds and for tokens;
- a flush, a rotation and a backup while a sync runs;
- a sync that waits for the one that runs: it starts by itself, and is taken back when the first one fails;
- a sync that fails, and one whose flush fails too;
- a log written past the end of its room, with a power cut before the last sync;
- a write that fails, with and without `directLog`, while the archive needs the records;
- a simulated disk that loses its power at 16 different moments, beside writers, steps and readers: every value that a commit or a read told is there after the crash.

---

This document is licensed under [CC BY-NC-ND 4.0](../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
