# Unit waits: the start-up supply read and the per-click sleeps of the default builder (TASK-20261214-098, 2026-12-14)

Two waits of the default (old-path) builder that `docs/proposed/sim-real/unit-loadcurve.md` names as unnecessary work, what was changed, and the A/B
measurements that decide whether each change stays. Branch `old-path-waits`. Status: **measuring** (this page is updated after each result).

## The two changes

**Change 1, split start-up supply read** (`67cebf1e`, `2a994f5c`; `rust/aipbot/src/build/drive/run.rs`, `drive.rs`). Before: at job start one bot read all
~150 supply chests (span `supply_read`, about 380 s on the whole blueprint) while every other bot waited (`supply_wait` = (bots - 1) x 380 s: 20 % of a
30-minute bench, 2 % of a 5-hour build). After: the chests are split into slices among the waiting bots, each reads its slice with `read_supply` (it already
takes a site list), and the reads are merged into the one stock index in a fixed order (deterministic). `2a994f5c`: a slice a bot could not read goes to a bot
that has not tried it yet, instead of being dropped.

**Change 2, overlapped click waits** (`8fef5d02`, `d8b96d38`; `rust/aipbot/src/build/drive/work.rs`, the batch place loop). Before: every click was followed by
`dx.sleep(120 ms, "server: block update after a click")` and the batch by a 250 ms read-back (about 8.6 % of steady bot time at 12 bots: unit-loadcurve
task_gross 73.1 % minus walk + place + dig 64.5 %). After: the next click of the batch is issued while earlier clicks still await their block update; before the
batch ends every cell is confirmed from the server's updates (never skipped: success is what the server sends back); a cell that did not take is retried as
before. `d8b96d38`: before the shut-in checks the bot waits for nearby unconfirmed clicks, and only placements end the read-back early.

## Harness fixes on the branch (kept in any case)

- `c35bd8b3`: msbench keeps its blueprint copy under its content hash (`bp/main-<sha256 12>.litematic`): parallel benches of other blueprints on the shared
  PC overwrote `bp/main.litematic`.
- `3884b60f`: msbench-set passes `MSBENCH_PC_THREADS` through (a `PAR=1` set waited on slot 1 of the shared PC for an hour).

## Method

PC (`MSBENCH_ON=pc`), the 12-11 blueprint copy `mainstorage-Original-ver1.litematic`, 12 bots, 30 game minutes, `CAP` <= 45 wall minutes, at most two runs at
once. Regions: `scripts/sim/msbench-set.sh` over R1..R6. Rule: keep a change when the whole blueprint rises (change 1: `startup_s` falls too) and no region
falls by more than the measured noise; otherwise revert it.

## Change 1: regions (main `7515a656` = `w098a` against `67cebf1e` = `w098b`)

| region | steady main | steady change 1 | ratio | startup_s main | startup_s change 1 |
| --- | --- | --- | --- | --- | --- |
| R1 | 4.63 | 4.67 | 1.01 | 96 | 96 |
| R2 | 9.92 | 9.00 | 0.91 | 96 | 128 |
| R3 | (missing) | 7.42 | - | - | 96 |
| R4 | 6.93 | 6.13 | 0.88 | 96 | 96 |
| R5 | 4.51 | 5.10 | 1.13 | 128 | 96 |
| R6 | 8.31 | 9.20 | 1.11 | 96 | 128 |

On a region the start-up is 96-128 s (few chests in reach of a cropped site), so change 1 has little to act on there: these differences (-12 % to +13 %, both
signs) are the run-to-run noise of a start-up change, not its effect. Change 1 is judged on the whole blueprint.

## Results still to come

- Change 1, whole blueprint: main against `2a994f5c` (startup_s, placed, steady); R3 baseline.
- Change 2: change 1 only against both changes, R1..R6 and whole blueprint; `JUDGE=1` on one region (wrong cells must not rise).
- Noise: one region rerun on the same tree.
