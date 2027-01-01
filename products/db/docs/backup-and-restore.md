# Backup and restore

Backups are taken while the database runs, without stopping writers. A backup is a directory holding a manifest (`BACKUP`), the database's sorted tables and the log segments needed to make them consistent. Every file carries a checksum.

## Taking a backup

```kotlin dovy
let full = db.backup("/backups/mon")?
let incremental = db.backup("/backups/tue", base = "/backups/mon")?
```

An incremental backup refers to the tables its base already holds instead of copying them; `copiedBytes` says how much it copied. `verifyBackup(dir)` reads every file back and checks it, including the tables it refers to.

## Point-in-time recovery

Open the database with `Options(archive = "/archive")` and finished log segments are copied there. `db.rotateLog()` closes the current segment early, so the archive is never far behind.

```kotlin dovy
restoreBackup("/backups/tue", into = "/restored", target = RecoveryTarget.Time(nanos), archive = "/archive")?
let restored = Database.open("/restored")?
```

Targets: `Latest` (every commit the backup and archive hold), `Commit(ts)` (up to that commit, included) and `Time(nanos)` (commits made at or before that wall-clock time). A target older than the backup is refused with a message saying to restore an older backup.

## Restoring one object

`restoreObject(backup, db, "orders", scratch = "/tmp/r", rename = "orders_before")` brings back one table, collection, graph or other object as it was at a target, into the running database, beside the current data. A table's indexes come back with it. The copy is one transaction; the name must be free (`42P07` otherwise).

## Scheduled backups and retention

```kotlin dovy
let schedule = BackupSchedule.start(db, "/backups", interval = 1h, keep = 24, alert = { e -> log.error(e.message) })
```

The schedule takes a backup every interval, removes the oldest beyond `keep`, and hands a failed backup to `alert`. `runOnce()` takes one now; `close()` stops it.

## Off-site storage

A backup can be uploaded to any store implementing `BackupStore` (list, put, get, delete). Two come with the database: `DirectoryStore(root)` for a mounted disk, and `S3BackupStore(bucket, prefix)` in `dovydb_s3` for Amazon S3 and compatible services (requests are signed with Signature Version 4 by the standard library's `objectstore` module).

```kotlin dovy
let store = S3BackupStore(S3(endpoint, "backups", "eu-west-3", Credentials(accessKey, secretKey)), prefix = "prod/")
let info = uploadBackup("/backups/tue", store, "tue")?
downloadBackup(store, "tue", into = "/restore/tue")?
```

Tables are stored once under their id and checksum, so uploading a series of backups sends each table once (`tablesShared` counts those skipped). `storedBackups` lists the backups in a store and `removeStoredBackup` removes one, keeping tables other backups still use.

## Backups of a cluster

`db.backup()` on any node of a cluster gives a `ClusterBackup`: every row of every range as of one point, the same point for all of them. `writeClusterBackup(b, path)` writes it to a checksummed file (through a staging file renamed into place), `readClusterBackup(path)` reads it back and refuses a damaged file with SQLSTATE XX001, and `db.restore(b)` makes the cluster's rows those of the backup, deleting keys the backup lacks.

```kotlin dovy
let b = db.backup()?                        // one consistent point, from any node
writeClusterBackup(b, "/backups/orders-1")?
// ...
db.restore(readClusterBackup("/backups/orders-1")?)?
```

The point is consistent although no clock is shared. The backup first places a fence on every range, a span intent over all its keys, so any transaction that tries to write a range after its fence is refused with 40001 and runs again later. Once every range holds its fence, the set of committed transactions the backup can see stops growing. The backup then reads each range from its leader. It settles the transactions that prepared before the fences from their anchors' outcomes, waiting for any still deciding, and then lets the fences go. A transaction is in the backup whole, or not at all. Writers wait only while the ranges are read.

Incremental cluster backups store only what changed since a base: `db.backupSince(base)` takes a backup as above and keeps the keys written since `base` (in key order, with their values) and the keys deleted since, as a `ClusterIncrement`. `writeClusterIncrement` and `readClusterIncrement` keep it in a checksummed file like a full backup, and `base.plus(inc)` gives the later backup again, refusing an increment taken over another base with SQLSTATE 22023. A chain of increments over one full backup restores any of their points:

```dovy
let base = readClusterBackup("/backups/orders-full")?
writeClusterIncrement(db.backupSince(base)?, "/backups/orders-inc-1")?
db.restore(base.plus(readClusterIncrement("/backups/orders-inc-1")?)?)?
```

An increment still reads every range at its point, since the ranges keep no record of the keys deleted since a time; only what it stores and sends is smaller. For now a cluster backup is held in memory and written as one file, and a restore runs in transactions of `batch` keys while no one else writes. Point-in-time recovery of a cluster: start each node with `archive = dir` and it keeps, in the same local transaction that applies it, a record of every transaction its ranges commit (the transaction, the wall-clock time of its decision, the version it wrote at, its writes on that range), and moves the records into a checksummed file in `dir` every `archiveEvery` (or at once with `db.archiveNow()`). Every replica archives what it applies, so a record is usually in several archives, and `readClusterArchive(dirs)` keeps one copy of each. `base.rolledForward(records, t)` is the cluster as of wall-clock time `t`: the backup with the transactions decided after it and at or before `t`, the newest version of each key standing. Every range of a transaction across ranges records the same decision time, so `t` never splits one.

```dovy
let records = readClusterArchive(["/archive/node-1", "/archive/node-2", "/archive/node-3"])?
db.restore(readClusterBackup("/backups/orders-full")?.rolledForward(records, at))?
```

Recovery is as exact as the nodes' clocks agree: transactions decided within the clocks' skew of `t` may fall on either side.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-DB's documentation.
