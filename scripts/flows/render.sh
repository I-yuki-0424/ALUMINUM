#!/usr/bin/env bash
# scripts/flows/render.sh [--png DIR] [NAME...] | --check     docs/flows/**/*.mmd (Mermaid, for LLMs) -> the .svg next to each (for humans); docs/flows/README.md
#   (no option)  renders every diagram whose .svg does not match its source; NAME (sim/tick) renders those only, matching or not
#   --png DIR    also writes DIR/<name with - for />.png of what it renders, to look at
#   --check      renders nothing, needs no docker: exit 1 when an .svg is missing, has no source, or was made from another source, configuration or version
# Each .svg ends with a comment: the sha256 of its source and of the renderer (mermaid.json and the pinned version). mermaid-cli is installed once into
# $FLOWS_CACHE (default ~/.cache/aip-flows) in a container (the only step with network); the rendering container has none.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
DOC=$HERE/docs/flows; CONF=$HERE/scripts/flows/mermaid.json
VERSION=11.12.0; IMG=${FLOWS_IMG:-mcr.microsoft.com/playwright:v1.64.0-noble}; CACHE=${FLOWS_CACHE:-$HOME/.cache/aip-flows}/mermaid-cli-$VERSION
check=0; png=; names=()
while [ $# -gt 0 ]; do case $1 in
  --check) check=1;; --png) png=${2:?--png DIR}; shift;; -*) sed -n '2,7p' "$0" >&2; exit 2;; *) names+=("${1%.mmd}");; esac; shift; done

tool=$({ cat "$CONF"; echo "$VERSION"; } | sha256sum | cut -c1-16)
stamp() { echo "<!-- source-sha256: $(sha256sum < "$DOC/$1.mmd" | cut -d' ' -f1) renderer: $tool -->"; }
fresh() { [ -f "$DOC/$1.svg" ] && [ "$(tail -n 1 "$DOC/$1.svg")" = "$(stamp "$1")" ]; }
mapfile -t all < <(cd "$DOC" && find . -name '*.mmd' | sed 's|^\./||; s|\.mmd$||' | sort)

if [ $check = 1 ]; then
  bad=0
  for n in "${all[@]}"; do fresh "$n" || { echo "$n.svg does not match $n.mmd: scripts/flows/render.sh" >&2; bad=1; }; done
  while read -r s; do [ -f "$DOC/${s%.svg}.mmd" ] || { echo "$s has no source" >&2; bad=1; }; done < <(cd "$DOC" && find . -name '*.svg' | sed 's|^\./||')
  [ $bad = 0 ] && echo "render --check: ${#all[@]} diagrams match their sources"
  exit $bad
fi

[ ${#names[@]} -gt 0 ] || for n in "${all[@]}"; do fresh "$n" || names+=("$n"); done
[ ${#names[@]} -gt 0 ] || { echo "nothing to render"; exit 0; }
for n in "${names[@]}"; do [ -f "$DOC/$n.mmd" ] || { echo "no $DOC/$n.mmd" >&2; exit 2; }; done
if [ ! -f "$CACHE/ok" ]; then
  mkdir -p "$CACHE"
  docker run --rm --name "aip-flows-install-$$" -v "$CACHE":/c -w /c -e PUPPETEER_SKIP_DOWNLOAD=1 "$IMG" npm install --ignore-scripts --no-audit --no-fund --save-exact "@mermaid-js/mermaid-cli@$VERSION" >&2
  touch "$CACHE/ok"
fi
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir "$tmp/in" "$tmp/out"; cp "$CONF" "$tmp/in/mermaid.json"
for n in "${names[@]}"; do cp "$DOC/$n.mmd" "$tmp/in/${n//\//-}.mmd"; done
docker run --rm --name "aip-flows-render-$$" --network none -e PNG="${png:+1}" -v "$CACHE":/c:ro -v "$HERE/scripts/flows/render.mjs":/render.mjs:ro -v "$tmp/in":/in:ro -v "$tmp/out":/out "$IMG" node /render.mjs 2>&1 | { grep -vE '^(Slow network is detected|$)' >&2 || true; }
for n in "${names[@]}"; do
  o=$tmp/out/${n//\//-}.svg
  if grep -q '<foreignObject' "$o"; then echo "$n: foreignObject text (only browsers show it): check htmlLabels in mermaid.json" >&2; exit 1; fi
  { cat "$o"; echo; stamp "$n"; } > "$DOC/$n.svg"
  echo "rendered $n.svg"
done
if [ -n "$png" ]; then mkdir -p "$png"; cp "$tmp"/out/*.png "$png"/; fi
