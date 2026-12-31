# usage: tip.sh SHA nine-list mr-list fortyone-list
. /opt/bench-env.sh; export MSBUILDDISABLENODEREUSE=1 UseSharedCompilation=false
cd /opt/w/new; T=$1
C="--no-builds --languages Dovy,C --dovy /opt/c/dovy-$T --commit $T --dovy-before /opt/c/dovy-057 --before-name"
echo "$(uptime -s) $(date -u +%T) start $T" >> /opt/m/r/tip.uptime
[ -n "$2" ] && python3 bench/compare.py --runs 9 --only "$2" $C "Dovy 0.5.7" --json /opt/m/r/tip-$T-9.json --out /opt/m/r/tip-$T-9.md > /dev/null 2> /opt/m/r/tip-$T-9.err
[ -n "$3" ] && python3 bench/compare.py --runs 31 --only "$3" $C "Dovy 0.5.7" --json /opt/m/r/tip-$T-31.json --out /opt/m/r/tip-$T-31.md > /dev/null 2> /opt/m/r/tip-$T-31.err
[ -n "$4" ] && python3 bench/compare.py --runs 41 --only "$4" $C "Dovy 0.5.7" --json /opt/m/r/tip-$T-41.json --out /opt/m/r/tip-$T-41.md > /dev/null 2> /opt/m/r/tip-$T-41.err
echo "$(uptime -s) $(date -u +%T) end $T" >> /opt/m/r/tip.uptime
