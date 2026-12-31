import sys,collections
stk=[];cur=[]
for l in open('/tmp/w/prf.txt'):
    l=l.strip()
    if not l:
        if cur: stk.append(cur)
        cur=[];continue
    s=l.split(' ',1)[1].split('+0x')[0] if ' ' in l else l
    cur.append(s.replace('_DV7dovy_db','').replace('_RNvCsi8t5hKeWk1g_12dovy_runtime','rt:').replace('_RNvNtCsi8t5hKeWk1g_12dovy_runtime','rt:')[:80])
N=len(stk)
for f in sys.argv[1:]:
    c=collections.Counter();t=0
    for s in stk:
        ix=[i for i,x in enumerate(s) if x.endswith(f)]
        if ix: t+=1; i=ix[-1]; c[s[i-1] if i else '(self)']+=1
    print(f'{f} {t/N*100:.1f}%:',', '.join(f'{k.split("dovydb_",1)[-1]} {n/N*100:.1f}' for k,n in c.most_common(16)))
