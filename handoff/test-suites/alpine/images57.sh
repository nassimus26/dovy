# the servers' part of release.yml's `images` job, amd64 only, into a local registry
set -e; cd /home/user/musl/src; mkdir -p ic; cp tools/packaging/server.Dockerfile ic/; cp dist/dovy-db-linux-x64.tar.gz dist/dovy-cache-linux-x64.tar.gz dist/dovy-stream-linux-x64.tar.gz ic/
docker run -d --rm --network host --name reg -e REGISTRY_HTTP_ADDR=127.0.0.1:5999 registry:2 >/dev/null; sleep 2
docker buildx use default
R=localhost:5999/n; version=0.5.7
image() { docker buildx build ic --file ic/server.Dockerfile --platform linux/amd64 --build-arg VERSION=$version --build-arg NAME=$1 --build-arg "DESCRIPTION=$2" --target $1 --tag $R/$1:$version --tag $R/$1:latest --push -q; }
image dovy-db "Dovy-DB: x"; image dovy-cache "Dovy-Cache: x"
grep -q ' AS dovy-stream$' ic/server.Dockerfile; image dovy-stream "Dovy-Stream: x"
docker run --rm $R/dovy-db:$version --version
docker run -d --rm --network host --name br $R/dovy-stream:$version; sleep 3; docker logs br 2>&1 | tail -3
/home/user/venv/bin/python - <<'P'
from confluent_kafka import Producer, Consumer
p=Producer({'bootstrap.servers':'localhost:9092'}); p.produce('t',b'hello'); print('left',p.flush(15))
c=Consumer({'bootstrap.servers':'localhost:9092','group.id':'g','auto.offset.reset':'earliest'}); c.subscribe(['t']); m=c.poll(20); print(m and (m.error() or m.value()))
P
curl -s localhost:9308/metrics | grep -c '^dovystream_'; docker stop -t 3 br; docker run --rm --entrypoint /usr/local/bin/dovy-stream $R/dovy-stream:latest --help 2>&1 | head -1; echo IMAGES ok
