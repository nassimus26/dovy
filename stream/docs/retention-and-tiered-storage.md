# Retention and tiered storage

A log grows forever unless something removes old records. Dovy-Stream removes them by age or size, or keeps only the latest record per key, and moves old segments to object storage so that keeping data long costs little.

> **Status.** Retention by time and size works on one node, and `DeleteRecords` moves a partition's start. Log compaction and tiered storage are planned. The settings follow Kafka's topic configuration, so the same names apply.

## Retention by time and size

| Setting | Effect |
|---|---|
| `retention.ms` | Segments whose newest record is older than this are deleted (7 days by default; `-1` keeps them forever) |
| `retention.bytes` | Old segments are deleted while a partition is larger than this |
| `segment.ms`, `segment.bytes` | When the active segment is closed and a new one started; only closed segments are deleted or moved |

Today the broker keeps each batch as one key of Dovy-DB and deletes whole batches, the oldest first, when it checks retention (every 30 seconds by default); `segment.ms` and `segment.bytes` are accepted and kept but not used, since there are no segment files to close. Deletion costs nothing per record.

## Log compaction

With `cleanup.policy=compact`, a partition keeps at least the latest record of each key, and a record with a null value (a tombstone) deletes its key after `delete.retention.ms`. Compaction suits changelogs and state: a consumer that reads a compacted topic from the start gets the latest value of every key. `compact,delete` combines both policies.

## Tiered storage

Closed segments are copied to object storage (S3 and the stores that speak its protocol, through the standard library's `objectstore`), and deleted from local disk once copied and older than `local.retention.ms`. The partition's log still reaches back to `retention.ms`:

- A consumer reading recent records reads from local disk, as before.
- A consumer reading old records is served from object storage, with segments fetched in ranges and cached, without the producer path noticing.
- A new replica, after a node joins, catches up from object storage instead of copying the whole log from its leader, so rebalancing moves far less data.

Tiered segments carry checksums, are written once and never modified, and are removed when retention passes. The settings follow Kafka's tiered storage (KIP-405): `remote.storage.enable`, `local.retention.ms`, `local.retention.bytes`.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
