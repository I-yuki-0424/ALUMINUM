# HANDOFF: current state (updated 2026-12-20)

## State

- `main` = `main-stage` = live worlds = hub = `faf325c3` (gate PASS 2026-12-19, plans 102-105; deployed by `aip-deploy`).
- The gate now runs static (fmt, clippy) first and has a docs-only path (plan 105). Before pushing to `main-stage`, run the gate's checks on the same commit.
- Default builder: the sweep builder (`BUILD_SWEEP=0` = the old one). No build has finished, simulated or real (every run `time_up`).

## Next

1. R13 (REMAINING-WORK 3a): a bot on a hopper cannot start a move.
2. R1: the live worlds have no backup; then R2 (shut-in bot, strokes given up).

## Hazards

- Six real worlds at once use about 45 of 62 GB memory: no build or bench beside such a batch.
- A detached checkout for `scripts/eval/run.sh` suite runs needs an empty `node_modules` directory.
- msbench beside other msbench runs: set `BENCH_ENV=MS_OWN_SRC=1`.
- A new file under `scripts/`, `tests/`, `rust/` or `tools/sim` needs a row in `docs/flows/coverage.tsv`.
- `aipsim-human` (the owner's play server) keeps its world in memory only: never restart it.
- Never `pkill -f` by pattern. Cancelled sweeps leave PC containers `sweep-<label>-*`: kill them by name.
- A PR aimed at `main` never merges: target `main-stage` (`gh pr edit N --base main-stage`).
- The deployed gate needs `GATE_BASE_GB` + `GATE_RUST_GB` free on / (or the PC for Rust); the disk was at 6 GB on 2026-12-19 from stale `tmp/aipbot-target-*`.
