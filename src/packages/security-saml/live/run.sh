#!/bin/sh
# The live test of security_saml, against an identity provider made with
# pysaml2 and xmlsec1, in a container:
#     src/packages/security-saml/live/run.sh [DOVY]
# SAML_IMAGE names an image already built, instead of building one.
set -e
here=$(cd "$(dirname "$0")" && pwd)
dovy=${1:-dovy}
work=$(mktemp -d)
name=dovy-saml-live-$$
trap 'docker rm -f $name > /dev/null 2>&1; rm -rf "$work"' EXIT
image=${SAML_IMAGE:-}
if [ -z "$image" ]; then
    image=dovy-saml-live
    docker build -q -t $image "$here/server" > /dev/null
fi
for one in idp sp other; do
    openssl req -x509 -newkey rsa:2048 -nodes -keyout "$work/$one.key" -out "$work/$one.pem" -days 2 -subj "/CN=Live test $one" 2> /dev/null
    openssl pkcs8 -topk8 -nocrypt -in "$work/$one.key" -outform DER -out "$work/$one.der"
done
chmod 755 "$work" && chmod 644 "$work"/*
docker run -d --name $name -p 127.0.0.1::8080 -v "$work:/keys:ro" $image > /dev/null
export SAML_KEYS="$work" SAML_PORT=$(docker port $name 8080 | head -1 | sed 's/.*://')
for _ in $(seq 60); do
    if curl -s -o /dev/null "http://127.0.0.1:$SAML_PORT/"; then break; fi
    sleep 0.5
done
cd "$here"
if "$dovy" run . > "$work/out" 2> "$work/err" && diff "$here/expected.txt" "$work/out"; then
    echo "security_saml: the live test passes"
else
    cat "$work/out" "$work/err"
    docker logs $name 2>&1 | tail -20
    exit 1
fi
