# run.sh NAME CMD... : in rust:alpine, sources at /src, this machine's clang and perl beside
N=$1; shift
docker run --rm --name $N --network host --cpuset-cpus 0,1 -v /:/host:ro -v /usr/lib64:/lib64:ro -v /usr/lib/x86_64-linux-gnu:/lib/x86_64-linux-gnu:ro -v /usr/lib/llvm-18:/usr/lib/llvm-18:ro -v /home/user/musl/bin:/hb:ro -v /home/user/musl/src:/src -v /root/.cargo/registry:/usr/local/cargo/registry -e DOVY_NO_APK=1 -w /src rust:1-alpine sh -c 'export PATH=/hb:$PATH; exec "$@"' sh "$@"
