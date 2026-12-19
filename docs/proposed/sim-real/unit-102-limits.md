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

From 7c359ea5 on, every msbench and build_t run ends in exactly one of these states. msbench prints it as `end=` in the MSBENCH and RESULT lines. build_t prints it as `[end]`.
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
- **Hosts.** Every run went to the VPS, two at a time, sharing it with another task's evaluation (`p102-before`) and a gate run.
- **Why not the PC.** Through `run.sh` the PC is used only inside its 50 % share. `run.sh` unsets `PC_SHARE` (line 52), so PC_SHARE=100 cannot apply through it, and the runner
  was not changed. At that share the PC showed `pc -2/8` to `pc -4/8` threads free (other jobs held it) each time a run was picked.
- **Seeds.** Five seeds did not fit. 19 runs took 17:35 to 21:00, and the runner was stopped (SIGTERM) after the third seed of every condition. a/sweep seed 4 was cut while it ran
  and is not counted.
- **The report's own lines** (`report.py`, `p102-long/report.md`), quoted as they stand:

```
CONCLUSION a/old: INCONCLUSIVE: 4 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION a/sweep: INCONCLUSIVE: 3 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION c/old: INCONCLUSIVE: 3 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION c/sweep: INCONCLUSIVE: 3 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION d/old: INCONCLUSIVE: 3 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION d/sweep: INCONCLUSIVE: 3 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION a (sweep - old): INCONCLUSIVE: 3 paired simulated seeds; at least 5 needed
CONCLUSION c (sweep - old): INCONCLUSIVE: 3 paired simulated seeds; at least 5 needed
CONCLUSION d (sweep - old): INCONCLUSIVE: 3 paired simulated seeds; at least 5 needed
CONCLUSION overall: INCONCLUSIVE: 9 of 9 conclusions have no number
```

- The tables below are observations, not rates.

### End states

The baseline ran b9b1e10a, before 7c359ea5, so its lines carry `state=` and `validity=` but no `end=`. The table maps them through `END_OF` and the validity verdict.

| condition | runs | finished | time_up | stalled / invalid / crashed / hung | judge at the end, right of the blueprint's non-air cells |
|---|---|---|---|---|---|
| a/old (region, 4 bots, 120 min) | start seeds 1 to 4 | 0 | 4 | 0 | 1,579 / 1,626 / 1,455 / 1,914 of 26,919 |
| a/sweep | start seeds 1 to 3 | 0 | 3 | 0 | 25,365 / 25,054 / 25,569 of 26,919 |
| c/old (natural, 4 bots, 180 min) | worlds 7909…, 8573…, 1910… | 0 | 3 | 0 | 1,428 / 1,428 / 1,423 of 1,501 |
| c/sweep | the same worlds | 0 | 3 | 0 | 1,427 / 1,430 / 1,421 of 1,501 |
| d/old (CI-build, 8 bots, 90 min) | start seeds 1 to 3 | 0 | 3 | 0 | 1,805 / 1,810 / 1,788 of 1,908 |
| d/sweep | start seeds 1 to 3 | 0 | 3 | 0 | 1,855 / 1,851 / 1,843 of 1,908 |

- **No run finished.** All 19 reached their limit with wrong cells, as in eval-101.
- **None stalled, crashed, hung or was invalid.**
- The longer limit shows what happens after minute 30. Each table below is built from the runs' own `[progress]`, `[stall]`, `[left]`, `[temps]` and `[judge]` lines.

### What `placed` does after minute 30 (builder's own count)

| run | placed @30 | @60 | @90 | @120 | @180 | temporaries in place @30 → end | longest window with no new `placed` that ends after min 30 |
|---|---|---|---|---|---|---|---|
| a/old s1 | 438 | 575 | 641 | 1,079 | | 12 → 15 | 16.5 game min (21.9 to 38.4) |
| a/old s2 | 645 | 718 | 811 | 1,136 | | 12 → 12 | 13.9 (26.7 to 40.5) |
| a/old s3 | 460 | 531 | 576 | 946 | | 13 → 42 | 12.3 (69.9 to 82.1) |
| a/old s4 | 505 | 643 | 766 | 1,403 | | 10 → 15 | 10.1 (60.3 to 70.4) |
| a/sweep s1 | 24,616 | 25,422 | 25,735 | 25,927 | | 671 → 207 | 4.8 (103.5 to 108.3) |
| a/sweep s2 | 24,527 | 25,247 | 25,678 | 26,038 | | 728 → 228 | 1.1 |
| a/sweep s3 | 24,427 | 25,047 | 25,637 | 26,163 | | 723 → 189 | 2.1 |
| c/old 7909… | 774 | 1,084 | 1,107 | 1,125 | 1,140 | 83 → 29 | 15.5 (139.2 to 154.7) |
| c/old 8573… | 234 | 939 | 1,090 | 1,110 | 1,146 | 47 → 26 | 7.5 (167.5 to 174.9) |
| c/old 1910… | 0 | 817 | 1,088 | 1,126 | 1,146 | 1 → 58 | 39.5 (0 to 39.5: the first placement came at minute 39.5) |
| c/sweep 7909… | 1,411 | 1,459 | 1,464 | 1,470 | 1,478 | 263 → 38 | 17.1 (60.3 to 77.3) |
| c/sweep 8573… | 1,131 | 1,485 | 1,500 | 1,511 | 1,525 | 389 → 39 | 21.9 (141.9 to 163.7) |
| c/sweep 1910… | 208 | 1,304 | 1,437 | 1,445 | 1,470 | 86 → 34 | 25.1 (19.2 to 44.3) |
| d/old s1 | 1,349 | 1,686 | 1,811 (end) | | | 106 → 280 | 2.0 |
| d/old s2 | 1,462 | 1,767 | 1,808 (end) | | | 269 → 561 | 9.5 (80.5 to 90.0) |
| d/old s3 | 1,411 | 1,579 | 1,857 (end) | | | 325 → 305 | 5.3 |
| d/sweep s1 | 1,633 | 2,012 | 2,093 (end) | | | 487 → 931 | 7.5 (65.6 to 73.1) |
| d/sweep s2 | 1,807 | 2,019 | 2,032 (end) | | | 544 → 381 | 8.9 (81.1 to 90.0) |
| d/sweep s3 | 1,732 | 1,999 | 2,055 (end) | | | 420 → 254 | 7.5 (58.7 to 66.1) |

- **The sweep builder on the region** places 93 to 95 % of its 120-minute total by minute 30. In the next 90 minutes it adds about 1,300 to 1,750 blocks.
- **On natural ground** neither builder adds more than 60 blocks after minute 90. 71 to 80 cells stay wrong.
- **On CI-build** placement slows after minute 60: 13 to 278 more blocks in the last 30 minutes.
- **Stall measures stop at the strokes' end.** `stall_report.py` and `longestStallS` measure only up to the end of the strokes, near minute 30 on the region. The late windows above come from the
  `[progress]` lines.

### Late faults (first seen after game minute 30)

Owners: t2 = retry and wait timers, t3 = containers, t4 = mover and paths, t5 = this unit. Run folders are under `runs/`; the log is `$AIP_DATA/t26/out/<log>/msbench-fixed.log`.

| # | fault | when | runs and logs | evidence | cause | owner |
|---|---|---|---|---|---|---|
| L1 | **finish never reached: cells parked with no stance** | from 45 on the region | a-sweep/1 (`simci-1218-1700-b9b1e10a-msbb4-rdae8-s-ed2xb`), a-sweep/2 (`…-1838-…-s-ere27`), a-sweep/3 (`…-1951-…-s-e35t7`) | parked 924 / 658 / 1,333 at minute 120. `[left]`: "parked: no stance" 754 / 384 / 955, "parked: no way to the stance" 159 / 268 / 359. The survey's `right` is flat from minute 81 to 89 | After the strokes end, the rest cells (rails, wall torches, hoppers, observers inside the built mass) have no stance that the place search accepts (`rejected {"solid":…,"way":12}`), or no path to one. The same "no stance" class also leads `[left]` in c and d (13 to 157 tasks) | t4 (paths and stances); evidence only |
| L2 | **built cells dug again by a bot that cannot start a move** | after 30 in every a/sweep run; from 59 in d/sweep s1 | a-sweep/1, 2, 3 ("dug the built … on the way out": 560 / 1,020 / 614 lines, of them 557 / 961 / 614 after minute 30); d-sweep/1 (`simci-1218-1758-b9b1e10a-msbb8-s-etw7a`, log lines 2,460 to 3,540: 40 lines) | d/sweep s1: the survey's `right` falls 81,484 → 80,948 between minutes 60 and 90. Bd0g: "[move] no start at 38,-20,11 (in air, on smooth_quartz_stairs)", "closed in … out", "wedged … dug composter, smooth_quartz_slab". Most of the dug cells are smooth_quartz_stairs | The mover treats a bot standing on stairs as in the air and finds no start. The bot digs out through built cells, which become place tasks again: work done twice, and a source of the extra cells | t4; evidence only |
| L3 | **temporaries left, and still growing at the end** | 75 to 90 (d/sweep s1: 439 → 931 in place) | d-sweep/1, 2, 3; d-old/1, 2, 3 | `[temps]` left at the end: d/sweep 901 / 374 / 203, d/old 278 / 529 / 295. Judge: 881 / 354 / 165 and 275 / 530 / 294 cells that should be empty hold something. d/sweep s1 `[temps]` reasons: "a tall column: from its top" 604, "orphaned (left by the pit)" 185. Pillar placements 13,166 → 15,650 in minutes 75 to 90 | Bots climb more and more late: pillars to cells that can be reached only from above, and escape pits. A tall column is removed only from its top, and nobody goes back up | t4 for the climbing and pits. The untemp order is the builder's: not fixed here (section 4) |
| L4 | hand-over waits | after 30 in d/old | d-old/1, 2, 3 (`…-1740-…-ehobn`, `…-1932-…-epoz3`, `…-2034-…-e5crj`) | 34 / 57 / 56 `[stall]` lines after minute 30. In d/old s1, 23 of 34 are "wait: hand-over (asker)" | Bots wait for each other's hand-over while temporaries stay and cells wait | t2 (wait timers); evidence only |
| L5 | temporary churn without progress (old builder) | the whole run, clearest after 30 | a-old/1 to 4, c-old/all | a/old s1: temporaries `removed` 3,763 → 15,311 from minute 30 to 120 while `placed` grows by 641. c/old: `removed` 14,276 and 17,761 for 1,140 and 1,146 placed (`temps_per_block` 12.6 and 15.6) | The old builder places and removes temporary blocks again and again for cells it then cannot place | t4 (access and paths); evidence only |
| L6 | **strokes given up for want of an item (R2)** | 51 and 55 (d/sweep s1); 23 (d/sweep s3, before 30) | d-sweep/1 (log lines 1,966 to 2,289), d-sweep/3 (`…-2042-…-s-ekqid`, line 1,365) | s1: "stroke 48 given up (noItem) … no repeater" (24 cells), "stroke 69 … no redstone_torch" (4 cells). The first short of stroke 48 is at line 1,966 (minute 46), the give-up at line 2,168 (minute 51). Earlier, at line 1,798, Bd0c took 7 repeaters after asking for 2; other trips also brought back more than asked (observer 30 → 59). s3: "stroke 43 … no hopper" (18 cells, minute 23) | Not settled. Two readings fit the log. (a) The items were in another bot's pack: `there()` sees them and raises the limit from `SHORTS` (3) to `5 * SHORTS` tries, but nothing hands them over or gives the stroke to that bot. (b) Over-taking: trips take more than the stroke needs against a stock of the blueprint's count × 1.05, so the last ones run out for others. The log does not say who held the repeaters at minute 51, or which branch gave up. In s1 only 1 repeater cell is wrong at the end, so the cost was a slower finish of 28 cells, not lost cells | t5 (stroke supply). **Not fixed** (section 4) |
| L7 | strokes given up as blocked or with no way | before 30 (11 to 31) | a-sweep/1 to 3 ("stroke 65 … blocked, 313 cells, NoFloor" in each); c-sweep 4 / 4 / 11 strokes; d-sweep/2 and 3 (stroke 68, 13 cells, minute 31) | | Mostly before minute 30, so not a late fault. Listed because its 313 cells on the region feed L1's rest | t4 |
| L8 | out of stock at the end | late (in `[left]` at the end) | c-old/7909… (torch 15), c-old/1910… and c-sweep/1910… (cobblestone_stairs 16 and 24), d-old/1 (repeater 2), d-sweep/1 (rail 2), d-sweep/3 (scaffolding) | Items the stock (blueprint × 1.05) no longer has | Items lost when built or temporary cells are dug (L2, L5) | t4 (the cause); evidence only |
| L9 | containers empty at the end | end | a-sweep/1 and 2 (39 of 69 empty), d-sweep/1 (8 empty, 3 wrong items), d-old/2 (18 empty) | RESULT `containers=empty:…` | Container contents are filled late or never | t3; evidence only |

Stalls (`[stall] … no action for N s`, 65 to 76 s each, after minute 30):

| condition | `[stall]` lines per run | main reasons |
|---|---|---|
| a/old | 0 | |
| a/sweep | 4 / 15 / 6 | "nothing to claim … after untemp: no way to the stance" (L1) |
| c/old | 50 / 20 / 16 | "nothing to claim" (17 of 50 in 7909…), "after clear: no way to the stance" 8, "wait: hand-over" 6 |
| c/sweep | 33 / 27 / 25 | "nothing to claim" 13, "hand-over" 7 (7909…) |
| d/old | 34 / 57 / 56 | "hand-over (asker)" 23 of 34 (s1) |
| d/sweep | 41 / 41 / 39 | |

The hand-over waits belong to t2 (retry and wait timers). The "no way to the stance" stalls belong to t4.

**One run at HEAD (41fe5835).** d/sweep start seed 1 with the plan's arguments, run with msbench directly (`MS_OWN_SRC=1`, VPS, log `simci-1218-2111-41fe5835-msbb8-s`, 547 s wall):

- It printed `end=time_up` in both lines and exited 3. This is the first live run with `end=`.
- It printed `projected_min=116.5`. The offline computation of section 4 gives 116.5 from the same log, so the computed after values there use the same rule as the code.
- `given_up=0 given_up_by=none`.
- **NOT REPRODUCIBLE.** The Rust is the same as the baseline's, and the logs are equal up to line 306, but `[det]` differs from t=2400 on (`f122760ed3dc1278` against the baseline's `1560d19dd2bdb9ca`).
  This is the known open `[det]` mismatch (R4). This run is not compared with the baseline run.

## 4. Fixes made here, and what is left

| item | state | before / after |
|---|---|---|
| R6 `projected_min` (build_t) | fixed (b9b1e10a, then 784887eb) | **Before** (the baseline ran b9b1e10a, whose rule used the judge's start count whenever the survey's total differed from the blueprint's): the sweep runs end at `projected_min` 90.0 (d/sweep, all 3) and 180.0 (c/sweep, all 3), which means "0 left" while 53 to 80 cells are wrong: the placed count passed the need because cells were placed twice. **After** (784887eb: the judge's count only when the job has no survey, `right 0`; otherwise the survey's own count), *computed from the same runs' last `[progress]` lines, not run*: d/sweep 132.8 / 109.8 / 103.6, c/sweep 217.6 / 217.9 / 214.5, a/sweep 128.1 / 129.3 / 126.7 (before 122.5 / 122.0 / 121.4), d/old 98.7 / 95.1 / 107.6 (before 94.4 / 94.6 / 92.0). The survey's count includes the box's air cells that hold temporaries, so the after value also counts the temporaries still to remove |
| R6 `given_up` in MSBENCH and report.py | fixed (b9b1e10a, b1a84dcf) | before: n/a. Now `given_up=1 given_up_by=blocked:1` (a/sweep s1) and `given_up=2 given_up_by=noItem:2` (d/sweep s1) |
| end state (section 2) | fixed (7c359ea5) | before: msbench's `state=` could also be `ended` or `capped`, and a cut run left only the exit code to say why. Now every run has one `end=` from the closed set, with exit 4 to 7 for the four that are not measurements |
| R2 noItem give-ups (L6) | **not fixed** | The cause is not settled (two readings, L6), so no change was made. A fix for reading (a) would park the stroke while another bot's pack holds the item and offer the stroke to that bot. A fix for (b) would cap a trip at what the stroke needs. In this baseline it hit 2 of 3 d/sweep runs (46 cells sent to the rest, 1 wrong cell at the end in s1). Next step: log at each give-up who holds the item, then fix, then 5 seeds of d/sweep per arm. A Rust build for it was not attempted |
| end-of-build finish (L1, L3) | **not fixed** | Both come from stances, paths and climbing (t4). The untemp order of tall columns (L3) is the builder's part and is left open: the rest stage would need to send a bot up the column again |

## 5. How to repeat

```bash
export EVAL_MAIN_STORAGE=... EVAL_IRONFARM=... EVAL_NATURAL_SEEDS=scripts/sim/natural-seeds.txt   # the owner's files
scripts/eval/run.sh scripts/eval/plans/long-102.txt --label p102-long        # goes on where it stopped; five seeds take about 5 to 6 h on the VPS alone
```

## 5. The long evaluation at these limits (task t6)

`docs/results/eval-102-sim.md` (plan `scripts/eval/plans/p102-sim.txt`, label `eval-102-sim`, on the PC):
- a, c and d have n=5 at `cdcc47d3`, with equal `[det]` on every repeat. Every run ended `time_up` except two: c/old on world 1910…, INVALID twice (diamond pickaxe lost at minute 180).
- The script says "sweep is higher" on a (+196.8) and d (+0.7). c is INCONCLUSIVE (4 valid).
- b, f and g (the whole blueprint at 12, 24 and 50 bots) were not run within the time box.
- No run finished its build (L1 and L3 remain).
- The default builder is not switched; the reasons are listed there.
- A fix for the late tour-area idle was tried on d and taken out: no gain shown, and more wrong cells on the old builder.
