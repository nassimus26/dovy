# Data types

Dovy-Cache keeps the data types of Redis, with the same commands and the same semantics, so a client written for Redis gets the answers it expects.

> **Works on one node today**: every type below, with the encodings Redis reports (`OBJECT ENCODING`). The in-process `Cache<K, V>` of the standard library keeps typed Dovy values instead: see [API reference](api-reference.md).

| Type | What it holds | Typical commands |
|---|---|---|
| String | Bytes up to 512 MB: text, numbers, serialized values | `GET`, `SET` (with `EX`, `PX`, `NX`, `XX`, `KEEPTTL`, `GET`), `INCR`, `INCRBY`, `INCRBYFLOAT`, `APPEND`, `GETRANGE`, `SETRANGE`, `MGET`, `MSET` |
| Hash | Fields and values under one key | `HSET`, `HGET`, `HMGET`, `HGETALL`, `HDEL`, `HINCRBY`, `HEXISTS`, `HLEN`, `HSCAN` |
| List | An ordered sequence, pushed and popped at both ends | `LPUSH`, `RPUSH`, `LPOP`, `RPOP`, `LRANGE`, `LLEN`, `LMOVE`, `BLPOP`, `BRPOP`, `BLMOVE` |
| Set | Unordered unique members | `SADD`, `SREM`, `SMEMBERS`, `SISMEMBER`, `SCARD`, `SINTER`, `SUNION`, `SDIFF`, `SSCAN` |
| Sorted set | Unique members ordered by a score | `ZADD`, `ZREM`, `ZRANGE` (by rank, score or lexicographic, with `REV` and `LIMIT`), `ZRANK`, `ZSCORE`, `ZINCRBY`, `ZPOPMIN`, `BZPOPMIN` |
| Stream | An append-only log of entries with ids, read by consumer groups | `XADD`, `XRANGE`, `XREAD`, `XGROUP`, `XREADGROUP`, `XACK`, `XPENDING`, `XCLAIM`, `XTRIM` |

## Keys and their life

- Every key has at most one type; a command on a key of another type fails with `WRONGTYPE`, as in Redis.
- Any key can expire ([Expiry and eviction](expiry-and-eviction.md)).
- `SCAN`, `TYPE`, `EXISTS`, `DEL`, `UNLINK`, `RENAME`, `EXPIRE`, `TTL` and `PERSIST` work on keys of every type.

## Blocking commands

`BLPOP`, `BRPOP`, `BLMOVE`, `BZPOPMIN` and `XREAD BLOCK` park the client's fiber on the server, not a thread, so a node holds tens of thousands of waiting clients at the cost of their memory alone. In a cluster, a blocked client waits on the node that owns its key, and is redirected if the key's slot moves.

## Pub/sub

`SUBSCRIBE`, `PSUBSCRIBE`, `PUBLISH` and sharded pub/sub (`SSUBSCRIBE`, `SPUBLISH`) work as in Redis. Messages are not stored: a subscriber gets the messages published while it listens. For messages that must be kept, use a stream here, or [Dovy-Broker](../../broker/docs/overview.md).

## How values are stored

Each node keeps its keys in a hash table sharded by slot, with small hashes, lists, sets and sorted sets in compact encodings that convert to full ones as they grow, as Redis does. Memory is accounted per key, so eviction can keep a node under its budget ([Expiry and eviction](expiry-and-eviction.md)).

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
