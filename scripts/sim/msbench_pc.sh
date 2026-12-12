#!/usr/bin/env bash
# scripts/sim/msbench_pc.sh LABEL SRC   the throughput bench of scripts/sim/msbench.sh (same build_t.js arguments, same MSBENCH line) run on the owner's PC (WSL, docker),
# not on the VPS (TASK-20261212-097, fallback unit). SRC = `work` (the working tree of this checkout) or a commit-ish (git archive). Needs MS_LITEMATIC (host path of the owner's
# blueprint: copied to the PC only, never into the repository). Env: BOTS=12 GAME_MIN=30 CAP=40 (wall minutes) REGION= BENCH_ENV="A=b ..." PC_CPUS=2 PC_BUILD_JOBS=6.
# The tree goes to /root/aip/fallback-supply/<kind>/ (kind = base for a commit, work for the working tree; its cargo target stays between runs), is built in a rust:1-bookworm
# container at nice 10, and the run starts in the background on the PC (so the ssh call returns); `msbench_pc.sh LABEL wait` blocks until it ends and prints the MSBENCH line.
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
LABEL=${1:?LABEL}; SRC=${2:?SRC (work | commit-ish | wait)}
[[ $LABEL =~ ^[a-z0-9-]{1,30}$ ]] || { echo "bad LABEL" >&2; exit 2; }
HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}; R=/root/aip/fallback-supply
PCSH=(ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=20 -o ServerAliveInterval=30 -i "$KEY" "$HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -s')
BOTS=${BOTS:-12}; GAME_MIN=${GAME_MIN:-30}; CAP=${CAP:-40}; REGION=${REGION:-}; BENCH_ENV=${BENCH_ENV:-}; PC_CPUS=${PC_CPUS:-2}; BJ=${PC_BUILD_JOBS:-6}
OUTL=/mnt/data/forgeaip-play/t26/out/fallback-supply/$LABEL; mkdir -p "$OUTL"
fetch() {   # fetch <remote file> <local file>: wsl.exe's stdout is not binary safe: gzip + base64
  printf '%s\n' "gzip -1 < $1 | base64 -w0" | "${PCSH[@]}" 2>/dev/null | tr -d '\r\n' | base64 -d 2>/dev/null | gzip -dc > "$2"; }
if [ "$SRC" = wait ]; then
  for _ in $(seq 1 $((CAP * 6 + 60))); do
    printf '%s\n' "test -f $R/runs/$LABEL/status && cat $R/runs/$LABEL/status" | "${PCSH[@]}" 2>/dev/null | tr -d '\r' | grep -q '^rc=' && break; sleep 10
  done
  fetch "$R/runs/$LABEL/log" "$OUTL/log"; WALL=$(printf '%s\n' "cat $R/runs/$LABEL/status" | "${PCSH[@]}" | tr -d '\r' | sed -n 's/.*wall_s=\([0-9]*\).*/\1/p'); RC=$(printf '%s\n' "cat $R/runs/$LABEL/status" | "${PCSH[@]}" | tr -d '\r' | sed -n 's/^rc=\([0-9]*\).*/\1/p')
  [ -s "$OUTL/log" ] || { echo "no log for $LABEL" >&2; exit 1; }
  BOTS=$(sed -n 's/.*BOTS=\([0-9]*\).*/\1/p' "$OUTL/args" | head -1); GAME_MIN=$(sed -n 's/.*LIMIT_MIN=\([0-9]*\).*/\1/p' "$OUTL/args" | head -1)
  sed -n '/^python3 -I - /,/^PY$/p' "$HERE/scripts/sim/msbench.sh" | sed '1s/.*/python3 -I - "$LOG" "$BOTS" "$GAME_MIN" "${WALL:-0}" "${RC:-1}" <<'"'"'PY'"'"'/' > "$OUTL/parse.sh"
  LOG=$OUTL/log WALL=$WALL RC=$RC BOTS=$BOTS GAME_MIN=$GAME_MIN bash "$OUTL/parse.sh"; exit $?
fi
[ -n "${MS_LITEMATIC:-}" ] && [ -f "$MS_LITEMATIC" ] || { echo "MS_LITEMATIC (the blueprint) is required" >&2; exit 2; }
for a in $BENCH_ENV; do [[ $a =~ ^[A-Z][A-Z0-9_]{0,40}=[A-Za-z0-9._/,:-]{0,100}$ ]] || { echo "bad BENCH_ENV entry $a" >&2; exit 2; }; done
. "$HERE/scripts/t26/profile.sh"   # NODE_IMG, TW_PROFILE, TW_BOT
KIND=work; [ "$SRC" != work ] && KIND=base-$(git -C "$HERE" rev-parse --short=8 "$SRC")
PATHS=(rust tools/sim scripts src models docker/tw data package.json tests/golden_native)
# 1. the tree and the fixed inputs
{ if [ "$SRC" = work ]; then (cd "$HERE" && git ls-files -z -co --exclude-standard -- "${PATHS[@]}" | tar --null -T - -cf -); else git -C "$HERE" archive --format=tar "$SRC" "${PATHS[@]}"; fi; } |
  ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" "wsl.exe -d Ubuntu-24.04 -- bash -c \"mkdir -p $R/$KIND $R/inputs && tar xf - -C $R/$KIND\"" || { echo "shipping the tree failed" >&2; exit 1; }
{ cd /mnt/data/forgeaip-play/sim/worlds/88088 && tar cf - level.dat; } | ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" "wsl.exe -d Ubuntu-24.04 -- bash -c \"mkdir -p $R/inputs/world88088/region && tar xf - -C $R/inputs/world88088\"" || exit 1
printf '{"seed": 88088, "spawn": [0, -60, 0], "r": 16, "version": "1.21.1", "made": "msbench_pc"}\n' | ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" "wsl.exe -d Ubuntu-24.04 -- bash -c \"cat > $R/inputs/world88088/meta.json\"" || exit 1
ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" "wsl.exe -d Ubuntu-24.04 -- bash -c \"mkdir -p $R/inputs/bp && cat > $R/inputs/bp/main.litematic\"" < "$MS_LITEMATIC" || exit 1
ARGS="LITEMATIC=/out/msbench/bp/main.litematic FLAT=1 JUDGE=0 TEMP_BLOCK=packed_mud AIPBOT_VIEW_DISTANCE=32 SIM_VIEW=${MS_VIEW:-32} BOTS=$BOTS LIMIT_MIN=$GAME_MIN WRAP_MIN=0 MSBENCH=1 BUDGET_WALL_X=20 PROGRESS_MS=30000 $BENCH_ENV"
if [ -n "$REGION" ]; then ARGS="$ARGS REGION=$REGION"; else ARGS="$ARGS TOOL_VOL=300650"; fi
echo "$ARGS" > "$OUTL/args"
MEM=$(( 4 + (BOTS + 3) / 4 ))g
ENVS=""; for a in MC_PLATFORM=fabric "MC_VERSION=$TW_BOT" BOT_REGISTRY=vanilla T26_WORLD=0 "TW_PROFILE=$TW_PROFILE" RCON_PASSWORD=sim REGIONS=/world/region "SIM_SPAWN=0,-60,0" SIM_SEED=88088 SIM_SPEED=20 SIM_R=16 \
  SIM_BIN_UNUSED=1 CAPTURE=/out/simrec/capture-1.21.1.jsonl "RUN=pc-$LABEL" REPLAY=0 "RUN_SHA=$LABEL" "SIM_VIEW=10" SIM_TICKETS=1 SIM_SIM_DIST=8 AIPBOT_BIN=/app/rust/aipbot/bin/aipbot RCON_PORT=25575 SIM_PACE=follow SIM_GAME_PORT=127.0.0.1:25565 $ARGS; do
  ENVS="$ENVS -e '$a'"; done
# 2. build (rust container, nice 10, BJ jobs), then the run in the background
cat > "$OUTL/remote.sh" <<EOF
set -uo pipefail
R=$R; K=\$R/$KIND; L=\$R/runs/$LABEL
mkdir -p \$L \$R/target-$KIND \$R/out-$LABEL/msbench/bp \$R/out-$LABEL/simrec; rm -f \$L/status
cp \$R/inputs/bp/main.litematic \$R/out-$LABEL/msbench/bp/main.litematic
cp /root/aip/fx/t26/out/simrec/capture-1.21.1.jsonl \$R/out-$LABEL/simrec/capture-1.21.1.jsonl
mkdir -p \$K/rust/aipbot/bin \$K/node_modules
docker run --rm --network none --cpus $BJ --memory 16g -e CARGO_TARGET_DIR=/t -e CARGO_BUILD_JOBS=$BJ -v \$K/rust:/w/rust:ro -v \$K/tools/sim:/w/tools/sim:ro -v \$R/target-$KIND:/t -w /w/rust/aipbot rust:1-bookworm nice -n 10 cargo build --release --offline -q > \$L/build.log 2>&1 || { echo "rc=99 wall_s=0 build failed" > \$L/status; exit 0; }
install -m 755 \$R/target-$KIND/release/aipbot \$K/rust/aipbot/bin/aipbot
NM=\$(ls -d /root/aip/sweep/nm-*/node_modules | head -1)
t0=\$(date +%s)
timeout --kill-after=30 $((CAP * 60)) docker run --rm --name fbsup-$LABEL --network none --cpus $PC_CPUS --memory $MEM --add-host sim:127.0.0.1 \
  -v \$K:/app:ro -v \$NM:/app/node_modules:ro -v \$R/inputs/world88088:/world:ro -v \$R/out-$LABEL:/out -w /app $ENVS "$NODE_IMG" bash scripts/bot/sim_run.sh scripts/t26/build_t.js > \$L/log 2>&1
rc=\$?
docker kill fbsup-$LABEL >/dev/null 2>&1; rm -rf \$R/out-$LABEL
echo "rc=\$rc wall_s=\$(( \$(date +%s) - t0 ))" > \$L/status
EOF
# the script is stored on the PC, then run by an ssh session of its own that stays open for the whole run (WSL ends a background process when its session ends)
{ echo "mkdir -p $R/runs/$LABEL; rm -f $R/runs/$LABEL/status; cat > $R/runs/$LABEL/remote.sh <<'EOS'"; cat "$OUTL/remote.sh"; echo EOS; } | "${PCSH[@]}" >/dev/null || exit 1
setsid nohup ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ServerAliveInterval=30 -i "$KEY" "$HOST" "wsl.exe -d Ubuntu-24.04 -- bash $R/runs/$LABEL/remote.sh" > "$OUTL/ssh.log" 2>&1 < /dev/null &
echo started
