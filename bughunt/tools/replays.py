#!/usr/bin/env python3
# replays.py SEED COUNT: random programs of several fibers over locks, channels,
# select, timeouts, races, thread-safe collections, files, the clock and random
# numbers. Each is recorded, then replayed in the same build: the replay must
# print the same and end the same way (33.4). Settings: DOVY, WORK.
import random,sys,subprocess,os,shutil
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.path.abspath(os.environ.get('DOVY',R+'/target/release/dovy')); W=os.environ.get('WORK','/tmp/replays'); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_VERIFY_MIR='0')
HEAD='''import fs
import math.{Random}
import sync.{Atomic, ConcurrentMap}

shared class Team(var names: List<Int> = [], var turns: Int = 0) {
    pub fun join(n: Int): Int {
        names.add(n)
        return names.count
    }
    pub fun turn(n: Int): Int {
        waitUntil { turns >= n }
        turns += 1
        return turns
    }
    pub fun bump() {
        turns += 1
    }
    pub fun all(): List<Int> = names
}

fun clock(): Int = __monotonicNanos()

fun spin(n: Int): Int {
    var k = clock()
    for i in 0..<n {
        k = (k * 31 + i) & 65535
    }
    return k
}

fun main() {
    let team = Team()
    let map: ConcurrentMap<Int, Int> = ConcurrentMap()
    let count: Atomic<Int> = Atomic(0)
    let one = Channel<Int>(capacity = 2)
    let two = Channel<Int>(capacity = 50)
    let says = Channel<String>(capacity = 5000)
'''
def gen(seed):
    r=random.Random(seed); n=r.randint(3,7); src=HEAD
    src+=f'    let all = (0..<{n}).toList().map {{ f ->\n        async {{\n            let random = Random()\n            for i in 0..<{r.randint(2,6)} {{\n                match f {{\n'
    def op(d,p):
        c=[lambda:[f'says.send("$f.$i join ${{team.join(f * 100 + i)}}")'],lambda:[f'if clock() % {r.randint(2,5)} == 0 {{',f'    sleep({r.choice(["1us","50us","300us"])})','}'],lambda:['count.update { it + 1 }','says.send("$f.$i count ${count.load()}")'],lambda:[f'let w@ = map.getOrPut(i % {r.randint(1,3)}, {{ f }})','says.send("$f.$i map $w@")'],
           lambda:['one.trySend(i)'],lambda:['two.trySend(spin(100))'],lambda:['let g@ = select {','    x from one -> "one $x"','    y from two -> "two $y"',f'    after {r.choice(["1us","200us","1ms"])} -> "none"','}','says.send("$f.$i select $g@")'],
           lambda:[f'let t@ = timeout({r.choice(["10us","200us"])}) {{',f'    sleep({r.choice(["5us","200us","1ms"])})','    spin(50)','}','says.send("$f.$i timeout $t@")'],lambda:['let r@ = race({ -> spin(%d) }, { -> spin(%d) })'%(r.randint(1,900),r.randint(1,900)),'says.send("$f.$i race $r@")'],lambda:['says.send("$f.$i random ${random.below(1000)}")'],
           lambda:['says.send("$f.$i spin ${spin(%d)}")'%r.randint(1,3000)],lambda:['team.bump()'],lambda:['_ = fs.writeText("f$f.txt", "${clock()}")','says.send("$f.$i file ${fs.readText("f$f.txt").ok()}")'],lambda:['let p@ = [1, 2, 3].parMap { x -> x * 2 + spin(20) }','says.send("$f.$i par $p@")'],
           lambda:['let c@ = catchFailure<Int> {','    if clock() % 3 == 0 {','        fail("odd")','    }','    team.join(i)','}','says.send("$f.$i caught ${c@.isOk()}")']]
        if d: c.append(lambda:[f'if spin(5) % 2 == 0 {{']+['    '+x for x in op(d-1,p+'a')]+['} else {']+['    '+x for x in op(d-1,p+'b')]+['}'])
        return [x.replace('@',p) for x in r.choice(c)()]
    for f in range(n):
        src+=f'                    {f} -> {{\n'+''.join('                        '+l+'\n' for k in range(r.randint(2,5)) for l in op(1,str(k)))+'                    }\n'
    src+='                    else -> {}\n                }\n            }\n        }\n    }\n    for t in all {\n        await t\n    }\n    says.close()\n    for s in says {\n        print(s)\n    }\n    print("${team.all()} ${map.count} ${count.load()}")\n}\n'
    return src
def sh(c,d):
    try: p=subprocess.run(c,capture_output=True,text=True,env=env,cwd=d,timeout=60,errors='replace'); return p.returncode,p.stdout,p.stderr
    except subprocess.TimeoutExpired: return 'timeout','',''
def go(seed):
    d=f'{W}/r{seed}'; shutil.rmtree(d,ignore_errors=True); os.makedirs(d); open(d+'/p.dovy','w').write(gen(seed)); bad=[]
    for rel in ([],['--release']):
        for k in range(2):
            t=f't{len(rel)}{k}.trace'; a=sh([DOVY,'run',*rel,'--record',t,'p.dovy'],d)
            if 'could not compile' in a[2]: return ('BUILD',a[2][:900])
            b=sh([DOVY,'replay',*rel,t],d)
            if a[:2]!=b[:2]: bad.append((rel,k,a[0],b[0],[(x,y) for x,y in zip(a[1].split('\n'),b[1].split('\n')) if x!=y][:2],a[2][-200:],b[2][-300:]))
    if not bad: shutil.rmtree(d)
    return bad
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=0
    for s in range(a,a+n):
        b=go(s)
        if b: print('SEED',s,b,flush=True)
        else: ok+=1
    print('ok',ok,'of',n)
