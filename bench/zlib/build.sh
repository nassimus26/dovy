#!/bin/sh
# Copyright (c) 2026 Nassim MOUALEK
# SPDX-License-Identifier: MIT OR Apache-2.0
# build.sh DOVY TRAINING OUT: the program of dovy/ for this processor, with a
# profile made on the files of TRAINING, as the other libraries are built.
set -eu
here=$(dirname "$(realpath "$0")")
dovy=$(realpath "$1") training=$(realpath "$2") out=$(realpath "$3") work=$(mktemp -d)
cd "$here/dovy"
rm -rf target/pgo
"$dovy" build --release --cpu native --pgo record -o "$work/record" .
files=$(find "$training" -type f)
for level in 1 2 3 4 5 6 7 8 9; do
  set --
  for file in $files; do set -- "$@" "$(stat -c %s "$file")" "$file"; done
  "$work/record" compress-zlib $level "$work/packed" "$@" > "$work/lengths"
  # What it wrote, cut into the files again, is decompressed.
  python3 - "$work" "$@" > "$work/list" <<'P'
import sys
work, pairs = sys.argv[1], sys.argv[2:]
data = open(work + "/packed", "rb").read()
at = 0
for i, line in enumerate(open(work + "/lengths")):
    n = int(line.split()[1])
    open(f"{work}/{i}.z", "wb").write(data[at:at + n])
    at += n
    print(pairs[2 * i], f"{work}/{i}.z")
P
  "$work/record" decompress-zlib 0 "$work/packed" $(cat "$work/list") > /dev/null
done
"$dovy" build --release --cpu native --pgo target/pgo -o "$out" .
rm -rf "$work"
