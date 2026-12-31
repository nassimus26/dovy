# race.sh LABEL ROUNDS CMD...: three builds of one project at once; the project is removed target first
L=$1; N=$2; shift 2; W=/tmp/race.$L; mkdir -p $W; cp -r /home/user/w57/tools/monitor/src /home/user/w57/tools/monitor/dovy.toml $W/; cd $W; f=0
for i in $(seq 1 $N); do rm -rf target
for j in 1 2 3; do (sleep 0.0$((j*3)); timeout 100 "$@" build . $EXTRA -o $W/o$j >$W/$j.log 2>&1 || echo "$L fail $i $j: $(grep -o 'undefined.*\|error.*' $W/$j.log | head -2 | cut -c1-100 | tr '\n' ' ')") & done; wait; done; echo $L end
