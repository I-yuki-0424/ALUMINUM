#!/usr/bin/env bash
# scripts/t26/limits.sh BOTS [--export]   memory, heap, cpus and player slots of a world as a function of its crew size (owner 2026-12-14: "increasing the number of BOTs
# makes the server slower: increase it as appropriate"). Prints KEY=VALUE lines (--export: `export KEY=VALUE`, for `eval "$(limits.sh 50 --export)"`).
#   MAX_PLAYERS  BOTS + 10 (owner and spares), at least 30
#   HEAP         server heap: 3000M + 60M per bot (chunk load and entity tracking grow with the crew)
#   MEM_LIMIT    HEAP + 1 GB off-heap (JIT, netty, metaspace), rounded up to whole GB
#   CPUS         server: 2 + 1 per 20 bots, at most 4 (the tick thread plus generation workers)
#   HOST_MEM     Rust bot host: 1g + 80M per bot (BOT-RUST-v1: 5 MB per bot walking, 195 MB for 8 bots building from the simulator; msbench uses 0.25g per bot with the simulator inside)
#   HOST_CPUS    bot host: 1 + 1 per 16 bots, at most 3 (unit-host-cpu: the driver loop dominates)
#   CONSOLE_MEM  work console, 2g (it holds no world per bot); CONSOLE_CPUS 2
# The host has 62 GB and 12 cores; the other services (Nextcloud, Collabora, MariaDB, ...) keep >= 16 GB and 4 cores, so one world of 60 bots (server 8g, host 6g, console 2g) and a second
# one fit. Limits are ceilings, not reservations. Outputs of the simulator do not depend on cpus.
set -euo pipefail
B=${1:?usage: limits.sh BOTS [--export]}; [[ $B =~ ^[0-9]{1,3}$ ]] && [ "$B" -ge 1 ] || { echo "bad BOTS: $B (1..999)" >&2; exit 2; }
P=$((B + 10)); [ $P -ge 30 ] || P=30
H=$((3000 + 60 * B))
M=$(( (H + 1024 + 1023) / 1024 )); S=$((2 + B / 20)); [ $S -le 4 ] || S=4
HM=$(( 1024 + 80 * B )); HM=$(( (HM + 1023) / 1024 )); HC=$((1 + B / 16)); [ $HC -le 3 ] || HC=3
pre=; [ "${2:-}" = --export ] && pre='export '
printf '%s%s=%s\n' "$pre" MAX_PLAYERS "$P" "$pre" HEAP "${H}M" "$pre" MEM_LIMIT "${M}g" "$pre" CPUS "$S" "$pre" HOST_MEM "${HM}g" "$pre" HOST_CPUS "$HC" "$pre" CONSOLE_MEM 2g "$pre" CONSOLE_CPUS 2 "$pre" MAX_BOTS "$B"
