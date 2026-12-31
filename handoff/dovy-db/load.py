import sys,time,json
sys.path.insert(0,'/tmp/w/w57/bench/search')
src=open('/tmp/w/w57/bench/search/run.py').read().replace("\nmain()\n","\n")
exec(src)
kind=sys.argv[1]; n=int(sys.argv[2]) if len(sys.argv)>2 else 0
docs=[]
for l in open('/tmp/w/fiqa/corpus.jsonl'):
    d=json.loads(l); docs.append((int(d["_id"]),d["text"].replace("\0"," ")))
if n: docs=docs[:n]
p=Pg('127.0.0.1',5432)
p.query("drop table if exists d")
p.query("create table d (id integer primary key, body text"+(", tsv tsvector generated always as (to_tsvector('english', body)) stored)" if kind=="gin" else ")"))
if kind!="plain": p.query("create index d_i on d using "+("gin (tsv)" if kind=="gin" else "search (body) with (analyzer = english)"))
t=time.perf_counter()
for i in range(0,len(docs),500): p.query("insert into d (id, body) values "+",".join(f"({d},{lit(x)})" for d,x in docs[i:i+500]))
t=time.perf_counter()-t
print(kind,"load_s",round(t,2),"docs/s",round(len(docs)/t))
