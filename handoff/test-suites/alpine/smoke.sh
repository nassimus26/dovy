# the step "The servers start on an empty image" of release.yml, arch x64
cd /home/user/musl/src; rm -rf ctx
set -e
for name in dovy-db dovy-cache dovy-stream dovy-serve; do
 mkdir -p "ctx/$name" && tar -xzf "dist/$name-linux-x64.tar.gz" -C "ctx/$name" --strip-components 1
 printf 'FROM scratch\nCOPY %s /s\nENTRYPOINT ["/s"]\n' "$name" > "ctx/$name.Dockerfile"
 docker build -q -t "smoke-$name" -f "ctx/$name.Dockerfile" "ctx/$name"
 out="$(docker run --rm "smoke-$name" --help 2>&1)" || true
 echo "$name: $(printf '%s\n' "$out" | head -n 1)"
 printf '%s\n' "$out" | grep -qiE 'usage|unknown option'
done; echo SMOKE ok
