# usage: build_at.sh SHA [programs for callgrind]
. /opt/bench-env.sh
cd /opt/w/bis && s=$(git rev-parse --short=7 $1) && git checkout -q --detach $s || exit 1
if [ ! -x /opt/c/dovy-$s ]; then
  touch crates/*/src/lib.rs crates/dovy_cli/src/main.rs crates/*/build.rs
  cargo build --release -p dovy_cli > /opt/m/build-$s.log 2>&1 || { echo "build failed $s"; exit 1; }
  cp target/release/dovy /opt/c/dovy-$s
fi
[ -n "$2" ] && python3 /opt/m/bin/irone.py /opt/c/dovy-$s /opt/m/bis/$s --jobs 4 --only "$2" > /opt/m/bis-ir-$s.log 2>&1
echo "$s $(cat /opt/m/bis/$s/ir.json 2>/dev/null | tr -d '\n ')"
