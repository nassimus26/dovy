#!/bin/bash
# fzz.sh BIN SEED ROUNDS STATEMENTS: all fuzzers against PostgreSQL on 5433, one after another; then race_in and race_all (20 s)
cd /tmp/w/checks; D=/tmp/dbf/$1-d; rm -rf $D; mkdir -p $D
/tmp/w/bin/$1 --listen 127.0.0.1:5440 --data $D --trust > /tmp/dbf/$1.log 2>&1 & P=$!
sleep 1; [ -d /proc/$P ] || { tail -5 /tmp/dbf/$1.log; exit 1; }
docker exec pgfz psql -U postgres -qc "drop schema public cascade" -c "create schema public" >/dev/null 2>&1
for f in ${F:-pgfuzz kindfuzz txfuzz infuzz spanfuzz keyfuzz formfuzz}; do echo "$f $(timeout 200 python3 $f.py 5440 5433 $2 $3 $4 2>&1 | grep -v "^  \|^ {" | tail -${N:-2} | cut -c1-900 | tr '\n' ' ')"; done
for f in ${RA:-race_in race_all}; do echo "$f $(timeout 200 python3 $f.py 5440 $2 ${T:-20} 2>&1 | tail -3 | cut -c1-300 | tr '\n' ' ')"; done
kill $P; rm -rf $D
