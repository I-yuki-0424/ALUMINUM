# Unit scale: the builder's load curve on current main, the chosen path and N*, and three walking limiters tried (one kept) (TASK-20261214-098, 2026-12-14)

The load curve of the default builder on the owner's whole main storage blueprint, re-measured at 12 / 24 / 32 / 40 / 48 bots on main `1527fcef`
(after limit-2, host-cpu and unit-waits). It also records the choice of build path and crew size N*, and the A/B of each change tried against the largest non-placing share at N*.
Goal: 300,650 blocks in 300 game minutes = **1,002 blocks per game minute**, with the server and host at real-time speed (>= 1.0 game min per wall min).

## Method

- **Bench:** `scripts/sim/msbench.sh` with `MSBENCH_ON=pc`, the 12-11 copy `mainstorage-Original-ver1.litematic`, whole blueprint, `GAME_MIN=30`, `CAP=80`, `CI_CPUS=2`.
- **Host:** every run went to the owner's PC. The PC was shared with other agents' benches. Its 1-minute load (mean over the run) is recorded per row.
- **Counting:** game-time numbers are exact (lockstep) and do not depend on the host; speed and cpu do.
- **Derived figures, as in unit-loadcurve.md:**
  - Steady = from the first progress sample with a placement (480 game s at every size) to the end.
  - Steady shares = growth of each time-table name over that window / (bots x window).
  - Host cpu s per game s and speed come from the `[host] sim` lines from game 480 s on.
  - Extraction: a throwaway script outside the repository.
- **Tree:** `9df9cceaf853` = main `1527fcef` unchanged.
  - Its 12-bot run gives the same line (`placed=5420`, steady 20.51) and the same final `[det] 978927c15b2aff83` as unit-waits' main arm (`7515a656`) and limit-2's kept arm.
  - So that arm's region set `msbench-set/w098a` is this tree's R1..R6 x 12 baseline.

## 1. Load curve (whole blueprint, 30 game minutes, main `1527fcef`)

| bots | placed | placed @20 min | crew steady / game min | per-bot steady | crew, last 10 game min | temps per block | host cpu s per game s (steady) | speed (steady / whole run) | PC load (mean) | gap to 1,002 (steady) |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 12 | 5,420 | 2,582 | 246 | 20.51 | 283 | 0.66 | 0.95 | 0.95 / 1.19 | 16.5 | 4.1x |
| 24 | 8,196 | 4,420 | 372 | 15.50 | 377 | 0.78 | 1.59 | 0.56 / 0.76 | 13.5 | 2.7x |
| 32 | 7,552 | 5,033 | 343 | 10.71 | 251 | 0.95 | 2.02 | 0.45 / 0.59 | 11.7 | 2.9x |
| 40 | 6,785 | 4,316 | 308 | 7.70 | 246 | 1.21 | 2.12 | 0.43 / 0.60 | 5.7 | 3.3x |
| 48 | 9,277 | 5,696 | 421 | 8.78 | 358 | 0.67 | 2.39 | 0.38 / 0.53 | 7.3 | 2.4x |

Runs: `$AIP_DATA/t26/out/msbench-pc/1214-085935-b12-9df9cceaf853`, `1214-085956-b24-…`, `1214-090017-b32-…`, `1214-093521-b40-…`, `1214-094947-b48-…`.

**Speed at 12 bots on this busy PC.**
- With the PC at load 16.5, the steady speed was 0.95 at 0.95 cpu s per game s.
- The variant runs below spent the same game time on the PC at loads 4.5-9.9:
  - A: 0.56 cpu s per game s, speed 1.60;
  - B: 0.59 cpu s per game s, speed 1.53.
- So the cpu cost per game second rises with the PC's load (shared cores). The idle-PC figure for main is limit-2's 0.53 / 1.70.
- 24 bots ran at 0.56 here and 0.69 on an idle PC in unit-loadcurve.

### Steady time table (share of bot time after the first placement; `task_gross` left out as in unit-loadcurve)

| bots | walk + up + down | place | trip + retry | idle | peer + handover | named | empty supply trips |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 12 | 25.7 + 16.3 + 2.8 = **44.8 %** | 23.6 % | 8.6 % | 10.6 % | 0 % | 91.6 % | 0 of 49 |
| 24 | 23.7 + 12.2 + 3.4 = **39.3 %** | 17.2 % | 19.4 + 2.9 % | 8.9 % | 2.9 % | 92.5 % | 932 of 1,037 |
| 32 | 15.6 + 10.9 + 5.1 = 31.6 % | 12.4 % | **22.7 + 5.9 %** | 12.9 % | 8.3 % | 95.1 % | 2,544 of 2,706 |
| 40 | 18.0 + 8.0 + 2.1 = 28.1 % | 8.0 % | **26.4 + 3.2 %** | 22.5 % | 5.2 % | 96.6 % | 1,706 of 1,891 |
| 48 | 11.9 + 6.8 + 2.2 = 20.9 % | 9.3 % | **35.1 + 1.6 %** | 23.0 % | 5.1 % | 96.3 % | 1,067 of 1,286 |

**Gap and next limiter per row:**
- **12:** 246 steady, 4.1x short. The next limiter is walking and climbing (44.8 %, about twice the placing share). A place claim batches 5.2 of the 26.5 doable cells in reach of its stance (last 12 game minutes).
- **24:** 372 steady, 2.7x short. Walking 39 %, then trips 22 %: 90 % of the trips come back empty (limiter 1 of unit-loadcurve).
- **32:** 343 steady, 2.9x short. Trips 29 % (94 % of them empty), then walking.
- **40:** 308 steady, 3.3x short. Trips 30 %, then idle 23 %: `idleBy` the ready work needs items that are out of stock 6,437 bot-s, nothing ready in the tour area 5,286 bot-s (whole run).
- **48:** 421 steady, 2.4x short; the highest crew output measured. Trips 37 % and idle 23 %, and the host speed is 0.38.

**Since unit-loadcurve (tree `9e4e23a2`) the curve has risen at every size:**

| bots | steady then | steady now |
| --- | --- | --- |
| 12 | 180 | 246 |
| 24 | 281 | 372 |
| 32 | 369 | 343 |
| 48 | 357 | 421 |

32 bots is the exception. The 32/40 dip and the 48 rise are where the curve sits on the empty-trip loops: few bots make most of the empty trips (24 bots: Bd0x21 504, Bd0a 322, Bd0x23 105 of 932; 32: four bots 1,784 of 2,544; 40: four bots 1,319 of 1,706; 48: four bots 822 of 1,067). That this decides the row is a reading, not tested.

## 2. Build path: the old builder stays the default

The line executor lost the A/B of `docs/proposed/build-order/unit-line.md` (third pass, R1-R6 x 12 bots):
- geometric mean of executor / old 0.34x rate and 0.35x steady over the four regions where both placed;
- R1 and R5 placed nothing with the executor.

So the default is unchanged: no `BUILD_PLAN`, the old claim builder. The executor stays opt-in (`BUILD_PLAN` / `MS_PLAN`).

## 3. N* = 12

- 12 is the only crew size whose steady speed reaches 1.0 on a PC that is not saturated: 1.53-1.70 at loads 2-10, and 0.95 at load 16.5.
- 24 bots ran at 0.56 here and 0.69 on an idle PC in unit-loadcurve, with steady cpu cost 1.59 s per game s. The single game-loop thread cannot reach that without a worker pool (unit-host-cpu, item 6).
- The crew output keeps rising past 12 bots (372 at 24, 421 at 48), but only below real-time speed.
- 16-20 bots were not measured. They may sit at speed ~1.0 with more output than 12. That is one equal-seed run pair, left for later.

## 4. Limiter at N*: walking and climbing (44.8 %). Three changes: two lost and were removed, one (C) is kept

Every arm uses the whole blueprint, 12 bots, 30 game minutes, on the PC.
- Main = `1214-085935-b12-9df9cceaf853`: 5,420 placed, steady 20.51.
- The variants were built on throwaway detached worktrees. Only C (kept) is on the branch; A and B were never committed to it.
- **Rule:** keep a change only if the whole blueprint rises. Only then run R1..R6 x 12 against `w098a` as a regression check. Region falls are reported, and the whole blueprint decides.
- A and B did not rise, so their region sets were not run. One region run of A was started and stopped after A's whole-blueprint loss.

| arm | change | placed | steady / bot-min | crew steady | walk + up + down | place | idle | batch / doable in reach (last 12 min) | temps / block | verdict |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| main | | 5,420 | 20.51 | 246 | 44.8 % | 23.6 % | 10.6 % | 5.2 / 26.5 | 0.66 | |
| A | `WINDOW_CREW` 10 -> 13 (`build/job.rs`) | 3,768 (−30.5 %) | 14.23 | 171 | 47.5 % | 20.2 % | 10.3 % | 5.4 / 44.3 | 0.94 | **removed** |
| B | `SMALL_BATCH` 2 -> 4 (`build/job/claim.rs`) | 4,944 (−8.8 %) | 18.70 | 225 | 51.1 % | 23.6 % | 3.7 % | 7.5 / 25.8 | 0.76 | **removed** |
| C | dense-seed bonus (`claim.rs` seed score) | **5,955 (+9.9 %)** | **22.53** | **270** | 44.6 % | 27.6 % | 4.1 % | 6.8 / 25.3 | 0.56 | **kept** |

Runs: A `msbench-pc/1214-100101-b12-a1135b1c2dfc`, B `1214-110057-b12-b-ea3baa6b6be8`, C `1214-110127-b12-c-e8f16fa7a55f`.

**A: a taller place window (13 layers).**
- This was unit-limit-2's "12-14 may give more".
- The reach of a stance grew (44 doable cells), but its batch did not (5.4).
- The extra open layers left more cells hanging, with more temporaries per block (0.94).
- The `spawn` share rose to 4.5 % of bot time, from 0.8 % (its cause was not examined).
- **Verdict:** the window stays at 10.

**B: set aside place claims of 4 or fewer cells (was 2).**
- Batches grew, 5.2 -> 7.5, and idle fell, 10.6 -> 3.7 %.
- Walking rose from 44.8 to 51.1 % and placed fell 8.8 %. A likely reading is that the larger batches lie farther from the bot; the walk distances were not examined.
- **Verdict:** `SMALL_BATCH` stays at 2.

**C: prefer seeds in dense clusters of doable place cells.**
- The change: a seed score bonus of 0.5 per doable place cell in the seed's 3x3x3 block of 4-cell grid cells, capped at 24 cells, for crews of 8 or more.
- The aim is to send claims where a stance reaches many cells, without changing the bottom-up order by more than about 12 layers.
- **Whole blueprint:** placed 5,420 -> 5,955 (+9.9 %); placed at 20 game minutes 2,582 -> 3,055.
  - Steady 20.51 -> 22.53 per bot-minute: 246 -> 270 per game minute for the crew.
  - Last 10 game minutes: 283 -> 290 per game minute, only +2.5 %. **The gain is front-loaded:** +473 blocks by minute 20, +62 in minutes 20-30. Whether C still beats main late in a long build is **open**. Its check is one pair: `RESUME=1214-090030-b12` on a main tree and `RESUME=1214-113417-b12-c` on this branch, `GAME_MIN=60` (the checkpoints stay on the PC). It was not run.
- **Bot time:** the place share rose 23.6 -> 27.6 % and idle fell 10.6 -> 4.1 %. The walking share stayed the same (44.6 %), but it now buys more blocks: batch 5.2 -> 6.8.
- **Temporaries** per block fell 0.66 -> 0.56.
- **Host:** 0.70 cpu s per game s, speed 1.28 steady at PC load 9.9. That is within N*'s real-time range. At the same PC load, B cost 0.59. Main was measured only at load 16.5 (0.95) and on an idle PC (limit-2: 0.53), so C's host cost against main at equal load is not measured.
- **Regions** (R1..R6 x 12, 30 game minutes, label `msbench-set/t13-C` against `w098a`, the same main behaviour):

  | region | placed main | placed C | steady main | steady C | ratio |
  | --- | --- | --- | --- | --- | --- |
  | R1 | 1,581 | 1,518 | 4.63 | 4.44 | 0.96 |
  | R2 | 3,389 | 3,411 | 9.92 | 9.99 | 1.01 |
  | R3 | 2,543 | 2,554 | 7.53 | 7.56 | 1.00 |
  | R4 | 2,368 | 2,122 | 6.93 | 6.21 | 0.90 |
  | R5 | 1,513 | 1,620 | 4.51 | 4.83 | 1.07 |
  | R6 | 2,835 | 3,078 | 8.31 | 9.03 | 1.09 |

  - Geometric mean of the steady ratios: 1.00.
  - **R4 (the sorter row) −10 % and R1 −4 % are measured regressions.** The bench is deterministic. limit-2 used a 5 % regression limit, and unit-waits counted 6-8 % region falls against its change. They are accepted here only because the whole blueprint decides this task's verdict.
  - R4 is the first thing to look at if C is revisited, for example by gating the bonus by kind or by faced cells.
- **Verdict: kept.** It is on the branch as one commit in `rust/aipbot/src/build/job/claim.rs`.
  - The bonus is computed only for crews of `CREW_WINDOW_MIN` (8) bots or more. Below 8 bots the score is main's, so 4-bot behaviour is unchanged by construction. This was not re-run.
- **Narrow test:** `RUST_ON=pc RUST_JOBS=4 DIRTY=1 scripts/pc/rust.sh run 'cd rust/aipbot && cargo test --release -q build'`. Every test binary reports `ok`, none failed (lib 113 passed, 2 ignored).

## 5. Remaining gap and the next limiter

**At N\* = 12 with C:** 270 blocks per game minute steady (290 in the last 10 game minutes), against 1,002 needed. That is **3.7x short** on this 22-minute steady window. In the last 10 game minutes C is level with main (290 vs 283), so on a long build the gap is closer to 3.5-3.9x and is not measured.
- The steady projection of this 30-minute run is minute 1,120 (msbench `projected_min`), against 300.
- Walking and climbing are still the largest non-placing share: 44.6 % of bot time against 27.6 % placing.
- Batches are 6.8 of the 25 doable cells in reach of a stance. unit-limit-2 found that 78 % of the cells left out hang in the air.
- Next candidates, not tried:
  1. Count the faced cells (not all doable cells) in C's density, so that clusters of hanging cells are not preferred.
  2. Tune `DENSE_W` / `DENSE_CAP`: only 0.5 / 24 was measured.
  3. Measure 16 and 20 bots for an N* between 12 and 24 at speed >= 1.0.

**Above N\*:**
- The best crew output measured is 421 per game minute at 48 bots (2.4x short), at speed 0.38.
- From 24 bots up the next limiter is the empty supply trips: 83-94 % of all trips come back empty (24: 90 %, 32: 94 %, 40: 90 %, 48: 83 %), most of them from three or four looping bots. Trips and idle together take 42-60 % of bot time at 32-48 bots. The out-of-stock idle at 40-48 bots fits these loops; it was not traced bot by bot.
- limit-1's fixes for this are on the do-not-retry list. unit-limit-1 left one lead untried: a claim that prefers ready cells of the kinds the bot carries.
- Reaching real-time speed above 12 bots also needs the host's worker pool (unit-host-cpu item 6): the steady cost is 1.6-2.4 cpu s per game s at 24-48 bots on one game-loop thread.
