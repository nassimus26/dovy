# A database behind a slow connection: python3 slow.py 5545 5432 3
# slow.py PORT TO MS: a server at PORT that passes everything on to TO, MS later.
import asyncio,sys
P,T,D=int(sys.argv[1]),int(sys.argv[2]),float(sys.argv[3])/1000
async def pipe(r,w):
    try:
        while b:=await r.read(65536):
            await asyncio.sleep(D); w.write(b); await w.drain()
    except OSError: pass
    w.close()
async def one(r,w):
    a,b=await asyncio.open_connection('127.0.0.1',T); await asyncio.gather(pipe(r,b),pipe(a,w))
async def main():
    s=await asyncio.start_server(one,'127.0.0.1',P); await s.serve_forever()
asyncio.run(main())
