#!/usr/bin/env bash
# scripts/sim/ci.sh [REF=origin/main] [TESTS="tags place_a ..."] [NODE_MODULES=a checkout's node_modules (default: this checkout's, else the main checkout's)] [CI_ENV="CORE_RUST=1 ..."] [LABEL=word] [NAME=..] [WHY=commit|nightly|manual] [JOBS=3] [SIM_SPEED=20] [SIM_PACE=follow|speed] [RECORD=1]
# The regression suite of scripts/ci/plan.txt on the Rust server instead of test world 9 (TASK-20261130-085, docs/proposed/SIM-SERVER-v1.md): every test on its fixed seed's
# pristine region files (scripts/sim/regions.sh caches them in $AIP_DATA/sim/worlds/<seed>/), the real bot code on the packet front end (scripts/sim/front.js ->
# forgeaip-sim serve), JOBS tests at a time on one core each, graded by the tests themselves through the server's own RCON answers. Output in the CI-v1 format, in its own history
# ($AIP_DATA/t26/out/simci/, scripts/env.sh): history.js compares each run with the previous simulated run.
# SEEDS=n (1-9, default 1 = the fixed seed alone; the gate runs 5): every test also runs on the next n-1 seeds that the commit's scripts/ci/baseline.json lists for it, kinds
# s1, s2 ...: worlds the Rust server generates (scripts/sim/mkworld.py, vanilla's own spawn, wrapped by seed_probe.js, as scripts/sim/sweep.sh does it). RERUN=1: the fixed seed a
# second time, kind `rerun`: its [det] hash must equal the first one's (scripts/ci/judge.py). tests.txt: `ran name kind seed wall rc speed det`. A run that the validity watch
# calls INVALID for a stall of this machine (host_stall) is made once more.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
. "$HERE/scripts/env.sh"
# node_modules: NODE_MODULES, else this checkout's, else the main checkout's (a worktree has none of its own, or an empty one)
NM=${NODE_MODULES:-$HERE/node_modules}
[ -n "${NODE_MODULES:-}" ] || [ -d "$NM/mineflayer" ] || NM=$(git -C "$HERE" worktree list --porcelain | awk 'NR==1{print $2}')/node_modules
[ -d "$NM/mineflayer" ] || { echo "no usable node_modules at $NM (npm ci in the main checkout, or NODE_MODULES=)" >&2; exit 2; }
GENC=${SIM_GEN_CACHE_DIR-$AIP_DATA/sim/gencache}; OUTROOT=$AIP_DATA/t26/out; CI_HOME=${CI_HOME:-$OUTROOT/simci}; WORLDS=${SIM_WORLDS:-$AIP_DATA/sim/worlds}
SRC=${CI_SRC:-$AIP_DATA/simci/repo}; URL=https://github.com/I-yuki-0424/ALUMINUM.git
REF=${REF:-origin/main}; LABEL=${LABEL:-}; JOBS=${JOBS:-3}; SPEED=${SIM_SPEED:-20}; NAME=${NAME:-}; WHY=${WHY:-manual}
[[ $REF =~ ^[A-Za-z0-9._/-]{1,80}$ ]] || { echo "bad REF" >&2; exit 2; }
[[ $LABEL =~ ^[a-z0-9-]{0,24}$ ]] || { echo "bad LABEL" >&2; exit 2; }
[[ $NAME =~ ^[A-Za-z0-9\ ._:/,+\'-]{0,60}$ ]] || { echo "bad NAME" >&2; exit 2; }
[[ $WHY =~ ^(commit|nightly|manual)$ ]] || { echo "bad WHY" >&2; exit 2; }
# extra NAME=value settings for every test of the run (A/B runs of a switch, e.g. CORE_RUST=1 / =0: CORE-RUST-v1)
SEEDS=${SEEDS:-1}; RERUN=${RERUN:-0}; [[ $SEEDS =~ ^[1-9]$ && $RERUN =~ ^[01]$ ]] || { echo "bad SEEDS (1-9) or RERUN (0, 1)" >&2; exit 2; }
CI_ENV=${CI_ENV:-}; for a in $CI_ENV; do [[ $a =~ ^[A-Z][A-Z0-9_]{0,40}=[A-Za-z0-9._-]{0,40}$ ]] || { echo "bad CI_ENV entry" >&2; exit 2; }; done
[[ $JOBS =~ ^[1-6]$ && $SPEED =~ ^[0-9]{1,2}$ ]] || { echo "bad JOBS or SIM_SPEED" >&2; exit 2; }
# The bot runtime (docs/implemented/BOT-RUST-v1.md): CI_ENV="BOT_RUNTIME=js|rust" wins, else scripts/bot/runtime.sh decides for the profile (rust on Fabric 1.21.1).
# rust (docs/proposed/bot-rust/sim.md): the bots run in the Rust host with the simulator linked in (`aipbot sim serve`: the same serve, the packet front end in Rust,
# bots and server in lockstep), started by scripts/bot/sim_run.sh next to the test; RCON is answered by the simulated server on the container's loopback. The
# commit's host binary is built first when its sources changed (scripts/bot/ensure.sh). js: the JS bots on scripts/sim/front.js. RECORD=1 records the JS bot (record.js).
RTE=; for a in $CI_ENV; do case "$a" in BOT_RUNTIME=*) RTE=${a#BOT_RUNTIME=};; esac; done
[ "${RECORD:-0}" = 1 ] && [ -z "$RTE" ] && RTE=js
TW_BOT_NOW=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["bot"])' "$HERE/docker/tw/$(tr -d ' \n' < "$HERE/docker/tw/PROFILE").json")
RUST=0; [ "$(BOT_RUNTIME=$RTE "$HERE/scripts/bot/runtime.sh" fabric "$TW_BOT_NOW")" = rust ] && RUST=1
# SIM_PACE (BOT_RUNTIME=rust only; docs/proposed/bot-rust/harness-clock.md): follow (default) = the harness's clock is the host's game clock and the game runs unpaced
# while the harness only waits; speed = the game at SIM_SPEED x wall and the harness on its own clock at the same factor (sim.md section 3, before the harness clock)
PACE=${SIM_PACE:-follow}; [[ $PACE =~ ^(follow|speed)$ ]] || { echo "bad SIM_PACE" >&2; exit 2; }
[ "$RUST" = 1 ] && [ "${RECORD:-0}" = 1 ] && { echo "RECORD=1 records the JS bot (scripts/sim/record.js): not with BOT_RUNTIME=rust" >&2; exit 2; }
mkdir -p "$CI_HOME/runs"
. "$HERE/scripts/pc/host.sh"; vps_register "$JOBS" 8   # the VPS slot table sees this run (host.sh): the pickers of rust.sh and msbench.sh count its threads; it runs on the VPS and never waits for the PC
exec 9>"$CI_HOME/lock"; flock -n 9 || { echo "a simulated CI run is already going" >&2; exit 75; }
# unit speed: generation cache folders (one per tools/sim source hash, seed, dimension) that no run wrote to for 14 days go
if [ -n "$GENC" ] && [ -d "$GENC" ]; then find "$GENC" -mindepth 1 -maxdepth 1 -type d -mtime +14 -exec rm -rf {} + 2>/dev/null || true; fi

# the commit under test: its own clone (never the main checkout), the main checkout's node_modules read-only
export GIT_LFS_SKIP_SMUDGE=1
[ -d "$SRC/.git" ] || git clone -q --no-checkout "$URL" "$SRC" || exit 1
git -C "$SRC" fetch -q --prune origin '+refs/heads/*:refs/remotes/origin/*' || exit 1
git -C "$SRC" checkout -q --detach --force "$REF" && git -C "$SRC" clean -qfdx -e node_modules -e tools/sim/target -e rust/aipbot/bin || exit 1
mkdir -p "$SRC/node_modules"
"$SRC/tools/sim/build.sh" || { echo "forgeaip-sim did not build" >&2; exit 1; }
# the host binary: kept between runs (not cleaned) and rebuilt only when its sources changed (scripts/bot/ensure.sh; an older commit without it builds every time)
if [ "$RUST" = 1 ]; then if [ -x "$SRC/scripts/bot/ensure.sh" ]; then "$SRC/scripts/bot/ensure.sh"; else "$SRC/scripts/bot/build.sh"; fi || { echo "aipbot did not build" >&2; exit 1; }; fi
[ "$SEEDS" = 1 ] || [ "$RUST" = 1 ] || { echo "SEEDS > 1 needs the Rust bot host (generated worlds)" >&2; exit 2; }
SHA=$(git -C "$SRC" rev-parse HEAD); ID=$(TZ=Asia/Tokyo date +%m%d-%H%M)-${SHA:0:8}${LABEL:+-$LABEL}; OUT=$OUTROOT/simci-$ID; mkdir -p "$OUT"
. "$SRC/scripts/t26/profile.sh"
{ echo "id=$ID"; echo "sha=$SHA"; echo "ref=$REF"; echo "label=$LABEL"; echo "name=$NAME"; echo "why=$WHY"; echo "profile=$TW_PROFILE"; echo "backend=sim x$SPEED$([ "$RUST" = 1 ] && echo " rust-host pace-$PACE")"; echo "env=$CI_ENV"; echo "runtime=$([ "$RUST" = 1 ] && echo rust || echo js)"; echo "started=$(date +%s)"; git -C "$SRC" log -1 --format='subject=%s%ncommitted=%ct' HEAD; } > "$OUT/run.env"
echo "simulated CI run $ID: $REF = ${SHA:0:8} ($(git -C "$SRC" log -1 --format=%s HEAD | cut -c1-100))"

one() {   # one <kind> <name> <script> <seed> <cap minutes> [args...]: one test on its seed's world (cached: fixed, rerun; generated: s1 ...), in its own container (sim-ci-<id>-<name>-<kind>)
  local kind=$1 name=$2 script=$3 seed=$4 cap=$5; shift 5
  local w=$WORLDS/$seed t0 spawn=auto rad=16 gen=0 mem=${CI_MEM:-2g} tag=$name; t0=$(date +%s)
  case $kind in fixed) ;; rerun) tag=$name-$kind;; *) gen=1; tag=$name-$kind;; esac
  if [ "$gen" = 1 ]; then
    w=$OUT/worlds/$name-$kind; local flat=; [[ " $* " == *" FLAT=1 "* ]] && flat=flat
    python3 -I "$HERE/scripts/sim/mkworld.py" "$w" "$seed" $flat || { echo "noworld $name $kind $seed 0" >> "$OUT/tests.txt"; return; }
    [ "$script" = move_a.js ] && mem=${CI_MEM:-4g}                  # as sweep.sh: generated terrain along the way
  else
    if [ ! -f "$w/meta.json" ]; then echo "noworld $name $kind $seed 0" >> "$OUT/tests.txt"; echo "$name: no cached world for $seed (scripts/sim/regions.sh)"; return; fi
    spawn=$(python3 -c 'import json,sys; print(",".join(str(v) for v in json.load(open(sys.argv[1]))["spawn"]))' "$w/meta.json")
    rad=$(python3 -c 'import json,sys; print(int(json.load(open(sys.argv[1])).get("r", 16)))' "$w/meta.json")   # the whole cached radius (move_a walks 500 blocks)
  fi
  local env=(-e MC_PLATFORM=fabric -e "MC_VERSION=$TW_BOT" -e BOT_REGISTRY=vanilla -e TEMP_BLOCK=pumpkin -e T26_WORLD=0 -e "TW_PROFILE=$TW_PROFILE" -e RCON_PASSWORD=sim
             -e REGIONS=/world/region -e "SIM_SPAWN=$spawn" -e "SIM_SEED=$seed" -e "SIM_SPEED=$SPEED" -e "SIM_R=$rad" -e SIM_BIN=/app/tools/sim/target/bookworm/release/forgeaip-sim
             -e CAPTURE=/out/simrec/capture-1.21.1.jsonl -e "RUN=ci-$ID-$kind" -e REPLAY=0 -e "RUN_SHA=$SHA"
             -e "SIM_VIEW=${SIM_VIEW:-10}" -e "SIM_TICKETS=${SIM_TICKETS:-1}" -e "SIM_SIM_DIST=${SIM_SIM_DIST:-8}")   # the test worlds' view-distance (docker/tw/compose.yaml VIEW_DISTANCE 10; unit fid): chunks loaded and generated, so natural spawning
                                              # has the real worlds' ticking chunks (their simulation-distance 8 = NaturalSpawner's fixed 8); CI_ENV="SIM_VIEW=4" for the old
                                              # unit unload: SIM_TICKETS=1 = vanilla's chunk ticket levels (tools/sim/src/tickets.rs), SIM_SIM_DIST = simulation-distance
  local req="--require ./scripts/sim/front.js"; [ "${RECORD:-0}" = 1 ] && { req="--require ./scripts/sim/record.js $req"; env+=(-e "SIMREC_DIR=/out/simrec/simci-$ID-$name"); }
  local cmd=(node $req "scripts/t26/$script") xh=()
  [ "$RUST" = 1 ] || env+=(-e BOT_RUNTIME=js)
  # the Rust host instead of front.js: no SIM_BIN (remote.js refuses it), the host and the test in one container (scripts/bot/sim_run.sh); clients of the
  # test's own (place_c's sharing bot, createBot to MC_HOST=sim) reach the host's loopback game port (SIM_GAME_PORT, `sim` -> 127.0.0.1 in the container)
  if [ "$RUST" = 1 ]; then
    local k; for k in "${!env[@]}"; do [[ ${env[$k]} == SIM_BIN=* ]] && env[k]=SIM_BIN_UNUSED=1; done
    env+=(-e AIPBOT_BIN=/app/rust/aipbot/bin/aipbot -e RCON_PORT=25575 -e "SIM_PACE=$PACE" -e SIM_GAME_PORT=127.0.0.1:25565); cmd=(bash scripts/bot/sim_run.sh "scripts/t26/$script"); xh=(--add-host sim:127.0.0.1)
    [ "$gen" = 1 ] && { env+=(-e "PROBE_TEST=$script"); cmd=(bash scripts/bot/sim_run.sh scripts/sim/seed_probe.js); }
  fi
  # stuck snapshots (src/debug/stuck.js): /out/stuck is the shared folder the console's Snapshots page reads; one snapshot run per test (RUN stays the result folder's name)
  env+=(-e "STUCK_RUN=$(printf '%s' "simci-$ID-$tag" | tr -c 'A-Za-z0-9_\n-' '_' | cut -c1-64)")
  local a; for a in $CI_ENV "$@"; do env+=(-e "$a"); done
  local as=(); [ -d /mnt/data/forgeaip/mc-assets ] && as=(-v /mnt/data/forgeaip/mc-assets:/mc-assets:ro)          # block textures for the pictures (as scripts/t26/run.sh)
  # unit speed (docs/proposed/sim-real/unit-speed.md): the persistent CARVERS cache per seed (tools/sim wg/gcache.rs; bit-identical by key:
  # code hash, seed, dimension, settings, chunk, beard); SIM_GEN_CACHE_DIR= (empty) turns it off
  local gc=(); if [ -n "$GENC" ]; then mkdir -p "$GENC" && gc=(-v "$GENC":/gencache -e SIM_GEN_CACHE=/gencache); fi
  local rc try log=$OUT/$name-$kind.log
  for try in 1 2; do
    timeout --kill-after=30 "$((cap * 60))" docker run --rm --name "sim-ci-$ID-$name-$kind" --network none --cpus "${CI_CPUS:-1}" --memory "$mem" "${xh[@]}" \
      -v "$SRC":/app:ro -v "$NM":/app/node_modules:ro -v "$w":/world:ro -v "$OUTROOT":/out "${as[@]}" "${gc[@]}" -w /app "${env[@]}" \
      "$NODE_IMG" "${cmd[@]}" > "$log" 2>&1; rc=$?
    docker kill "sim-ci-$ID-$name-$kind" >/dev/null 2>&1
    [ "$try" = 1 ] && grep -q '^\[validity\] INVALID host_stall' "$log" || break
    mv -f "$log" "$log.stalled"; echo "$name $kind: this machine stalled, run again"
  done
  [ "$gen" = 1 ] && rm -rf "$OUT/worlds/$name-$kind"
  local det; det=$(sed -n 's/^.*\[det\] \([0-9a-f]\{16\}\) (ticks .*$/\1/p' "$log" | tail -1)
  echo "ran $name $kind $seed $(( $(date +%s) - t0 )) $rc $SPEED ${det:--}" >>"$OUT/tests.txt"
  echo "$name $kind seed $seed: exit $rc, $(( $(date +%s) - t0 )) s: $(grep -h "trials passed" "$log" | tail -1 | cut -c1-120)"
}
# seeds_of NAME: the further seeds of a test (SEEDS - 1 of them) from the commit's baseline.json
seeds_of() { python3 -I -c 'import json,sys; t=json.load(open(sys.argv[1]))["tests"].get(sys.argv[2]) or {}; print(*[int(s) for s in t.get("seeds", [])[1:int(sys.argv[3])]])' "$SRC/scripts/ci/baseline.json" "$1" "$SEEDS"; }
slotwait() { while [ "$(jobs -rp | wc -l)" -ge "$JOBS" ]; do wait -n; done; }
# PLAN: another plan file than the commit's (scripts/sim/seed_run.sh)
mapfile -t LINES < <(grep -v '^\s*#' "${PLAN:-$SRC/scripts/ci/plan.txt}" | grep -v '^\s*$')
for l in "${LINES[@]}"; do
  read -r n sc seed cap args <<< "$l"
  [ -n "${TESTS:-}" ] && [[ " $TESTS " != *" $n "* ]] && continue
  # shellcheck disable=SC2086
  { slotwait; one fixed "$n" "$sc" "$seed" "$cap" $args & }
  # shellcheck disable=SC2086
  [ "$RERUN" = 1 ] && { slotwait; one rerun "$n" "$sc" "$seed" "$cap" $args & }
  if [ "$SEEDS" -gt 1 ]; then
    i=0
    # shellcheck disable=SC2086
    for x in $(seeds_of "$n"); do i=$((i + 1)); slotwait; one "s$i" "$n" "$sc" "$x" "$cap" $args & done
  fi
done
wait
rmdir "$OUT/worlds" 2>/dev/null
echo "ended=$(date +%s)" >> "$OUT/run.env"
# the history goes to CI_HOME (a unit's own CI home keeps its own history.jsonl)
docker run --rm --network none -v "$HERE":/app:ro -v "$OUTROOT":/out -v "$CI_HOME":/ci -w /app "$NODE_IMG" node scripts/ci/history.js "/out/simci-$ID" /ci | tee "$CI_HOME/report-latest.txt"
