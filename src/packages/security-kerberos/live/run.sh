#!/bin/sh
# The live test of security_kerberos, against two realms of MIT Kerberos and
# their clients in a container:
#     src/packages/security-kerberos/live/run.sh [DOVY]
# KERBEROS_IMAGE names an image already built, instead of building one.
set -e
here=$(cd "$(dirname "$0")" && pwd)
dovy=${1:-dovy}
work=$(mktemp -d)
name=dovy-kerberos-live-$$
trap 'docker rm -f $name > /dev/null 2>&1; rm -rf "$work"' EXIT
image=${KERBEROS_IMAGE:-}
if [ -z "$image" ]; then
    image=dovy-kerberos-live
    docker build -q -t $image "$here/server" > /dev/null
fi
chmod 777 "$work"
docker run -d --name $name --add-host host.docker.internal:host-gateway -v "$work:/work" $image > /dev/null
for _ in $(seq 120); do
    if [ -e "$work/ready" ]; then break; fi
    sleep 0.5
done
cd "$here"
export KERBEROS_WORK="$work" KRB5_CONFIG="$work/krb5.conf"
printf '[libdefaults]\n' > "$work/krb5.conf"
fail() {
    cat "$work/out" "$work/err"
    docker logs $name 2>&1 | tail -20
    exit 1
}
"$dovy" run . > "$work/out" 2> "$work/err" || fail
# Without the library's own memory of requests, the program's is left.
KRB5RCACHENAME=none: "$dovy" run . -- again >> "$work/out" 2>> "$work/err" || fail
# Again, by clocks that may differ by a second only: what was sent before
# has grown old.
sleep 4
printf '[libdefaults]\n    clockskew = 1\n' > "$work/krb5.conf"
"$dovy" run . -- late >> "$work/out" 2>> "$work/err" || fail
diff "$here/expected.txt" "$work/out" || fail
echo "security_kerberos: the live test passes"
