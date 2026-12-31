#!/bin/bash
# srv2.sh pg|dovy|none BIN : a fresh server on port 5432, cores 0 and 1
[ -f /tmp/w/srv2.pid ] && kill -9 $(cat /tmp/w/srv2.pid) 2>/dev/null; rm -f /tmp/w/srv2.pid; docker rm -fv pgx >/dev/null 2>&1; sleep 1; rm -rf /var/tmp/one
case $1 in
pg) docker run -d --name pgx --network host --cpuset-cpus 0-1 -e POSTGRES_HOST_AUTH_METHOD=trust postgres:17 -c shared_buffers=512MB -c max_wal_size=4GB -c wal_buffers=16MB -c random_page_cost=1.1 >/dev/null; sleep 6;;
dovy) DOVY_THREADS=${DOVY_THREADS:-2} setsid nohup taskset -c 0-1 $2 --listen 127.0.0.1:5432 --data /var/tmp/one --trust > /tmp/w/srv2.log 2>&1 < /dev/null & echo $! > /tmp/w/srv2.pid; sleep 2;;
esac
