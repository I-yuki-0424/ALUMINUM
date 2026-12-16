#!/usr/bin/env bash
# scripts/ops/smoke.sh RELEASE_DIR   does this release obey the console? (docs/implemented/WORK-CONSOLE-v1.md "Smoke test"; scripts/ops/deploy.sh calls it before a release goes live)
# Starts the release's bot host and world console against a throwaway Rust server, all in ONE container of its own name without network (loopback inside it only, nothing published, /tmp in memory,
# removed at the end), then through the console's HTTP API: add a bot, walk 10 blocks and back (the server's position counts), a command during a walk, Stop, a map region, the player list, remove;
# once with an empty roster and once with a saved construct job that claims the bot. The steps are scripts/ops/smoke.js of THIS checkout, so an old release can be judged by today's test.
# RELEASE_DIR needs node_modules and rust/aipbot/bin/aipbot (scripts/bot/ensure.sh). No owner's world, bot or file is touched.
# Exit 0 = all ok (last line `SMOKE OK <sha> <seconds>`), 1 = a step failed (last line `SMOKE FAIL <step>: <why>`), 2 = it could not run.
# Environment: SMOKE_SETUPS=empty,job  SMOKE_KEEP_GOING=1 (all steps, first failure reported)  SMOKE_LOGS=<dir> (the processes' logs are copied there)  SMOKE_SEED (a cached world, scripts/sim/regions.sh)
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
cannot() { echo "SMOKE CANNOT RUN $*"; exit 2; }
[ $# = 1 ] || { sed -n 2,9p "$0"; exit 2; }
REL=$(cd "$1" 2>/dev/null && pwd) || cannot "no directory $1"
. "$HERE/../t26/profile.sh" || cannot "profile"
SEED=${SMOKE_SEED:-1082013240725284109}; W=${SMOKE_WORLD:-$AIP_DATA/sim/worlds/$SEED}; CAP=$AIP_DATA/t26/out/simrec/capture-1.21.1.jsonl
[[ $SEED =~ ^-?[0-9]{1,20}$ ]] || cannot "SMOKE_SEED: a number"
[ -x "$REL/rust/aipbot/bin/aipbot" ] || cannot "no bot host binary in $REL (scripts/bot/ensure.sh)"
[ -d "$REL/node_modules" ] || cannot "no node_modules in $REL"
[ -f "$W/meta.json" ] && [ -f "$CAP" ] || cannot "no cached world $SEED or login capture (scripts/sim/regions.sh)"
SHA=$(git -C "$REL" rev-parse --short=8 HEAD 2>/dev/null || basename "$REL" | cut -c1-8)
NAME=aip-smoke-$$-$RANDOM; export RCON_PASSWORD; RCON_PASSWORD=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n')
trap 'docker rm -f "$NAME" >/dev/null 2>&1' EXIT
trap 'exit 2' INT TERM HUP
out=$(mktemp); trap 'docker rm -f "$NAME" >/dev/null 2>&1; rm -f "$out"' EXIT
LOGV=(); if [ -n "${SMOKE_LOGS:-}" ]; then mkdir -p "$SMOKE_LOGS" || cannot "SMOKE_LOGS"; fi
EX=(); [ -n "${SMOKE_EXTRA:-}" ] && EX=(-e SMOKE_EXTRA=1 -v "$(realpath "$SMOKE_EXTRA")":/smoke/extra.js:ro)      # more steps for a hand-made reproduction
timeout -k 10 "${SMOKE_TIMEOUT:-420}" docker run --name "$NAME" --init --network none --memory 4g --cpus "${SMOKE_CPUS:-3}" --tmpfs /tmp:rw,exec,size=1g -w /app --entrypoint node \
  -e RCON_PASSWORD -e "SHA=$SHA" -e "SEED=$SEED" -e SMOKE_SETUPS -e SMOKE_KEEP_GOING \
  -v "$REL":/app:ro -v "$HERE/smoke.js":/smoke/smoke.js:ro -v "$W":/world:ro -v "$CAP":/capture.jsonl:ro "${EX[@]}" "$NODE_IMG" /smoke/smoke.js 2>&1 | tee "$out"
rc=${PIPESTATUS[0]}
case $rc in
  0) grep -q '^SMOKE OK ' "$out" || { echo "SMOKE CANNOT RUN no verdict"; exit 2; };;
  1) grep -q '^SMOKE FAIL ' "$out" || { echo "SMOKE CANNOT RUN the steps crashed"; exit 2; };;
  124|137) echo "SMOKE FAIL time: no verdict in ${SMOKE_TIMEOUT:-420} s"; rc=1;;
  *) rc=2;;
esac
exit "$rc"
