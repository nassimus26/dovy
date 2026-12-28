#!/bin/sh
# run.sh DOVY: a package whose trait method loses its default body.
set -e
D=$(mktemp -d)
cd "$D"
mkdir src
printf '[package]\nname = "shapes"\nversion = "1.0.0"\n' > dovy.toml
cat > src/lib.dovy <<'END'
pub trait Shape {
    fun sides(): Int = 4
}
END
git init -q
git add .
git -c user.name=a -c user.email=a@b commit -qm 1.0.0
git tag v1.0.0
sed -i.old 's/ = 4//' src/lib.dovy
rm src/lib.dovy.old
cat src/lib.dovy
"$1" check --compatibility 1.0.0
