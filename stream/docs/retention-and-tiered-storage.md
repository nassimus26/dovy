# Retention and tiered storage

A log grows forever unless something removes old records. Dovy-Stream removes them by age or size, or keeps only the latest record per key, and moves old segments to object storage so that keeping data long costs little.

> **Status.** Retention by time and size and log compaction work, on one node and in a cluster, and `DeleteRecords` moves a partition's start. Tiered storage is planned. The settings follow Kafka's topic configuration, so the same names apply.

## Retention by time and size

| Setting | Effect |
|---|---|
| `retention.ms` | Segments whose newest record is older than this are deleted (7 days by default; `-1` keeps them forever) |
| `retention.bytes` | Old segments are deleted while a partition is larger than this |
| `segment.ms`, `segment.bytes` | When the active segment is closed and a new one started; only closed segments are deleted or moved |

Today the broker keeps each batch as one key of Dovy-DB and deletes whole batches, the oldest first, when it checks retention (every 30 seconds by default); `segment.ms` and `segment.bytes` are accepted and kept but not used, since there are no segment files to close. Deletion costs nothing per record.

## Log compaction

With `cleanup.policy=compact`, a partition keeps at least the latest record of each key, and a record with a null value (a tombstone) deletes its key after `delete.retention.ms`. Compaction suits changelogs and state: a consumer that reads a compacted topic from the start gets the latest value of every key. `compact,delete` combines both policies; `compact` alone is never trimmed by time or size.

| Setting | Effect |
|---|---|
| `min.cleanable.dirty.ratio` | A partition is cleaned once what was written since its last cleaning is at least this share of what can be cleaned (0.5) |
| `min.compaction.lag.ms` | Batches younger than this are not cleaned (0) |
| `delete.retention.ms` | How long a tombstone stays once written, so slow consumers still see the delete (one day) |

How the cleaner works (`stream/broker/src/compact.dovy`), as often as retention is checked:

- It looks at the batches below the last stable offset (so no open transaction is cleaned), finds the newest offset of each key among them, and rewrites each batch with only the records that are still the newest of their key. A rewritten batch keeps its base offset, its last offset, its timestamps and its producer, so offsets never move: consumers see gaps, as with Kafka. A batch left empty is deleted.
- Batches of every codec Kafka's clients write are read: gzip and zstd by the standard library's `compress`, LZ4 frames and Snappy (raw, or in the xerial framing of Java clients) by the broker itself. Rewritten batches are stored uncompressed.
- Records of aborted transactions go; transaction markers stay.
- Each replica cleans its own copy, as each Kafka broker does: what it keeps depends only on the log and the clock, and offsets are the same everywhere.

Tested by `stream/broker/src/compact_test.dovy`: 250 records written in five rounds, one per codec (none, gzip, Snappy, LZ4, zstd), over ten keys, cleaned down to the ten of the last round at their original offsets, with new records read after them. *Planned:* compressing rewritten batches again with their codec, and a key required on every record of a compacted topic, as Kafka requires.

## Tiered storage

Closed segments are copied to object storage (S3 and the stores that speak its protocol, through the standard library's `objectstore`), and deleted from local disk once copied and older than `local.retention.ms`. The partition's log still reaches back to `retention.ms`:

- A consumer reading recent records reads from local disk, as before.
- A consumer reading old records is served from object storage, with segments fetched in ranges and cached, without the producer path noticing.
- A new replica, after a node joins, catches up from object storage instead of copying the whole log from its leader, so rebalancing moves far less data.

Tiered segments carry checksums, are written once and never modified, and are removed when retention passes. The settings follow Kafka's tiered storage (KIP-405): `remote.storage.enable`, `local.retention.ms`, `local.retention.bytes`.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Stream's documentation.
