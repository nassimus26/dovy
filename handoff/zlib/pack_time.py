#!/usr/bin/env python3
# pack_time.py PROGRAM..: packing speed and size of builds of bench/zlib/dovy, in
# turn, the best time of each file. Settings: CORPUS (a folder of folders), L
# (levels), S (files below CORPUS, as patterns), R (rounds), CORE.
#   CORPUS=work/corpus S='held-out-4k/*' L='1 3 6 9' R=20 ./pack_time.py old new
import subprocess,sys,os,glob
C=os.environ['CORPUS']
fs=[f for s in os.environ['S'].split() for f in sorted(glob.glob(C+'/'+s)) if os.path.isfile(f)]
T=sum(map(os.path.getsize,fs));tags=sys.argv[1:]
for lv in os.environ['L'].split():
    best={t:{} for t in tags};size={}
    for r in range(int(os.environ.get('R','5'))):
        for t in (tags if r%2 else tags[::-1]):
            a=[]
            for f in fs:a+=[str(os.path.getsize(f)),f]
            o=subprocess.run(['taskset','-c',os.environ.get('CORE','1'),os.path.abspath(t),'compress-zlib',lv,'/tmp/pack_time.out']+a,capture_output=True)
            assert o.returncode==0,o.stderr[-300:]
            z=0
            for f,l in zip(fs,o.stdout.split(b'\n')):
                x,y=l.split()[:2];z+=int(y);best[t][f]=min(best[t].get(f,1<<60),int(x))
            size[t]=z
    print('L'+lv,' '.join(f"{t}: {T/sum(best[t].values())*1000:.0f} MB/s {100*size[t]/T:.2f}%  " for t in tags),flush=True)
