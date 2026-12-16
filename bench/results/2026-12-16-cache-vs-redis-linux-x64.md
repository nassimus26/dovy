# Dovy-Cache against Redis, 2026-12-16

Machine: x86_64 Linux, 4 cores, shared cloud machine (Intel(R) Xeon(R) Processor @ 2.10GHz), client on the same machine. Redis 8.12.2 (the latest release), its `redis-benchmark`; `dovy-cache` built by dovy 0.1.1 in release mode. 50 clients, 200,000 requests. One node: median of 3 runs. Cluster: three Redis masters without replicas against three `dovy-cache` nodes with three Raft replicas per group. Scripts and raw output: `bench/cache/`. Chart: https://dovy.cc/ecosystem.html#cache (drawn by `bench/cache/chart.py` from the `.json` beside this file).

Dovy loses every case: 73-82% of Redis one command at a time on one node (MSET 56%), 20-44% with 16 commands pipelined, and in the cluster 40% for reads and 8% for writes (median of 3 runs), which Dovy commits to a majority of three replicas before answering.
