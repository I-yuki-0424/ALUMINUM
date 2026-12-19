#!/usr/bin/env bash
# Rust builds and tests, spread over the VPS and the owner's PC by free capacity (owner 2026-12-14, binding: "the server alone doesn't have enough resources, so use the PCs too ... Distribute
# the load. Allocate it according to each machine's resource strength"; RUST_ON=auto: scripts/pc/host.sh, a slot table per machine, the machine with the larger free share, a wait only when both
# are full; every run prints `[host] pc|vps (free: pc a/b, vps c/d)` on stderr). RUST_ON=vps|pc pins a host (only for same-host speed comparisons). On the PC: nice 10, RUST_JOBS (default 4) compile jobs and
# test threads, which the job takes from the PC's ONE shared budget (scripts/pc/share.sh: all our job kinds together use at most PC_SHARE % = 50 of its threads and memory, 8 of 16 threads; RUST_JOBS above the
# budget is cut with a message; waits RUST_LOCK_WAIT=1800 s for room, then exit 75 = busy), build trees unused for 7 days pruned. On the VPS (owner 2026-12-07) in a rust:1-bookworm container
# (the host has no C linker) at nice 10 with RUST_JOBS (default 6) compile jobs and test threads. The PC: 16 threads, WSL2
# Ubuntu-24.04, root, rustup with 1.99.1 = the gate's clippy and stable). On the VPS the tree goes to /mnt/data/forgeaip-play/aip/src/<name>,
# the target to /mnt/data/forgeaip-play/aip/target/<name>, the fixtures are read in place (no `fixtures` / `wgfx` copy needed). The committed HEAD of this checkout (rust/, tools/sim, tools/order-ml, tests/, models/, scripts/) goes to
# /root/aip/src/<name> in WSL; the target dir /root/aip/target/<name> stays between runs. Fixtures (corpus, cached CI world, 1.21.1 capture)
# are copied once with `fixtures` and read from /root/aip/fx.
#   scripts/pc/rust.sh fixtures                    copy /mnt/data/forgeaip-play/{corpus,sim/worlds/<CI seed>,t26/out/simrec/capture-1.21.1.jsonl}
#   scripts/pc/rust.sh wgfx                        copy the world generation oracle /mnt/data/forgeaip-play/wg/oracle (again after adding data)
#   scripts/pc/rust.sh test [cargo test args]      fmt, clippy -D warnings (1.99.1), cargo test of rust/aipbot (= scripts/bot/test.sh), then tools/sim
#   scripts/pc/rust.sh run 'bash commands'         anything, in /root/aip/src/<name>, cargo on PATH
# By default only the committed HEAD is sent; DIRTY=1 sends the working tree (tracked + untracked, not ignored). NAME (default: the branch)
# keeps parallel sessions apart.
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/../env.sh"   # AIP_DATA (the VPS: /mnt/data/forgeaip-play)
HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}
. "$(dirname "${BASH_SOURCE[0]}")/host.sh"
[[ ${RUST_ON:-auto} =~ ^(auto|vps|pc)$ ]] || { echo "RUST_ON=auto|vps|pc" >&2; exit 2; }
# the job's declared need (host.sh): 24 GB is the VPS container's limit, RUST_JOBS threads (4 on the PC, 6 on the VPS: the pick uses these unless RUST_JOBS is set)
HEAVY_CLASS=rust; HEAVY_THREADS=${RUST_JOBS:-6}; HEAVY_PC_THREADS=${RUST_JOBS:-4}; HEAVY_MEM_GB=24
# disk (plan 103): the VPS needs GATE_RUST_GB free for a Rust job (scripts/ops/prune.sh: prune_for deletes every unused build cache, any age, before the pick looks); short of it the PC takes the job
HEAVY_DISK_GB=${GATE_RUST_GB:-20}
root=$(git rev-parse --show-toplevel); name=${NAME:-$(git -C "$root" rev-parse --abbrev-ref HEAD | tr -c 'A-Za-z0-9._\n-' _)}
export PRUNE_KEEP="$name"      # this job's own target and source folder are not pruned
case ${1:-} in test|run) pc_pick "${RUST_ON:-auto}"; rc=$?; [ $rc = 0 ] || exit $rc; ON=$PICK ;; fixtures|wgfx) [ "${RUST_ON:-auto}" = vps ] && ON=vps || ON=pc ;; *) ON=vps ;; esac   # fixtures and wgfx only copy files to the PC: no slot
[ "$ON" = vps ] && { prune_for "$HEAVY_DISK_GB" || echo "[host] vps: only $(free_gb /) GB free after pruning every unused build cache, a Rust job wants $HEAVY_DISK_GB" >&2; }   # a pinned VPS run is not refused: it goes on with what there is
[ "$ON" = pc ] && DJ=4 || DJ=6
J=${RUST_JOBS:-$DJ}; [[ $J =~ ^[0-9]{1,2}$ && $J -ge 1 ]] || { echo "bad RUST_JOBS" >&2; exit 2; }
if [ "$ON" = vps ]; then A=$AIP_DATA/aip; FXD=$AIP_DATA; else A=/root/aip; FXD=/root/aip/fx; fi
# vps: in the rust:1-bookworm image (the host has no C linker), the host's rustup toolchains mounted, no network, RUST_JOBS cpus, 24 GB
vps() { local c=aip-rust-$name-$$; trap "docker kill $c >/dev/null 2>&1; exit 143" INT TERM HUP
  docker run --rm -i --init --name "$c" --network none --cpus "$J" --memory 24g -e HOME=/root -e RUSTUP_HOME=/root/.rustup -e CARGO_HOME=/root/.cargo -v "$HOME/.cargo":/root/.cargo -v "$HOME/.rustup":/root/.rustup \
    -v "$AIP_DATA":"$AIP_DATA" rust:1-bookworm nice -n 10 bash -s; }
pc() { [ "$ON" = vps ] && { vps; return; }; ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=15 -i "$KEY" "$HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -s' | tr -d '\r'; }
FX=$AIP_DATA; SEED=1082013240725284109
# the PC side before any work: nice 10 for everything below, then the job's threads and memory from the PC's shared budget (share.sh, sent inline; a request above the budget is cut with a message;
# CARGO_BUILD_JOBS and RUST_TEST_THREADS follow what was granted), the prune of old trees
SHARE_LIB=$(dirname "${BASH_SOURCE[0]}")/share.sh
RMB=$(( (${HEAVY_MEM_GB} < ${PC_JOB_GB_CAP:-10} ? ${HEAVY_MEM_GB} : ${PC_JOB_GB_CAP:-10}) * 1024 ))
pc_pre() { printf '%s\n' "renice -n 10 -p \$\$ >/dev/null 2>&1"; share_script
  printf '%s\n' "SHARE_WAIT=${RUST_LOCK_WAIT:-1800}; share_take $J $RMB rust-$name || { echo '[host] pc busy: no room in the shared budget' >&2; exit 75; }" \
    'export CARGO_BUILD_JOBS=$SHARE_T RUST_TEST_THREADS=$SHARE_T' "$PC_PRUNE"; }
env_lines() {
  printf '%s\n' '. ~/.cargo/env; set -eo pipefail' "export CARGO_TARGET_DIR=$A/target/$name AIP_DATA=$FXD AIPBOT_CORPUS=$FXD/corpus" \
    "export AIPBOT_SIM_WORLD=$FXD/sim/worlds/$SEED AIPBOT_SIM_CAPTURE=$FXD/t26/out/simrec/capture-1.21.1.jsonl" \
    "export SIM_WG_ORACLE=$FXD/wg/oracle" \
    "export CARGO_BUILD_JOBS=$J RUST_TEST_THREADS=$J" \
    "mkdir -p $A/target/$name && touch $A/target/$name/.used" \
    "$([ "$ON" = pc ] && pc_pre || echo "for d in $A/target/*/; do d=\${d%/}; case \${d##*/} in main-*|tmp) continue;; esac; f=\$d/.used; [ -e \$f ] || f=\$d; [ -n \"\$(find \$f -maxdepth 0 -mmin +10080)\" ] && rm -rf \$d; done; true")" \
    "cd $A/src/$name"
}
sync() {
  # stdin of wsl.exe carries the tar (binary-safe over the Windows OpenSSH), then the script runs in a second call
  if [ "${DIRTY:-0}" = 1 ]; then (cd "$root" && git ls-files -z -co --exclude-standard -- rust tools/sim tests tools/order-ml models scripts | tar --null -T - -cf -)
  else git -C "$root" archive --format=tar HEAD rust tools/sim tests tools/order-ml models scripts; fi |
    if [ "$ON" = vps ]; then bash -c "rm -rf $A/src/$name && mkdir -p $A/src/$name && tar xf - -C $A/src/$name"; else ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" "wsl.exe -d Ubuntu-24.04 -- bash -c \"rm -rf /root/aip/src/$name && mkdir -p /root/aip/src/$name && tar xf - -C /root/aip/src/$name\""; fi
}
# FX_CHECK=1 (the gate): on the PC the fixtures of the parity tests and host_sim must be there and not older than the corpus, or the tests would skip and the coverage would drop; copied again when not
fx_check() {
  [ "${FX_CHECK:-0}" = 1 ] && [ "$ON" = pc ] || return 0
  local want have; want=$(stat -c %Y "$FX/corpus" 2>/dev/null || echo 0)
  have=$(printf '%s\n' "for f in /root/aip/fx/sim/worlds/$SEED/meta.json /root/aip/fx/t26/out/simrec/capture-1.21.1.jsonl; do [ -f \$f ] || exit 3; done; stat -c %Y /root/aip/fx/corpus" |
         ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=15 -i "$KEY" "$HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -s' 2>/dev/null | tr -d '\r' | tail -1)
  [[ $have =~ ^[0-9]+$ ]] && [ "$have" -ge "$want" ] && return 0
  echo "[host] pc: fixtures missing or older than the corpus: copying them (rust.sh fixtures)" >&2
  (cd "$FX" && tar cf - corpus "sim/worlds/$SEED" t26/out/simrec/capture-1.21.1.jsonl) |
    ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -c "mkdir -p /root/aip/fx && tar xf - -C /root/aip/fx"'
}
case ${1:-} in
  fixtures) [ "$ON" = vps ] && exit 0; (cd "$FX" && tar cf - corpus "sim/worlds/$SEED" t26/out/simrec/capture-1.21.1.jsonl) |
              ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -c "mkdir -p /root/aip/fx && tar xf - -C /root/aip/fx"' ;;
  wgfx) [ "$ON" = vps ] && exit 0; (cd "$FX" && tar cf - wg/oracle) |
          ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -i "$KEY" "$HOST" 'wsl.exe -d Ubuntu-24.04 -- bash -c "rm -rf /root/aip/fx/wg/oracle && mkdir -p /root/aip/fx && tar xf - -C /root/aip/fx"' ;;
  test) shift; fx_check; sync; { env_lines; printf '%s\n' 'cd rust/aipbot && cargo +1.99.1 fmt --check && cargo +1.99.1 clippy -q --all-targets -- -D warnings' \
          "cargo +1.99.1 test -q $*" 'cd ../../tools/sim && cargo +1.99.1 test --release -q'; } | pc ;;
  run) shift; fx_check; sync; { env_lines; printf '%s\n' "$*"; } | pc ;;
  *) sed -n 2,10p "$0"; exit 2 ;;
esac
