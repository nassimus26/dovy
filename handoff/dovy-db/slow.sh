# slow.sh BIN THREADS US EVERY: reads by key while another client saves rows, on a disk whose every EVERYth sync takes US
export SLOW_US=$3 SLOW_EVERY=$4 LD_PRELOAD= ; d=/var/tmp/slow; rm -rf $d
LD_PRELOAD=/tmp/w/slow.so DOVY_THREADS=$2 taskset -c 0-1 bin/$1 --listen 127.0.0.1:5461 --data $d --trust > slow.log 2>&1 & P=$!; sleep 1.5
psql -h 127.0.0.1 -p 5461 -U postgres -qc "create table g (id bigserial primary key, who bigint, v text)" 2>/dev/null
psql -h 127.0.0.1 -p 5461 -U postgres -qc "insert into g (who,v) values $(seq -s, 1 2000 | sed 's/[0-9]*/(&,1)/g')" 2>&1 | head -2
taskset -c 2 pgbench -M prepared -n -h 127.0.0.1 -p 5461 -U postgres -c 1 -T 5 -f s-ins.sql postgres > slow.i 2>&1 &
sed 's/60000/2000/' s-key.sql > s-key2.sql; rm -f slow_l*; sleep .5
taskset -c 3 pgbench -M prepared -n -h 127.0.0.1 -p 5461 -U postgres -c 2 -T 4 -l --log-prefix=slow_l -f s-key2.sql postgres > slow.k 2>&1; wait %2
echo "$1 threads $2 sync $3 every $4: inserts $(awk '/^tps/{print int($3)}' slow.i)/s reads $(awk '/^tps/{print int($3)}' slow.k)/s read us: $(cat slow_l* | awk '{print $3}' | sort -n | awk '{a[NR]=$1} END{print "middle",a[int(NR/2)],"99%",a[int(NR*.99)],"99.9%",a[int(NR*.999)],"most",a[NR]}')"
kill -9 $P; rm -rf $d slow_l*
