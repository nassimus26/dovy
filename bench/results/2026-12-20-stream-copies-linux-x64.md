# Dovy-Stream: fewer byte copies on the produce path, 2026-12-20

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel Xeon @ 2.30GHz); the brokers and Kafka's Java perf tools share the 4 cores. Two release builds of `products/broker/server` with the same runtime, before and after the change. `bench/stream/run.sh` (Kafka 4.4.0's perf tools, topics of 8 partitions, replication factor 1 on one node and 3 on three), three runs each; raw output in `bench/stream/raw/dovy-{1,3}-copies-{before,after}-*.txt`, summary in `2026-12-20-stream-copies-linux-x64.json`.

## What changed

After the scheduler change of 19 December, `memmove` was the top symbol of a three-node profile (15 to 18% of the brokers' processor time). Its callers are many and small. The ones changed:

- **Records framed in place.** A Raft log record (`src/std/cluster/consensus`) or a database log record (`products/db/core/src/wal.dovy`) was encoded into one buffer, then copied behind a group number, then copied again behind its length and checksum: three copies of every entry for the shared Raft log. Now the record is built once, after eight zero bytes. Its CRC-32C is taken over the whole buffer from the seed `0xDFB7EFED`, under which eight zero bytes leave the register as it starts, so the sum is that of the payload alone, and the header is written over the zeros. The file format is unchanged.
- **Reading at an offset.** The cluster's `FrameReader` and the broker's Kafka `Conn` joined each read to what was waiting and cut each frame off the front, copying everything left each time. That is quadratic in a large produce request read 64 KiB at a time. Both now keep one `ByteBuffer`, read from an offset, and compact it only once half of it is consumed.
- Buffers sized ahead in `encodeEntries`, `encodeCommit` and `encodeFrame`, where they grew by reallocation.

## Processor time per record

A profile of three nodes producing 100 B records with acks=all (perf at 499 Hz on all three nodes for 8 s):

| | before | after |
|---|---|---|
| Records/s during the profile | 376,719 | 422,342 |
| Samples per million records | 2,250 | 1,696 |
| `memmove` samples per million records | 402 | 277 |

So each record costs about a quarter less processor time, and its copies about 31% less.

## Throughput

Median of three runs by rate; worst latency of the three runs.

| Case | 3 nodes before | 3 nodes after | 1 node before | 1 node after |
|---|---|---|---|---|
| Produce 100 B, acks=all (records/s) | 303,030 | 357,462 | 582,920 | 649,351 |
| Produce 1 KiB, acks=all (records/s) | 34,667 | 38,241 | 78,284 | 77,304 |
| Produce 100 B, acks=1 (records/s) | 329,381 | 340,948 | 632,111 | 636,740 |
| Consume 100 B (records/s) | 1,434,720 | 1,318,392 | 971,345 | 1,190,476 |
| Worst latency, 1 KiB acks=all | 2.4 s | 2.0 s | 1.1 s | 1.0 s |

The rates on this shared machine spread by 20 to 40% from run to run, more than the change, so the profile above is the measure that holds. Produce went up in five of the six cases. The consumer path was not changed.

## Left

The largest copies left: writing bytes to a file or a socket goes through `__string(bytes.toList())`, which copies them into a `String` for the runtime. Removing that needs an entry that takes a `List<u8>`, in both compilers. Also left: `Bytes.slice` copying (decoding Raft messages and partition commands, `BinaryReader.bytes`), dovydb's `TableWriter` (`putEntry`, `seal`) and the broker's `placed`, which copies a batch to set its base offset.
