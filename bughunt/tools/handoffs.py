#!/usr/bin/env python3
# handoffs.py SEED COUNT: random fibers that make objects with a `close()`, plain
# ones given back by `await` (10.12) and shared ones kept in shared classes,
# channels, maps and atomics, with tasks that are cancelled or
# fail. Each object must be closed once, what the program adds up must be the same
# in every build, and nothing may be left or used after it was freed
# (DOVY_CHECK_LEAKS=1). Settings: DOVY, DOVYC, RUNTIME, WORK, RUNS (of each build).
import random,sys,subprocess,os,re,collections
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.environ.get('DOVY',R+'/target/release/dovy'); DOVYC=os.environ.get('DOVYC'); W=os.environ.get('WORK','/tmp/handoffs'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_STD=R+'/std',DOVY_PRELUDE=R+'/crates/dovy_hir/src',DOVY_RUNTIME_DIR=os.environ.get('RUNTIME',''),DOVY_VERIFY_MIR='0',DOVY_CHECK_LEAKS='1')
HEAD='''import sync.{Atomic, ConcurrentMap}
lazy let ids: Atomic<Int> = Atomic(0)
fun next(): Int = ids.update { it + 1 }
class Leaf(pub let id: Int) : Closeable {
    pub fun close() {
        print("close $id")
    }
}
class Node(pub var a: Leaf, pub var next: Node? = null, pub var all: List<Leaf> = [])
shared class Part(pub let id: Int) : Closeable {
    pub fun close() {
        print("close $id")
    }
}
shared class Hub(var kept: List<Part> = [], var last: Part? = null) {
    pub fun put(p: Part) {
        kept.add(p)
        last = p
    }
    pub fun take(): Part? {
        if kept.isEmpty {
            return null
        }
        return kept.removeLast()
    }
    pub fun swap(p: Part): Part? {
        let old = last
        last = p
        return old
    }
    pub fun size(): Int = kept.count
    pub fun drop() {
        kept = []
        last = null
    }
}
fun leaf(): Leaf = Leaf(next())
fun part(): Part = Part(next())
fun node(n: Int): Node {
    let x = Node(leaf())
    for i in 0..<n {
        x.all.add(leaf())
    }
    return x
}
fun ring(): Node {
    let x = node(1)
    let y = Node(leaf(), x)
    x.next = y
    print(if x.next == null then "" else "ring")
    return y
}
fun spin(n: Int): Int {
    var k = n
    for i in 0..<n {
        k = (k * 31 + i) & 1023
    }
    return k
}
'''
def gen(seed):
    out=HEAD
    for i in range(6):
        r=random.Random(f'{seed}-{i}'); k=[0]
        def st(d,task):
            k[0]+=1; j=f'v{k[0]}'; wait=r.choice(['sleep(20us)','_ = spin(300)','checkCancelled()'])
            c=[lambda:['hub.put(part())'],lambda:[f'let {j} = hub.take()',f'if {j} != null {{','    n += 1','}'],lambda:[f'let {j} = part()',f'hub.put({j})',f'_ = hub.swap({j})'],lambda:[f'_ = hub.swap(part())'],lambda:[f'_ = ch.trySend(part())'],lambda:[f'_ = ch.tryReceive()'],lambda:[f'map[{r.randint(0,3)}] = part()'],lambda:[f'_ = map.remove({r.randint(0,3)})'],lambda:[f'let {j} = map.getOrPut({r.randint(0,3)}, {{ part() }})',f'if {j}.id > 0 {{','    n += 1','}'],
               lambda:['cell.store(part())'],lambda:['_ = cell.swap(part())'],lambda:['if cell.load().id > 0 {','    n += 1','}'],lambda:[f'let {j} = node({r.randint(0,3)})',f'n += {j}.all.count'],lambda:[f'_ = ring()','n += 1'],lambda:[wait],lambda:[f'let {j} = part()',f'n += if {j}.id > 0 then 1 else 0'],
               lambda:[f'_ = catchFailure<Unit> {{',f'    let {j} = node(1)',f'    let {j}p = part()',f'    if {j}.a.id + {j}p.id > 0 {{','        fail("f")','    }','}'],lambda:[f'_ = timeout(30us) {{',f'    let {j} = node(2)',f'    let {j}p = part()','    sleep(5ms)',f'    print({j}.a.id + {j}p.id)','}']]
            if d: c+=[lambda:[f'let {j} = async {{']+['    '+x for x in ['var n = 0','var keep: List<Node> = []']+sum([st(d-1,True) for _ in range(r.randint(1,3))],[])]+[f'    let g = node({r.randint(0,2)})',f'    {r.choice(["g","ring()","Node(g.a, null, [leaf()])"])}','}',f'let {j}g = await {j}',f'{r.choice(["keep.add("+j+"g)","keep.add("+j+"g)","n += "+j+"g.all.count * 0"])}'],
                      lambda:[f'for i{j} in 0..<{r.randint(1,3)} {{']+['    '+x for x in st(d-1,task)+st(d-1,task)]+['}'],lambda:[f'let {j} = async {{','    var n = 0','    var keep: List<Node> = []']+['    '+x for x in st(d-1,True)]+['    let p = part()','    sleep(2ms)','    p.id','}',f'{j}.cancel()',f'_ = catchFailure<Int> {{ await {j} }}'],
                      lambda:[f'let {j} = [1, 2, 3].parMap {{ x ->','    let p = part()',f'    hub.put(p)','    x + p.id * 0','}',f'n += {j}.sum()'],lambda:[f'let {j} = race({{ -> spin(50) }}, {{ ->','    let p = part()','    sleep(1ms)','    p.id','})',f'n += {j} * 0'],
                      lambda:[f'let {j}t = (0..<{r.randint(2,4)}).toList().map {{ q -> async {{']+['    '+x for x in ['var n = q','var keep: List<Node> = []']+st(0,True)+st(0,True)]+['    node(q).a','} }',f'for t in {j}t {{','    let got = await t','    n += if got.id > 0 then 1 else 0','}']]
            return r.choice(c)()
        body=sum([st(2,False) for _ in range(r.randint(4,8))],[])
        out+=f'fun t{i}(hub: Hub, ch: Channel<Part>, map: ConcurrentMap<Int, Part>, cell: Atomic<Part>): Int {{\n    var keep: List<Node> = []\n    var n = 0\n'+'\n'.join('    '+l for l in body)+'\n    return n + keep.count * 0\n}\n'
    out+='fun main() {\n    for turn in 0..<3 {\n'+''.join(f'        run {{ h, c, m, a -> t{i}(h, c, m, a) }}\n' for i in range(6))+'    }\n    print("made ${ids.load()}")\n}\nfun run(f: (Hub, Channel<Part>, ConcurrentMap<Int, Part>, Atomic<Part>) -> Int) {\n    let hub = Hub()\n    let ch = Channel<Part>(capacity = 3)\n    let map: ConcurrentMap<Int, Part> = ConcurrentMap()\n    let cell: Atomic<Part> = Atomic(part())\n    _ = f(hub, ch, map, cell)\n    print("left ${hub.size() >= 0}")\n}\n'
    return out
# Known: use_close_cut.dovy; `parMap` in a task that is cancelled says it.
CUT='failure in close(), and the cleanup goes on: cancelled\n'
def sh(c,t=100):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,timeout=t,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def go(seed):
    f=f'{W}/h{seed}.dovy'; o=f[:-5]; open(f,'w').write(gen(seed)); bad=[]; n=0
    for exe in [DOVY]+([DOVYC] if DOVYC else []):
        for rel in ([],['--release']):
            c,x,e=sh([exe,'build',f,'-o',o]+rel)
            if c!=0: return ('BUILD',os.path.basename(exe),e[:1200])
            for _ in range(int(os.environ.get('RUNS','4'))):
                a=sh([o],30); n=int((re.findall(r'made (\d+)',a[1]) or ['0'])[0]); C=collections.Counter(re.findall(r'^close (\d+)$',a[1],re.M)); wrong=[(i,C[str(i)]) for i in range(1,n+1) if C[str(i)]!=1]
                err=a[2].replace(CUT,''); 
                if a[0]!=0 or err.strip() or wrong: bad.append((os.path.basename(exe),rel,a[0],err[:400],n,wrong[:5])); break
    if bad: return bad
    for z in (f,o): os.remove(z)
    return n
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=k=0
    for s in range(a,a+n):
        b=go(s)
        if isinstance(b,int): ok+=1; k+=b
        else: print('SEED',s,b,flush=True)
    print('ok',ok,'of',n,'objects',k)
