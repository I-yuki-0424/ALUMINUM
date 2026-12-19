#!/usr/bin/env bash
# scripts/pc/host.sh   sourced by scripts/pc/rust.sh and scripts/sim/msbench.sh: which machine runs a heavy job. Heavy jobs are spread over the VPS and the owner's PC by free capacity
# (owner 2026-12-14, binding: "the server alone doesn't have enough resources, so use the PCs too. I never said to run it only on a PC. Distribute the load. Allocate it according to
# each machine's resource strength."). Pin a host only for same-host speed comparisons.
#   pc_pick <setting>   sets PICK=pc|vps, WHY; prints `[host] pc|vps (free: pc a/b, vps c/d)` on stderr (a/b, c/d = free/budget threads; the PC's budget is its share). <setting>: vps | pc (pinned: no table, no wait) | auto (empty = auto).
#   The job declares what it needs before the call: HEAVY_CLASS=rust|bench (default rust), HEAVY_THREADS (default 6), HEAVY_MEM_GB (default 24; rust build/test 24, msbench 4 + 0.25 per bot).
#   auto, one round (under one pick lock on the VPS, so parallel starts see each other):
#     VPS  = a slot table of flock files in $VPS_LOCKS (default ~/.local/state/aip/locks); each held slot records its threads and GB. Budget = nproc - 4 cores (VPS_RESERVE_CPU) and MemAvailable - 16 GB
#            (VPS_RESERVE_GB) kept for the services (Nextcloud, Collabora, MariaDB, code-server, the standing worlds and their bot hosts); free threads = budget - max(1-minute loadavg, threads held by slots).
#     PC   = one ssh probe (8 s connect, 20 s overall) to WSL Ubuntu-24.04: ONE shared budget for all job kinds (scripts/pc/share.sh, owner 2026-12-15: "until instructed otherwise, do not occupy all of the PC's
#            resources. Use it with about half left free."): PC_SHARE % (default 50) of the threads and of the memory, a lock file per thread in /root/aip/locks/share; rust jobs, sweep lines, msbench runs and
#            moe jobs take their threads there (old-version slot files rust1.., msb/slots/* still held are counted). free threads = budget - held; free GB = budget - held, at most WSL MemAvailable;
#            /root disk (PC_MIN_GB 20 after pruning trees older than 7 days). Picks made but not yet running count for PC_PEND_TTL (300) s.
#     A machine is FREE when its free threads and free GB cover the job (a job needs at most PC_JOB_GB_CAP=10 GB there; HEAVY_PC_THREADS = its threads on the PC, default HEAVY_THREADS, cut to the budget).
#     Both free: the larger free share (free threads x free GB). One free: that one. Neither: poll both every PICK_POLL (10) s and take the first that frees (at most PICK_WAIT, default 10800 s, then exit 75).
#     PC not answering: the VPS alone, by its slot table only (no load or reserve test beyond 8 GB MemAvailable), so a job queues fairly and never fails because the PC is away.
#   A VPS pick holds its slot (a flock fd) until the calling shell ends; msbench.sh passes it on through exec. vps_register THREADS GB takes a slot without waiting (ci.sh).
#   Env: FORGEAIP_PC (user@host), FORGEAIP_PC_KEY (key path), PC_MIN_GB, PC_SHARE (50), PC_SLOT_THREADS (8, old slot files), MSBENCH_PC_DATA (/root/aip/data), PC_NPROC is set to what the PC reported.
#   `scripts/pc/host.sh --selftest` checks the choices with stubbed machines (no ssh, no real locks).
# Disk (plan 103): a heavy job that builds on the VPS declares HEAVY_DISK_GB (rust: GATE_RUST_GB of scripts/ops/prune.sh, 20 = the 16 GB gate target measured with du + slack; bench: 0). The VPS counts
# as free only when / has that much after prune_for deleted every unused build cache (any age); otherwise the PC takes the job, and a job waits only when both machines are full.
PC_HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; PC_KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}
VPS_LOCKS=${VPS_LOCKS:-$HOME/.local/state/aip/locks}
. "$(dirname "${BASH_SOURCE[0]}")/share.sh"   # share_script, share_state ... (the PC budget)
. "$(dirname "${BASH_SOURCE[0]}")/../ops/prune.sh"   # free_gb, prune_for (the VPS disk: the one prune rule), GATE_RUST_GB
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
# pc_ssh: a bash script on stdin, run as root in WSL Ubuntu-24.04 (the selftest replaces it with a local bash)
pc_ssh() { timeout 20 ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=8 -i "$PC_KEY" "$PC_HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -s' 2>/dev/null; }
# pc_state: prints `free_threads free_gb budget_threads`, or nothing when the PC does not answer / is out of disk. ONE shared budget (scripts/pc/share.sh): PC_SHARE % (default 50) of the PC's threads and
# memory for all our jobs together; free = budget - held (the new lock table and the old slot files), free GB also capped by the WSL MemAvailable.
pc_state() {
  local out n gb mem ht hm bt bm
  out=$({ printf '%s\n' "$PC_PRUNE" 'echo free_gb=$(df -BG --output=avail /root | tail -1 | tr -dc 0-9)' \
      "echo mem_gb=\$(awk '/MemAvailable/{print int(\$2/1048576)}' /proc/meminfo)"; share_script; echo 'echo state=$(share_state)'; } | pc_ssh | tr -d '\r')
  gb=$(sed -n 's/^free_gb=\([0-9]*\)$/\1/p' <<<"$out" | tail -1); mem=$(sed -n 's/^mem_gb=\([0-9]*\)$/\1/p' <<<"$out" | tail -1)
  read -r ht hm bt bm <<<"$(sed -n 's/^state=\([0-9]* [0-9]* [0-9]* [0-9]*\)$/\1/p' <<<"$out" | tail -1)"
  if [ -z "$gb" ] || [ -z "$mem" ] || [ -z "${bm:-}" ]; then PC_WHY="PC did not answer within 8 s"; return 0; fi
  if [ "$gb" -lt "${PC_MIN_GB:-20}" ]; then PC_WHY="PC disk full: ${gb} GB free, need ${PC_MIN_GB:-20}"; return 0; fi
  PC_NPROC=$bt; hm=$(( (bm - hm) / 1024 )); [ "$hm" -lt "$mem" ] || hm=$mem
  [ "$hm" -ge 0 ] || hm=0      # held memory above the budget (old-version slots count 1 GB per thread): no room, never a negative figure
  echo "$(( bt - ht )) $hm $bt"
}
# picks made but not yet running on the PC (their slot appears only after the tree is shipped): threads
pc_pending() {
  local d=$VPS_LOCKS/pc-pending f t=0 th cls now; now=$(date +%s); mkdir -p "$d"
  for f in "$d"/*; do [ -e "$f" ] || continue
    read -r th cls < "$f" 2>/dev/null || th=0
    if [ $(( now - $(stat -c %Y "$f") )) -gt "${PC_PEND_TTL:-300}" ]; then rm -f "$f"; else t=$((t + ${th:-0})); fi
  done
  PEND_T=$t
}
pc_reserve() { printf '%s %s\n' "$PCTH" "$HEAVY_CLASS" > "$VPS_LOCKS/pc-pending/$$.$RANDOM"; }
pick_sleep() { sleep "${PICK_POLL:-10}"; }

# pc_up: 0 when the PC answers and its disk has PC_MIN_GB; else PC_WHY says why (the gate uses it to pin the Rust checks to the PC)
pc_up() { local f; f=$(mktemp) || return 1; PC_WHY=""; pc_state > "$f"; local o; o=$(cat "$f"); rm -f "$f"; [ -n "$o" ]; }
# vps_disk_gb NEED: the VPS's free GB on / after the unused build caches were deleted down to NEED (the selftest replaces it)
vps_disk_gb() { prune_for "$1" >&2; free_gb /; }
pc_pick() {
  local want=${1:-auto} th=${HEAVY_THREADS:-6} gbn=${HEAVY_MEM_GB:-24} cls=${HEAVY_CLASS:-rust}
  local pl t0 left=0 pcs vs pf pm pn vf vg vb pcok vpsok vd dn=${HEAVY_DISK_GB:-0} cap shown=0 cut=0 psc vsc pth=${HEAVY_PC_THREADS:-${HEAVY_THREADS:-6}} PCTH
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
    PC_WHY=""; PEND_T=0; pc_pending
    pcs=$(pc_state); [ -n "$pcs" ] || { sleep "${PICK_POLL_RETRY:-2}"; pcs=$(pc_state); }   # one retry: a lost ssh must not send a job to a loaded VPS
    read -r pf pm pn _ <<<"$pcs"; [ -n "$pcs" ] && PC_NPROC=$pn
    pcok=0; vpsok=0
    if [ -n "$pcs" ]; then
      pf=$(( pf - PEND_T ))
      PCTH=$pth; if [ "$PCTH" -gt "$pn" ]; then [ "$cut" = 1 ] || echo "[host] $PCTH threads wanted on the PC, cut to its budget of $pn" >&2; cut=1; PCTH=$pn; fi
      [ "$pf" -ge "$PCTH" ] && [ "$pm" -ge "$pcgb" ] && pcok=1
      vs=$(vps_state strict)
    else
      vs=$(vps_state own)
    fi
    read -r vf vg vb <<<"$vs"
    if [ "$vf" -ge "$th" ] && [ "$vg" -ge "$gbn" ] || { [ -z "$pcs" ] && [ "$vf" -ge "$th" ] && [ "$vg" -ge "$(( gbn < 8 ? gbn : 8 ))" ]; }; then vpsok=1; fi
    if [ $vpsok = 1 ] && [[ $dn =~ ^[0-9]+$ ]] && [ "$dn" -gt 0 ]; then vd=$(vps_disk_gb "$dn"); [[ $vd =~ ^[0-9]+$ ]] && [ "$vd" -ge "$dn" ] || { vpsok=0; }; fi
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
    if [ $shown = 0 ]; then echo "[host] both full (pc $([ -n "$pcs" ] && echo "$pf/$pn threads, $pm GB" || echo "away: no answer or disk full"), vps $vf/$vb, need $th threads $gbn GB and $dn GB of disk): waiting for the first free slot" >&2; shown=1; fi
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
  # 0. the shared PC budget (share.sh, a local lock table; the machine is a stub: 16 threads, 32 GB, so the budget is 8 threads and 16384 MB)
  SELF=$(dirname "${BASH_SOURCE[0]}"); export SHARE_DIR=$T/share SHARE_NPROC=16 SHARE_MEM_MB=32768 SHARE_OLD_DIR=$T/old MSBENCH_PC_DATA=$T/data SHARE_POLL=1 PC_PRUNE=true; unset PC_SHARE
  mkdir -p "$T/old" "$T/data/msb/slots"; HOLD=()
  hold() { ( . "$SELF/share.sh"; share_take "$@" 2>/dev/null || exit 75; exec sleep 120 ) & HOLD+=($!); }   # hold THREADS MB TAG WAIT: a job that holds its locks until it is killed
  release() { [ ${#HOLD[@]} -eq 0 ] || { kill "${HOLD[@]}" 2>/dev/null; wait "${HOLD[@]}" 2>/dev/null; }; HOLD=(); }
  state() { ( . "$SELF/share.sh"; share_state ); }
  alive() { local n=0 p; for p in "${HOLD[@]}"; do kill -0 "$p" 2>/dev/null && n=$((n + 1)); done; echo $n; }
  ok "budget of 16 threads, 32768 MB" "$( . "$SELF/share.sh"; share_budget )" "8 16384"
  ok "PC_SHARE=100 set explicitly" "$( . "$SELF/share.sh"; PC_SHARE=100 share_budget )" "16 32768"
  ok "bad PC_SHARE falls back to 50" "$( . "$SELF/share.sh"; PC_SHARE=abc share_budget 2>/dev/null )" "8 16384"
  # a rust job (4 threads, 10 GB), six sweep lines (1 thread, 2 GB) and three msbench runs (2 threads, 4 GB) asked for together: 16 threads / 34 GB wanted, 8 / 16 GB allowed
  hold 4 10240 rust 2; for i in 1 2 3 4 5 6; do hold 1 2048 line$i 2; done; for i in 1 2 3; do hold 2 4096 msb$i 2; done
  sleep 4; st=$(state); read -r ht hm bt bm <<<"$st"
  ok "together: threads held <= 8 of 16" "$([ "$ht" -le 8 ] && [ "$ht" -ge 1 ] && echo yes || echo "no ($st)")" yes
  ok "together: memory held <= half" "$([ "$hm" -le 16384 ] && [ "$hm" -ge 1 ] && echo yes || echo "no ($st)")" yes
  ok "together: the budget is mostly used (>= 6 threads)" "$([ "$ht" -ge 6 ] && echo yes || echo "no ($st)")" yes
  release; ok "all released" "$(state)" "0 0 8 16384"
  # memory binds before threads: three jobs of 1 thread and 8 GB
  hold 1 8192 m1 2; hold 1 8192 m2 2; hold 1 8192 m3 2; sleep 4
  ok "memory: two of three 8 GB jobs fit" "$(alive):$(state)" "2:2 16384 8 16384"; release
  # a killed holder frees its locks
  hold 8 1000 big 30; sleep 1; ok "8 threads held" "$(state | cut -d' ' -f1-2)" "8 1000"
  kill -9 "${HOLD[0]}"; wait "${HOLD[0]}" 2>/dev/null; HOLD=(); ok "killed holder frees its locks" "$(state)" "0 0 8 16384"
  # a request over the budget is cut, with a message
  out=$( . "$SELF/share.sh"; share_take 12 99999 cuttest 1 2>"$T/cut"; echo "$SHARE_T $SHARE_MB" ); ok "request over the budget is cut" "$out" "8 16384"
  ok "  with a message on stderr" "$(grep -c 'cut to the budget' "$T/cut")" 2
  # old-version slot files still held count (a rust slot = 8 threads, an msbench slot = 2)
  ( exec 9>>"$T/old/rust1"; flock -n 9; exec sleep 120 ) & OLDP=$!; sleep 1
  ok "old rust slot counted" "$(state | cut -d' ' -f1)" 8
  hold 1 100 late 2; sleep 3; ok "  nothing else fits beside it" "$(alive)" 0; release; kill "$OLDP" 2>/dev/null; wait "$OLDP" 2>/dev/null
  ( exec 9>>"$T/data/msb/slots/1"; flock -n 9; exec sleep 120 ) & OLDP=$!; sleep 1
  ok "old msbench slot counted" "$(state | cut -d' ' -f1)" 2; kill "$OLDP" 2>/dev/null; wait "$OLDP" 2>/dev/null
  # pc_state through the probe script (run locally): free = budget - held
  eval "real_$(declare -f pc_state)"; pc_ssh() { bash -s; }
  hold 3 2048 probe 2; sleep 1; read -r f1 f2 f3 <<<"$(real_pc_state)"; ok "pc_state: free threads / budget" "$f1/$f3" "5/8"; release
  ok "pc_state: free memory below the budget's 16 GB" "$([ "$f2" -le 14 ] && [ "$f2" -ge 1 ] && echo yes || echo "no ($f2)")" yes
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
  # 5b. disk (plan 103): the VPS has threads and memory but too little disk after pruning -> the PC; the PC full too -> it waits; no declared need -> disk is not looked at
  pc_state() { echo "8 20 16 1"; }; vps_state() { echo "8 40 8"; }; HEAVY_DISK_GB=20; vps_disk_gb() { echo 12; }
  pc_pick_q; ok "vps short of disk: the pc" "$PICK" pc
  pc_state() { echo "0 20 16 0"; }; PICK_WAIT=0; pc_pick_q; rc=$?; ok "vps short of disk, pc full: waits (75)" "$rc:$PICK" "75:"; PICK_WAIT=10800
  pc_state() { :; }; PICK_WAIT=0; pc_pick_q; rc=$?; ok "vps short of disk, pc away: waits, never runs into a full disk" "$rc:$PICK" "75:"; PICK_WAIT=10800
  vps_disk_gb() { echo 30; }; pc_state() { echo "8 20 16 1"; }; vps_state() { echo "8 40 8"; }
  pc_pick_q; ok "vps with the disk, larger share: the vps" "$PICK" vps
  vps_disk_gb() { echo 1; }; HEAVY_DISK_GB=0; pc_state() { echo "0 20 16 0"; }
  pc_pick_q; ok "no disk need declared: disk not looked at" "$PICK" vps; unset HEAVY_DISK_GB; vps_state() { echo "0 40 8"; }; pc_state() { echo "8 20 16 1"; }
  # 6. pinned hosts keep working
  pc_pick vps 2>/dev/null; ok "pinned vps" "$PICK" vps; pc_pick pc 2>/dev/null; ok "pinned pc" "$PICK" pc
  # 7. the real slot table: two takes get two slots, a third while both are held sees them used
  VPS_LOCKS=$T/real; real_vps_take 6 24; a=$VPS_SLOT; real_vps_take 2 4; b=$VPS_SLOT; ok "two real slots" "$a/$b" "1/2"
  ok "held threads counted" "$( ( VPS_LOCKS=$T/real; vps_state own ) | cut -d' ' -f1 )" "$(( $(nproc) - 4 - 8 ))"
  [ $fails = 0 ] && echo "host.sh selftest: all passed" || { echo "host.sh selftest: $fails failed"; exit 1; }
fi
