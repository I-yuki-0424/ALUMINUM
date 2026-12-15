#!/usr/bin/env bash
# scripts/pc/share.sh   ONE shared budget on the owner's PC (WSL side): all our jobs together use at most PC_SHARE % (default 50) of its threads and of its memory.
# Owner 2026-12-15: "until instructed otherwise, do not occupy all of the PC's resources. Use it with about half left free."
# Sourced on the PC by every job kind (scripts/pc/rust.sh, scripts/sim/sweep.sh lines, scripts/sim/msbench-pc.sh, scripts/moe/pc.sh) and by the probe of scripts/pc/host.sh;
# the VPS side sends this file's text in front of its remote script (`share_script`), so the PC needs no copy of the repository.
#   The table: directory $SHARE_DIR (default /root/aip/locks/share) with one lock file t1..tN per thread of the budget; budget = nproc * PC_SHARE / 100 threads, MemTotal * PC_SHARE / 100 MB.
#   share_take THREADS MB TAG [WAIT_S]  takes THREADS lock files (all or none, under one short pick lock) when the threads and the memory (the MB, recorded in the files) fit in the budget;
#                                       else polls every SHARE_POLL (5) s up to WAIT_S (SHARE_WAIT, default 1800), then returns 75. The locks are flock on file descriptors this shell keeps
#                                       open (SHARE_FDS), so they end with the process: a killed job frees them. A request above the budget is cut to it, with a message on stderr.
#   share_state                         prints `held_threads held_mb budget_threads budget_mb` (old-version slot files counted: rust1..N of /root/aip/locks, 8 threads each, and the msbench slots
#                                       $MSBENCH_PC_DATA/msb/slots/*, 2 threads each; SHARE_OLD_MB (1024) MB per old thread)
#   PC_SHARE above 50 works only when it is set explicitly (the default is always 50). SHARE_NPROC / SHARE_MEM_MB override the machine (selftest only).
SHARE_DIR=${SHARE_DIR:-/root/aip/locks/share}
SHARE_SELF=${BASH_SOURCE[0]:+$(readlink -f "${BASH_SOURCE[0]}")}
share_pct() { local s=${PC_SHARE:-50}; if [[ $s =~ ^[0-9]{1,3}$ ]] && [ "$s" -ge 1 ] && [ "$s" -le 100 ]; then echo "$s"; else echo "[share] bad PC_SHARE '$s', using 50" >&2; echo 50; fi; }
share_budget() {   # prints `threads mb`
  local s np mb t; s=$(share_pct); np=${SHARE_NPROC:-$(nproc)}; mb=${SHARE_MEM_MB:-$(awk '/^MemTotal:/{print int($2/1024)}' /proc/meminfo)}
  t=$(( np * s / 100 )); [ "$t" -ge 1 ] || t=1; echo "$t $(( mb * s / 100 ))"
}
share_old() {   # threads held by old-version slot files
  local t=0 f
  for f in "${SHARE_OLD_DIR:-/root/aip/locks}"/rust[0-9]*; do [ -f "$f" ] || continue; ( flock -n 9 ) 9<"$f" 2>/dev/null || t=$(( t + ${PC_SLOT_THREADS:-8} )); done
  for f in "${MSBENCH_PC_DATA:-/root/aip/data}"/msb/slots/*; do [ -f "$f" ] || continue; ( flock -n 9 ) 9<"$f" 2>/dev/null || t=$(( t + 2 )); done
  echo "$t"
}
share_state() {
  local bt bm f ht=0 hm=0 m ot; read -r bt bm <<<"$(share_budget)"
  for f in "$SHARE_DIR"/t[0-9]*; do [ -f "$f" ] || continue
    ( flock -n 9 ) 9<"$f" 2>/dev/null && continue
    ht=$(( ht + 1 )); m=; read -r m _ < "$f" 2>/dev/null || true; [[ $m =~ ^[0-9]+$ ]] || m=0; hm=$(( hm + m ))
  done
  ot=$(share_old); echo "$(( ht + ot )) $(( hm + ot * ${SHARE_OLD_MB:-1024} )) $bt $bm"
}
share_take() {
  local want=$1 mb=$2 tag=${3:-job} wait=${4:-${SHARE_WAIT:-1800}} bt bm t0=$SECONDS pf i f n fd ht hm ot m per got free fds
  [[ $want =~ ^[0-9]{1,3}$ && $mb =~ ^[0-9]{1,7}$ ]] && [ "$want" -ge 1 ] || { echo "[share] $tag: bad request '$1' threads '$2' MB" >&2; return 2; }
  read -r bt bm <<<"$(share_budget)"
  [ "$want" -le "$bt" ] || { echo "[share] $tag: $want threads requested, cut to the budget of $bt threads ($(share_pct) % of the PC)" >&2; want=$bt; }
  [ "$mb" -le "$bm" ] || { echo "[share] $tag: $mb MB requested, cut to the budget of $bm MB ($(share_pct) % of the PC)" >&2; mb=$bm; }
  mkdir -p "$SHARE_DIR" || return 2
  for i in $(seq 1 "$bt"); do [ -e "$SHARE_DIR/t$i" ] || : >> "$SHARE_DIR/t$i"; done
  while :; do
    exec {pf}>>"$SHARE_DIR/pick"
    if flock -w 60 "$pf"; then
      ht=0; hm=0; free=()
      for f in "$SHARE_DIR"/t[0-9]*; do n=${f##*/t}
        if ( flock -n 9 ) 9<"$f" 2>/dev/null; then if [ "$n" -le "$bt" ]; then free+=("$f"); fi
        else ht=$(( ht + 1 )); m=; read -r m _ < "$f" 2>/dev/null || true; [[ $m =~ ^[0-9]+$ ]] || m=0; hm=$(( hm + m )); fi
      done
      ot=$(share_old); ht=$(( ht + ot )); hm=$(( hm + ot * ${SHARE_OLD_MB:-1024} ))
      if [ $(( bt - ht )) -ge "$want" ] && [ "${#free[@]}" -ge "$want" ] && [ $(( bm - hm )) -ge "$mb" ]; then
        per=$(( (mb + want - 1) / want )); fds=(); got=0
        for f in "${free[@]:0:$want}"; do
          printf '%s %s %s\n' "$per" "$tag" "$$" > "$f"      # the memory is written before the lock, so a reader never sees a held file without it
          exec {fd}>>"$f"
          if flock -n "$fd"; then fds+=("$fd"); got=$(( got + 1 )); else exec {fd}>&-; fi
        done
        if [ "$got" = "$want" ]; then SHARE_FDS=("${fds[@]}"); SHARE_T=$want; SHARE_MB=$mb; exec {pf}>&-; return 0; fi
        for fd in "${fds[@]}"; do exec {fd}>&-; done      # a reader's test lock raced us: none, retry
      fi
    fi
    exec {pf}>&-
    [ $(( SECONDS - t0 )) -lt "$wait" ] || { echo "[share] $tag: no room for $want threads / $mb MB within $wait s (held $(share_state))" >&2; return 75; }
    sleep "${SHARE_POLL:-5}"
  done
}
# VPS side: the text a remote PC script starts with (PC_SHARE passed on when set, then this file)
share_script() { [[ ${PC_SHARE:-} =~ ^[0-9]{1,3}$ ]] && echo "export PC_SHARE=$PC_SHARE"; cat "$SHARE_SELF"; }
