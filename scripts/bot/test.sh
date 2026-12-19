#!/usr/bin/env bash
# Checks of rust/aipbot (docs/implemented/BOT-RUST-v1.md): fmt and clippy on the host, then cargo test in the rust container (the host has no C linker for
# native binaries; AIP_NATIVE=1 (scripts/env.sh: where docker is missing) runs cargo test on the host). The target dir is kept between runs in $AIP_DATA/tmp/aipbot-target-<checkout hash> (incremental builds, plan 103); KEEP_TARGET=0 uses a temporary one that is deleted. The disk rule (scripts/ops/prune.sh) deletes it when / runs short and nothing uses it. Args go to cargo test.
# Modes (first argument; the default runs both): `--static` = fmt and clippy only, `--tests` = cargo test only (the gate runs the static part first, plan 104 t3); the rest of the args go to cargo test.
# Mounts: rust/, tools/sim (the simulator, a path dependency of host::sim) and tests, tools/order-ml (the ranker model) and models (what the tests include or read through ../../) read-only at /w, the target dir; CORPUS (default $AIP_DATA/corpus) read-only at /corpus for the parity tests.
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd); d=$root/rust/aipbot
. "$root/scripts/env.sh"
mkdir -p "$AIP_DATA/tmp"
if [ "${KEEP_TARGET:-1}" = 1 ]; then t=$AIP_DATA/tmp/aipbot-target-$(echo "$root" | md5sum | cut -c1-8); mkdir -p "$t"; else t=$(mktemp -d "$AIP_DATA/tmp/aipbot-XXXXXX"); trap 'rm -rf "$t"' EXIT; fi
mode=all; case ${1:-} in --static) mode=static; shift;; --tests) mode=tests; shift;; esac
if [ "$mode" != tests ]; then
  # both run even when fmt fails: one verdict shows every static fault
  f=0; (cd "$d" && cargo fmt --check) || f=1; (cd "$d" && CARGO_TARGET_DIR="$t/host" cargo clippy --quiet --all-targets -- -D warnings) || f=1
  [ "$f" = 0 ] || exit 1
  [ "$mode" = static ] && exit 0
fi
C=${CORPUS:-$AIP_DATA/corpus}; CV=(); [ -d "$C" ] && CV=(-v "$C":/corpus:ro)
# tests/host_sim.rs: a cached CI world and the captured 1.21.1 login (docs/proposed/bot-rust/sim.md), read-only, when present
SW=${SIM_WORLD:-$AIP_DATA/sim/worlds/1082013240725284109}; SC=${SIM_CAPTURE:-$AIP_DATA/t26/out/simrec/capture-1.21.1.jsonl}
if [ "$AIP_NATIVE" = 1 ]; then
  [ -d "$C" ] && export AIPBOT_CORPUS=$C
  [ -f "$SW/meta.json" ] && export AIPBOT_SIM_WORLD=$SW; [ -f "$SC" ] && export AIPBOT_SIM_CAPTURE=$SC
  cd "$d" && CARGO_TARGET_DIR=$t/host exec cargo test --offline -q "$@"
fi
[ -f "$SW/meta.json" ] && [ -f "$SC" ] && CV+=(-v "$SW":/simworld:ro -v "$SC":/simcap.jsonl:ro -e AIPBOT_SIM_WORLD=/simworld -e AIPBOT_SIM_CAPTURE=/simcap.jsonl)
docker run --rm --network none -e CARGO_TARGET_DIR=/t -e AIPBOT_CORPUS=/corpus -v "$root/rust":/w/rust:ro -v "$root/tools/sim":/w/tools/sim:ro -v "$root/tests":/w/tests:ro -v "$root/tools/order-ml":/w/tools/order-ml:ro -v "$root/models":/w/models:ro -v "$t":/t "${CV[@]}" -w /w/rust/aipbot rust:1-bookworm cargo test --offline -q "$@"
