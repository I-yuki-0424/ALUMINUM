#!/usr/bin/env bash
# scripts/ops/prune.sh   sourced by scripts/ops/gate.sh, scripts/pc/rust.sh and scripts/pc/host.sh: the ONE rule for freeing the VPS disk (plan 103, 2026-12-19; the gate stood still
# for a day on `only 49 GB free, needs 60` while 29 GB of unused build caches lay on the disk). Nothing here ever refuses a job: it only deletes what can be rebuilt and nothing uses.
#   free_gb PATH           whole GB free on PATH's disk
#   cache_in_use DIR       0 when a process names DIR in its environ or command line, has its working directory in it, or a container mounts it (an unanswered docker counts as in use)
#   prune_for NEED_GB      returns at once when / has NEED_GB free; else deletes, whatever their age and one by one until it has, the build caches that are not in use:
#                          1. $AIP_DATA/aip/target/* (the gate's own, $PRUNE_KEEP and anything written in the last 10 min stay), 2. aip/src/* (source copies of rust.sh), 3. tmp/aipbot-* (bot/test.sh
#                          targets), 4. dangling docker images, 5. only then the gate's own target (the one way left to reach NEED_GB). Never docker volumes, run folders, evidence, or a link.
#                          PRUNE_KEEP = names a caller keeps (its own target and source folder). PRUNE_BASE (default /mnt/data/forgeaip-play) is the data root, PRUNE_DISK the disk measured (default /).
# Sizes (measured 2026-12-19 with `du -sh /mnt/data/forgeaip-play/aip/target/gate`: 16 GB; the gate run of 2026-12-18 built 44 GB afresh because bot/test.sh used a temporary target):
GATE_RUST_GB=${GATE_RUST_GB:-20}       # the persistent target of the Rust checks (fresh build 15 GB measured with line-tables-only debug info, 44 GB before: 15 GB + 0.7 GB clippy + 25 %) + its source copy and slack: what a Rust job needs free on the VPS
GATE_BASE_GB=${GATE_BASE_GB:-15}       # npm test, the simulated CI and the worktree: node_modules 1.3 GB, repo and worktrees 0.6 GB, sim worlds and run output, docker layers; no Rust
free_gb() { df -BG --output=avail "$1" 2>/dev/null | tail -1 | tr -dc 0-9; }
pr_say() { echo "[prune $(date '+%F %T')] $*" >&2; }
cache_in_use() {
  local d=$1 p m
  grep -lsaF -f <(printf '%s' "$d") /proc/[0-9]*/environ /proc/[0-9]*/cmdline 2>/dev/null | grep -q . && return 0      # (the pattern by file: grep must not find itself)
  for p in /proc/[0-9]*/cwd; do case "$(readlink "$p" 2>/dev/null)/" in "$d"/*) return 0;; esac; done
  m=$(docker ps -q | xargs -r docker inspect --format '{{range .Mounts}}{{println .Source}}{{end}}') || return 0         # no answer from docker: not known to be free
  while read -r p; do case "$p/" in "$d"/*) return 0;; esac; done <<< "$m"
  return 1
}
# prune_dir GLOB_DIR NEED [SKIP_GATE]: the entries of one folder, every one not in use, until NEED GB are free; the gate's own target only when SKIP_GATE=0
prune_dir() {
  local dir=$1 need=$2 skipgate=${3:-1} d n k
  [ -d "$dir" ] || return 0
  for d in "$dir"/*; do
    [ "$(free_gb "${PRUNE_DISK:-/}")" -ge "$need" ] 2>/dev/null && return 0
    n=${d##*/}
    [ -d "$d" ] && [ ! -L "$d" ] && [[ $n =~ ^[A-Za-z0-9._-]+$ ]] || continue
    [ "$skipgate" = 1 ] && [ "$n" = gate ] && continue
    for k in ${PRUNE_KEEP:-}; do [ "$n" = "$k" ] && continue 2; done
    [ -z "$(find "$d" -maxdepth 1 -mmin -10 -print -quit 2>/dev/null)" ] || continue         # written a moment ago: a job is just starting there
    cache_in_use "$d" && { pr_say "$d: in use, kept"; continue; }
    pr_say "disk low: deleting $d ($(du -sh "$d" 2>/dev/null | cut -f1))"
    rm -rf -- "$d"
  done
}
prune_for() {
  local need=$1 b=${PRUNE_BASE:-/mnt/data/forgeaip-play} d
  [[ $need =~ ^[0-9]+$ ]] || return 1
  [ "$(free_gb "${PRUNE_DISK:-/}")" -ge "$need" ] 2>/dev/null && return 0
  prune_dir "$b/aip/target" "$need"
  prune_dir "$b/aip/src" "$need"
  for d in "$b"/tmp/aipbot-*; do
    [ "$(free_gb "${PRUNE_DISK:-/}")" -ge "$need" ] 2>/dev/null && return 0
    [ -d "$d" ] && [ ! -L "$d" ] || continue
    [ -z "$(find "$d" -maxdepth 1 -mmin -10 -print -quit 2>/dev/null)" ] || continue
    cache_in_use "$d" && { pr_say "$d: in use, kept"; continue; }
    pr_say "disk low: deleting $d ($(du -sh "$d" 2>/dev/null | cut -f1))"; rm -rf -- "$d"
  done
  [ "$(free_gb "${PRUNE_DISK:-/}")" -ge "$need" ] 2>/dev/null && return 0
  [ "${PRUNE_DOCKER:-1}" = 1 ] && docker image prune -f >/dev/null 2>&1
  [ "$(free_gb "${PRUNE_DISK:-/}")" -ge "$need" ] 2>/dev/null && return 0
  [ -n "${PRUNE_KEEP_GATE:-}" ] || prune_gate
  [ "$(free_gb "${PRUNE_DISK:-/}")" -ge "$need" ] 2>/dev/null
}
# the gate's own target, last (PRUNE_KEEP_GATE=1 keeps it): only when it is not in use and the need is still not met
prune_gate() {
  local g=${PRUNE_BASE:-/mnt/data/forgeaip-play}/aip/target/gate
  [ -d "$g" ] && [ ! -L "$g" ] || return 0
  [ -z "$(find "$g" -maxdepth 1 -mmin -10 -print -quit 2>/dev/null)" ] || return 0
  cache_in_use "$g" && { pr_say "$g: in use, kept"; return 0; }
  pr_say "disk still low: deleting the gate's own target ($(du -sh "$g" 2>/dev/null | cut -f1)); the next Rust check builds it again"; rm -rf -- "$g"
}
