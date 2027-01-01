import subprocess,os,statistics as st,json,sys
bins={"lane7-ui f44f6ac":"/opt/w/bis/ui/bench/cpu/target/release/uicpubench","speed-joined d8b3844":"/opt/w/sj/ui/bench/cpu/target/release/uicpubench"}
only=sys.argv[1]; n=int(sys.argv[2])
env=dict(os.environ,ONLY=only)
s={k:{} for k in bins}
for i in range(n+1):
    for k,p in bins.items():
        out=subprocess.run(["taskset","-c","3",p],env=env,capture_output=True,text=True,cwd=os.path.dirname(os.path.dirname(os.path.dirname(p)))).stdout
        if i==0: continue
        for l in out.split("\n"):
            if l.strip(): a,b=l.split(); s[k].setdefault(a,[]).append(int(b))
json.dump(s,open(f"/opt/m/r/ui-{only or 'all'}.json","w"))
ks=list(bins)
for name in s[ks[0]]:
    a,b=s[ks[0]][name],s[ks[1]][name]
    pr=sorted(y/x for x,y in zip(a,b))
    print(f"{name:9} lane7 median {st.median(a):>12.0f} best {min(a):>12}   joined median {st.median(b):>12.0f} best {min(b):>12}   joined/lane7 median {st.median(b)/st.median(a):.3f} paired {st.median(pr):.3f} [{pr[len(pr)//4]:.3f},{pr[3*len(pr)//4]:.3f}] best {min(b)/min(a):.3f}")
