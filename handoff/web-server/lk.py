"""lk.py BIN [REQS]: atomic instructions a request, by function (after cgi.sh)"""
import sys,collections,subprocess,re
src=open('ci.py').read(); src=src[src.index('def rd'):src.index('a,b=rd')]; exec(src)
a,b=rd('/tmp/cli.50'),rd('/tmp/cli.250'); fn=''; F=collections.Counter(); T=0
for l in subprocess.Popen(['objdump','-d','--no-show-raw-insn',sys.argv[1]],stdout=subprocess.PIPE,text=True).stdout:
    m=re.match(r'[0-9a-f]+ <(.*)>:',l)
    if m: fn=m[1]; continue
    p=l.split('\t')
    if len(p)>1 and ('lock ' in p[1] or re.match(r'xchg .*\(',p[1])):
        n=(b[int(p[0].strip(' :'),16)]-a[int(p[0].strip(' :'),16)])/8000
        if n>.02: F[fn]+=n; T+=n
print('total',round(T,1))
for f,n in F.most_common(40): print(f'{n:6.2f} {f[:100]}')
