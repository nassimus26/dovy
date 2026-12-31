. /opt/bench-env.sh; export MSBUILDDISABLENODEREUSE=1 UseSharedCompilation=false
cd /opt/w/new
uptime -s > /opt/m/r/run.uptime
C="--no-builds --languages Dovy,C --dovy /opt/c/dovy-b2f1532 --commit b2f15321f --dovy-before /opt/c/dovy-057 --before-name"
python3 bench/compare.py --runs 9 $C "Dovy 0.5.7" --json /opt/m/r/run9.json --out /opt/m/r/run9.md > /dev/null 2> /opt/m/r/run9.err
python3 bench/compare.py --runs 31 --only mapreduce $C "Dovy 0.5.7" --json /opt/m/r/mr31.json --out /opt/m/r/mr31.md > /dev/null 2> /opt/m/r/mr31.err
uptime -s >> /opt/m/r/run.uptime; date -u >> /opt/m/r/run.uptime
