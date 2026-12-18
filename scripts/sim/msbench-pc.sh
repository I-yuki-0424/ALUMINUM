#!/usr/bin/env bash
# scripts/sim/msbench-pc.sh   scripts/sim/msbench.sh on the owner's PC (owner 2026-12-12: "if there's no instruction not to, you may use it"; TASK-20261212-097,
# docs/proposed/sim-real/unit-msbench.md). Same env and the same ONE output line as msbench.sh; start it as `MSBENCH_ON=pc scripts/sim/msbench.sh` or directly.
# Exit and the two output lines (MSBENCH, then RESULT last) as msbench.sh (0 complete and correct | 3 valid, not complete or not correct | 5 invalid).
# What it does: (1) a snapshot of THIS working tree (as msbench.sh: tracked + untracked, not ignored), (2) ships to the PC (WSL Ubuntu 24.04, scripts/sim/pc-lib.sh: the ssh and
# pc_ship helpers of sweep.sh) the tree, the owner's blueprint (MS_LITEMATIC, copied from the VPS path; PC: $PCDATA/msb/bp-<hash>/; never into the repository), the flat world's level.dat,
# node_modules and the login capture (the last two are sweep.sh's copies under /root/aip/sweep), each once per content, (3) starts `msbench.sh` THERE, detached, under nice 10, with
# AIP_NATIVE=0: aipbot and forgeaip-sim are built in the rust:1-bookworm container (the binaries must run in the bookworm node image; WSL's own glibc is newer), the test runs in the
# same node container as on the VPS, (4) polls it, then brings back the MSBENCH line (stdout, exit code as msbench.sh) and the logs to $AIP_DATA/t26/out/msbench-pc/<job>/.
# Several benches at once: a bench takes CI_CPUS threads and its memory from the PC's ONE shared budget (scripts/pc/share.sh: all our job kinds together use at most PC_SHARE % = 50 of its threads and memory; a request above it is cut with a message) and waits for room. The first bench of a tree builds it (one at a time, under
# msbench.sh's src.lock); the next ones find the binaries current.
# Env as msbench.sh (MS_LITEMATIC required: the VPS path; BOTS GAME_MIN REGION CAP BENCH_ENV CI_CPUS CI_MEM MS_VIEW RESUME EARLY STALL_MIN WARM_MIN MARGIN GOAL_MIN CKPT CKPT_MIN; the
# checkpoints stay on the PC, so RESUME a PC run on the PC; its harness.json comes back with the result), plus: MSBENCH_PC_THREADS=8 (the most this bench may take there; cut to the PC's budget), MSBENCH_PC_DATA=/root/aip/data (the PC's AIP_DATA), FORGEAIP_PC / FORGEAIP_PC_KEY (pc-lib.sh). Bench time on the PC is counted from its slot, not
# from the call. stderr: progress; the logs: $OUT/msbench-fixed.log (the test), err (msbench.sh's stderr), outer (this script's remote part).
set -uo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)

if [ "${1:-}" = --on-pc ]; then
  # ---- the PC side (WSL, root): msbench-pc.sh --on-pc <job dir>; the job dir holds `env` (NAME=value lines written by the VPS side, already validated)
  J=$2; set -a; . "$J/env"; set +a
  # the files come from the VPS's uid, this side is root: git's ownership check would refuse them (command-line scope config, nothing is written to the PC's gitconfig)
  export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=safe.directory GIT_CONFIG_VALUE_0='*'
  T_DIR=$PCDATA/msb/trees/$T; cd "$T_DIR" || exit 2
  exec 4>"$PCDATA/msb/prep.lock"; flock 4        # one prepares at a time: images, clone, git
  docker image inspect rust:1-bookworm >/dev/null 2>&1 || docker pull -q rust:1-bookworm >/dev/null 2>&1 || { echo "pc: no rust:1-bookworm image and no pull" >&2; echo 2 > "$J/rc"; exit 2; }
  docker image inspect "$NODE_IMG" >/dev/null 2>&1 || docker pull -q "$NODE_IMG" >/dev/null 2>&1 || { echo "pc: no node image" >&2; echo 2 > "$J/rc"; exit 2; }
  # the tree as a git repository with a fixed commit (msbench.sh snapshots the working tree: equal trees give the same commit, so the same RUN_SHA everywhere)
  if [ ! -d .git ]; then git init -q . && echo .ok > .git/info/exclude && git add -A && GIT_AUTHOR_DATE=2026-01-01T00:00:00Z GIT_COMMITTER_DATE=2026-01-01T00:00:00Z git -c user.name=msbench -c user.email=msbench@localhost commit -q -m "msbench tree $T" || { echo 2 > "$J/rc"; exit 2; }; fi
  # the shared clone of msbench.sh (MS_SRC): initialised here with itself as `origin`, so ci.sh's own `git fetch origin` has something to fetch
  SRC=$PCDATA/simci/repo-msbench
  if [ ! -d "$SRC/.git" ]; then mkdir -p "$SRC" && git init -q "$SRC" && git -C "$SRC" remote add origin "$SRC/.git"; fi
  mkdir -p "$PCDATA/sim/worlds/88088" "$PCDATA/t26/out/simrec" "$PCDATA/msb/slots"
  cp -f "$FLAT/level.dat" "$PCDATA/sim/worlds/88088/level.dat"
  if [ -n "${MS_SEED:-}" ]; then mkdir -p "$PCDATA/sim/worlds/$MS_SEED" && cp -f "$NATW/level.dat" "$NATW/meta.json" "$PCDATA/sim/worlds/$MS_SEED/"; fi   # (TASK-099) the natural world
  [ -f "$PCDATA/t26/out/simrec/capture-1.21.1.jsonl" ] && cmp -s "$CAPTURE" "$PCDATA/t26/out/simrec/capture-1.21.1.jsonl" || cp -f "$CAPTURE" "$PCDATA/t26/out/simrec/capture-1.21.1.jsonl"
  find "$PCDATA/msb/trees" -mindepth 1 -maxdepth 1 -type d -mtime +3 ! -name "$T" -exec rm -rf {} + 2>/dev/null
  flock -u 4; exec 4>&-
  # the PC's shared budget: CI_CPUS threads (the container's --cpus) and its memory (CI_MEM, else msbench.sh's default 4 GB + 0.25 GB per bot), held by this process and its children until the bench ends (a killed bench frees them)
  . "$T_DIR/scripts/pc/share.sh"
  [ "$CI_CPUS" -le "$THREADS" ] || { echo "[share] msbench: CI_CPUS $CI_CPUS above MSBENCH_PC_THREADS $THREADS, cut" >&2; CI_CPUS=$THREADS; }
  case ${CI_MEM:-} in *m) MB=${CI_MEM%m};; *g) MB=$(( ${CI_MEM%g} * 1024 ));; *) CI_MEM=$(( 4 + (BOTS + 3) / 4 ))g; MB=$(( ${CI_MEM%g} * 1024 ));; esac
  SHARE_WAIT=86400 share_take "$CI_CPUS" "$MB" "msbench-b$BOTS" || { echo "pc: no room in the shared budget" >&2; echo 75 > "$J/rc"; exit 75; }
  [ "$SHARE_T" -ge "$CI_CPUS" ] || CI_CPUS=$SHARE_T; [ "$SHARE_MB" -ge "$MB" ] || CI_MEM=${SHARE_MB}m     # the container gets what the budget granted
  echo "holds $SHARE_T threads, $SHARE_MB MB" > "$J/slot"; date +%s > "$J/started"
  export AIP_DATA=$PCDATA AIP_NATIVE=0 NODE_MODULES=$NM MS_LITEMATIC=$BP CI_CPUS GIT_LFS_SKIP_SMUDGE=1
  export BOTS GAME_MIN CAP CI_CPUS; [ -n "$REGION" ] && export REGION; for v in RESUME EARLY STALL_MIN WARM_MIN MARGIN GOAL_MIN CKPT CKPT_MIN MS_TAG JUDGE MS_TOOL_VOL NODE_HEAP MS_SEED; do [ -n "${!v}" ] && export "$v"; done; [ -n "$MS_VIEW" ] && export MS_VIEW; [ -n "$CI_MEM" ] && export CI_MEM; [ -n "$BENCH_ENV" ] && export BENCH_ENV
  export BUILD_CPUS=$CI_CPUS    # the build container of scripts/bot/build.sh gets the threads this bench holds
  export MSBENCH_ON=vps    # on the PC itself: no second hop
  # the PC's 1-minute load average every 30 s while the bench runs (other jobs share the box: the wall-time numbers (speed=) must be read with it)
  ( while :; do cut -d' ' -f1 /proc/loadavg >> "$J/load"; sleep 30; done ) & LP=$!
  nice -n 10 bash scripts/sim/msbench.sh > "$J/line" 2> "$J/err"; rc=$?
  kill "$LP" 2>/dev/null
  LOG=$(sed -n 's/^msbench: log \([^ ]*\) (wall.*/\1/p' "$J/err" | tail -1)
  CK=$(sed -n 's/.* ckpt=\([^ ]*\).*/\1/p' "$J/line" | tail -1); [ -n "$CK" ] && cp "$PCDATA/t26/out/msbench/ckpt/$CK/harness.json" "$J/" 2>/dev/null   # (the checkpoint itself stays on the PC: RESUME=<id> with MSBENCH_ON=pc)
  if [ -n "$LOG" ] && [ -f "$LOG" ]; then cp "$LOG" "$J/msbench-fixed.log"; cp "$(dirname "$LOG")/tests.txt" "$(dirname "$LOG")/run.env" "$J/" 2>/dev/null; fi
  echo "$rc" > "$J/rc"; exit "$rc"
fi

# ---- the VPS side
. "$HERE/scripts/env.sh"
. "$HERE/scripts/sim/pc-lib.sh"
. "$HERE/scripts/t26/profile.sh"      # NODE_IMG
[ -n "${MS_LITEMATIC:-}" ] && [ -f "$MS_LITEMATIC" ] || { echo "msbench-pc: MS_LITEMATIC must be the VPS path of the owner's main storage .litematic (kept out of the repository, which is public)" >&2; exit 2; }
BOTS=${BOTS:-12}; GAME_MIN=${GAME_MIN:-120}; REGION=${REGION:-}; CAP=${CAP:-90}; BENCH_ENV=${BENCH_ENV:-}; CI_CPUS=${CI_CPUS:-2}; CI_MEM=${CI_MEM:-}; MS_VIEW=${MS_VIEW:-}
MS_TAG=${MS_TAG:-}; JUDGE=${JUDGE:-}; MS_TOOL_VOL=${MS_TOOL_VOL:-}; NODE_HEAP=${NODE_HEAP:-}; MS_SEED=${MS_SEED:-}
[[ $MS_SEED =~ ^(-?[0-9]{1,20})?$ ]] || { echo "msbench-pc: MS_SEED must be a world seed" >&2; exit 2; }
[[ $MS_TAG =~ ^[a-z0-9]{0,8}$ && $JUDGE =~ ^([01]|cells)?$ && $MS_TOOL_VOL =~ ^[0-9]{0,8}$ && $NODE_HEAP =~ ^[0-9]{0,6}$ ]] || { echo "msbench-pc: bad MS_TAG, JUDGE, MS_TOOL_VOL or NODE_HEAP" >&2; exit 2; }
RESUME=${RESUME:-}; EARLY=${EARLY:-}; STALL_MIN=${STALL_MIN:-}; WARM_MIN=${WARM_MIN:-}; MARGIN=${MARGIN:-}; GOAL_MIN=${GOAL_MIN:-}; CKPT=${CKPT:-}; CKPT_MIN=${CKPT_MIN:-}
[[ $RESUME =~ ^([0-9]{4}-[0-9]{6}-[a-z0-9-]+)?$ ]] || { echo "msbench-pc: bad RESUME" >&2; exit 2; }
for v in EARLY STALL_MIN WARM_MIN MARGIN GOAL_MIN CKPT CKPT_MIN; do [[ ${!v} =~ ^([0-9]{1,4}(\.[0-9]{1,3})?)?$ ]] || { echo "msbench-pc: bad $v" >&2; exit 2; }; done
THREADS=${MSBENCH_PC_THREADS:-8}; PCDATA=${MSBENCH_PC_DATA:-/root/aip/data}; PCROOT=/root/aip/sweep
[[ $BOTS =~ ^[0-9]{1,2}$ && $BOTS -ge 1 && $BOTS -le 64 && $GAME_MIN =~ ^[0-9]{1,4}$ && $CAP =~ ^[0-9]{1,4}$ && $CI_CPUS =~ ^[1-8]$ && $THREADS =~ ^[0-9]{1,2}$ ]] || { echo "msbench-pc: bad BOTS, GAME_MIN, CAP, CI_CPUS or MSBENCH_PC_THREADS" >&2; exit 2; }
[[ ${PC_SHARE:-} =~ ^([0-9]{1,3})?$ ]] || { echo "msbench-pc: bad PC_SHARE" >&2; exit 2; }
[[ $REGION =~ ^([0-9]+(,[0-9]+){5})?$ && $CI_MEM =~ ^([0-9]{1,3}[gm])?$ && $MS_VIEW =~ ^([0-9]{1,2})?$ && $PCDATA =~ ^(/[A-Za-z0-9_.-]+){1,6}$ ]] || { echo "msbench-pc: bad REGION, CI_MEM, MS_VIEW or MSBENCH_PC_DATA" >&2; exit 2; }
for a in $BENCH_ENV; do [[ $a =~ ^[A-Z][A-Z0-9_]{0,40}=[A-Za-z0-9._/,:-]{0,100}$ ]] || { echo "msbench-pc: bad BENCH_ENV entry $a" >&2; exit 2; }; done
OUTROOT=$AIP_DATA/t26/out; FLATW=$AIP_DATA/sim/worlds/88088; CAPFILE=$OUTROOT/simrec/capture-1.21.1.jsonl
[ -f "$FLATW/level.dat" ] && [ -f "$CAPFILE" ] || { echo "msbench-pc: no $FLATW/level.dat or no $CAPFILE" >&2; exit 2; }
NM=${NODE_MODULES:-$HERE/node_modules}
[ -n "${NODE_MODULES:-}" ] || [ -d "$NM/mineflayer" ] || NM=$(git -C "$HERE" worktree list --porcelain | awk 'NR==1{print $2}')/node_modules
[ -d "$NM/mineflayer" ] || { echo "msbench-pc: no usable node_modules at $NM" >&2; exit 2; }
log() { echo "msbench-pc: $*" >&2; }

# 1. the tree: a tree object of the working tree (tracked + untracked, not ignored), as msbench.sh snapshots it
TMPIDX=$(mktemp -u "${TMPDIR:-/tmp}/msbpc-idx.XXXXXX")
TREE=$(GIT_INDEX_FILE=$TMPIDX git -C "$HERE" read-tree HEAD && GIT_INDEX_FILE=$TMPIDX git -C "$HERE" add -A && GIT_INDEX_FILE=$TMPIDX git -C "$HERE" write-tree) || { rm -f "$TMPIDX"; exit 2; }
rm -f "$TMPIDX"; T=${TREE:0:12}
JOB=$(date +%m%d-%H%M%S)-b$BOTS${MS_TAG:+-$MS_TAG}-$T${REGION:+-r$(printf %s "$REGION" | md5sum | cut -c1-4)}; OUT=$OUTROOT/msbench-pc/$JOB; mkdir -p "$OUT"
echo 'echo pc-ok' | timeout 60 "${PCSH[@]}" 2>/dev/null | tr -d '\r' | grep -q pc-ok || { echo "msbench-pc: the PC cannot be reached (ssh $HOST)" >&2; exit 2; }
BPH=$(sha256sum "$MS_LITEMATIC" | cut -c1-12); FLH=$(sha256sum "$FLATW/level.dat" | cut -c1-12); NMH=$(sha256sum "$NM/.package-lock.json" | cut -c1-16)
log "job $JOB tree $T blueprint $BPH on the PC (${HOST#*@}), $CI_CPUS cpus from its shared budget"
printf '%s\n' "mkdir -p $PCDATA/msb/trees $PCDATA/msb/jobs/$JOB" | timeout 60 "${PCSH[@]}" >/dev/null 2>&1

# 2. what the PC needs, each once per content (pc_ship: skipped when <dir>/.ok exists)
D=$(mktemp -d "${TMPDIR:-/tmp}/msbpc-XXXXXX"); trap 'rm -rf "$D"' EXIT
if ! echo "test -f $PCDATA/msb/trees/$T/.ok && echo have" | timeout 60 "${PCSH[@]}" 2>/dev/null | tr -d '\r' | grep -q have; then
  git -C "$HERE" archive --format=tar "$TREE" | tar -x -C "$D" || exit 2
  pc_ship "$PCDATA/msb/trees/$T" "$D" . || { echo "msbench-pc: shipping the tree failed" >&2; exit 2; }
fi
rm -rf "$D"
BPN=$(basename "$MS_LITEMATIC"); BPDIR=$PCDATA/msb/bp-$BPH-$(printf %s "$BPN" | md5sum | cut -c1-4)   # content and name: the same file under another name is another directory
pc_ship "$BPDIR" "$(dirname "$MS_LITEMATIC")" "$(basename "$MS_LITEMATIC")" || { echo "msbench-pc: shipping the blueprint failed" >&2; exit 2; }
FLDIR=$PCDATA/msb/flat-$FLH; pc_ship "$FLDIR" "$FLATW" level.dat || { echo "msbench-pc: shipping level.dat failed" >&2; exit 2; }
if [ -n "$MS_SEED" ]; then NATW=$AIP_DATA/sim/worlds/$MS_SEED; NATDIR=$PCDATA/msb/nat-$(cat "$NATW/level.dat" "$NATW/meta.json" | sha256sum | cut -c1-12)
  D2=$(mktemp -d "${TMPDIR:-/tmp}/msbpc-XXXXXX") && cp "$NATW/level.dat" "$NATW/meta.json" "$D2/" && pc_ship "$NATDIR" "$D2" . || { echo "msbench-pc: shipping the natural world failed" >&2; exit 2; }; rm -rf "$D2"; fi
pc_ship "$PCROOT/nm-$NMH" "$(dirname "$NM")" node_modules || { echo "msbench-pc: shipping node_modules failed" >&2; exit 2; }
pc_ship "$PCROOT/cap" "$(dirname "$CAPFILE")" "$(basename "$CAPFILE")" || { echo "msbench-pc: shipping the capture failed" >&2; exit 2; }

# 3. start it on the PC, detached (the ssh session of a 40-minute run is not kept open: polled below)
{ echo "T=$T"; echo "PC_SHARE=${PC_SHARE:-}"; echo "PCDATA=$PCDATA"; echo "NODE_IMG=$NODE_IMG"; echo "THREADS=$THREADS"; echo "CI_CPUS=$CI_CPUS"; echo "BOTS=$BOTS"; echo "GAME_MIN=$GAME_MIN"; echo "CAP=$CAP"
  echo "REGION=$REGION"; echo "MS_VIEW=$MS_VIEW"; for v in RESUME EARLY STALL_MIN WARM_MIN MARGIN GOAL_MIN CKPT CKPT_MIN MS_TAG JUDGE MS_TOOL_VOL NODE_HEAP MS_SEED; do echo "$v=${!v}"; done; echo "NATW=${NATDIR:-}"; echo "CI_MEM=$CI_MEM"; echo "BENCH_ENV='$BENCH_ENV'"
  printf 'BP=%q\n' "$BPDIR/$(basename "$MS_LITEMATIC")"; echo "FLAT=$FLDIR"; echo "NM=$PCROOT/nm-$NMH/node_modules"; echo "CAPTURE=$PCROOT/cap/$(basename "$CAPFILE")"; } > "$OUT/env"
J=$PCDATA/msb/jobs/$JOB
{ echo "cat > $J/env <<'ENV'"; cat "$OUT/env"; echo ENV
  echo "cd $PCDATA/msb/trees/$T; setsid nohup bash scripts/sim/msbench-pc.sh --on-pc $J > $J/outer 2>&1 < /dev/null & echo \$! > $J/pid; sleep 1; echo started"
} | timeout 120 "${PCSH[@]}" 2>/dev/null | tr -d '\r' | grep -q started || { echo "msbench-pc: could not start the job on the PC" >&2; exit 2; }
cancel() {   # the bench's process group and its container (named sim-ci-<id>-msbb<BOTS>[-r<hash>]-msbench by ci.sh) on the PC
  printf '%s\n' "kill -- -\$(cat $J/pid) 2>/dev/null; docker ps --format '{{.Names}}' | grep -E -- '-msbb$BOTS(-r[0-9a-f]{4})?${MS_TAG:+-$MS_TAG}-msbench\$' | xargs -r docker kill >/dev/null 2>&1; echo 130 > $J/rc" | timeout 60 "${PCSH[@]}" >/dev/null 2>&1
  exit 130
}
trap 'cancel' INT TERM HUP

# 4. wait for rc (a status line every 5 minutes), then fetch the result
T0=$(date +%s); LAST=0; RC=
while :; do
  sleep 20
  RC=$(echo "cat $J/rc 2>/dev/null" | timeout 90 "${PCSH[@]}" 2>/dev/null | tr -d '\r' | tail -1)
  [[ $RC =~ ^[0-9]{1,3}$ ]] && break
  now=$(date +%s)
  if [ $((now - LAST)) -ge 300 ]; then LAST=$now; log "$(( (now - T0) / 60 )) min: $(echo "cat $J/slot 2>/dev/null || echo waiting-for-a-slot" | timeout 90 "${PCSH[@]}" 2>/dev/null | tr -d '\r' | tail -1)"; fi
  [ $((now - T0)) -le $(( (CAP + 60) * 60 + 3600 )) ] || { log "no end after $(( (now - T0) / 60 )) min: cancelling"; RC=1; cancel; }
done
echo "tar -C $J -cf - . | gzip -1 | base64 -w0" | timeout 600 "${PCSH[@]}" 2>/dev/null | tr -d '\r\n' | base64 -d 2>/dev/null | tar -xzf - -C "$OUT" 2>/dev/null
printf '%s\n' "rm -rf $J" | timeout 60 "${PCSH[@]}" >/dev/null 2>&1
[ -s "$OUT/err" ] && sed 's/^/pc: /' "$OUT/err" >&2
log "result in $OUT (exit $RC)"
[ -s "$OUT/load" ] && log "PC load average during the run (1 min, every 30 s): mean $(awk '{ t += $1 } END { printf "%.1f", t / NR }' "$OUT/load"), max $(sort -n "$OUT/load" | tail -n 1)"
# the line, with what the run on the PC adds: the host's rss and cpu seconds (its last [host] line) and the PC's mean load average (speed= is only comparable at equal load)
if [ -s "$OUT/line" ]; then
  HL=$(grep -a '\[host\] simulated: stopped' "$OUT/msbench-fixed.log" 2>/dev/null | tail -n 1); [ -n "$HL" ] || HL=$(grep -a '\[host\] sim t=' "$OUT/msbench-fixed.log" 2>/dev/null | tail -n 1)
  RSS=$(sed -n 's/.*rss[= ]\([0-9]*\) kB.*/\1/p' <<< "$HL"); CPU=$(sed -n 's/.*cpu[= ]\([0-9.]*\) s.*/\1/p' <<< "$HL")
  LD=$([ -s "$OUT/load" ] && awk '{ t += $1 } END { printf "%.1f", t / NR }' "$OUT/load")
  # (the host fields go to the MSBENCH line; the RESULT line stays the last)
  sed "/^MSBENCH /s/\$/ host_rss_mb=$(( ${RSS:-0} / 1024 )) host_cpu_s=${CPU:-0} pc_load=${LD:-?} on=pc/" "$OUT/line"
fi
exit "$RC"
