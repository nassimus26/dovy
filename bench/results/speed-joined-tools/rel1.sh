. /opt/bench-env.sh; export MSBUILDDISABLENODEREUSE=1 UseSharedCompilation=false; unset JAVA_TOOL_OPTIONS
cd /opt/w/rel; D="--no-builds --dovy /opt/c/dovy-e43669a --commit e43669aaa"
echo "$(uptime -s) $(date -u +%T) start" > /opt/m/r/rel1.uptime
python3 bench/compare.py --runs 9 $D --languages Dovy,C,Rust --dovy-before /opt/c/dovy-c8be7af --before-name "Dovy 0.5.6" --json /opt/m/r/rel-a9.json --out /opt/m/r/rel-a9.md > /dev/null 2> /opt/m/r/rel-a9.err
python3 bench/compare.py --runs 31 --only mapreduce $D --languages Dovy,C,Rust --dovy-before /opt/c/dovy-c8be7af --before-name "Dovy 0.5.6" --json /opt/m/r/rel-a31.json --out /opt/m/r/rel-a31.md > /dev/null 2> /opt/m/r/rel-a31.err
echo "$(uptime -s) $(date -u +%T) A done" >> /opt/m/r/rel1.uptime
python3 bench/compare.py --runs 9 $D --languages Dovy,C --dovy-before /opt/c/dovy-9c25cef --before-name "Dovy main 9c25cef" --json /opt/m/r/rel-b9.json --out /opt/m/r/rel-b9.md > /dev/null 2> /opt/m/r/rel-b9.err
python3 bench/compare.py --runs 31 --only mapreduce $D --languages Dovy,C --dovy-before /opt/c/dovy-9c25cef --before-name "Dovy main 9c25cef" --json /opt/m/r/rel-b31.json --out /opt/m/r/rel-b31.md > /dev/null 2> /opt/m/r/rel-b31.err
echo "$(uptime -s) $(date -u +%T) B done" >> /opt/m/r/rel1.uptime
