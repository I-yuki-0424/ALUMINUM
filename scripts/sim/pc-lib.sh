# scripts/sim/pc-lib.sh   sourced by scripts/sim/sweep.sh and scripts/sim/msbench-pc.sh: how this VPS reaches the owner's PC (WSL Ubuntu 24.04 over the tailnet, key-only ssh).
# Defines HOST, KEY, SSH (ssh to the PC's Windows side), PCSH (a bash script on stdin, run as root in WSL) and pc_ship. Env: FORGEAIP_PC (user@host), FORGEAIP_PC_KEY.
HOST=${FORGEAIP_PC:-sigure@100.120.92.113}; KEY=${FORGEAIP_PC_KEY:-$HOME/.ssh/vps-to-pc}
SSH=(ssh -T -o BatchMode=yes -o IdentitiesOnly=yes -o ConnectTimeout=20 -o ServerAliveInterval=30 -o ServerAliveCountMax=6 -i "$KEY" "$HOST")
PCSH=("${SSH[@]}" 'wsl.exe -d Ubuntu-24.04 -- bash -s')   # a script on stdin, run as root in WSL
pc_ship() {   # pc_ship <remote dir> <local dir> [tar args]: send <local dir>'s files (tar args: what to pack, e.g. `tree` or `.`) into <remote dir> unless <remote dir>/.ok exists
  local r=$1 d=$2; shift 2
  echo "test -f $r/.ok && echo have" | timeout 60 "${PCSH[@]}" 2>/dev/null | tr -d '\r' | grep -q have && return 0
  tar -C "$d" -cf - "$@" | gzip -1 | timeout 1800 "${SSH[@]}" "wsl.exe -d Ubuntu-24.04 -- bash -c \"rm -rf $r && mkdir -p $r && tar xzf - -C $r && touch $r/.ok\"" >/dev/null 2>&1
}
