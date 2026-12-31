"""ci.py BIN FN [MIN]: counts for each instruction of FN per request (after cgi.sh)"""
import sys,collections,subprocess
def rd(f):
    c=collections.Counter(); skip=False; addr=0
    for l in open(f):
        if l.startswith('calls='): skip=True; continue
        if l[0] in '0+-*':
            p=l.split(); a=p[0]
            addr = int(a,16) if a.startswith('0x') else addr if a=='*' else addr+int(a[1:],0)*(1 if a[0]=='+' else -1)
            if not skip: c[addr]+=int(p[2])
            skip=False
    return c
a,b=rd('/tmp/cli.50'),rd('/tmp/cli.250'); mn=float(sys.argv[3]) if len(sys.argv)>3 else .5
for l in subprocess.run(['objdump','-d','--no-show-raw-insn','--disassemble='+sys.argv[2],sys.argv[1]],capture_output=True,text=True).stdout.split('\n'):
    p=l.split('\t')
    if len(p)>1:
        ad=int(p[0].strip(' :'),16); n=(b[ad]-a[ad])/8000
        if n>=mn: print(f"{n:6.2f} {ad:x} {' '.join(p[1:])[:90]}")
