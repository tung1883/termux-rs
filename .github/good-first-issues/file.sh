#!/usr/bin/env bash
# Create the starter issues on the current repository's GitHub remote (needs `gh auth login`). Run once.
set -euo pipefail
cd "$(dirname "$0")"
gh label create "good first issue" --color 7057ff --description "Good for newcomers" 2>/dev/null || true
gh label create "help wanted" --color 008672 --description "Extra attention is needed" 2>/dev/null || true
for area in render core android docs ci input; do gh label create "area: $area" --color ededed 2>/dev/null || true; done
for f in [0-9]*.md; do
  title=$(sed -n 's/^title: //p' "$f" | head -1)
  labels=$(sed -n 's/^labels: //p' "$f" | head -1)
  body=$(mktemp)
  awk 'BEGIN{n=0} /^---$/{n++; next} n>=2{print}' "$f" > "$body"
  gh issue create --title "$title" --label "$labels" --body-file "$body"
  rm -f "$body"
done
