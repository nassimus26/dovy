import json,re,sys
T=json.loads(open('timing.js').read()[15:]); L=json.load(open('lines.json')); f=lambda x:"%02d:%02d:%02d,%03d"%(x//3600,x//60%60,x%60,round(x%1*1000)%1000)
t=0;n=0;o=[]
for s,v in T.items():
    for name,text in L[s]:
        a,b=v['at'][name]; parts=[text]
        if len(text)>84:
            c=[m.end() for m in re.finditer(r'[,.:] ',text)]; k=min(c,key=lambda q:abs(q-len(text)/2)); parts=[text[:k].strip(),text[k:]]
        x=a
        for p in parts:
            y=x+(b-a)*len(p)/sum(map(len,parts)); n+=1; o.append(f"{n}\n{f(t+x)} --> {f(t+y+0.15 if p is parts[-1] else t+y)}\n{p.replace("dovy dot c c","dovy.cc")}\n"); x=y
    t+=v['frames']/30
open('Dovy-Flow.srt','w').write("\n".join(o))
