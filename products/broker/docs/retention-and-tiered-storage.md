# Retention and tiered storage

A log grows forever unless something removes old records. Dovy-Broker removes them by age or size, or keeps only the latest record per key, and moves old segments to object storage so that keeping data long costs little.

> **Status.** Retention by time and size, log compaction and tiered storage work, on one node and in a cluster, and `DeleteRecords` moves a partition's start. The settings follow Kafka's topic configuration, so the same names apply.

## Retention by time and size

| Setting | Effect |
|---|---|
| `retention.ms` | Segments whose newest record is older than this are deleted (7 days by default; `-1` keeps them forever) |
| `retention.bytes` | Old segments are deleted while a partition is larger than this |
| `segment.ms`, `segment.bytes` | When a run of batches is closed as a segment for tiered storage (7 days, 1 GiB) |

The broker keeps each batch as one key of Dovy-DB and deletes whole batches, the oldest first, when it checks retention (every 30 seconds by default). Deletion costs nothing per record. On a topic with tiered storage, retention counts the segments in the store and the local batches together, and removes whole segments from the store.

## Log compaction

With `cleanup.policy=compact`, a partition keeps at least the latest record of each key, and a record with a null value (a tombstone) deletes its key after `delete.retention.ms`. Compaction suits changelogs and state: a consumer that reads a compacted topic from the start gets the latest value of every key. `compact,delete` combines both policies; `compact` alone is never trimmed by time or size.

| Setting | Effect |
|---|---|
| `min.cleanable.dirty.ratio` | A partition is cleaned once what was written since its last cleaning is at least this share of what can be cleaned (0.5) |
| `min.compaction.lag.ms` | Batches younger than this are not cleaned (0) |
| `delete.retention.ms` | How long a tombstone stays once written, so slow consumers still see the delete (one day) |

How the cleaner works (`products/broker/broker/src/compact.dovy`), as often as retention is checked:

- It looks at the batches below the last stable offset (so no open transaction is cleaned), finds the newest offset of each key among them, and rewrites each batch with only the records that are still the newest of their key. A rewritten batch keeps its base offset, its last offset, its timestamps and its producer, so offsets never move: consumers see gaps, as with Kafka. A batch left empty is deleted.
- Batches of every codec Kafka's clients write are read: gzip and zstd by the standard library's `compress`, LZ4 frames and Snappy (raw, or in the xerial framing of Java clients) by the broker itself. Rewritten batches are stored uncompressed.
- Records of aborted transactions go; transaction markers stay.
- Each replica cleans its own copy, as each Kafka broker does: what it keeps depends only on the log and the clock, and offsets are the same everywhere.

Tested by `products/broker/broker/src/compact_test.dovy`: 250 records written in five rounds, one per codec (none, gzip, Snappy, LZ4, zstd), over ten keys, cleaned down to the ten of the last round at their original offsets, with new records read after them. *Planned:* compressing rewritten batches again with their codec, and a key required on every record of a compacted topic, as Kafka requires.

## Tiered storage

A topic made with `remote.storage.enable=true` keeps its older records in object storage, and only the recent ones on the nodes' disks. The partition's log still reaches back to `retention.ms`, and nothing changes for clients:

- A consumer reading recent records reads from local disk, as before.
- A consumer reading old records is served from the store: the segment holding the offset is fetched whole, checked, and kept in a cache (64 MiB by default, `StreamOptions.tierCacheBytes`), so reading on through it costs one request.
- `ListOffsets` answers the earliest local offset (`-4`, `kafka-get-offsets.sh --time -4`) and the latest tiered one (`-5`), and a lookup by time finds the batch inside a segment.
- A new replica, after a node joins or replicas move, installs a snapshot of the partition (its segments, producers and the batches not tiered yet, carried or pulled from another replica, see [Clusters](clusters.md)) instead of the partition's whole log, and reads the tiered part from the store. In a test with 500,000 records over three partitions (52 MB), a fourth node took three replicas with 2 MB of local data.

| Setting | Effect |
|---|---|
| `remote.storage.enable` | Tiered storage for the topic; refused (`INVALID_CONFIG`) when the broker has no store, and for compacted topics, as in Kafka |
| `segment.bytes`, `segment.ms` | A run of batches is closed as a segment, and copied, once it reaches this size or its oldest batch this age; only batches below the last stable offset are copied, so no open transaction is |
| `local.retention.ms`, `local.retention.bytes` | How long, and up to what size, copied batches also stay on local disk (`-2`, the default, means the same as `retention.ms` and `retention.bytes`) |

The store is a directory (on a shared disk, `--tier-dir DIR`) or an S3 bucket and the stores that speak its protocol (`--tier-s3 s3://BUCKET/PREFIX`, through the standard library's `objectstore`, with the credentials and endpoint of the usual `AWS_*` variables). In a program, `StreamOptions(tier = TierStore.directory(...))` or `TierStore.s3(StoreAt(...), prefix)`.

How it works (`products/broker/broker/src/tier.dovy`, `snapshot.dovy`), as often as retention is checked:

- The partition's leader reads the next closed run of batches, writes it as one object, `TOPIC/PARTITION/BASE-LAST.seg` (the batches as stored, between a header and a CRC-32C), and records the segment through the partition's Raft group, so every replica knows it. An object is written once and never changed; a leader lost during an upload leaves an object that the next leader writes again, identical.
- Each replica then drops its own copies of the tiered batches that are past local retention.
- Right after a segment is recorded, each replica replaces the partition's Raft log by a snapshot, which holds only the batches not tiered yet: the Raft logs stop growing with the data (in the test above, from 53 MB to 1 MB per node).
- Retention moves the partition's start as before; the segments that fall below it are deleted from the store, and a deleted topic's segments go with it.

Tested by `products/broker/broker/src/tier_test.dovy` (a directory store: records read back from the store, also after a restart; retention emptying the store; a topic refused without a store; an S3 bucket served in-process, with signed requests) and `cluster_test.dovy` (segments recorded through Raft serving a new leader's readers; a new replica installing a snapshot and leaving the tiered batches in the store), and by three `dovy-broker` processes with Kafka 4.4's tools: 500,000 records tiered and read back, a node killed and a new one joining. *Planned:* fetching segments in ranges rather than whole, and reads of tiered data from followers.

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Broker's documentation.
