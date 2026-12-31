#!/bin/bash
# miss.sh LIST: data reads+writes and first-level/last-level cache misses, Dovy against C (cachegrind's model)
while read n d s; do
  [ -x outs/$n/dovy-base ] || continue
  a=$(valgrind --tool=cachegrind --cache-sim=yes --cachegrind-out-file=/dev/null outs/$n/dovy-base </dev/null 2>&1 >/dev/null | awk '/D1 +misses:/{d=$4} /LLd +misses:/{l=$4} / I +refs:/{i=$4} END{gsub(",","",d);gsub(",","",l);gsub(",","",i);print i,d,l}')
  c=$(valgrind --tool=cachegrind --cache-sim=yes --cachegrind-out-file=/dev/null outs/$n/c $s </dev/null 2>&1 >/dev/null | awk '/D1 +misses:/{d=$4} /LLd +misses:/{l=$4} / I +refs:/{i=$4} END{gsub(",","",d);gsub(",","",l);gsub(",","",i);print i,d,l}')
  echo "$n $a $c" | awk '{printf "%-14s instr %6.0fM / %6.0fM   D1 miss %8.0fk / %8.0fk (x%.1f)   LL miss %7.0fk / %7.0fk (x%.1f)\n",$1,$2/1e6,$5/1e6,$3/1e3,$6/1e3,($6>0?$3/$6:0),$4/1e3,$7/1e3,($7>0?$4/$7:0)}'
done < $1
