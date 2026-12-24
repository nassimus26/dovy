#!/bin/bash
# Dovy-DB, Dovy-Cache, PostgreSQL and Redis on a job queue, a cache with a
# time to live and a hot counter (src/main.dovy). Every server and the
# client run in containers of one Linux machine, on 4 CPUs of its own each,
# one server at a time, each with its default settings except where a target's name says
# otherwise. BIN holds the Linux programs: dovy-db, dovy-cache, jobs_bench.
#
#     BIN=dir OUT=results.jsonl [RUNS=3] [SECS=5] [MILLION=1000000] [SUITES="queue latency"] ./run.sh [target...]
#
# N names its network and server container: another name for a second copy
# on the same machine. MILLIONS are the targets of the million jobs.
set -e -o pipefail
BIN=${BIN:?}; OUT=${OUT:?}; RUNS=${RUNS:-3}; SECS=${SECS:-5}; MILLION=${MILLION:-1000000}
PG=${PG:-postgres:17}; REDIS=${REDIS:-redis:8}; BASE=${BASE:-debian:bookworm-slim}
N=${N:-jobsbench}; MILLIONS=${MILLIONS:-postgres dovydb}
docker network inspect $N >/dev/null 2>&1 || docker network create $N >/dev/null
stop() { docker rm -f -v $N-server >/dev/null 2>&1 || true; }
trap stop EXIT
client() { docker run --rm --network $N --cpuset-cpus ${CLIENT_CPUS:-4-7} -v "$BIN":/bin/bench:ro "$BASE" timeout ${LIMIT:-900} /bin/bench/jobs_bench "$@"; }
server() { # target
  stop
  R="docker run -d --name $N-server --network $N --cpuset-cpus ${SERVER_CPUS:-0-3} -v /data"
  case $1 in
    postgres) $R -e POSTGRES_HOST_AUTH_METHOD=trust "$PG" -c max_connections=200 ;;
    dovydb) $R -v "$BIN":/bin/bench:ro "$BASE" /bin/bench/dovy-db --listen 0.0.0.0:5432 --data /data/db --trust ;;
    redis) $R "$REDIS" redis-server --protected-mode no --port 5432 ;;
    redis-synced) $R "$REDIS" redis-server --protected-mode no --port 5432 --appendonly yes --appendfsync always ;;
    dovycache) $R -v "$BIN":/bin/bench:ro "$BASE" /bin/bench/dovy-cache --bind 0.0.0.0 --port 5432 ;;
  esac >/dev/null
  sleep 5
}
size() { # target: kilobytes of its files
  case $1 in
    postgres) docker exec $N-server sh -c 'du -sk $PGDATA/base | cut -f1' ;;
    *) docker exec $N-server sh -c 'du -sk /data | cut -f1' ;;
  esac
}
table() { # target: kilobytes of the jobs' table with its index, or of the queue's files
  case $1 in
    postgres) docker exec $N-server psql -U postgres -Atc "select pg_total_relation_size('jobs') / 1024" ;;
    *) size "$1" ;;
  esac
}
kind() { case $1 in redis*|dovycache) echo redis ;; *) echo "$1" ;; esac; }
note() { sed "s/^{/{\"target\": \"$1\", \"suite\": \"$2\", \"run\": $3, /" >> "$OUT"; }
suite() { # target suite run
  if [ "$1" = embedded ]; then
    docker run --rm --cpuset-cpus ${SERVER_CPUS:-0-3} -v /data -v "$BIN":/bin/bench:ro "$BASE" sh -c "mkdir -p /data/db && timeout ${LIMIT:-900} /bin/bench/jobs_bench $2 embedded /data/db 0 $SECS" | note "$1" "$2" "$3"
  else
    server "$1"
    client "$2" "$(kind "$1")" $N-server 5432 "$SECS" | note "$1" "$2" "$3"
  fi
}
for ((run = 1; run <= RUNS; run++)); do
  for t in ${@:-postgres dovydb embedded redis redis-synced dovycache}; do
    for s in ${SUITES:-queue latency cache counter}; do suite "$t" $s "$run"; done
    [ -n "$SUITES" ] || case $t in dovydb|embedded) suite "$t" counter-window "$run" ;; esac
  done
done
# A million jobs, once, then once more with a transaction left open.
[ "$MILLION" = 0 ] || for t in $MILLIONS; do
  for s in million held; do
    server $t
    client $s $t $N-server 5432 "$MILLION" | note $t $s 1
    echo "{\"name\": \"size at the end\", \"value\": $(table $t), \"unit\": \"KiB\"}" | note $t $s 1
    sleep 90
    echo "{\"name\": \"size 90 s later\", \"value\": $(table $t), \"unit\": \"KiB\"}" | note $t $s 1
  done
done
