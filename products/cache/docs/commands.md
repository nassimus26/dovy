# Commands

The Redis commands Dovy-Cache answers, by group. The goal is that Redis clients' own test suites pass against it; a command not listed here is answered with an error that names it, never silently ignored.

> **Works today**: 209 commands, listed by `COMMAND`, with Redis's arity, flags and key positions, on one node and in a cluster, with the cluster commands below.

## Protocol

RESP2 and RESP3 on the same port. `HELLO 3` switches a connection to RESP3, with maps, sets, doubles, push messages and client-side caching (`CLIENT TRACKING`). TLS and `AUTH` with users and ACLs (`ACL SETUSER`, `ACL WHOAMI`) are supported.

## By group

| Group | Commands |
|---|---|
| Keys | `DEL`, `UNLINK`, `EXISTS`, `TYPE`, `RENAME`, `RENAMENX`, `COPY`, `SCAN`, `KEYS`, `RANDOMKEY`, `TOUCH`, `OBJECT`, `DUMP`, `RESTORE` |
| Expiry | `EXPIRE`, `PEXPIRE`, `EXPIREAT`, `PEXPIREAT`, `TTL`, `PTTL`, `EXPIRETIME`, `PERSIST` |
| Strings | `GET`, `SET`, `GETSET`, `GETDEL`, `GETEX`, `SETNX`, `SETEX`, `MGET`, `MSET`, `MSETNX`, `APPEND`, `STRLEN`, `GETRANGE`, `SETRANGE`, `INCR`, `INCRBY`, `INCRBYFLOAT`, `DECR`, `DECRBY` |
| Bits | `SETBIT`, `GETBIT`, `BITCOUNT`, `BITPOS`, `BITOP`, `BITFIELD` |
| Hashes | `HSET`, `HSETNX`, `HGET`, `HMGET`, `HGETALL`, `HDEL`, `HEXISTS`, `HLEN`, `HKEYS`, `HVALS`, `HINCRBY`, `HINCRBYFLOAT`, `HSCAN`, `HRANDFIELD` |
| Lists | `LPUSH`, `RPUSH`, `LPUSHX`, `RPUSHX`, `LPOP`, `RPOP`, `LLEN`, `LRANGE`, `LINDEX`, `LSET`, `LINSERT`, `LREM`, `LTRIM`, `LPOS`, `LMOVE`, `LMPOP`, `BLPOP`, `BRPOP`, `BLMOVE`, `BLMPOP` |
| Sets | `SADD`, `SREM`, `SMEMBERS`, `SISMEMBER`, `SMISMEMBER`, `SCARD`, `SPOP`, `SRANDMEMBER`, `SMOVE`, `SINTER`, `SINTERCARD`, `SUNION`, `SDIFF` and their `STORE` forms, `SSCAN` |
| Sorted sets | `ZADD`, `ZREM`, `ZCARD`, `ZCOUNT`, `ZSCORE`, `ZMSCORE`, `ZINCRBY`, `ZRANK`, `ZREVRANK`, `ZRANGE`, `ZRANGESTORE`, `ZRANGEBYSCORE`, `ZRANGEBYLEX`, `ZPOPMIN`, `ZPOPMAX`, `BZPOPMIN`, `BZPOPMAX`, `ZMPOP`, `ZUNION`, `ZINTER`, `ZDIFF` and their `STORE` forms, `ZSCAN` |
| Streams | `XADD`, `XLEN`, `XRANGE`, `XREVRANGE`, `XREAD`, `XDEL`, `XTRIM`, `XGROUP`, `XREADGROUP`, `XACK`, `XPENDING`, `XCLAIM`, `XAUTOCLAIM`, `XINFO` |
| HyperLogLog | `PFADD`, `PFCOUNT`, `PFMERGE` |
| Geo | `GEOADD`, `GEODIST`, `GEOPOS`, `GEOSEARCH`, `GEOSEARCHSTORE` |
| Pub/sub | `SUBSCRIBE`, `UNSUBSCRIBE`, `PSUBSCRIBE`, `PUNSUBSCRIBE`, `PUBLISH`, `SSUBSCRIBE`, `SPUBLISH`, `PUBSUB` |
| Transactions | `MULTI`, `EXEC`, `DISCARD`, `WATCH`, `UNWATCH` |
| Scripts | `FUNCTION LOAD`, `FUNCTION LIST`, `FUNCTION DELETE`, `FCALL`, `FCALL_RO` (Dovy functions; see [Transactions and scripts](transactions-and-scripts.md)) |
| Connection | `HELLO`, `AUTH`, `PING`, `ECHO`, `SELECT` (database 0 only in a cluster), `CLIENT`, `RESET`, `QUIT` |
| Cluster | `CLUSTER SLOTS`, `CLUSTER SHARDS`, `CLUSTER NODES`, `CLUSTER KEYSLOT`, `CLUSTER INFO`, `CLUSTER MYID`, `CLUSTER COUNTKEYSINSLOT`, `CLUSTER GETKEYSINSLOT`, `ASKING`, `READONLY`, `READWRITE`; Dovy-Cache's own `CLUSTER MOVESLOTS`, `CLUSTER MOVESLOTSRANGE`, `CLUSTER REBALANCE` and `CLUSTER GROUPS` ([Clusters](clusters.md)) |
| Server | `INFO`, `DBSIZE`, `FLUSHDB`, `FLUSHALL`, `CONFIG GET`, `CONFIG SET`, `TIME`, `MEMORY USAGE`, `SLOWLOG`, `LATENCY` |

## What differs from Redis

| Difference | Why |
|---|---|
| `EVAL` and `EVALSHA` with Lua are refused | Scripts are Dovy functions, loaded with `FUNCTION LOAD` |
| `SAVE`, `BGSAVE` and `BGREWRITEAOF` map to the persistence of [Persistence](persistence.md) | Durability uses Dovy-DB's log, not RDB files and an append-only file |
| `REPLICAOF` and Sentinel commands are not offered | Replication and failover are Raft's, inside the cluster ([Clusters](clusters.md)) |
| `MODULE` is not offered | Extensions are Dovy packages compiled into the server |

---

This document is licensed under [CC BY-NC-ND 4.0](../../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
