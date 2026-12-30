import json,os
R={}
for p in ("draw","kinds","script","try","each","versions","both"):
    f=f"rec/{p}/frames.jsonl"
    if os.path.exists(f): R[p]=[[d["file"],round(d["x"]),round(d["y"]),1 if d["down"] else 0] for d in map(json.loads,open(f))]
open("rec.js","w").write("const REC = "+json.dumps(R)+"\n"); print({k:len(v) for k,v in R.items()})
