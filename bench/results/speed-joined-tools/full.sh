. /opt/bench-env.sh
cd /home/user/dovy && git fetch -q origin speed-joined; T=$(git rev-parse --short=7 FETCH_HEAD); echo "tip $T up since $(uptime -s)"
bash /opt/m/build_at.sh $T || exit 1
W=/opt/w/new/target/bench-compare
cd /opt/w/new && for n in $(ls $W); do [ -f $W/$n/main.dovy ] || continue; /opt/c/dovy-$T build --release --cpu x86-64-v3 $W/$n/main.dovy -o $W/$n/dovy_tip_$T >/dev/null 2>$W/$n/tip.err || echo "BUILD FAILS $n"; done
mkdir -p /opt/m/tip/$T; python3 /opt/m/bin/codediff.py $W /opt/m/tip/$T/code.json dovy_main dovy_tip_$T > /opt/m/tip/$T/code.log
CH=$(awk '$2=="True" || $10!=0 {print $1}' /opt/m/tip/$T/code.log | tr '\n' ',' | sed 's/,$//'); echo "changed: $CH"
F=cd,havlak,deltablue,inventory,hashmap,knucleotide,nbody,sort,binary-trees,pipeline,dispatch,interpreter
N=$(ls $W | grep -v -x -E "$(echo $F | tr ',' '|')|mapreduce|peak.*" | tr '\n' ',' | sed 's/,$//')
bash /opt/m/tip.sh $T "$N" mapreduce "$F"
for k in 9 31 41; do echo /opt/m/r/tip-$T-$k.json >> /opt/m/r/files.list; done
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
echo "timed $(date -u +%T) up since $(uptime -s)"
cp /opt/m/r/ir.json /opt/m/r/ir-before-$T.json
[ -n "$CH" ] && python3 /opt/m/bin/ir.py $W /opt/m/r/ir.json --jobs 1 --cols main --only "$CH" > /opt/m/tip/$T/ir.log 2>&1
python3 - $T "$CH" <<'P'
import json,sys
T,ch=sys.argv[1],sys.argv[2].split(",")
a={r["name"]:r for r in json.load(open(f"/opt/m/r/ir-before-{T}.json"))}; b={r["name"]:r for r in json.load(open("/opt/m/r/ir.json"))}
for n in ch:
    x,y=a.get(n,{}).get("ir_main"),b.get(n,{}).get("ir_main")
    if isinstance(x,int) and isinstance(y,int): print("instructions",n,x,"->",y,f"{100*(y/x-1):+.2f}%")
P
python3 /opt/m/bin/codediff.py $W /opt/m/r/code.json > /dev/null
for f in /opt/m/r/tip-$T-*.json; do python3 /opt/m/bin/paired.py $f; done
echo $T > /opt/m/last_tip; echo "MEASURED $T $(date -u +%T)"
