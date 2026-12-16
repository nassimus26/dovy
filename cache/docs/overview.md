# Overview

Dovy-Cache is an in-memory data store written in Dovy. It speaks Redis's protocol, so Redis clients and tools connect to it unchanged; it shards itself across a cluster and moves its slots online when a node joins or fails; and it can keep its data on Dovy-DB's write-ahead log when a cache must survive a restart.

> **Status.** One node passes most of Redis 7.4's own test suite, redis-py's suite passes 978 tests against a three-node cluster, Lua scripts, ACLs, client-side caching and TLS included, and the cluster moves slots online, fails over and grows by itself (step 5.2 of the [roadmap](../../spec/roadmap.md), about 95%). The cache inside one program, `cache.Cache` and `@Cached`, works and is tested. See [Status](status.md).

## Two forms, one cache

| Form | What it is | Status |
|---|---|---|
| **In a program** | `cache.Cache<K, V>`: a map safe from every fiber, with a size bound, a time to live, statistics and loads that run once per key; `@Cached` and `memoize` on top of it | Works today |
| **As a server** | A cluster of nodes that answer Redis's protocol, RESP2 and RESP3, with the Redis data types, pub/sub, transactions and scripts | Works, as one node or a cluster |

The two meet in services: `@Cached` keeps its entries in the program by default, and will take the server as its store when a service asks for a cache shared between its instances ([Caching in services](caching-in-services.md)).

## Why a cache written in Dovy

- **Drop-in.** Existing Redis clients, in any language, run their own test suites against it. Nothing in an application changes but the address.
- **The cluster runs itself.** Slots are owned by Raft groups on Dovy's cluster runtime. A node that joins takes its share, a node that is lost has its slots taken over, and clients follow `MOVED` redirects. There is no separate sentinel or manager to run.
- **Scripts, old and typed.** Redis's Lua scripts and function libraries run unchanged, and server-side scripts can also be Dovy functions, compiled and type-checked ([Transactions and scripts](transactions-and-scripts.md)).
- **Shared foundations.** Dovy-Cache reuses what Dovy-DB already proved: SWIM membership, Raft consensus (`cluster.consensus`), the write-ahead log, `cluster.rebalancing` and deterministic simulation of crashes and partitions.

## Competes with

Redis and Valkey. Every benchmark against Redis is run on the same machines and published with the cases Dovy loses.

---

This document is licensed under [CC BY-NC-SA 4.0](../../LICENSE-DOCS), like the rest of Dovy-Cache's documentation.
