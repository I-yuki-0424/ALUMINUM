# Unit waits: the start-up supply read and the per-click sleeps of the default builder (TASK-20261214-098, 2026-12-14)

Two waits of the default (old-path) builder that `docs/proposed/sim-real/unit-loadcurve.md` names as unnecessary work, what was changed, and the A/B
measurements that decide whether each change stays. Branch `old-path-waits`. Status: **done; both changes lost and were reverted** (`git revert` on the branch); the two harness fixes stay.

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
| R3 | 7.53 | 7.42 | 0.99 | 128 | 96 |
| R4 | 6.93 | 6.13 | 0.88 | 96 | 96 |
| R5 | 4.51 | 5.10 | 1.13 | 128 | 96 |
| R6 | 8.31 | 9.20 | 1.11 | 96 | 128 |

On a region the start-up is 96-128 s (few chests in reach of a cropped site), so change 1 has little to act on there: these differences (-12 % to +13 %, both
signs) are the run-to-run noise of a start-up change, not its effect. Change 1 is judged on the whole blueprint.

## Change 1: whole blueprint (decides)

12 bots, 30 game minutes, PC. Runs are deterministic: the same tree gives the same line (the change-1 arm ran twice, `1214-072832-b12-d45f21e9a5db` from
`67cebf1e` alone and `1214-074729-b12-1887742565a4` from `67cebf1e` + `2a994f5c`: identical lines, the fallback never fired).

| arm | tree (msbench-pc run) | placed | rate | steady | startup_s | temps per block | idle_s |
| --- | --- | --- | --- | --- | --- | --- | --- |
| main `7515a656` + harness fixes | `1214-064456-b12-d343b819cec8` | 5,420 | 15.06 | 20.51 | 480 | 0.66 | 1,681 |
| change 1 (`67cebf1e`, `2a994f5c`) | `1214-074729-b12-1887742565a4` | 3,299 | 9.16 | 12.47 | 480 | 1.21 | 2,466 |

**Verdict: removed.** `startup_s` did not fall (480 in both: the first placement waits for the survey, not only for the read) and placed fell by 39 %. The
split read leaves every bot with a partial view while it starts, and the claims made from it cost more temporaries and idle time. Reverted in `f355aa3e`.

## Change 2: overlapped clicks (main + change 2 only, since change 1 was removed)

Tree `7515a656` + harness fixes + `8fef5d02` + `d8b96d38`. Whole blueprint `1214-080415-b12-0c9bf958afb4`; regions `msbench-set/w098d` against `w098a`.

| arm | placed | rate | steady | startup_s | temps per block |
| --- | --- | --- | --- | --- | --- |
| main | 5,420 | 15.06 | 20.51 | 480 | 0.66 |
| change 2 | 5,373 | 14.93 | 20.32 | 480 | 0.78 |

| region | steady main (`w098a`) | steady change 2 (`w098d`) | ratio |
| --- | --- | --- | --- |
| R1 | 4.63 | 4.56 | 0.98 |
| R2 | 9.92 | 9.17 | 0.92 |
| R3 | 7.53 | 7.49 | 0.99 |
| R4 | 6.93 | 6.48 | 0.94 |
| R5 | 4.51 | 4.99 | 1.11 |
| R6 | 8.31 | 9.18 | 1.10 |

**Verdict: removed.** The whole blueprint does not rise (-0.9 %), and two regions fall by 6-8 %. The 120 ms / 250 ms waits are not on the critical path of
the steady rate: overlapping them moves which cells a batch confirms first, not how many blocks a bot places per minute. Reverted in the commit after
`f355aa3e`. `JUDGE=1` was not run: no change was kept.

## Noise

The bench is deterministic (equal tree, equal line), so there is no same-tree noise; the noise that matters is how far an unrelated behaviour change moves a
region: change 1 barely touches a region's start-up (96-128 s) yet moved steady by -12 % to +13 %. Region changes inside that band are not evidence either way;
the whole blueprint is the deciding number.

## What is left

The wait budget of unit-loadcurve (8.6 % of steady time; supply_wait 20 % of a 30-minute bench) is real time spent, but removing it this way does not turn into
placed blocks. Next candidates stay walking and climbing (31 % of bot time, unit-loadcurve).
