# HANDOFF: current state (updated 2026-12-19)

## State

- `main` = live worlds = hub = `a1e78b6f` (gate PASS 2026-12-18).
- `main-stage` = `b1153eff` (plans 102 and 103): gate **FAIL**, `scripts/bot/test.sh failed (exit 101)`.
  Details: `/mnt/data/forgeaip-play/ops/gate/last.json`. Fixing it comes before any other work.
- Default builder: the old one (drive). No build has finished, simulated or real (every run `time_up`).

## Next

1. Make the gate pass on `main-stage` so plan 102/103 reach `main`.
2. R13 (REMAINING-WORK 3a): a bot on a hopper cannot start a move.
3. R1: the live worlds have no backup; then R2 (shut-in bot, strokes given up).

## Hazards

- Six real worlds at once use about 45 of 62 GB memory: no build or bench beside such a batch.
- A detached checkout for `scripts/eval/run.sh` suite runs needs an empty `node_modules` directory.
- msbench beside other msbench runs: set `BENCH_ENV=MS_OWN_SRC=1`.
- A new file under `scripts/`, `tests/`, `rust/` or `tools/sim` needs a row in `docs/flows/coverage.tsv`.
- `aipsim-human` (the owner's play server) keeps its world in memory only: never restart it.
- Never `pkill -f` by pattern. Cancelled sweeps leave PC containers `sweep-<label>-*`: kill them by name.
- A PR aimed at `main` never merges: target `main-stage` (`gh pr edit N --base main-stage`).
