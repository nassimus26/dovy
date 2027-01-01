. /opt/bench-env.sh; export MSBUILDDISABLENODEREUSE=1 UseSharedCompilation=false; unset JAVA_TOOL_OPTIONS
bash /opt/m/build_at.sh 09359a0e1 || exit 1
cd /opt/w/rel && git checkout -q -f --detach 09359a0e1 || exit 1
D="--dovy /opt/c/dovy-09359a0 --commit 09359a0e1"
echo "$(uptime -s) $(date -u +%T) quick" > /opt/m/r/pub.uptime
python3 bench/compare.py --quick --no-builds $D --dovy-before /opt/c/dovy-c8be7af --before-name "Dovy 0.5.6" --json /opt/m/r/pub-quick.json --out /opt/m/r/pub-quick.md > /dev/null 2> /opt/m/r/pub-quick.err
echo "$(uptime -s) $(date -u +%T) run" >> /opt/m/r/pub.uptime
python3 bench/compare.py --runs 9 --no-builds $D --dovy-before /opt/c/dovy-c8be7af --before-name "Dovy 0.5.6" --json /opt/m/r/pub-9.json --out /opt/m/r/pub-9.md > /dev/null 2> /opt/m/r/pub-9.err
echo "$(uptime -s) $(date -u +%T) mapreduce" >> /opt/m/r/pub.uptime
python3 bench/compare.py --runs 31 --only mapreduce --no-builds $D --dovy-before /opt/c/dovy-c8be7af --before-name "Dovy 0.5.6" --merge /opt/m/r/pub-9.json --json /opt/m/r/pub.json --out /opt/m/r/pub.md > /dev/null 2> /opt/m/r/pub-31.err
echo "$(uptime -s) $(date -u +%T) builds" >> /opt/m/r/pub.uptime
cp /opt/m/r/pub.json /opt/m/r/pub-nobuilds.json
python3 bench/compare.py --builds /opt/m/r/pub.json $D --json /opt/m/r/pub.json --out /opt/m/r/pub.md > /dev/null 2> /opt/m/r/pub-builds.err
echo "$(uptime -s) $(date -u +%T) done" >> /opt/m/r/pub.uptime
