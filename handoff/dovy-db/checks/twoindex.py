"""python3 twoindex.py SEED ROUNDS PORT [PORT ...]: conditions on several indexed
columns, in a table with indexes and in one without, on one server or on the
nodes of a cluster: both must give the same rows, inside a transaction too."""
import random, sys, psycopg, time
rng = random.Random(int(sys.argv[1])); rounds = int(sys.argv[2])
C = [psycopg.connect(host='127.0.0.1', port=int(p), user='u', dbname='u', sslmode='disable', autocommit=True, prepare_threshold=None) for p in sys.argv[3:]]
def ex(c, q):
    for _ in range(400):
        try: return c.execute(q)
        except psycopg.errors.SerializationFailure: time.sleep(.01)
        except psycopg.errors.ConnectionException: time.sleep(.05)
    raise SystemExit('gave up: ' + q[:200])
for t in ('ixa', 'ixb'):
    ex(C[0], f'drop table if exists {t}')
    ex(C[0], f'create table {t} (id text primary key, a int, b text, c int, n int)')
for col in 'abc': ex(C[0], f'create index ixa_{col} on ixa ({col})')
live = {}
def val(col):
    if rng.random() < .05: return 'null'
    # a: few values with many rows, b: some, c: nearly one a row
    return {'a': lambda: str(rng.choice([0, 0, 0, 0, 0, 0, 1, 2])), 'b': lambda: "'s%d'" % rng.randrange(12), 'c': lambda: str(rng.randrange(900))}[col]()
def write():
    k = rng.random()
    if k < .5 or len(live) < 200:
        n = rng.choice([1, 3, 150])
        rows = {f'k{rng.randrange(10**7)}': (val('a'), val('b'), val('c'), rng.randrange(100)) for _ in range(n)}
        rows = {i: v for i, v in rows.items() if i not in live}
        if not rows: return []
        live.update(rows)
        s = ', '.join(f"('{i}', {v[0]}, {v[1]}, {v[2]}, {v[3]})" for i, v in rows.items())
        return [f'insert into %s values {s}']
    if k < .8:
        col = rng.choice('abc')
        return [f"update %s set {col} = {val(col)}, n = n + 1 where id = '{rng.choice(list(live))}'"]
    if k < .9: return [f"update %s set b = {val('b')} where {cond()}"]
    i = rng.choice(list(live)); del live[i]
    return [f"delete from %s where id = '{i}'"]
def cond():
    out = []
    for col in rng.sample('abc', rng.choice([1, 2, 2, 3])):
        if rng.random() < .25: out.append(f"{col} in ({', '.join(val(col) for _ in range(3))})")
        else: out.append(rng.choice([f'{col} = {val(col)}', f'{col} = {val(col)}', f'{val(col)} = {col}']))
    if rng.random() < .2: out.append('n < 50')
    return ' and '.join(out)
asked = found = 0
def check(c, r):
    global asked, found
    w = cond()
    for q in (f'select id, a, b, c, n from %s where {w} order by id', f'select count(*), sum(n), min(id) from %s where {w}'):
        x, y = (ex(c, q % t).fetchall() for t in ('ixa', 'ixb'))
        asked += 1; found += len(x)
        if x != y: raise SystemExit(f'round {r}: DIFFERENT {len(x)} {len(y)}: {q}\n{x[:3]}\n{y[:3]}')
for r in range(rounds):
    c = rng.choice(C)
    whole = rng.random() < .3
    kept = dict(live); undo = whole and rng.random() < .3
    while True:
        mark = rng.getstate(); before = dict(live)
        try:
            if whole:
                c.execute('begin')
                for _ in range(3):
                    for q in write():
                        for t in ('ixa', 'ixb'): c.execute(q % t)
                    w = cond()
                    x, y = (c.execute(f'select id, a, b, c, n from {t} where {w} order by id').fetchall() for t in ('ixa', 'ixb'))
                    asked += 1; found += len(x)
                    if x != y: raise SystemExit(f'round {r}, in a transaction: DIFFERENT {len(x)} {len(y)}: {w}')
                c.execute('rollback' if undo else 'commit')
                if undo: live.clear(); live.update(kept)
            else:
                for q in write():
                    for t in ('ixa', 'ixb'): ex(c, q % t)
            break
        except psycopg.errors.SerializationFailure:
            if whole: c.execute('rollback')
            rng.setstate(mark); live.clear(); live.update(before)
    check(rng.choice(C), r)
print(f'twoindex: {rounds} rounds, {asked} questions, {found} rows, {len(live)} live, 0 different')
