# HANDOFF: current state (updated 2026-12-19)

## State

- `main` = live worlds = hub = `a1e78b6f` (gate PASS 2026-12-18).
- `main-stage` = plans 102-104. Gate FAIL on `b1153eff` (clippy `collapsible_if`, claim.rs:807; fixed by PR 172) and on `9a68c16f`
  (`tests/test_flows_pure.js`: no TEST-COVERAGE row for the new gate check `static`; fixed by the plan-104 docs PR). Details: `/mnt/data/forgeaip-play/ops/gate/last.json`.
- Default builder: sweep (`BUILD_SWEEP=0` = the old one alone, PR 173). No build has finished, simulated or real (every run `time_up`).
- Guards (plan 104): GitHub CI job `aipbot` and `scripts/hooks/pre-push` run fmt + clippy; the gate runs them first as check `static`.

## Next

1. Watch the gate judge the head of `main-stage`; fix whatever it names before other work.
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
