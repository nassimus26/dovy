# Dovy-Cache against Redis, 2026-12-16

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz), client on the same machine. Redis 8.12.2 (the latest release), its `redis-benchmark`; `dovy-cache` built by dovy 0.1.1 in release mode. 50 clients, 200,000 requests. Cluster: three Redis masters without replicas against three `dovy-cache` nodes with three Raft replicas per group. Scripts and raw output: `bench/cache/`. Chart: https://dovy.cc/ecosystem.html#cache (drawn by `bench/cache/chart.py` from the `.json` beside this file).

Dovy loses every case: on one node 69-91% of Redis one command at a time and 30-47% with 16 commands pipelined; on three nodes reads at 44-50%, writes at 8-9% one at a time and 12-14% pipelined, which Dovy commits to a majority of three replicas before answering while the Redis masters had no replicas. Medians of 3 runs, one node and cluster alike.
