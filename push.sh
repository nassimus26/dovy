#!/usr/bin/env bash
# Commit everything that is not ignored, then rebase on origin/main and push.
# Refuses to commit private files (Claude session transcripts) or any file
# over 50 MB, so a stray big or private file never reaches the public repo.
set -euo pipefail
cd "$(dirname "$0")"

MAX_BYTES=$((50 * 1024 * 1024))
PRIVATE_RE='(^|/)(sessions|sessions-recent)/|\.jsonl$|(^|/)\.deploy\.env$'

git add -A

bad=0
while IFS= read -r -d '' f; do
  if [[ "$f" =~ $PRIVATE_RE ]]; then
    echo "push.sh: refusing private file: $f" >&2; bad=1
  fi
  if [ -f "$f" ] && [ "$(wc -c <"$f")" -gt "$MAX_BYTES" ]; then
    echo "push.sh: refusing file over 50 MB: $f" >&2; bad=1
  fi
done < <(git diff --cached --name-only --diff-filter=AM -z)

# Also check commits that are not pushed yet, in case one slipped in earlier.
if git rev-parse -q --verify origin/main >/dev/null; then
  while IFS= read -r f; do
    [ -n "$f" ] && [[ "$f" =~ $PRIVATE_RE ]] && { echo "push.sh: unpushed commit holds private file: $f" >&2; bad=1; }
  done < <(git log --format= --name-only --diff-filter=AM origin/main..HEAD | sort -u)
fi

if [ "$bad" -ne 0 ]; then
  git reset -q
  echo "push.sh: nothing committed or pushed. Remove or ignore those files first." >&2
  exit 1
fi

if ! git diff --cached --quiet; then
  git commit -m "${1:-a}"
fi
git pull --rebase=merges
git push
