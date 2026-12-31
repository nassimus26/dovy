# cg.sh BIN PATH : instructions for each request, by function (two runs of Cachegrind, subtracted)
cat > /tmp/cgc.py <<'P'
import socket,sys
port,p,n=int(sys.argv[1]),sys.argv[2],int(sys.argv[3]); cs=[socket.create_connection(('127.0.0.1',port)) for _ in range(40)]
rq=(f"GET {p} HTTP/1.1\r\nHost: 127.0.0.1:18600\r\n\r\n").encode()
for i in range(n):
    for c in cs: c.sendall(rq)
    for c in cs:
        d=b''
        while b'}' not in d and b']' not in d: d+=c.recv(65536)
P
one(){ PORT=$4 DB_PORT=15433 valgrind --tool=callgrind --dump-instr=yes --callgrind-out-file=/tmp/cli.$3 --main-stacksize=8000000 $1 >/tmp/cg.log.$3 2>&1 & local v=$!
sleep 5; python3 /tmp/cgc.py $4 $2 $3; sleep .3; kill -TERM $v; for k in 1 2 3 4 5 6 7 8 9 10 11 12; do kill -0 $v 2>/dev/null || break; sleep .5; done; kill -9 $v 2>/dev/null; }
one $1 $2 50 18630 & one $1 $2 250 18631 & wait
