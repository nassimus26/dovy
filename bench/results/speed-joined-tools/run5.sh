. /opt/bench-env.sh; export MSBUILDDISABLENODEREUSE=1 UseSharedCompilation=false
cd /opt/w/new
uptime -s > /opt/m/r/run41.uptime; date -u >> /opt/m/r/run41.uptime
python3 bench/compare.py --runs 41 --only "$1" --no-builds --languages Dovy,C --dovy /opt/c/dovy-b2f1532 --commit b2f15321f --dovy-before /opt/c/dovy-057 --before-name "Dovy 0.5.7" --json /opt/m/r/$2.json --out /opt/m/r/$2.md > /dev/null 2> /opt/m/r/$2.err
uptime -s >> /opt/m/r/run41.uptime; date -u >> /opt/m/r/run41.uptime
