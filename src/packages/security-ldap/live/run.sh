#!/bin/sh
# The live test of security_ldap, against OpenLDAP in a container:
#     src/packages/security-ldap/live/run.sh [DOVY]
# LDAP_IMAGE names an image that already has slapd, instead of building one.
set -e
here=$(cd "$(dirname "$0")" && pwd)
dovy=${1:-dovy}
work=$(mktemp -d)
name=dovy-ldap-live-$$
trap 'docker rm -f $name > /dev/null 2>&1; rm -rf "$work"' EXIT
image=${LDAP_IMAGE:-}
if [ -z "$image" ]; then
    image=dovy-ldap-live
    docker build -q -t $image "$here/server" > /dev/null
fi
cd "$work"
printf 'basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\n' > ca.ext
printf 'subjectAltName=DNS:localhost\nextendedKeyUsage=serverAuth\n' > server.ext
for one in ca other; do
    openssl req -newkey rsa:2048 -nodes -keyout $one.key -out $one.csr -subj "/CN=Live test $one" 2> /dev/null
    openssl x509 -req -in $one.csr -signkey $one.key -days 2 -extfile ca.ext -out $one.pem 2> /dev/null
done
openssl req -newkey rsa:2048 -nodes -keyout server.key -out server.csr -subj "/CN=localhost" 2> /dev/null
openssl x509 -req -in server.csr -CA ca.pem -CAkey ca.key -CAcreateserial -days 2 -extfile server.ext -out server.pem 2> /dev/null
chmod 755 . && chmod 644 server.key
docker run -d --name $name --entrypoint sh -p 127.0.0.1::389 -p 127.0.0.1::636 -v "$work:/tls:ro" -v "$here/server/start.sh:/start.sh:ro" $image /start.sh > /dev/null
for _ in $(seq 60); do
    if docker logs $name 2>&1 | grep -q "slapd starting"; then break; fi
    sleep 0.5
done
export LDAP_PORT=$(docker port $name 389 | head -1 | sed 's/.*://') LDAPS_PORT=$(docker port $name 636 | head -1 | sed 's/.*://') LDAP_CA="$work/ca.pem" LDAP_OTHER_CA="$work/other.pem"
cd "$here"
if "$dovy" run . > "$work/out" 2>&1 && diff "$here/expected.txt" "$work/out"; then
    echo "security_ldap: the live test passes"
else
    cat "$work/out"
    docker logs $name 2>&1 | tail -20
    exit 1
fi
