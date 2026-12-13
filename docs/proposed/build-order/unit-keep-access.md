# Unit keep-access: the mover keeps the bot's access column across walks (K1)

A walk no longer digs the bot's own access (its pillar, its bridge) before it plans: the plan starts from where the bot stands (TASK-20261212-097).

## What changed (rust/aipbot/src/build/mover/moves.rs, `goto_in`)

Before, every `goto` began with `walk_back` (back onto the top of its pillar, the bridge dug) and `unpillar` (the pillar dug down), then planned from the ground. Now the prologue
runs only when it must (`undo_access`): the bot stands on a column of its own and the goal is lower than a drop takes (`must_come_down`), or the plan finds no route from the kept
access (the same try is repeated once after the old prologue). Everything else keeps the access, so the next walk reuses it and the sweep at the end takes it with the area.

## Method

`scripts/sim/msbench-set.sh` on the owner's PC, regions of the main storage blueprint, 30 game minutes, 4 and 12 bots; rate = blocks placed per bot-minute, temps/block =
temporaries placed per block placed. Variants were measured on branch keep-access (`BUILD_KEEP` bit mask: 1 goto prologue = this unit, 2 `behind`, 4 `temps::release` keeping;
M5 cap of a personal column; `BUILD_AREA`); K1 = `BUILD_KEEP=1 BUILD_PILLAR_CAP=0`. Results in `$AIP_DATA/t26/out/msbench-set/ka-*/summary.tsv`.

| region, bots | main rate / temps per block | K1 rate / temps per block |
|---|---|---|
| R1 4 | 6.79 / 5.43 | 11.62 / 2.40 |
| R1 12 | 4.02 / 7.51 | 3.92 / 5.96 |
| R5 4 | 9.46 / 3.70 | 9.65 / 2.72 |
| R5 12 | 3.48 / 7.70 | 4.12 / 4.54 |
| R2 4 | 13.32 / 2.09 | 12.95 / 1.92 |
| R2 12 | 9.66 (froze at 680 placed) / - | 8.37 / 1.67 (3,014 placed, no freeze) |

K7 (all three parts) lost badly at 12 bots (R1 0.46, R2 0.42) and on R5 at 4 bots (1.56); K2 was not finished. **Verdict: K1 wins or is neutral everywhere; the other parts lose.**

## Deleted

`BUILD_KEEP` and its bit mask (`keep_bits`, `access_kept`), bit 2 (`behind` leaving what it dug: `behind` is as on main again), bit 4 (`temps::release` keeping the access in an AREA:
`keep_area`, `keeps_area`, `AREA_FLAT`, `AREA_SWEEP_MS`, the area sweep, the stats `keptArea` / `areaSweep`), the M5 cap (`pillar_cap` hook, `BUILD_PILLAR_CAP`, `over_cap`,
`column_over_cap`, `pillar_capped`, the replan under the cap) and `BUILD_AREA`, with their unit tests. `drive/hooks.rs`, `drive/temps.rs`, `mover.rs` are as on main.
`tests/build_mover_sim.rs` is as on main too: "every temporary block taken back" holds with K1 alone (the branch's relaxed assertion was for bits 2 and 4). `git diff main --stat`
of the code: `build/mover/moves.rs` only.

## Confirmation (label ka-final; the PC, GAME_MIN=30)

| run | result |
|---|---|
| R1 x 4 | rate 11.62, steady 12.35, temps/block 2.40, 1,395 placed: identical to K1 |
| R2 x 12 | rate 8.37, steady 8.82, temps/block 1.67, 3,014 placed, no freeze: identical to K1 |
| whole blueprint x 12 | capped at 19.7 game min (wall cap; the PC was shared): 2,202 placed (main: 1,442 in 30 game min), rate 9.30, steady 15.60 (main 5.44), temps/block 0.90, startup 480 s |
| whole blueprint x 24 | capped at 14.9 game min: 2,195 placed (main: 2,059 in 17.6 game min), rate 6.12, steady 13.14, temps/block 0.48, startup 480 s |
| `build_ci` (simulated CI, seed 88088, fixture CI-build, 8 bots, 15 min + wrap-up) | the branch's parent on main, 1845d8e2: timeout, 81,920 cells judged, 1,031 wrong (80,889 right), 970 placed at 14 min; K1 4a9c3bc5: timeout, 1,006 wrong (80,914 right), 892 placed at 14 min. 2.4 % fewer wrong cells, so no worse; the test fails on both (timeout) |

Reference on main (lead's figures): whole blueprint 12 bots 1,442 placed in 30 game min (steady 5.44); 24 bots 2,059 placed in 17.6 game min.
The whole-blueprint runs were capped by the 60 wall-minute limit (the PC was shared with other sweeps), so they end before 30 game minutes: compare `placed` at the game minutes shown, and `steady`.

Checks on the PC: `cargo test --release` of `build::` in the library (101 passed), `--test build_mover_sim` (passed), clippy `-D warnings` (clean), `cargo fmt --check` (clean).
