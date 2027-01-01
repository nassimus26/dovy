#!/bin/bash
# Step 7: if speed-joined moved, build it, find the programs whose code changed, measure those.
. /opt/bench-env.sh
cd /home/user/dovy && git fetch -q origin speed-joined || { echo "fetch failed"; exit 1; }
T=$(git rev-parse --short=7 FETCH_HEAD); L=$(cat /opt/m/last_tip)
echo "tip $T last $L $(date -u +%T) up since $(uptime -s)"
[ "$T" = "$L" ] && { echo UNCHANGED; exit 0; }
git log --first-parent --oneline $L..$T | cut -c1-150
echo "bench files changed: $(git diff --name-only $L $T -- bench | tr '\n' ' ')"
echo "compiler/library files changed: $(git diff --name-only $L $T -- crates std compiler/src | wc -l)"
bash /opt/m/build_at.sh $T || exit 1
W=/opt/w/new/target/bench-compare
cd /opt/w/new && for n in $(ls $W); do [ -f $W/$n/main.dovy ] || continue; /opt/c/dovy-$T build --release --cpu x86-64-v3 $W/$n/main.dovy -o $W/$n/dovy_tip_$T >/dev/null 2>$W/$n/tip.err || echo "BUILD FAILS $n: $(head -c 300 $W/$n/tip.err)"; done
mkdir -p /opt/m/tip/$T
python3 /opt/m/bin/codediff.py $W /opt/m/tip/$T/code.json dovy_main dovy_tip_$T > /opt/m/tip/$T/code.log
CH=$(awk '$2=="True" || $12!=0 {print $1}' /opt/m/tip/$T/code.log | tr '\n' ',' | sed 's/,$//')
echo "changed: $CH"
[ -z "$CH" ] && { echo $T > /opt/m/last_tip; echo NO-CODE-CHANGE; exit 0; }
# rounds as before: mapreduce 31, the programs already at 41 rounds or more 41, the others 9
python3 - "$CH" > /opt/m/tip/$T/lists <<'P'
import json,sys
ch=sys.argv[1].split(",")
runs={p["name"]:p["runs"] for p in json.load(open("/home/user/dovy/bench/results/2026-12-31-speed-joined-linux-x64.json"))["programs"]}
nine=[n for n in ch if n!="mapreduce" and runs.get(n,9)<41]; f=[n for n in ch if n!="mapreduce" and runs.get(n,9)>=41]
print(",".join(nine)); print("mapreduce" if "mapreduce" in ch else ""); print(",".join(f))
P
N=$(sed -n 1p /opt/m/tip/$T/lists); M=$(sed -n 2p /opt/m/tip/$T/lists); F=$(sed -n 3p /opt/m/tip/$T/lists)
bash /opt/m/tip.sh $T "$N" "$M" "$F"
for k in 9 31 41; do [ -f /opt/m/r/tip-$T-$k.json ] && echo /opt/m/r/tip-$T-$k.json >> /opt/m/r/files.list; done
# over 3% slower at nine rounds: again with 41
if [ -f /opt/m/r/tip-$T-9.json ]; then
  S=$(python3 - /opt/m/r/tip-$T-9.json <<'P'
import json,sys
d=json.load(open(sys.argv[1])); o=[]
for b in d["benchmarks"]:
    s={r["language"]:r["seconds"] for r in b["results"]}
    if s.get("Dovy") and s.get("Dovy 0.5.7") and s["Dovy"]/s["Dovy 0.5.7"]>1.03: o.append(b["name"])
print(",".join(o))
P
)
  if [ -n "$S" ]; then echo "again with 41: $S"; cd /opt/w/new; python3 bench/compare.py --runs 41 --only "$S" --no-builds --languages Dovy,C --dovy /opt/c/dovy-$T --commit $T --dovy-before /opt/c/dovy-057 --before-name "Dovy 0.5.7" --json /opt/m/r/tip-$T-41b.json --out /opt/m/r/tip-$T-41b.md > /dev/null 2> /opt/m/r/tip-$T-41b.err; echo /opt/m/r/tip-$T-41b.json >> /opt/m/r/files.list; fi
fi
cp /opt/m/r/ir.json /opt/m/r/ir-before-$T.json
python3 /opt/m/bin/ir.py $W /opt/m/r/ir.json --jobs 1 --cols main --only "$CH" > /opt/m/tip/$T/ir.log 2>&1
python3 - $T "$CH" <<'P'
import json,sys
T,ch=sys.argv[1],sys.argv[2].split(",")
a={r["name"]:r for r in json.load(open(f"/opt/m/r/ir-before-{T}.json"))}; b={r["name"]:r for r in json.load(open("/opt/m/r/ir.json"))}
for n in ch:
    x,y=a.get(n,{}).get("ir_main"),b.get(n,{}).get("ir_main")
    print("instructions",n,x,"->",y,f"{100*(y/x-1):+.2f}%" if isinstance(x,int) and isinstance(y,int) else "")
P
python3 /opt/m/bin/codediff.py $W /opt/m/r/code.json > /dev/null
cd /home/user/dovy && python3 /opt/m/bin/report.py bench/results/2026-12-31-speed-joined-linux-x64.json /opt/m/r/t.md $(cat /opt/m/r/files.list) > /opt/m/tip/$T/report.log
for f in /opt/m/r/tip-$T-*.json; do python3 /opt/m/bin/paired.py $f; done
tail -4 /opt/m/tip/$T/report.log
echo $T > /opt/m/last_tip
echo "MEASURED $T $(date -u +%T) up since $(uptime -s)"
