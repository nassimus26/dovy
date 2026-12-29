#!/usr/bin/env python3
# transactions.py SEED COUNT: random `@Transactional` methods that insert a row,
# call each other with every propagation, drop or pass on errors and fail, on an
# embedded Dovy-DB; and the rows and the `afterCommit` that 24.6 says must stay,
# computed here. Settings: DOVY, WORK; DB=postgres or mysql and URL, as
# postgres://user:password@host:port/name, for a server in place of Dovy-DB;
# LEVELS=1: with isolation levels and timeouts too (Dovy-DB and PostgreSQL);
# READS=1: some methods are `readOnly`; ROUTED=1: with a replica (Dovy-DB).
# STOPS=8: each method stopped at 8 different times by a `timeout` around it, on a
# server (DB, best behind a slow connection, timeout_requires_new/slow.py): what
# stays must be the first transactions that commit without the stop, each whole.
import random,sys,subprocess,os,shutil,re
R=os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
DOVY=os.path.abspath(os.environ.get('DOVY',R+'/target/release/dovy')); W=os.path.abspath(os.environ.get('WORK','/tmp/transactions')); os.makedirs(W,exist_ok=True)
env=dict(os.environ,DOVY_VERIFY_MIR='0')
P=['Required','RequiresNew','Nested','Mandatory','Supports','NotSupported','Never']
N=9; LV=os.environ.get('LEVELS'); NAMES=['ReadUncommitted','ReadCommitted','RepeatableRead','Serializable']
READS=os.environ.get('READS'); ROUTED=os.environ.get('ROUTED')
def gen(r):
    ms=[]
    for i in range(N):
        prop=r.choice(P+['Required','Nested','RequiresNew',None]); b=[]
        for _ in range(r.randint(1,4)):
            q=r.random()
            if q<.4 or i==0: b.append(('row',))
            elif q<.9: b.append((r.choice(['call','drop','drop']),r.randrange(i)))
            else: b.append(('hook',) if not LV or r.random()<.4 else ('sleep',))
        ms.append((prop,b,r.choice(['ok','ok','ok','err','fail'] if r.random()<.6 else ['ok']),
          *((r.choice([None,None,1,2,3]),r.random()<.35) if LV and prop in('Required','RequiresNew','Nested','Mandatory') else (None,False))))
    M.ro=[bool(READS) and m[0] not in(None,'Never') and random.Random(str(m)+str(i)).random()<.35 for i,m in enumerate(ms)]
    return ms
class Tx:
    def __init__(s,level=1): s.rows=[]; s.hooks=[]; s.doom=False; s.level=level
class Fail(Exception): pass
# The time of the outermost method with a `timeout` runs out first.
class Late(Exception): pass
class M:
    ro=[]
    def __init__(s,ms): s.units=[]; s.known=False; s.reading=False; s.ms=ms; s.rows=[]; s.hooks=[]; s.n=0; s.log=[]; s.clocks=[]
    # The transaction is a list of parts: the whole, then a savepoint for each `Nested`.
    def call(s,i,tx):
        p,_,_,want,limit=s.ms[i]
        if p is None: return s.body(i,tx)
        if p=='Never' and tx: return False
        if p=='Mandatory' and not tx: return False
        # Outside the transaction open, nothing of it holds; `readOnly` holds
        # for all that a method calls but that.
        was=s.reading; apart=tx and p in('RequiresNew','NotSupported')
        # Known: replica_read_only_apart.dovy.
        if apart and was and s.ro[i] and p=='RequiresNew': s.known=True
        s.reading=(was and not apart) or s.ro[i]
        try: return s.inside(i,tx,p,want,limit)
        finally: s.reading=was
    def inside(s,i,tx,p,want,limit):
        if p in('Never','NotSupported') or p=='Supports' and not tx: return s.body(i,None)
        if tx and p!='RequiresNew' and want and tx[0].level<want: return False
        if tx and p in('Required','Mandatory','Supports'):
            try: ok=s.timed(i,tx,limit)
            except (Fail,Late): tx[-1].doom=True; raise
            if not ok: tx[-1].doom=True
            return ok
        parts=(tx if tx and p=='Nested' else [])+[Tx(want or 1)]
        ok=s.timed(i,parts,limit)
        t=parts[-1]
        if not ok or t.doom: return False
        if len(parts)>1: parts[-2].rows+=t.rows; parts[-2].hooks+=t.hooks
        else: s.rows+=t.rows; s.hooks+=t.hooks; s.units.append((t.rows,t.hooks))
        return True
    def timed(s,i,tx,limit):
        if not limit: return s.body(i,tx)
        s.clocks.append(i); at=len(s.clocks)
        try: return s.body(i,tx)
        except Late:
            if at>1: raise
            return False
        finally: del s.clocks[at-1:]
    def body(s,i,tx):
        for o in s.ms[i][1]:
            if o[0]=='row':
                s.n+=1
                if s.reading: return False
                (tx[-1].rows if tx else s.rows).append(s.n)
                if not tx: s.units.append(([s.n],[]))
            elif o[0]=='sleep':
                if s.clocks: raise Late()
            elif o[0]=='hook': s.n+=1; (tx[-1].hooks if tx else s.hooks).append(s.n); s.units+=[] if tx else [([],[s.n])]
            else:
                ok=s.call(o[1],tx); s.log.append(f'{i}>{o[1]} {str(ok).lower()}')
                if not ok and o[0]=='call': return False
        if s.ms[i][2]=='fail': raise Fail()
        return s.ms[i][2]=='ok'
def program(ms):
    o='''import fs
import sql
import dovydb
import dovydb_migrate.{Embedded}
fun need<T, E: Error>(r: Result<T, E>): T = match r {
    Ok(v) -> v
    Err(e) -> fail(e.message)
}
class S(db: sql.Database) {
    var n: Int = 0
    pub var hooks: List<Int> = []
    pub fun reset() {
        n = 0
        hooks = []
    }
    fun row(): Result<Unit> {
        n += 1
        db.execute("insert into t (id) values ($n)")?
        return Ok(())
    }
    fun hook() {
        n += 1
        let k = n
        db.afterCommit { hooks.add(k) }
    }
'''
    for i,(p,b,end,want,limit) in enumerate(ms):
        if p: o+=f'    @Transactional(propagation = Propagation.{p}'+(f', isolation = Isolation.{NAMES[want]}' if want else '')+(', timeout = 300ms' if limit else '')+(', readOnly = true' if M.ro[i] else '')+')\n'
        o+=f'    pub fun m{i}(): Result<Unit> {{\n'
        for k,x in enumerate(b):
            if x[0]=='row': o+='        row()?\n'
            elif x[0]=='hook': o+='        hook()\n'
            elif x[0]=='sleep': o+='        sleep(800ms)\n'
            else: o+=f'        let r{k} = m{x[1]}()\n        print("{i}>{x[1]} ${{r{k}.isOk()}}")\n'+(f'        r{k}?\n' if x[0]=='call' else '')
        o+={'ok':'        return Ok(())\n','err':'        return Err(sql.DbError(sql.DbErrorKind.Driver, "stop"))\n','fail':'        return if n >= 0 { fail("bug") } else { Ok(()) }\n'}[end]+'    }\n'
    o+='}\nfun main() {\n    let base = "data-${__wallNanos()}"\n    _ = fs.createDir(base, parents = true)\n    let d = dovydb.Database.open(base).ok() ?? fail("cannot open")\n    let a = Embedded(d).database\n    need(a.execute("create table t (id integer primary key)"))\n    let s = S(a)\n'
    for i in range(N):
        o+=f'    need(a.execute("delete from t"))\n    s.reset()\n    print("= {i} ${{(catchFailure<Result<Unit>> {{ s.m{i}() }}.ok()?.isOk()) ?? false}} in ${{a.inTransaction}}")\n    print(need(a.query("select id from t order by id")).map({{ q -> need(sql.number(q)) }}))\n    print(s.hooks.sorted())\n'.replace('need(a.query("select id from t order by id")).map({ q -> need(sql.number(q)) })','rows(a)')
    return o+'}\nfun rows(a: sql.Database): List<Int> {\n    var out: List<Int> = []\n    for i in 1..200 {\n        if need(sql.number(a, "select count(*) from t where id = $i", [])) > 0 {\n            out.add(i)\n        }\n    }\n    return out\n}\n'
DB=os.environ.get('DB'); URL=os.environ.get('URL','')
def served(o):
    # The same program over a pool of connections to a server.
    o=o.replace('import dovydb\nimport dovydb_migrate.{Embedded}\n',f'import {DB}.{{Config, Pool}}\n')
    i=o.index('    let base ='); j=o.index('    need(a.execute("create table')
    return o[:i]+f'    let pool = Pool(need(Config.url("{URL}")), size = 12)\n    let a = pool.database()\n    need(a.execute("drop table if exists t"))\n'+o[j:].replace('}\nfun rows','    pool.close()\n}\nfun rows',1)
STOPS=int(os.environ.get('STOPS','0'))
STOP='''    need(a.execute("delete from t"))
    s.reset()
    from = __monotonicNanos()
    _ = catchFailure<Result<Unit>> { s.m@K() }
    took = __monotonicNanos() - from
    for q in 1..@S {
        need(a.execute("delete from t"))
        s.reset()
        let r = catchFailure { timeout(Duration(took * q / @T)) { s.m@K().isOk() } }.ok() ?? false
        print("stop @K ${rows(a)} ${s.hooks} ${r == null} ${a.inTransaction}")
    }
'''
def stopped(o):
    # Each method once to its end, for its time, then stopped before it.
    i=o.index('    need(a.execute("delete from t"))'); j=o.index('    pool.close()')
    b=''.join(STOP.replace('@K',str(k)).replace('@S',str(STOPS)).replace('@T',str(STOPS+1)) for k in range(N))
    return o[:i]+'    var from = 0\n    var took = 0\n'+b+o[j:]
def judge(ms,out):
    bad=[]; k=0; cut=0
    for l in out:
        m=re.match(r'stop (\d+) (\[.*?\]) (\[.*?\]) (\w+) (\w+)$',l)
        if not m: continue
        k+=1; x=M(ms); cut+=m[4]=='true'
        try: x.call(int(m[1]),None)
        except (Fail,Late): pass
        got,hooks=set(eval(m[2])),set(eval(m[3])); fits=False
        for n in range(len(x.units)+1):
            a=set(sum((u[0] for u in x.units[:n]),[])); h=[set(sum((u[1] for u in x.units[:q]),[])) for q in (n,max(n-1,0))]
            fits=fits or got==a and hooks in h
        if not fits or m[5]!='false': bad.append((l,x.units))
    if k!=N*STOPS: bad.append(('LINES',k,out[-2:]))
    return bad,cut
def go(seed):
    r=random.Random(seed); ms=gen(r); d=f'{W}/x{seed}'; shutil.rmtree(d,ignore_errors=True); os.makedirs(d+'/src')
    if ROUTED: ROUTE=('let s = S(a)','let s = S(sql.routed(a.primary(), [Embedded(d).database.primary()]))')
    open(d+'/dovy.toml','w').write(f'[package]\nname = "x"\nversion = "0.1.0"\n\n[dependencies]\ndovydb = {{ path = "{R}/db/core" }}\ndovydb_migrate = {{ path = "{R}/db/migrate" }}\n' if not DB else f'[package]\nname = "x"\nversion = "0.1.0"\n\n[dependencies]\n{DB} = {{ path = "{R}/db-drivers/{DB}" }}\n')
    o=program(ms); o=o.replace(*ROUTE) if ROUTED else o; open(d+'/src/main.dovy','w').write((stopped(served(o)) if STOPS else served(o)) if DB else o); want=[]
    for i in range(N):
        m=M(ms)
        try: ok=m.call(i,None)
        except (Fail,Late): ok=False
        if m.known and ROUTED: return []
        want+=m.log+[f'= {i} {str(ok).lower()} in false',str(sorted(m.rows)),str(sorted(m.hooks))]
    try: p=subprocess.run([DOVY,'run'],cwd=d,capture_output=True,text=True,env=env,timeout=110)
    except subprocess.TimeoutExpired: return 'timeout'
    if 'could not compile' in p.stderr: return ('BUILD',[l for l in p.stderr.split('\n') if l.startswith('error')][:3])
    got=p.stdout.strip().split('\n')
    if STOPS:
        bad,cut=judge(ms,got); go.cut=getattr(go,'cut',0)+cut
        if bad or p.returncode: return ('STOPPED',len(bad),bad[:3],p.stderr[-300:])
        shutil.rmtree(d); return []
    if got!=want or p.returncode: return ('WRONG',p.returncode,[(k,g,w) for k,(g,w) in enumerate(zip(got,want)) if g!=w][:3],p.stderr[-200:])
    shutil.rmtree(d); return []
if __name__=='__main__':
    a,n=int(sys.argv[1]),int(sys.argv[2]); ok=0
    for s in range(a,a+n):
        b=go(s)
        if b: print('SEED',s,b,flush=True)
        else: ok+=1
    print('ok',ok,'of',n,*(['stopped',getattr(go,'cut',0)] if STOPS else []))
