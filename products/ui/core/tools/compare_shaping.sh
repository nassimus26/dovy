#!/bin/sh
# Compares the shaping of complex scripts with HarfBuzz's, word by word:
#   tools/compare_shaping.sh FONT WORDS
# FONT is a TrueType font without `morx` tables (`hb-subset FONT --unicodes='*'
# --retain-gids --layout-features='*' --layout-scripts='*'
# --drop-tables+=morx,kerx` leaves them out), WORDS a file of one word a line,
# all of one script (`tools/shaping_words.py` writes some). Run it in products/ui/core;
# it needs `hb-shape`, of HarfBuzz 15 where a mark sits on a mark that is
# moved (8.3 places it otherwise). Prints each word that differs, and how
# many do.
set -eu
out=$(mktemp -d)
SHAPING_FONT=$1 SHAPING_WORDS=$2 SHAPING_OUT=$out/ours "${DOVY:-dovy}" test "compared with HarfBuzz" >"$out/log" 2>&1 || { cat "$out/log"; exit 1; }
# HarfBuzz draws an invisible character as a space without width. It is taken
# out here: where hb-shape takes it out, its width stays in the marks' places.
hb="hb-shape --shapers=ot --font-funcs=ot --no-glyph-names --no-clusters"
space=$($hb --no-positions "$1" ' ' | tr -d '[]')
$hb --text-file="$2" "$1" | sed -E "s/([[|])$space(@-?[0-9]+,-?[0-9]+)?\\+0(\\||])/\\1\\3/g; s/([[|])$space(@-?[0-9]+,-?[0-9]+)?\\+0(\\||])/\\1\\3/g; s/\\|+/|/g; s/\\[\\|/[/; s/\\|]/]/" >"$out/theirs"
paste "$2" "$out/theirs" "$out/ours" | awk -F '\t' '$2 != $3 { print $1; print "  HarfBuzz " $2; print "  ours     " $3; n++ } END { printf "%d of %d words differ\n", n, NR }'
