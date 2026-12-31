import socket,sys
H="Host: 127.0.0.1\r\nUser-Agent: Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36\r\nAccept: application/json, text/plain, */*\r\nAccept-Encoding: gzip, deflate, br, zstd\r\nAccept-Language: en-US,en;q=0.9,fr;q=0.8\r\nReferer: http://127.0.0.1/app/index.html\r\nCookie: session=0123456789abcdef0123456789abcdef; theme=dark\r\nSec-Fetch-Mode: cors\r\n"
B="{\"id\":3,\"name\":\"Bob\",\"email\":\"b@x.org\",\"tags\":[\"q\",\"r\"]}"
RQ={"big":"GET /big HTTP/1.1\r\nHost: a\r\n\r\n","small":"GET /json HTTP/1.1\r\nHost: a\r\n\r\n","head":"GET /json HTTP/1.1\r\n"+H+"\r\n","param":"GET /users/17 HTTP/1.1\r\nHost: a\r\n\r\n","post":"POST /users HTTP/1.1\r\nHost: a\r\nContent-Type: application/json\r\nContent-Length: %d\r\n\r\n%s"%(len(B),B)}
RQ={k:v.encode() for k,v in RQ.items()}
port,p,n=int(sys.argv[1]),sys.argv[2],int(sys.argv[3]); import ssl; X=ssl._create_unverified_context(); cs=[X.wrap_socket(socket.create_connection(('127.0.0.1',port))) for _ in range(40)]; [c.do_handshake() for c in cs]
rq=RQ[p]
for i in range(n):
    for c in cs: c.sendall(rq)
    for c in cs:
        d=b''
        while (len(d)<100000 if p=="big" else b"}" not in d): d+=c.recv(65536)
