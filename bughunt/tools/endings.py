#!/usr/bin/env python3
# endings.py SEED COUNT: random programs whose tasks of the root scope still run,
# start others and close objects when `main` returns (11.2). Each is run 8 times in
# each build, with the leak check every other time, and must end by itself with no
# failure; and recorded and replayed (33.4). Settings: DOVY, DOVYC, RUNTIME, WORK.
import subprocess,os,sys,random
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.path.abspath(os.environ.get('DOVY',R+'/target/release/dovy')); DOVYC=os.environ.get('DOVYC'); W=os.path.abspath(os.environ.get('WORK','/tmp/endings')); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_VERIFY_MIR='0',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''))
# Known: use_close_cut.dovy, and recorded_end_of_main.
CUT='failure in close(), and the cleanup goes on: cancelled\n'; KNOWN='a reference to a shared object given up'
HEAD='''import sync.{Atomic, ConcurrentMap}
lazy let made: Atomic<Int> = Atomic(0)
lazy let shut: Atomic<Int> = Atomic(0)
lazy let table: ConcurrentMap<Int, Part> = ConcurrentMap()
lazy let words: List<String> = ["a", "b", "c"]
lazy let late: List<Int> = (1..2000).toList()
lazy let box: Hub = Hub()
lazy let ch: Channel<Part> = Channel<Part>(2)
shared class Part(pub let id: Int, let deep: Int = 0) : Closeable {
    pub fun close() {
        _ = shut.update { it + 1 }
        let k = deep
        if k > 0 {
            TaskScope.root.spawn { _ = part(k - 1) }
        }
    }
}
shared class Hub(var kept: List<Part> = []) {
    pub fun put(p: Part) {
        kept.add(p)
    }
    pub fun size(): Int = kept.count
}
fun part(deep: Int): Part = Part(made.update { it + 1 }, deep)
'''
def gen(seed):
    r=random.Random(seed)
    def st(d):
        k=r.randint(1,40)
        c=[f'table[{r.randint(0,5)}] = part({r.randint(0,2)})',f'box.put(part({r.randint(0,2)}))',f'_ = ch.trySend(part(0))',f'sleep({r.choice(["1us","50us","1ms","5s"])})','_ = words[1]','_ = late.count','_ = table.count','_ = box.size()',f'_ = [1, 2, 3].parMap {{ it * {k} }}','_ = part(0)','_ = ch.receive()','checkCancelled()']
        o=[r.choice(c)]
        if d and r.random()<.5: o=['TaskScope.root.spawn {']+['    '+x for _ in range(r.randint(1,3)) for x in st(d-1)]+['}']
        elif d and r.random()<.3: o=[f'_ = async {{']+['    '+x for _ in range(2) for x in st(d-1)]+['    1','}']
        elif d and r.random()<.2: o=['while true {']+['    '+x for x in st(0)]+['    checkCancelled()','}']
        return o
    b=[]
    for _ in range(r.randint(2,6)): b+=['TaskScope.root.spawn {']+['    '+x for _ in range(r.randint(1,4)) for x in st(2)]+['}']
    b+=[f'sleep({r.choice(["1us","20us","300us"])})'] if r.random()<.7 else []
    if r.random()<.3: b+=['if made.load() >= 0 {','    return','}']
    if r.random()<.3: b+=['let keep = part(1)','_ = keep.id']
    return HEAD+'fun main() {\n'+'\n'.join('    '+x for x in b)+'\n    print("end")\n}\n'
def sh(c,t=60,e=env,cwd=W):
    try: p=subprocess.run(c,capture_output=True,text=True,env=e,timeout=t,cwd=cwd,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
a,n=int(sys.argv[1]),int(sys.argv[2]); ok=0
for s in range(a,a+n):
    f=f'{W}/e{s}.dovy'; open(f,'w').write(gen(s)); bad=[]
    for exe in [DOVY]+([DOVYC] if DOVYC else []):
        for rel in ([],['--release']):
            c,x,e=sh([exe,'build',f,'-o',f[:-5]]+rel,100)
            if c: bad.append(('BUILD',e[:500])); break
            for k in range(8):
                z=sh([f[:-5]],20,dict(env,DOVY_CHECK_LEAKS='1') if k%2 else env)
                if z[0]!=0 or z[2].replace(CUT,'').strip(): bad.append((os.path.basename(exe),rel,k,z[0],z[1][:60],z[2][:300])); break
        if bad and bad[-1][0]=='BUILD': break
    for rel in ([],['--release']):
        for k in range(2):
            x=sh([DOVY,'run',*rel,'--record',f'e{s}.tr',f]); y=sh([DOVY,'replay',*rel,f'e{s}.tr'])
            if (x[0]!=y[0] or x[1]!=y[1]) and KNOWN not in y[2]: bad.append(('REPLAY',rel,x[0],y[0],y[2][-400:]))
    for z in (f[:-5],f'e{s}.tr',f'e{s}.tr.key'):
        if os.path.exists(os.path.join(W,z)): os.remove(os.path.join(W,z))
    if bad: print('SEED',s,bad[:3],flush=True)
    else: ok+=1
print('ok',ok,'of',n)
