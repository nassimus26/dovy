#!/bin/sh
# compatibility.sh DIRECTORY COMPILER: runs DIRECTORY/client.dovy with
# DIRECTORY/old.dovy as the package `lib`, asks what changes in new.dovy, then
# compiles the same client with new.dovy.
here=$(cd "$1" && pwd); dovy=$2; d=$(mktemp -d); mkdir -p "$d/lib/src" "$d/app/src"
printf '[package]\nname = "lib"\nversion = "1.0.0"\n' > "$d/lib/dovy.toml"
printf '[package]\nname = "app"\nversion = "1.0.0"\n\n[dependencies]\nlib = { path = "../lib" }\n' > "$d/app/dovy.toml"
printf 'target\n.dovy-build\n' > "$d/lib/.gitignore"
cp "$here/old.dovy" "$d/lib/src/lib.dovy"; cp "$here/client.dovy" "$d/app/src/main.dovy"
cd "$d/lib" || exit 1
git init -q; git add .; git -c user.name=a -c user.email=a@b commit -qm 1.0.0; git tag v1.0.0
echo "the client with 1.0.0:"; (cd ../app && "$dovy" run)
cp "$here/new.dovy" src/lib.dovy
echo "check --compatibility 1.0.0:"; "$dovy" check --compatibility 1.0.0
echo "the client with the new version:"; (cd ../app && "$dovy" run)
