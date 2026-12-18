# Unit 102-limits: longer build limits, a closed end state, and the faults that show after game minute 30

TASK-20261218-102, task t5 of plan 102 (branch `p102-limits`). It raises the build limits so that late faults can show, makes every run end in one named state, and lists
what a long baseline shows after game minute 30. Every rate and count below comes from the Rust server (msbench, simulated). `placed` and the `[progress]` figures are
**the builder's own count**. The `right` and `wrong` figures at the end are the server's judge.

## 1. The new limits

| where | test or condition | before (game min) | now | file |
|---|---|---|---|---|
| simulated CI | place_c | 15 | 45 | scripts/ci/plan.txt |
| simulated CI | build_t (sorter cell) | 15 | 45 | scripts/ci/plan.txt |
| simulated CI | build_ci (CI-build, 8 bots) | 15 | 45 | scripts/ci/plan.txt |
| simulated CI, supply plan | build_ms (CI-build, 8 bots) | 30 | 90 | scripts/ci/plan-supply.txt |
| msbench default | `GAME_MIN` | 30 | 120 | scripts/sim/msbench.sh |
| final-sim / final-real | (a) region of the main storage, 4 bots | 30 | 120 | scripts/eval/plans/final-sim.txt, final-real.txt |
| final-sim / final-real | (c) natural ground, 4 bots | 60 | 180 | same |
| final-sim | (d) CI-build, 8 bots | 30 | 90 | same |
| final-sim | (b) the whole blueprint, 12 bots | 30 | 300 (the goal is 5 h) | same |

`scripts/ci/baseline.json` was rewritten from a fresh simulated CI of place_c, build_t and build_ci at 45 game minutes (run `simci-1218-1537-7c359ea5-p102`, commit 7c359ea5).
build_t finishes before the limit (11 to 75 s wall), so its rows did not change. place_c and build_ci still fail on every seed: they are known failures with limits.

**Gate wall time.** The same three tests took these wall seconds per run (`tests.txt`):

| test | gate run a1e78b6f (15 min limit) | ci.sh run 7c359ea5 (45 min limit) |
|---|---|---|
| place_c | 67 to 88 s | 145 to 338 s |
| build_t | 11 to 50 s | 11 to 75 s |
| build_ci | 66 to 82 s | 219 to 324 s |
| sum over 18 runs | 1,071 s | 3,179 s |

- The 18 runs together take 2,108 run-seconds more.
- The gate's simulated-CI stage of a1e78b6f ran all 66 runs in about 8 min of wall time (17:07 to 17:15; 2,715 run-seconds, about 5.7 runs at once).
- At that parallelism the stage grows to **about 14 min** (an estimate: 8 + 2,108 / 5.7 / 60). It cannot be shorter than the longest single run, 338 s.
- `ci.sh` with only these three tests took 19 min of wall time (15:37 to 15:56), sharing the VPS with other runs.

## 2. The closed end state

Every msbench and build_t run ends in exactly one of these states. msbench prints it as `end=` in the MSBENCH and RESULT lines. build_t prints it as `[end]`.
The rule is in `scripts/t26/validity.js` (`endOf`).

| state | meaning | exit |
|---|---|---|
| finished | the job ended by itself | 0 (complete and correct) or 3 |
| time_up | the game-minute limit was reached | 3 |
| stalled | no progress, or the job gave up (early stop, incomplete, cancelled, below) | 4 |
| invalid | the validity verdict is INVALID (CLAUDE.md "Measurement validity") | 5 |
| crashed | crash, out of memory, an unknown state, or no result line | 6 |
| hung | the wall cap killed the container | 7 |

- Only finished and time_up count as measurements.
- Every other state exits non-zero (4 to 7, `END_CODE`) and names its cause (`end_why=` for stalled, crashed and hung; the validity field for invalid). When two states hold, the order is hung > crashed > invalid > stalled > finished, time_up.
- A run that ends early without saying why can no longer pass.
- The cases are in `tests/test_t26_validity_pure.js`, one per state: 23 of 23 passed in the playwright image (node + python3).
- `tests/test_eval_report_pure.js` passed 14 of 14 there, including the `given_up=` case (R6).
- In node:20-slim both files exit 0 but skip their python cases.

R6 is also fixed in build_t: `projected_min` takes the judge's start count only when the job has no survey of its own (its survey `right` is 0).

## 3. The long baseline

- **Plan.** `scripts/eval/plans/long-102.txt`, label `p102-long`, commit b9b1e10a. Runs are in `$AIP_DATA/t26/out/eval/p102-long/runs/`. Each run's log is the
  `msbench-fixed.log` that its `err` names.
- **Code tested.** b9b1e10a has the same `rust/` and `tools/sim` as this branch (`git diff --stat b9b1e10a HEAD -- rust tools/sim` is empty). Later commits change only
  scripts, tests and docs.
- **Hosts.** Every run went to the VPS, two at a time, sharing it with another task's evaluation (`p102-before`).
- **Why not the PC.** The PC had no free slot. Its share showed `pc -2/8 threads` when the runs were picked. `scripts/eval/run.sh` unsets `PC_SHARE` (line 52), so PC_SHARE=100 cannot
  apply through it, and the runner was not changed.
- **Seeds.** At about 2 h for 9 to 11 runs, five seeds per condition did not fit. The runner was stopped after the seeds below.
- **Fewer than 5 seeds per condition: INCONCLUSIVE** for any comparison of the old builder with the sweep builder. The tables below are observations, not rates.

### End states

| condition | runs ended | finished | time_up | stalled / invalid / crashed / hung | judge at the end (right / non-air) |
|---|---|---|---|---|---|
| a/old (region, 4 bots, 120 min) | seeds 1, 2 | 0 | 2 | 0 | 1,579 and 1,626 / 26,919 |
| a/sweep | seeds 1, 2 | 0 | 2 | 0 | 25,365 and 25,054 / 26,919 |
| c/old (natural, 4 bots, 180 min) | worlds 7909…, 8573… | 0 | 2 | 0 | 1,428 and 1,428 / 1,501 |
| c/sweep | world 7909… (8573… still running when the runner was stopped) | 0 | 1 | 0 | 1,427 / 1,501 |
| d/old (CI-build, 8 bots, 90 min) | seed 1 | 0 | 1 | 0 | 1,805 / 1,908 |
| d/sweep | seed 1 | 0 | 1 | 0 | 1,855 / 1,908 |

- **No run finished.** Every run reached its limit with wrong cells, as in eval-101.
- **No run was invalid.** None stalled, crashed or hung.
- The longer limit shows what happens after minute 30. Each table below is built from the runs' own `[progress]`, `[stall]`, `[left]`, `[temps]` and `[judge]` lines.

### What `placed` does after minute 30 (builder's own count)

| run | placed @30 | @60 | @90 | @120 | @180 | longest window with no new `placed` after min 30 |
|---|---|---|---|---|---|---|
| a/old s1 | 438 | 575 | 641 | 1,079 | | 16.5 game min (21.9 to 38.4) |
| a/old s2 | 645 | 718 | 811 | 1,136 | | 13.9 (26.7 to 40.5) |
| a/sweep s1 | 24,616 | 25,422 | 25,735 | 25,927 | | 4.8 (103.5 to 108.3) |
| a/sweep s2 | 24,527 | 25,247 | 25,678 | 26,038 | | 1.1 |
| c/old 7909… | 774 | 1,084 | 1,107 | 1,125 | 1,140 | 15.5 (139.2 to 154.7) |
| c/old 8573… | 234 | 939 | 1,090 | 1,110 | 1,146 | 7.5 (167.5 to 174.9) |
| c/sweep 7909… | 1,411 | 1,459 | 1,464 | 1,470 | 1,478 | 17.1 (60.3 to 77.3) |
| d/old s1 | 1,349 | 1,686 | 1,811 (end) | | | 2.0 |
| d/sweep s1 | 1,633 | 2,012 | 2,093 (end) | | | 7.5 (65.6 to 73.1) |

- **The sweep builder** places 92 to 95 % of its 120-minute total on the region by minute 30. In the next 90 minutes it adds about 1,300 to 1,500 blocks.
- **On natural ground** both builders add almost nothing after minute 60: at most 56 blocks in 120 game minutes, while about 73 cells stay wrong.
- **Stall measures stop at the strokes' end.** `stall_report.py` and `longestStallS` measure only up to the end of the strokes, near minute 30 on the region. The late windows above come from the
  `[progress]` lines.

### Late faults (first seen after game minute 30)

Owners: t2 = retry timers, t3 = containers, t4 = mover and paths, t5 = this unit.

| # | fault | first minute | run folder (`runs/…`, log) | evidence | cause | owner |
|---|---|---|---|---|---|---|
| L1 | **finish never reached: cells parked with no stance** | 45 (a/sweep s1: parked 29 → 862); 45 (s2: 0 → 96) | a-sweep/1.sample.1 (`simci-1218-1700-…-s-ed2xb`), a-sweep/2.sample.1 (`simci-1218-1838-…-s-ere27`) | parked 924 and 658 at minute 120. `[left]`: "parked: no stance" 754 / 384, "parked: no way to the stance" 159 / 268. Progress `right` flat from minute 81 / 89 | After the strokes end, the rest cells (rails, wall torches, hoppers, observers, inside the built mass) have no stance the place search accepts (`rejected {"solid":…,"way":12}`) or no path to one. | t4 (paths and stances); evidence only |
| L2 | **built cells dug again by a shut-in bot** | 59 (d/sweep s1) | d-sweep/1.sample.1 (`simci-1218-1758-b9b1e10a-msbb8-s-etw7a`, log lines 2,460 to 3,540) | the judge's `right` in `[progress]` falls 81,484 → 80,948 between minutes 60 and 90. Bd0g: "[move] no start at 38,-20,11 (in air, on smooth_quartz_stairs)", "closed in … out", "wedged … dug composter, smooth_quartz_slab", "dug the built smooth_quartz_stairs … on the way out" (40 times) | The mover sees a bot standing on stairs as in the air and has no start. The bot digs out through built cells, and they become place tasks again. | t4; evidence only |
| L3 | **temporaries left and still growing** | 75 (d/sweep s1: 439 → 931 in place at minute 90) | d-sweep/1.sample.1 | `[temps]` at the end: 901 left, 881 inside the box ("a tall column: from its top" 604, "orphaned (left by the pit)" 185). Pillar placements 13,166 → 15,650 in minutes 75 to 90. Judge: 881 cells that should be empty hold something | Bots climb more and more late (pillars to cells reached only from above, and escape pits). Tall columns are removed only from their top, and nobody goes back up. | t4 for the climbing and pits; the untemp order is the builder's. Not fixed here (see section 4) |
| L4 | temporaries left (old builder) | 45 (d/old s1: 106 → 323) | d-old/1.sample.1 (`simci-1218-1740-b9b1e10a-msbb8-ehobn`) | 278 left, 275 cells that should be empty hold something. 23 `[stall]` lines "wait: hand-over (asker)" after minute 30 | Same shape as L3 with the old builder. The hand-over waits hold bots that could untemp. | t2 (hand-over waits); evidence only |
| L5 | temporary churn without progress (old builder) | whole run, visible after 30 | a-old/1,2; c-old/both | a/old: temporaries `removed` 3,763 → 15,311 from minute 30 to 120 while `placed` grows by 641. c/old: `removed` 14,276 and 17,761 for 1,140 placed (`temps_per_block` 12.6 to 15.6) | The old builder places and removes temporary blocks again and again for each cell (ladders to cells it then cannot place) | t4 (access and paths); evidence only |
| L6 | **strokes given up for want of an item (R2)** | 51 and 55 (d/sweep s1) | d-sweep/1.sample.1 (log lines 1,966 to 2,289) | "stroke 48 given up (noItem) … no repeater" (24 cells), "stroke 69 given up (noItem) … no redstone_torch" (4 cells). Bd0c took 7 repeaters at line 1,798 (it asked for 2). The stroke's bot asked 15 times (`5 * SHORTS`) before giving up | Repeaters were in another bot's pack. `there()` sees them, which lengthens the wait from 3 to 15 tries, but nothing hands them over or gives the stroke to that bot, so the stroke is given up anyway. The 24 cells went to the rest. At the end only 1 repeater cell is wrong (`[judge] wrong cells by what they hold`), so the cost was a slower finish of 28 cells, not lost cells | t5 (stroke supply). Diagnosed, **not fixed** (section 4) |
| L7 | strokes given up as blocked (no floor) | 20 and 21 (a/sweep), 12 to 19 (c/sweep) | a-sweep/*, c-sweep/7909… | "stroke 65 given up (blocked), 313 cells … NoFloor" on both region seeds | Before minute 30, so not a late fault. Listed because its 313 cells feed L1's rest | t4 |
| L8 | old builder out of stock | late (in `[left]` at the end) | c-old/7909… ("out of stock: torch" 15), d-old/1 ("repeater" 2), d-sweep/1 ("rail" 2) | items the stock (blueprint × 1.05) no longer has | Items lost when built or temporary cells are dug (L2, L5). A consequence, not a supply bug of its own | t4 (cause); evidence only |
| L9 | containers empty at the end | end | a-sweep/* (39 of 69 empty), d-sweep/1 (8 empty, 3 wrong items) | RESULT `containers=empty:39` | Container contents are filled late or never | t3; evidence only |

Stalls (`[stall] … no action for N s`, 65 to 76 s each, after minute 30):

| condition | `[stall]` lines | main reason |
|---|---|---|
| a/sweep | 4 and 15 | "nothing to claim … after untemp: no way to the stance" (L1) |
| c/old | 50 and 20 | "nothing to claim" 17, "after clear: no way to the stance" 8, "wait: hand-over" 6 |
| c/sweep | 33 | "nothing to claim" 13, "hand-over" 7 |
| d/old | 34 | "hand-over (asker)" 23 |
| d/sweep | 41 | none named here |

The hand-over waits belong to t2 (retry and wait timers). The "no way to the stance" stalls belong to t4.

## 4. Fixes made here, and what is left

| item | state | before / after |
|---|---|---|
| R6 `projected_min` (build_t) | fixed (commits b9b1e10a, 784887eb) | A job that has not surveyed reports `right 0` of the whole box, air included (7,761,177 cells for the main storage), so the projection used the wrong total. Now the judge's start count of the blueprint's non-air cells is used then. A job that has surveyed keeps its own count. In the baseline every run had a survey, so the figures above use the job's own count (for example a/old s1 `projected_min=2955.6`, a/sweep s1 122.5) |
| R6 `given_up` in MSBENCH and report.py | fixed (b9b1e10a, b1a84dcf) | before: n/a. Now `given_up=1 given_up_by=blocked:1` (a/sweep s1) and `given_up=2 given_up_by=noItem:2` (d/sweep s1) |
| end state (section 2) | fixed (7c359ea5) | before: msbench's `state=` could also be `ended` or `capped`, and a cut run left only the exit code to say why. Now every run has one `end=` from the closed set, with exit 4 to 7 for the four that are not measurements |
| R2 noItem give-ups (L6) | **not fixed** | Diagnosis above. A fix would park the stroke while another bot's pack holds the item, and offer the stroke to that bot. Gain seen in this baseline: 28 cells finished sooner, 1 cell wrong at the end. Testing it needs 5 seeds of d/sweep on both arms (a Rust build on the PC, which had no free slot). Left open |
| end-of-build finish (L1, L3) | **not fixed** | Both come from stances, paths and climbing (t4). The untemp order of tall columns (L3) is the builder's part and is left open: the rest stage would need to send a bot up the column again |

## 5. How to repeat

```bash
export EVAL_MAIN_STORAGE=... EVAL_IRONFARM=... EVAL_NATURAL_SEEDS=scripts/sim/natural-seeds.txt   # the owner's files
scripts/eval/run.sh scripts/eval/plans/long-102.txt --label p102-long        # goes on where it stopped; five seeds take about 5 to 6 h on the VPS alone
python3 /path/to/a/late-fault/script LOG                                     # the tables above came from the [progress], [stall], [left], [temps] and [judge] lines of each msbench-fixed.log
```
