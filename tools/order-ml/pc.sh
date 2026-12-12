#!/usr/bin/env bash
# Order-ML on the owner's PC (WSL Ubuntu-24.04; owner 2026-12-12: cargo builds, data generation and training go there, not on the busy VPS).
#   tools/order-ml/pc.sh sync             worktree (rust, tools/sim, tools/order-ml, tests/fixtures) -> /root/aip/order-ml/src
#   tools/order-ml/pc.sh build            cargo build --release of aipbot there (nice 10, 8 jobs), target /root/aip/order-ml/target
#   tools/order-ml/pc.sh run 'cmd'        a shell command in /root/aip/order-ml, foreground
#   tools/order-ml/pc.sh bg NAME 'cmd'    detached, log /root/aip/order-ml/logs/NAME.log
#   tools/order-ml/pc.sh pull REMOTE [LOCALDIR]   file or dir from the PC to here (default /mnt/data/forgeaip-play/order-ml)
#   tools/order-ml/pc.sh push LOCAL REMOTE        a file to the PC (blueprints: the owner's own machine, never the repo)
set -euo pipefail
HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}
SSH=(ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=15 -i "$KEY" "$HOST")
W() { "${SSH[@]}" 'wsl.exe -d Ubuntu-24.04 -- bash -s' | tr -d '\r'; }
root=$(git rev-parse --show-toplevel)
case ${1:-} in
  sync) (cd "$root" && git ls-files -z -co --exclude-standard -- rust tools/sim tools/order-ml tests/fixtures | tar --null -T - -cf -) |
          "${SSH[@]}" 'wsl.exe -d Ubuntu-24.04 -- bash -c "mkdir -p /root/aip/order-ml/src && rm -rf /root/aip/order-ml/src/* && tar xf - -C /root/aip/order-ml/src"' ;;
  build) printf '%s\n' '. ~/.cargo/env' 'cd /root/aip/order-ml/src/rust/aipbot' 'CARGO_TARGET_DIR=/root/aip/order-ml/target nice -n 10 cargo +1.99.1 build --release -j 8 2>&1 | tail -${TAIL:-30}' | W ;;
  devbuild) printf '%s\n' '. ~/.cargo/env' 'cd /root/aip/order-ml/src/rust/aipbot' 'CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_TARGET_DIR=/root/aip/order-ml/target-dev nice -n 10 cargo +1.99.1 build --release -j 8 2>&1 | tail -${TAIL:-30}' | W ;;
  devtest) printf '%s\n' '. ~/.cargo/env' 'cd /root/aip/order-ml/src/rust/aipbot' "CARGO_PROFILE_RELEASE_LTO=off CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_TARGET_DIR=/root/aip/order-ml/target-dev nice -n 10 cargo +1.99.1 test --release -q -j 8 $2 2>&1 | tail -\${TAIL:-40}" | W ;;
  run) printf '%s\n' '. ~/.cargo/env' 'mkdir -p /root/aip/order-ml/logs /root/aip/order-ml/data; cd /root/aip/order-ml' "$2" | W ;;
  bg) printf '%s\n' '. ~/.cargo/env' 'mkdir -p /root/aip/order-ml/logs /root/aip/order-ml/data; cd /root/aip/order-ml' "nohup setsid nice -n 10 bash -c '$3' > logs/$2.log 2>&1 < /dev/null &" 'sleep 2' 'echo started' | W ;;
  pull) L=${3:-/mnt/data/forgeaip-play/order-ml}; mkdir -p "$L"; "${SSH[@]}" "wsl.exe -d Ubuntu-24.04 -- tar cf - -C \$(dirname $2) \$(basename $2)" | tar xf - -C "$L" ;;
  push) printf '%s\n' "mkdir -p $(dirname "$3")" | W; cat "$2" | "${SSH[@]}" "wsl.exe -d Ubuntu-24.04 -- bash -c \"cat > $3\"" ;;
  *) sed -n 2,10p "$0"; exit 2 ;;
esac
