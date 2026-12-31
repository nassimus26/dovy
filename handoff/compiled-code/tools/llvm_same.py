# llvm_same.py DOVY DOVYC FILES: LLVM text of both compilers compared, whole and in 3 parts
import subprocess as P,sys,os,re,tempfile
from concurrent.futures import ThreadPoolExecutor
D,S,*F=sys.argv[1:]
def one(f):
    out=[]
    m=P.run([D,'mir-text',f],capture_output=True)
    if m.returncode: return 'skip'
    fd,p=tempfile.mkstemp(suffix='.mir'); os.write(fd,m.stdout); os.close(fd)
    try:
        for parts in (None,3):
            w=P.run([D,'llvm-ir',f]+(['--parts',str(parts)] if parts else []),capture_output=True)
            if w.returncode: return 'skip'
            first,ir=w.stdout.split(b'\n',1); dot=first.decode().removeprefix('; dot ').split(' ')
            t=re.search(rb'target triple = "([^"]*)"',ir).group(1).decode()
            g=P.run([S,'llvm-ir',p,t]+dot+([str(parts)] if parts else []),capture_output=True)
            if g.returncode: return f'{f}: dovyc fails {g.stderr[:200]}'
            a=ir.rstrip(); b=g.stdout.rstrip()
            if b.startswith(b'; dot'): b=b.split(b'\n',1)[1]
            if a!=b:
                al,bl=a.split(b'\n'),b.split(b'\n')
                i=next((i for i,(x,y) in enumerate(zip(al,bl)) if x!=y),min(len(al),len(bl)))
                return f'{f} parts={parts} line {i}: {al[i][:160]!r} / {bl[i][:160] if i<len(bl) else None!r}'
        return 'ok'+(' again' if b'.again"' in ir else '')
    finally: os.unlink(p)
with ThreadPoolExecutor(4) as e: r=list(e.map(one,F))
from collections import Counter
print(Counter(x if x.startswith(('ok','skip')) else 'DIFF' for x in r))
for x in r:
    if not x.startswith(('ok','skip')): print(x)
