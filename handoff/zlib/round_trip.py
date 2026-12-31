#!/usr/bin/env python3
# round_trip.py PROGRAM CORPUS: packs every file at levels 1 to 9 with a build of
# bench/zlib/dovy and reads it back with Python's zlib. Prints for each level the
# number of files and of faults.
import subprocess,sys,zlib,os,glob
from concurrent.futures import ThreadPoolExecutor
fs=[f for d in ('silesia','held-out','held-out-32k','held-out-4k') for f in sorted(glob.glob(sys.argv[2]+'/%s/*'%d))]
def one(l):
    o='/tmp/rt'+l; v=[]
    for f in fs:v+=[str(os.path.getsize(f)),f]
    if os.path.exists(o): os.remove(o)
    r=subprocess.run([sys.argv[1],'compress-zlib',l,o]+v,capture_output=True); bad=r.returncode
    with open(o,'rb') as h:
        for f,x in zip(fs,r.stdout.split(b'\n')): bad+= zlib.decompress(h.read(int(x.split()[1])))!=open(f,'rb').read()
    os.remove(o); return l,len(fs),bad
with ThreadPoolExecutor(3) as e: print(list(e.map(one,'123456789')))
