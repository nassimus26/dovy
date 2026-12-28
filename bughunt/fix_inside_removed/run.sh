#!/bin/sh
# run.sh COMPILER: fixes a copy of the program, prints it and runs it
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
mkdir "$work/src"
cp "$here/dovy.toml" "$work/"
cp "$here/main.dovy" "$work/src/main.dovy"
cd "$work" || exit 1
"${1:-dovy}" fix --compiles
sed -n '/^pub fun start/,$p' src/main.dovy
"${1:-dovy}" run
