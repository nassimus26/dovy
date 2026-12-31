#!/usr/bin/env python3
# exchange.py SEED COUNT PROGRAM FILE..: random inputs, some cut from the files,
# packed at levels 0 to 9 and read by Python's zlib; and streams of zlib, whole
# and broken, read by Dovy. PROGRAM is a build of exchange/. `bad 0` is right.
import random,zlib,struct,subprocess,sys,gzip,collections
seed=int(sys.argv[1]); N=int(sys.argv[2]); B=sys.argv[3]
R=random.Random(seed)
corp=[open(f,'rb').read(3000000) for f in sys.argv[4:]]
def data():
    k=R.randrange(9); n=R.choice([0,1,2,3,7,8,9,10,17,63,64,65,100,257,258,259,1000,4095,4096,4105,5000,33000,70000]) if R.random()<.5 else int(2**R.uniform(0,17.5))
    if k<=2:
        c=R.choice(corp); i=R.randrange(max(1,len(c)-n)); return c[i:i+n]
    if k==3: return R.randbytes(n)
    if k==4: return bytes([R.randrange(256)])*n
    if k==5:
        a=bytes(R.randrange(256) for _ in range(R.randrange(1,5))); return bytes(R.choice(a) for _ in range(n))
    if k==6:
        p=R.randbytes(R.randrange(1,40)); return (p*(n//len(p)+1))[:n]
    if k==7:
        o=bytearray()
        while len(o)<n:
            if o and R.random()<.6:
                d=min(len(o),int(2**R.uniform(0,15.2))); l=R.randrange(3,300)
                for _ in range(l): o.append(o[-d])
            else: o+=R.randbytes(R.randrange(1,60))
        return bytes(o[:n])
    c=R.choice(corp); o=bytearray(c[:n]); 
    for _ in range(max(1,n//50)):
        if o: o[R.randrange(len(o))]=R.randrange(256)
    return bytes(o)
def raw(d):
    lv=R.randrange(0,10); w=R.choice([9,10,12,15,15,15]); m=R.randrange(1,10); s=R.choice([0,0,0,1,2,3,4])
    o=zlib.compressobj(lv,8,-w,m,s); out=b''
    if R.random()<.3 and d:
        i=R.randrange(len(d)); out=o.compress(d[:i])+o.flush(R.choice([zlib.Z_SYNC_FLUSH,zlib.Z_FULL_FLUSH,zlib.Z_BLOCK])); d=d[i:]
    return out+o.compress(d)+o.flush()
pk=lambda xs:b''.join(struct.pack('<I',len(x))+x for x in xs)
ds=[data() for _ in range(N)]
t=f'/tmp/ex{seed}'
open(t+'a','wb').write(pk(ds)); 
subprocess.run([B,'pack',t+'a',t+'b'],check=True)
f=open(t+'b','rb').read(); at=0; bad=0
for i,d in enumerate(ds):
    for l in range(10):
        n=struct.unpack_from('<I',f,at)[0]; z=f[at+4:at+4+n]; at+=4+n
        try:
            o=zlib.decompressobj({0:-15,1:15,2:31}[l%3]); r=o.decompress(z)+o.flush()
            ok=r==d and o.eof and not o.unused_data and len(z)<=len(d)+5*(len(d)//65535+1)+30
        except Exception as e: ok=False; r=str(e)
        if not ok: bad+=1; print('PACK',seed,i,l,len(d),len(z)); open(f'/tmp/bad{seed}_{i}_{l}','wb').write(d)
# streams, whole and broken
zs=[]
for d in ds:
    z=raw(d) if len(d)<400000 else raw(d[:1000]); zs.append(z)
    for _ in range(3):
        b=bytearray(z)
        k=R.randrange(4)
        if k==0: b=b[:R.randrange(len(b)+1)]
        elif k==1:
            for _ in range(R.randrange(1,4)): 
                if b: b[R.randrange(len(b))]^=1<<R.randrange(8)
        elif k==2:
            for _ in range(2): 
                if b: b[R.randrange(min(len(b),60))]=R.randrange(256)
        else: b=bytearray(R.randbytes(R.randrange(1,200)))
        zs.append(bytes(b))
open(t+'c','wb').write(pk(zs)); subprocess.run([B,'unpack',t+'c',t+'d'],check=True)
ls=open(t+'d').read().split('\n'); assert len(ls)==len(zs)
cnt=collections.Counter()
for i,(z,l) in enumerate(zip(zs,ls)):
    o=zlib.decompressobj(-15)
    try:
        r=o.decompress(z,3000001)
        want='ok %d %d'%(len(r),zlib.crc32(r)) if o.eof and len(r)<=3000000 else ('err long' if len(r)>3000000 else 'err early')
    except zlib.error as e: want='err '+str(e)
    if want[:3]=='ok ' and l!=want or want[:3]=='err' and l[:3]!='err':
        bad+=1; print('UNPACK',seed,i,want,'|',l); open(f'/tmp/badz{seed}_{i}','wb').write(z)
    cnt[l.split()[0]+' '+(' '.join(l.split()[1:]) if l[0]=='e' else '')]+=1
print(seed,'bad',bad,dict(cnt))
