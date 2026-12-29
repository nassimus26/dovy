#!/usr/bin/env bash
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
#
# Gate 2 of chapter 27.9 for one change, without a machine kept for it: two
# compilers build the same benchmarks and are timed one after the other on
# the machine at hand, whichever it is, so its speed does not matter. A
# shared machine also changes its speed while it runs, so a benchmark that
# looks slower is timed again, the two compilers in turn, then built in one
# part, and counts only when it is slower each time.
#
#   bench/gate.sh BEFORE AFTER [bench-gate options, such as --filter sort]
#
# BEFORE and AFTER are two `dovy` commands. Prints the report of each run and
# fails when a benchmark has become slower.
set -u
before=$1
after=$2
shift 2
suite=$(cd "$(dirname "$0")" && pwd)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT

"$before" bench-gate --suite "$suite" --save "$out/before" "$@" > "$out/first.txt" || { cat "$out/first.txt"; exit 1; }
"$after" bench-gate --suite "$suite" --baseline "$out/before" "$@" | tee "$out/second.txt"
[ "${PIPESTATUS[0]}" = 0 ] || exit 1
slower=$(sed -n 's/^\([a-z][^ ]*\) .*: REGRESSION$/\1/p' "$out/second.txt" | grep -v '^suite$')

# Times $1 with the two compilers in turn, and says whether the new one is
# slower: both its best run and its best quarter.
in_turn() {
  rm -f "$out"/before.[1-4] "$out"/after.[1-4]
  for round in 1 2 3 4; do
    case $round in
      1 | 4) dovy=$after side=after ;;
      *) dovy=$before side=before ;;
    esac
    "$dovy" bench-gate --suite "$suite" --filter "$1" --save "$out/$side.$round" > /dev/null || exit 1
  done
  python3 - "$1" "$out"/before.[1-4] -- "$out"/after.[1-4] << 'END'
import json, sys
name, files = sys.argv[1], sys.argv[2:]
def times(paths):
    return sorted(t for p in paths for t in json.load(open(p))["benches"][name]["dovy"])
cut = files.index("--")
before, after = times(files[:cut]), times(files[cut + 1:])
best = after[0] / before[0] - 1
quarter = after[len(after) // 4] / before[len(before) // 4] - 1
print(f"{name}: best run {best:+.1%}, best quarter {quarter:+.1%}")
sys.exit(0 if min(best, quarter) > 0.03 else 1)
END
}

still=
for name in $slower; do
  echo
  echo "$name again, the two compilers in turn:"
  in_turn "$name" || continue
  # The same machine code gains or loses up to a tenth by its place in the
  # program, which moves with the parts that a build is split into. Built in
  # one part, a change of the code itself stays.
  echo "$name built in one part (DOVY_UNITS=1):"
  export DOVY_UNITS=1
  if in_turn "$name"; then
    still="$still $name"
  fi
  unset DOVY_UNITS
done
if [ -n "$still" ]; then
  echo "slower than before, each time:$still"
  exit 1
fi
echo "no benchmark is slower than before"
