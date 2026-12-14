#!/usr/bin/env bash
# scripts/pc/host.sh   sourced by scripts/pc/rust.sh and scripts/sim/msbench.sh: which host runs heavy work (owner 2026-12-14: the owner's PC is the default; the VPS only
# when the PC does not answer). pc_pick <setting> sets PICK=pc|vps and WHY, prints `[host] pc|vps (reason)` on stderr. <setting>: vps | pc | auto (empty = auto).
#   auto: one ssh probe (8 s connect timeout, 20 s overall) to WSL Ubuntu-24.04: the PC when it answers and /root has PC_MIN_GB (20) free after pruning build trees older than 7 days,
#   else the VPS. Env: FORGEAIP_PC (user@host), FORGEAIP_PC_KEY (key path), PC_MIN_GB. PC_NPROC is set to what the PC reported.
PC_HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; PC_KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}
# the prune of stale build trees on the PC (WSL side, run as root): targets and source copies not used for 7 days; main-* and tmp stay
PC_PRUNE='for d in /root/aip/target/*/ /root/aip/src/*/; do d=${d%/}; [ -d "$d" ] || continue; case ${d##*/} in main-*|tmp) continue;; esac; f=$d/.used; [ -e $f ] || f=$d; [ -n "$(find $f -maxdepth 0 -mmin +10080)" ] && rm -rf "$d"; done; true'
pc_pick() {
  local want=${1:-auto} out n gb
  case $want in
    vps) PICK=vps; WHY="requested"; echo "[host] vps ($WHY)" >&2; return 0 ;;
    pc) PICK=pc; WHY="requested"; echo "[host] pc ($WHY)" >&2; return 0 ;;
    auto) ;;
    *) echo "host setting must be vps|pc|auto" >&2; return 2 ;;
  esac
  out=$({ printf '%s\n' "$PC_PRUNE" 'echo nproc=$(nproc)' 'echo free_gb=$(df -BG --output=avail /root | tail -1 | tr -dc 0-9)'; } |
    timeout 20 ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=8 -i "$PC_KEY" "$PC_HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -s' 2>/dev/null | tr -d '\r')
  n=$(sed -n 's/^nproc=\([0-9]*\)$/\1/p' <<<"$out" | tail -1); gb=$(sed -n 's/^free_gb=\([0-9]*\)$/\1/p' <<<"$out" | tail -1)
  if [ -z "$n" ] || [ -z "$gb" ]; then PICK=vps; WHY="PC did not answer within 8 s"
  elif [ "$gb" -lt "${PC_MIN_GB:-20}" ]; then PICK=vps; WHY="PC disk full: ${gb} GB free, need ${PC_MIN_GB:-20}"
  else PICK=pc; WHY="PC answers, $n threads, ${gb} GB free"; PC_NPROC=$n; fi
  echo "[host] $PICK ($WHY)" >&2
}
