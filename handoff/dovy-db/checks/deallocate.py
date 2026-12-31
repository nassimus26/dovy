"""python3 deallocate.py PORT PGPORT: 250 different prepared statements on one
connection of psycopg 3, and rollbacks, after which it drops them by itself; then deallocate and
discard in each state of a transaction, the same answers as PostgreSQL's."""
import sys, psycopg
from psycopg import errors
seen = []
for port, user in ((int(sys.argv[1]), 'postgres'), (int(sys.argv[2]), 'postgres')):
    out = []
    c = psycopg.connect(host='127.0.0.1', port=port, user=user, dbname='postgres', sslmode='disable', autocommit=True)
    for again in range(2):
        for i in range(250):
            for _ in range(7 if i % 10 == 0 else 6):
                assert c.execute(f'select {i} + %s::int', (i,)).fetchone()[0] == 2 * i
    with c.pipeline():
        cur = [c.execute(f'select {i} - %s::int', (1,), prepare=True) for i in range(130)]
    assert [x.fetchone()[0] for x in cur] == [i - 1 for i in range(130)]
    with c.transaction():
        for i in range(120): c.execute(f'select {i} * %s::int', (1,), prepare=True)
    c.close()
    c = psycopg.connect(host='127.0.0.1', port=port, user=user, dbname='postgres', sslmode='disable')
    for _ in range(3):
        for i in range(8): c.execute('select %s::int', (i,))
        c.rollback()
    c.close()
    c = psycopg.connect(host='127.0.0.1', port=port, user=user, dbname='postgres', sslmode='disable', autocommit=True, prepare_threshold=None)
    P = c.pgconn
    def q(s):
        r = P.exec_(s.encode()); out.append((s, r.command_status.decode() if r.command_status else '', (r.error_field(psycopg.pq.DiagnosticField.SQLSTATE) or b'').decode()))
    def x(s, name=b''):
        r = P.exec_params(s.encode(), []); out.append(('x ' + s, r.command_status.decode() if r.command_status else '', (r.error_field(psycopg.pq.DiagnosticField.SQLSTATE) or b'').decode()))
    def ask(name):
        r = P.exec_prepared(name, []); out.append((name, r.ntuples, (r.error_field(psycopg.pq.DiagnosticField.SQLSTATE) or b'').decode()))
    def make(name): P.prepare(name, b'select 1')
    for run in (q, x):
        for n in (b'a', b'b', b'C d', b'e"f', b'g'): make(n)
        for s in ('deallocate A', 'deallocate a', 'deallocate prepare b', 'deallocate "C d"', 'deallocate c', 'DEALLOCATE PREPARE "e""f"', 'deallocate', 'deallocate a b', 'deallocate 1', "deallocate 'g'"): run(s)
        for n in (b'a', b'b', b'C d', b'e"f', b'g'): ask(n)
        run('begin'); run('deallocate g'); run('rollback'); ask(b'g')
        make(b'h'); make(b'i')
        run('begin'); run('selec'); run('deallocate h'); run('deallocate all'); run('discard all'); run('rollback'); ask(b'h')
        run('begin'); run('discard all'); run('rollback'); ask(b'i')
        run('begin'); run('deallocate all'); run('commit'); ask(b'i')
        make(b'j'); run('discard plans'); run('discard temp'); run('discard temporary'); run('discard sequences'); ask(b'j')
        run("set lock_timeout = '5s'"); run('discard all'); ask(b'j')
        out.append(c.execute('show lock_timeout').fetchone()[0])
        run('discard'); run('discard x')
    make(b'k'); q('select 1; discard all'); ask(b'k'); q('select 1; deallocate k'); ask(b'k')
    seen.append(out); c.close()
bad = [(a, b) for a, b in zip(*seen) if a != b]
for a, b in bad: print('DIFFERENT', a, b)
print('deallocate:', len(seen[0]), 'answers,', len(bad), 'different')
