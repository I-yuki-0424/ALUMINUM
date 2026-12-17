#!/usr/bin/env bash
# The console's browser test (tests/browser/console_map.js) in the Playwright image, without network. TREE=DIR: the checkout under test (default: this one; an older one shows what
# the test finds there), OUT=DIR: screenshots, ONLY=REGEX: some cases, NODE_MODULES=DIR (default: this checkout's).
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd); tree=$(cd "${TREE:-$root}" && pwd); nm=${NODE_MODULES:-$root/node_modules}
v=(-v "$root":/w:ro -v "$tree":/tree:ro -v "$nm":/node_modules:ro); e=(-e TREE=/tree -e "ONLY=${ONLY:-}")
if [ -n "${OUT:-}" ]; then mkdir -p "$OUT"; v+=(-v "$(cd "$OUT" && pwd)":/out); e+=(-e OUT=/out); fi
exec docker run --rm --init --network none "${v[@]}" "${e[@]}" -w /w "${BROWSER_IMAGE:-mcr.microsoft.com/playwright:v1.64.0-noble}" node tests/browser/console_map.js
