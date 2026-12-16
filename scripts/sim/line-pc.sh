#!/usr/bin/env bash
# scripts/sim/line-pc.sh: build THIS working tree on the owner's PC (WSL) and run build_t.js benches of the line executor there (TASK-20261212-097, unit line).
#   line-pc.sh ship                      tar the tree (tracked + untracked, not ignored) to /root/aip/line-fix1/tree and build rust/aipbot there (rust:1-bookworm container, nice 10, 6 jobs)
#   line-pc.sh run NAME CAP [A=b ...]    one build_t.js run in a node container (--cpus 2): NAME labels it, CAP = wall minutes; the log comes back to $OUT/NAME.log
#     CI-build:  line-pc.sh run ci4 25 LITEMATIC=/app/tests/fixtures/CI-build.litematic FLAT=1 BOTS=4 LIMIT_MIN=15 WRAP_MIN=2 BUILD_PLAN=auto
#     main storage region: line-pc.sh run r3-1 25 LITEMATIC=/out/bp/main.litematic FLAT=1 JUDGE=0 TEMP_BLOCK=packed_mud AIPBOT_VIEW_DISTANCE=32 SIM_VIEW=32 BOTS=1 LIMIT_MIN=30 WRAP_MIN=0 MSBENCH=1 BUDGET_WALL_X=20 PROGRESS_MS=30000 REGION=156,12,192,203,30,235 BUILD_PLAN=auto
#   line-pc.sh bp                        copy the owner's main storage blueprint ($MS_LITEMATIC) to the PC (never into the repo)
# LINE_TAG=x keeps another tree (/root/aip/line-fix1/tree-x) so runs of two variants can go side by side.
# Same container environment as scripts/sim/sweep.sh's env.list. Needs docker on the PC; the node_modules and the capture are the sweep's (/root/aip/sweep).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
TAG=${LINE_TAG:-a}
HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}; R=/root/aip/line-fix1
OUT=${LINE_OUT:-/mnt/data/forgeaip-play/t26/out/line-fix1}; mkdir -p "$OUT"
NODE_IMG=2cf067cfed83   # the PC's node image (untagged; the digest of the one the sweeps use)
SSH=(ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=20 -o ServerAliveInterval=30 -o ServerAliveCountMax=8 -i "$KEY" "$HOST")
pcsh() { "${SSH[@]}" 'wsl.exe -d Ubuntu-24.04 -- bash -s' | tr -d '\r'; }
case ${1:-} in
ship)
  (cd "$HERE" && git ls-files -z -co --exclude-standard -- . ':!docs' | tar --null -T - -cf - | gzip -1) |
    "${SSH[@]}" "wsl.exe -d Ubuntu-24.04 -- bash -c \"rm -rf $R/tree-$TAG && mkdir -p $R/tree-$TAG && tar xzf - -C $R/tree-$TAG\"" || exit 1
  stamp=$(cd "$HERE" && git ls-files -z -co --exclude-standard -- rust tools/sim | xargs -0 sha256sum | sha256sum | cut -c1-12)
  printf '%s\n' "set -e; cd $R/tree-$TAG; mkdir -p node_modules rust/aipbot/bin $R/target" \
    "docker run --rm --network none --cpus 4 -e CARGO_TARGET_DIR=/t -v $R/tree-$TAG/rust:/w/rust:ro -v $R/tree-$TAG/tools/sim:/w/tools/sim:ro -v $R/target:/t -w /w/rust/aipbot rust:1-bookworm nice -n 10 cargo build --release -j4 --offline -q 2>&1 | tail -30" \
    "install -m 755 $R/target/release/aipbot $R/tree-$TAG/rust/aipbot/bin/aipbot; echo built $stamp" | pcsh ;;
bp)
  : "${MS_LITEMATIC:?MS_LITEMATIC}"
  pcsh <<< "mkdir -p $R/bp" && "${SSH[@]}" "wsl.exe -d Ubuntu-24.04 -- bash -c \"cat > $R/bp/main.litematic\"" < "$MS_LITEMATIC" ;;
run)
  name=$2 cap=$3; shift 3
  [[ $name =~ ^[A-Za-z0-9_-]{1,30}$ && $cap =~ ^[0-9]{1,3}$ ]] || { echo "bad name or cap" >&2; exit 2; }
  for a in "$@"; do [[ $a =~ ^[A-Z][A-Z0-9_]{0,40}=[A-Za-z0-9._/,:-]{0,200}$ ]] || { echo "bad argument $a" >&2; exit 2; }; done
  . "$HERE/scripts/t26/profile.sh"; NODE_IMG=2cf067cfed83
  envs=""; for a in "$@"; do envs="$envs -e $a"; done
  # the world: the CI's flat world (level.dat of seed 88088, no regions); sent once
  W=/mnt/data/forgeaip-play/sim/worlds/88088
  tar -C "$W" -cf - level.dat meta.json | "${SSH[@]}" "wsl.exe -d Ubuntu-24.04 -- bash -c \"mkdir -p $R/w88088/region && tar xf - -C $R/w88088\"" || exit 1
  c=line-$name
  dk="timeout --kill-after=30 $((cap * 60)) nice -n 10 docker run --rm --name $c --network none --cpus 2 --memory 8g --add-host sim:127.0.0.1 -v $R/tree-$TAG:/app:ro -v /root/aip/sweep/nm-4eaec2348776ed07/node_modules:/app/node_modules:ro -v $R/w88088:/world:ro -v \$d/out:/out -w /app"
  dk="$dk -e MC_PLATFORM=fabric -e MC_VERSION=$TW_BOT -e BOT_REGISTRY=vanilla -e TEMP_BLOCK=pumpkin -e T26_WORLD=0 -e TW_PROFILE=$TW_PROFILE -e RCON_PASSWORD=sim -e REGIONS=/world/region -e SIM_SPAWN=0,-60,0 -e SIM_SEED=88088 -e SIM_SPEED=20 -e SIM_R=16"
  dk="$dk -e SIM_BIN_UNUSED=1 -e CAPTURE=/out/simrec/capture-1.21.1.jsonl -e RUN=line-$name -e REPLAY=0 -e RUN_SHA=line -e SIM_VIEW=10 -e SIM_TICKETS=1 -e SIM_SIM_DIST=8 -e AIPBOT_BIN=/app/rust/aipbot/bin/aipbot -e RCON_PORT=25575 -e SIM_PACE=follow -e SIM_GAME_PORT=127.0.0.1:25565$envs"
  printf '%s\n' "set -u; d=$R/runs/$name; rm -rf \$d; mkdir -p \$d/out/simrec \$d/out/bp; cp /root/aip/sweep/cap/capture-1.21.1.jsonl \$d/out/simrec/; cp -f $R/bp/main.litematic \$d/out/bp/ 2>/dev/null" \
    "docker rm -f $c >/dev/null 2>&1; t0=\$(date +%s)" \
    "$dk $NODE_IMG bash scripts/bot/sim_run.sh scripts/t26/build_t.js > \$d/log 2>&1; echo \"rc=\$? wall_s=\$((\$(date +%s)-t0))\" > \$d/status; docker kill $c >/dev/null 2>&1; cat \$d/status" | pcsh
  printf '%s\n' "gzip -c $R/runs/$name/log | base64 -w0" | pcsh | base64 -d | gunzip > "$OUT/$name.log" 2>/dev/null
  echo "log: $OUT/$name.log ($(wc -l < "$OUT/$name.log") lines)" ;;
seed)
  # line-pc.sh seed NAME CAP SCRIPT SEED X,Z [A=b ...]: one scripts/t26/SCRIPT run on a NATURAL world of SEED (a generated level.dat, as sweep_line.sh makes it),
  # the world spawn at X,Z, from the shipped tree (unit 099-pit: pit_f.js on the owner's creative seed)
  name=$2 cap=$3 script=$4 seed=$5 xz=$6; shift 6
  [[ $name =~ ^[A-Za-z0-9_-]{1,30}$ && $cap =~ ^[0-9]{1,3}$ && $script =~ ^[A-Za-z0-9_]{1,30}\.js$ && $seed =~ ^-?[0-9]{1,20}$ && $xz =~ ^-?[0-9]{1,8},-?[0-9]{1,8}$ ]] || { echo "bad arguments" >&2; exit 2; }
  for a in "$@"; do [[ $a =~ ^[A-Z][A-Z0-9_]{0,40}=[A-Za-z0-9._/,:-]{0,200}$ ]] || { echo "bad argument $a" >&2; exit 2; }; done
  . "$HERE/scripts/t26/profile.sh"; NODE_IMG=2cf067cfed83
  envs=""; for a in "$@"; do envs="$envs -e $a"; done
  c=line-$name; x=${xz%,*} z=${xz#*,}
  dk="timeout --kill-after=30 $((cap * 60)) nice -n 10 docker run --rm --name $c --network none --cpus ${LINE_CPUS:-2} --memory 8g --add-host sim:127.0.0.1 -v $R/tree-$TAG:/app:ro -v /root/aip/sweep/nm-4eaec2348776ed07/node_modules:/app/node_modules:ro -v \$d/world:/world:ro -v \$d/out:/out -w /app"
  dk="$dk -e MC_PLATFORM=fabric -e MC_VERSION=$TW_BOT -e BOT_REGISTRY=vanilla -e TEMP_BLOCK=pumpkin -e T26_WORLD=0 -e TW_PROFILE=$TW_PROFILE -e RCON_PASSWORD=sim -e REGIONS=/world/region -e SIM_SPAWN=$x,nan,$z -e SIM_SEED=$seed -e SIM_SPEED=20 -e SIM_R=16"
  dk="$dk -e SIM_BIN_UNUSED=1 -e CAPTURE=/out/simrec/capture-1.21.1.jsonl -e RUN=line-$name -e REPLAY=0 -e RUN_SHA=line -e SIM_VIEW=10 -e SIM_TICKETS=1 -e SIM_SIM_DIST=8 -e AIPBOT_BIN=/app/rust/aipbot/bin/aipbot -e RCON_PORT=25575 -e SIM_PACE=follow -e SIM_GAME_PORT=127.0.0.1:25565$envs"
  mk="import gzip, struct, sys
w, seed = sys.argv[1], int(sys.argv[2])
def tag(t, name, payload): return bytes([t]) + struct.pack('>H', len(name)) + name.encode() + payload
comp = lambda *kids: b''.join(kids) + b'\\\\0'
settings = comp(tag(4, 'seed', struct.pack('>q', seed)), tag(1, 'generate_features', b'\\\\x01'))
open(f'{w}/level.dat', 'wb').write(gzip.compress(tag(10, '', comp(tag(10, 'Data', comp(tag(10, 'WorldGenSettings', settings))))), mtime=0))"
  printf '%s\n' "set -u; d=$R/runs/$name; rm -rf \$d; mkdir -p \$d/out/simrec \$d/world/region; cp /root/aip/sweep/cap/capture-1.21.1.jsonl \$d/out/simrec/" \
    "python3 -I -c \"$mk\" \$d/world $seed || exit 1" \
    "docker rm -f $c >/dev/null 2>&1; t0=\$(date +%s)" \
    "$dk $NODE_IMG bash scripts/bot/sim_run.sh scripts/t26/$script > \$d/log 2>&1; echo \"rc=\$? wall_s=\$((\$(date +%s)-t0))\" > \$d/status; docker kill $c >/dev/null 2>&1; cat \$d/status" | pcsh
  printf '%s\n' "gzip -c $R/runs/$name/log | base64 -w0" | pcsh | base64 -d | gunzip > "$OUT/$name.log" 2>/dev/null
  echo "log: $OUT/$name.log ($(wc -l < "$OUT/$name.log") lines)" ;;
*) sed -n 2,9p "$0"; exit 2 ;;
esac
