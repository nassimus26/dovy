#!/bin/sh
# Publishes a copy of Dovy's documentation on GitHub Pages, at
# https://dovy-cc.github.io/, free. The original stays on dovy.cc:
#
#   - the root page sends visitors to https://dovy.cc/;
#   - docs/, spec/ and tutorials/ are copied from site/ as they are, and each
#     page keeps its <link rel="canonical"> to dovy.cc, so search engines
#     count the copy as dovy.cc's and the two never compete;
#   - a link to any other page of the site goes to dovy.cc.
#
#   tools/site/github-pages.sh          build and push
#   tools/site/github-pages.sh --dry    build into target/github-pages only
#
# Needs the GitHub organization dovy-cc and push access to its repository
# dovy-cc.github.io (created by this script the first time, through gh).
set -eu
cd "$(dirname "$0")/../.."
ORG="${PAGES_ORG:-dovy-cc}"
REPO="$ORG.github.io"
out=target/github-pages
rm -rf "$out"
mkdir -p "$out"

cp -R site/docs site/spec site/tutorials "$out/"
cp site/style.css site/common.js site/search.js site/code-hints.js "$out/" 2>/dev/null || true
mkdir -p "$out/img"
cp site/img/dovy-favicon* site/img/dovy-logo* "$out/img/" 2>/dev/null || true

# Links that leave the three folders go to dovy.cc.
python3 - "$out" <<'EOF'
import os, re, sys
out = sys.argv[1]
kept = ('docs/', 'spec/', 'tutorials/', 'img/', 'style.css', 'common.js', 'search.js', 'code-hints.js')
def fix(m):
    attr, path = m.group(1), m.group(2)
    rest = path[3:]
    if rest.startswith(kept):
        return m.group(0)
    return f'{attr}="https://dovy.cc/{rest}"'
for folder in ('docs', 'spec', 'tutorials'):
    for root, _, files in os.walk(os.path.join(out, folder)):
        for f in files:
            if f.endswith('.html'):
                p = os.path.join(root, f)
                s = open(p, encoding='utf-8').read()
                s = re.sub(r'(href|src)="(\.\./[^"]*)"', fix, s)
                open(p, 'w', encoding='utf-8').write(s)
EOF

cat > "$out/index.html" <<'EOF'
<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>Dovy programming language: documentation</title>
<link rel="canonical" href="https://dovy.cc/">
<meta name="description" content="Dovy: write it like Python or Kotlin, run it faster than Rust, ship it as one file. The documentation, the specification and the tutorials.">
<meta http-equiv="refresh" content="0; url=https://dovy.cc/">
</head>
<body>
<p>Dovy lives at <a href="https://dovy.cc/">dovy.cc</a>. Read here:
<a href="docs/index.html">the documentation</a>,
<a href="spec/index.html">the specification</a> and
<a href="tutorials/index.html">the tutorials</a>.</p>
</body>
</html>
EOF
cp site/robots.txt "$out/robots.txt" 2>/dev/null || printf 'User-agent: *\nAllow: /\n' > "$out/robots.txt"
touch "$out/.nojekyll"

[ "${1:-}" = --dry ] && { echo "Built $out"; exit 0; }

gh repo view "$ORG/$REPO" >/dev/null 2>&1 \
    || gh repo create "$ORG/$REPO" --public --description "Dovy's documentation, mirrored from dovy.cc" --homepage https://dovy.cc
cd "$out"
git init -q -b main
git add -A
git -c user.name="$(git -C ../.. config user.name)" -c user.email="$(git -C ../.. config user.email)" \
    commit -q -m "Documentation from dovy.cc, $(git -C ../.. rev-parse --short HEAD)"
git push -q --force "git@github.com:$ORG/$REPO.git" main
# Pages from the main branch, once.
gh api "repos/$ORG/$REPO/pages" >/dev/null 2>&1 \
    || gh api -X POST "repos/$ORG/$REPO/pages" -f 'source[branch]=main' -f 'source[path]=/' >/dev/null 2>&1 || true
echo "Published: https://$REPO/"
