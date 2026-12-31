#!/bin/sh
# Compares the shaping of complex scripts with HarfBuzz's, word by word:
#   tools/compare_shaping.sh FONT WORDS
# FONT is a TrueType font without `morx` tables (`hb-subset FONT --unicodes='*'
# --retain-gids --layout-features='*' --layout-scripts='*'
# --drop-tables+=morx,kerx` leaves them out), WORDS a file of one word a line,
# all of one script (`tools/shaping_words.py` writes some). Run it in ui/core;
# it needs `hb-shape`. Prints each word that differs, and how many do.
set -eu
out=$(mktemp -d)
SHAPING_FONT=$1 SHAPING_WORDS=$2 SHAPING_OUT=$out/ours "${DOVY:-dovy}" test "compared with HarfBuzz" >"$out/log" 2>&1 || { cat "$out/log"; exit 1; }
hb-shape --shapers=ot --font-funcs=ot --no-glyph-names --no-clusters --remove-default-ignorables --text-file="$2" "$1" >"$out/theirs"
paste "$2" "$out/theirs" "$out/ours" | awk -F '\t' '$2 != $3 { print $1; print "  HarfBuzz " $2; print "  ours     " $3; n++ } END { printf "%d of %d words differ\n", n, NR }'
