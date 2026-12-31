import re,sys,collections
L=open(sys.argv[1]).read().split('\n');k='';c=collections.OrderedDict()
for i,l in enumerate(L):
    if l.startswith(('56','same')): print(l[:200])
    if l.startswith('=='):print(l);k=l[:14]
    if l.startswith('   select'):
        q=l.strip(); m=re.search(r"\[\('(.*)', '(\w+)'\)\]",q)
        j=re.search(r"on a.(\w) = b.(\w)",q); w=re.search(r"where (.*)",q)
        if j: key=(k,'join/col=col',''.join(j.groups()))
        else:
            w=w[1]; f=re.fullmatch(r"(\w) = (\w)\s*",w)
            if f: key=(k,'join/col=col',''.join(f.groups()))
            else:
                col=re.search(r"(?<![\w'])([nbfctodsu])(?![\w'])",re.sub(r"'[^']*'","",w)); col=col[1] if col else '?'
                v=("$"+m[1][:12]+":"+m[2]) if m else (re.search(r"date '[^']*'|'[^']*'|\d[\d.]*|true|null",w) or [''])[0]
                key=(k,col,v)
        c.setdefault(key,[0,L[i+1].strip()[:90]]);c[key][0]+=1
g=collections.OrderedDict()
for (k,a,b),v in c.items(): g.setdefault((k,b if a!='join/col=col' else a, v[1]),[]).append(a if a!='join/col=col' else b)
for (k,b,e),cols in g.items(): print(k,'|',b,'| cols',' '.join(cols),'|',e)
