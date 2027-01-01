#!/bin/sh
# Dovy-Cache against Redis with redis-benchmark (from the Redis release
# being compared). One node: Redis on 6390, dovy-cache on 6391, both
# started with default settings and no persistence. Cluster: three Redis
# masters (no replicas) on 7311-7313, three dovy-cache nodes with three
# replicas per group on 7301-7303 (see products/cache/docs/clusters.md).
# Results go to res-PORT-PPIPE-RUN.csv and cl-PORT-PPIPE-RUN.csv; chart.py
# turns them into the summary and the chart.
set -e
B=${REDIS_BENCHMARK:-redis-benchmark}
T=set,get,incr,lpush,rpop,sadd,hset,zadd,lrange_100,mset
for run in 1 2 3; do
  for P in 1 16; do
    for port in 6390 6391; do
      $B -p $port -c 50 -n 200000 -P $P -t $T --csv -q > res-$port-P$P-$run.csv
    done
  done
done
T=set,get,incr,lpush,rpop,sadd,hset,zadd
for P in 1 16; do
  for port in 7311 7301; do
    for run in 1 2 3; do $B --cluster -p $port -c 50 -n 200000 -P $P -t $T --csv -q > cl-$port-P$P-$run.csv; done
  done
done
