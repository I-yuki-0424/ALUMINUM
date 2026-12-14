#!/usr/bin/env bash
# scripts/pc/host.sh   sourced by scripts/pc/rust.sh and scripts/sim/msbench.sh: which machine runs a heavy job. Heavy jobs are spread over the VPS and the owner's PC by free capacity
# (owner 2026-12-14, binding: "the server alone doesn't have enough resources, so use the PCs too. I never said to run it only on a PC. Distribute the load. Allocate it according to
# each machine's resource strength."). Pin a host only for same-host speed comparisons.
#   pc_pick <setting>   sets PICK=pc|vps, WHY; prints `[host] pc|vps (free: pc a/b, vps c/d)` on stderr (a/b, c/d = free/budget threads). <setting>: vps | pc (pinned: no table, no wait) | auto (empty = auto).
#   The job declares what it needs before the call: HEAVY_CLASS=rust|bench (default rust), HEAVY_THREADS (default 6), HEAVY_MEM_GB (default 24; rust build/test 24, msbench 4 + 0.25 per bot).
#   auto, one round (under one pick lock on the VPS, so parallel starts see each other):
#     VPS  = a slot table of flock files in $VPS_LOCKS (default ~/.local/state/aip/locks); each held slot records its threads and GB. Budget = nproc - 4 cores (VPS_RESERVE_CPU) and MemAvailable - 16 GB
#            (VPS_RESERVE_GB) kept for the services (Nextcloud, Collabora, MariaDB, code-server, the standing worlds and their bot hosts); free threads = budget - max(1-minute loadavg, threads held by slots).
#     PC   = one ssh probe (8 s connect, 20 s overall) to WSL Ubuntu-24.04: 16 threads (nproc), rust slots /root/aip/locks/rust1..PC_SLOTS (8 threads each) and the msbench slots (2 threads each) that are held,
#            WSL MemAvailable, /root disk (PC_MIN_GB 20 after pruning trees older than 7 days). Picks made but not yet running count for PC_PEND_TTL (300) s.
#     A machine is FREE when its free threads and free GB cover the job (the PC: a rust job also needs a free rust slot; a job needs at most PC_JOB_GB_CAP=10 GB there).
#     Both free: the larger free share (free threads x free GB). One free: that one. Neither: poll both every PICK_POLL (10) s and take the first that frees (at most PICK_WAIT, default 10800 s, then exit 75).
#     PC not answering: the VPS alone, by its slot table only (no load or reserve test beyond 8 GB MemAvailable), so a job queues fairly and never fails because the PC is away.
#   A VPS pick holds its slot (a flock fd) until the calling shell ends; msbench.sh passes it on through exec. vps_register THREADS GB takes a slot without waiting (ci.sh).
#   Env: FORGEAIP_PC (user@host), FORGEAIP_PC_KEY (key path), PC_MIN_GB, PC_SLOTS (2), PC_SLOT_THREADS (8), MSBENCH_PC_DATA (/root/aip/data), PC_NPROC is set to what the PC reported.
#   `scripts/pc/host.sh --selftest` checks the choices with stubbed machines (no ssh, no real locks).
PC_HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; PC_KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}
VPS_LOCKS=${VPS_LOCKS:-$HOME/.local/state/aip/locks}
# the prune of stale build trees on the PC (WSL side, run as root): targets and source copies not used for 7 days; main-* and tmp stay
PC_PRUNE='for d in /root/aip/target/*/ /root/aip/src/*/; do d=${d%/}; [ -d "$d" ] || continue; case ${d##*/} in main-*|tmp) continue;; esac; f=$d/.used; [ -e $f ] || f=$d; [ -n "$(find $f -maxdepth 0 -mmin +10080)" ] && rm -rf "$d"; done; true'

# ---- the VPS side
# vps_state strict|own: prints `free_threads free_gb budget_threads`. strict = the load and the reserves count; own = only the slots (the PC is away).
vps_state() {
  local mode=${1:-strict} np load avail used=0 f t m rc free_t free_gb
  np=$(nproc); load=$(cut -d' ' -f1 /proc/loadavg); load=${load%.*}
  avail=$(awk '/MemAvailable/{print int($2/1048576)}' /proc/meminfo)
  mkdir -p "$VPS_LOCKS"
  for f in "$VPS_LOCKS"/slot*; do [ -e "$f" ] || continue
    ( flock -n 9 ) 9<"$f" 2>/dev/null && continue            # free slot
    read -r t m < "$f" 2>/dev/null || true; used=$((used + ${t:-1}))
  done
  if [ "$mode" = own ]; then free_t=$(( np - 4 - used )); free_gb=$(( avail - 8 ))
  else free_t=$(( np - ${VPS_RESERVE_CPU:-4} - (load > used ? load : used) )); free_gb=$(( avail - ${VPS_RESERVE_GB:-16} )); fi
  echo "$free_t $free_gb $(( np - ${VPS_RESERVE_CPU:-4} ))"
}
# vps_take THREADS GB: a slot of the VPS table, non-blocking; the fd stays open in this shell (the lock lives as long as it). 0 = got it.
vps_take() {
  local i f fd
  mkdir -p "$VPS_LOCKS"
  for i in $(seq 1 32); do f=$VPS_LOCKS/slot$i
    exec {fd}>>"$f" || continue
    if flock -n "$fd"; then printf '%s %s\n' "$1" "$2" > "$f"; VPS_SLOT=$i; VPS_FD=$fd; return 0; fi
    exec {fd}>&-
  done
  return 1
}
vps_register() { vps_take "${1:-1}" "${2:-1}" || echo "[host] vps slot table full: not registered" >&2; return 0; }

# ---- the PC side
# pc_state: prints `free_threads free_gb nproc free_rust_slots`, or nothing when the PC does not answer / is out of disk
pc_state() {
  local out n gb mem rh mh used free_r
  out=$({ printf '%s\n' "$PC_PRUNE" 'echo nproc=$(nproc)' 'echo free_gb=$(df -BG --output=avail /root | tail -1 | tr -dc 0-9)' \
      "echo mem_gb=\$(awk '/MemAvailable/{print int(\$2/1048576)}' /proc/meminfo)" 'mkdir -p /root/aip/locks' \
      "r=0; for i in \$(seq 1 ${PC_SLOTS:-2}); do ( flock -n 9 ) 9>>/root/aip/locks/rust\$i || r=\$((r+1)); done; echo rust_held=\$r" \
      "m=0; for f in ${MSBENCH_PC_DATA:-/root/aip/data}/msb/slots/*; do [ -e \"\$f\" ] || continue; ( flock -n 9 ) 9<\"\$f\" || m=\$((m+1)); done; echo msb_held=\$m"; } |
    timeout 20 ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=8 -i "$PC_KEY" "$PC_HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -s' 2>/dev/null | tr -d '\r')
  n=$(sed -n 's/^nproc=\([0-9]*\)$/\1/p' <<<"$out" | tail -1); gb=$(sed -n 's/^free_gb=\([0-9]*\)$/\1/p' <<<"$out" | tail -1)
  mem=$(sed -n 's/^mem_gb=\([0-9]*\)$/\1/p' <<<"$out" | tail -1); rh=$(sed -n 's/^rust_held=\([0-9]*\)$/\1/p' <<<"$out" | tail -1); mh=$(sed -n 's/^msb_held=\([0-9]*\)$/\1/p' <<<"$out" | tail -1)
  if [ -z "$n" ] || [ -z "$gb" ] || [ -z "$mem" ] || [ -z "$rh" ] || [ -z "$mh" ]; then PC_WHY="PC did not answer within 8 s"; return 0; fi
  if [ "$gb" -lt "${PC_MIN_GB:-20}" ]; then PC_WHY="PC disk full: ${gb} GB free, need ${PC_MIN_GB:-20}"; return 0; fi
  used=$(( rh * ${PC_SLOT_THREADS:-8} + mh * 2 )); free_r=$(( ${PC_SLOTS:-2} - rh )); PC_NPROC=$n
  echo "$(( n - used )) $mem $n $free_r"
}
# picks made but not yet running on the PC (their slot appears only after the tree is shipped): threads
pc_pending() {
  local d=$VPS_LOCKS/pc-pending f t=0 th cls now; now=$(date +%s); mkdir -p "$d"
  for f in "$d"/*; do [ -e "$f" ] || continue
    read -r th cls < "$f" 2>/dev/null || th=0
    if [ $(( now - $(stat -c %Y "$f") )) -gt "${PC_PEND_TTL:-300}" ]; then rm -f "$f"; else t=$((t + ${th:-0})); [ "$cls" = rust ] && P_RUST=$((P_RUST + 1)); fi
  done
  PEND_T=$t
}
pc_reserve() { printf '%s %s\n' "$HEAVY_THREADS" "$HEAVY_CLASS" > "$VPS_LOCKS/pc-pending/$$.$RANDOM"; }
pick_sleep() { sleep "${PICK_POLL:-10}"; }

pc_pick() {
  local want=${1:-auto} th=${HEAVY_THREADS:-6} gbn=${HEAVY_MEM_GB:-24} cls=${HEAVY_CLASS:-rust}
  local pl t0 left=0 pcs vs pf pm pn pr vf vg vb pcok vpsok cap shown=0 psc vsc
  HEAVY_THREADS=$th; HEAVY_CLASS=$cls
  case $want in
    vps) PICK=vps; WHY="requested"; echo "[host] vps ($WHY)" >&2; return 0 ;;
    pc) PICK=pc; WHY="requested"; echo "[host] pc ($WHY)" >&2; return 0 ;;
    auto) ;;
    *) echo "host setting must be vps|pc|auto" >&2; return 2 ;;
  esac
  [[ $th =~ ^[0-9]{1,2}$ && $gbn =~ ^[0-9]{1,3}$ && $cls =~ ^(rust|bench)$ ]] || { echo "bad HEAVY_THREADS, HEAVY_MEM_GB or HEAVY_CLASS" >&2; return 2; }
  cap=${PC_JOB_GB_CAP:-10}; local pcgb=$(( gbn < cap ? gbn : cap )); t0=$SECONDS
  mkdir -p "$VPS_LOCKS"
  while :; do
    exec {pl}>>"$VPS_LOCKS/pick.lock"; flock -w 300 "$pl" || true
    PC_WHY=""; PEND_T=0; P_RUST=0; pc_pending
    pcs=$(pc_state); [ -n "$pcs" ] || { sleep "${PICK_POLL_RETRY:-2}"; pcs=$(pc_state); }   # one retry: a lost ssh must not send a job to a loaded VPS
    read -r pf pm pn pr <<<"$pcs"; [ -n "$pcs" ] && PC_NPROC=$pn
    pcok=0; vpsok=0
    if [ -n "$pcs" ]; then
      pf=$(( pf - PEND_T )); pr=$(( pr - P_RUST ))
      [ "$pf" -ge "$th" ] && [ "$pm" -ge "$pcgb" ] && { [ "$cls" != rust ] || [ "$pr" -ge 1 ]; } && pcok=1
      vs=$(vps_state strict)
    else
      vs=$(vps_state own)
    fi
    read -r vf vg vb <<<"$vs"
    if [ "$vf" -ge "$th" ] && [ "$vg" -ge "$gbn" ] || { [ -z "$pcs" ] && [ "$vf" -ge "$th" ] && [ "$vg" -ge "$(( gbn < 8 ? gbn : 8 ))" ]; }; then vpsok=1; fi
    PICK=; psc=0; vsc=0
    if [ $pcok = 1 ]; then psc=$(( pf * (pm > 64 ? 64 : pm) )); fi
    if [ $vpsok = 1 ]; then vsc=$(( vf * (vg > 64 ? 64 : vg) )); fi
    if [ $pcok = 1 ] && [ $vpsok = 1 ]; then [ "$psc" -gt "$vsc" ] && PICK=pc || PICK=vps
    elif [ $pcok = 1 ]; then PICK=pc
    elif [ $vpsok = 1 ]; then PICK=vps; fi
    if [ "$PICK" = vps ] && ! vps_take "$th" "$gbn"; then vpsok=0; [ $pcok = 1 ] && PICK=pc || PICK=; fi
    [ "$PICK" = pc ] && pc_reserve
    exec {pl}>&-
    if [ -n "$PICK" ]; then
      if [ -n "$pcs" ]; then PC_FREE="pc $pf/$pn"; else PC_FREE="pc away"; fi
      WHY="free: $PC_FREE, vps $vf/$vb"; [ $(( SECONDS - t0 )) -gt 0 ] && WHY="$WHY, waited $(( SECONDS - t0 )) s"
      echo "[host] $PICK ($WHY)" >&2; return 0
    fi
    if [ $shown = 0 ]; then echo "[host] both full (pc $([ -n "$pcs" ] && echo "$pf/$pn threads, $pm GB" || echo "away: no answer or disk full"), vps $vf/$vb, need $th threads $gbn GB): waiting for the first free slot" >&2; shown=1; fi
    [ $(( SECONDS - t0 )) -ge "${PICK_WAIT:-10800}" ] && { echo "[host] no free slot on either machine after ${PICK_WAIT:-10800} s" >&2; return 75; }
    pick_sleep
  done
}

if [ "${BASH_SOURCE[0]}" = "$0" ] && [ "${1:-}" = --selftest ]; then
  set -u; fails=0
  ok() { if [ "$2" = "$3" ]; then echo "ok   $1: $2"; else echo "FAIL $1: got '$2', want '$3'"; fails=$((fails + 1)); fi; }
  T=$(mktemp -d); VPS_LOCKS=$T/locks; trap 'rm -rf "$T"' EXIT
  PICK_POLL=0; PICK_POLL_RETRY=0; pick_sleep() { SLEPT=$((SLEPT + 1)); [ -n "${ON_SLEEP:-}" ] && eval "$ON_SLEEP"; }
  eval "real_$(declare -f vps_take)"; vps_take() { return 0; }          # the stubs have no real slots; the real table is checked below
  pc_pick_q() { PICK=; SLEPT=0; [ "${KEEP_PEND:-0}" = 1 ] || rm -rf "$VPS_LOCKS/pc-pending"; pc_pick auto 2>"$T/err"; }
  # 1. every PC slot taken, the VPS free -> vps
  pc_state() { echo "0 20 16 0"; }; vps_state() { echo "8 40 8"; }
  pc_pick_q; ok "pc slots all taken, vps free" "$PICK" vps
  # 2. both free: the larger free share (free threads x free GB)
  pc_state() { echo "16 20 16 2"; }; vps_state() { echo "6 20 8"; }
  pc_pick_q; ok "both free, pc larger" "$PICK" pc
  pc_state() { echo "8 20 16 1"; }; vps_state() { echo "8 40 8"; }
  pc_pick_q; ok "both free, vps larger (more free memory)" "$PICK" vps
  # 3. both full: it waits, then takes the first slot that frees
  PCN=0; pc_state() { echo "0 20 16 0"; }; vps_state() { if [ "${VFREE:-0}" = 1 ]; then echo "8 40 8"; else echo "0 40 8"; fi; }
  VFREE=0; ON_SLEEP='[ $SLEPT -ge 3 ] && VFREE=1'
  pc_pick_q; ok "both full, then the vps frees" "$PICK" vps; ok "  polled before taking it" "$SLEPT" 3
  vps_state() { echo "0 40 8"; }; PCFREE=0; pc_state() { if [ "$PCFREE" = 1 ]; then echo "16 20 16 2"; else echo "0 20 16 0"; fi; }
  ON_SLEEP='[ $SLEPT -ge 2 ] && PCFREE=1'
  pc_pick_q; ok "both full, then the pc frees" "$PICK" pc; ok "  polled before taking it" "$SLEPT" 2
  ON_SLEEP=
  # 4. the PC away: the vps alone, never a failure
  pc_state() { :; }; vps_state() { echo "8 20 8"; }
  pc_pick_q; ok "pc away" "$PICK" vps
  # 5. a pick made but not yet running holds its PC threads
  pc_state() { echo "8 20 16 1"; }; vps_state() { echo "0 40 8"; }; HEAVY_THREADS=8; KEEP_PEND=0
  pc_pick_q; ok "first pick of the last pc slot" "$PICK" pc
  KEEP_PEND=1; PICK_WAIT=0; pc_pick_q; rc=$?; ok "second pick while the first is pending: no free slot" "$rc:$PICK" "75:"; PICK_WAIT=10800; HEAVY_THREADS=6; KEEP_PEND=0
  # 6. pinned hosts keep working
  pc_pick vps 2>/dev/null; ok "pinned vps" "$PICK" vps; pc_pick pc 2>/dev/null; ok "pinned pc" "$PICK" pc
  # 7. the real slot table: two takes get two slots, a third while both are held sees them used
  VPS_LOCKS=$T/real; real_vps_take 6 24; a=$VPS_SLOT; real_vps_take 2 4; b=$VPS_SLOT; ok "two real slots" "$a/$b" "1/2"
  ok "held threads counted" "$( ( VPS_LOCKS=$T/real; vps_state own ) | cut -d' ' -f1 )" "$(( $(nproc) - 4 - 8 ))"
  [ $fails = 0 ] && echo "host.sh selftest: all passed" || { echo "host.sh selftest: $fails failed"; exit 1; }
fi
