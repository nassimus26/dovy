#!/usr/bin/env python3
# Lists the messages of src/compiler-rs/dovy_hir and src/compiler-rs/dovy_mir whose words are
# not in src/compiler/src: diagnostics the compiler written in Dovy may lack.
# Run from the repository root; many lines are internal texts, so each
# candidate is checked with a program both compilers build.
import re,glob,sys
dv=''.join(open(f).read() for f in glob.glob('src/compiler/src/**/*.dovy',recursive=True))
dv_n=dv.replace('\\$','$')
out=[]
for f in sorted(glob.glob('src/compiler-rs/dovy_hir/src/**/*.rs',recursive=True))+sorted(glob.glob('src/compiler-rs/dovy_mir/src/**/*.rs',recursive=True)):
    src=open(f).read()
    # drop test modules
    i=src.find('#[cfg(test)]')
    if i>0: src=src[:i]
    for m in re.finditer(r'"((?:[^"\\\n]|\\.)*)"',src):
        s=m.group(1)
        if len(s)<28 or ' ' not in s: continue
        line=src.count('\n',0,m.start())+1
        ls=src.rfind('\n',0,m.start())+1
        if src[ls:m.start()].lstrip().startswith('//'): continue
        s2=s.replace('\\"','"').replace('{{','\x01').replace('}}','\x02')
        frags=[x.replace('\x01','{').replace('\x02','}') for x in re.split(r'\{[^{}]*\}',s2)]
        frag=max(frags,key=len).strip()
        if len(frag)<14: continue
        if frag in dv or frag in dv_n or frag.replace('\\n','\n') in dv: continue
        out.append(f"{f}:{line}: {s[:150]}")
print(len(out))
for o in out: print(o)
