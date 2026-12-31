import json,os
cs=["9c25cef","1e8e2c2","5a98684","0573f83","9247c38","566ec6d","f6f866e","7604215"]
names=["main","lane8","lane9","lane4","lane3","lane2","lane5","lane6","lane1"]
ir={r["name"]:r for r in json.load(open("/opt/m/r/ir.json"))}
d=[json.load(open(f"/opt/m/bis/{c}/ir.json")) for c in cs]
out={}
print("program          0.5.7(M)  "+"  ".join(f"{n:>6}" for n in names)+"   total")
for n in sorted(ir):
    seq=[ir[n].get("ir_before")]+[x.get(n) for x in d]+[ir[n].get("ir_main")]
    if not all(isinstance(v,int) for v in seq): print(n,"-",[v if isinstance(v,int) else 'X' for v in seq][:3]); continue
    out[n]=seq
    st=[f"{100*(seq[i+1]/seq[i]-1):+6.2f}" for i in range(len(seq)-1)]
    print(f"{n:16} {seq[0]/1e6:8.0f}  "+"  ".join(st)+f"  {100*(seq[-1]/seq[0]-1):+6.2f}")
json.dump({"commits":["c1ca1edb8"]+cs+["b2f1532"],"steps":["0.5.7"]+names,"instructions":out},open("/opt/m/r/steps.json","w"),indent=1)
