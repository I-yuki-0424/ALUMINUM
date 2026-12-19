# Report of plan 102: longer build limits, game-tick retries, container and path causes, natural and real verification, the default builder, branch routing

This page answers each of the owner's requests of plan 102 (TASK-20261218-102): the cause found, the fix, the evidence before and after with its run folders, and what is still open.

Rules for the figures (CLAUDE.md "Measurement validity"):
- A rate is quoted as a conclusion only where `scripts/eval/report.py` printed a `CONCLUSION` line with a number. Those lines are quoted as they stand.
- Every other figure is one run or a few runs of one seed each: an observation, not a rate.
- "server" or "judge" = the server's judge; "builder's own count" = `placed`, `[progress]`, strokes given up.
- Run folders are under `/mnt/data/forgeaip-play/t26/out/` (written `$OUT` below) unless a full path is given.

## 1. Result in seven lines

1. **No build was finished**, simulated or real: every measured run ended `time_up` (the closed end states are new, section 2.1).
2. The limits are 3 to 10 times longer. They show late faults L1 to L9: cells parked with no stance, temporaries never removed, built cells dug again. These are the reasons a build does not end.
3. Retries now wait game ticks, not doubling seconds. **No gain was shown** (one seed per arm; the 5-seed runs have no before arm), and the waits that cost time were not retries.
4. Wrong containers are **gaps** (`empty`, `short`), not foreign items. The foreign items of CI-build came three ways: two are fixed (one not re-run on its seed), and one source is not identified.
5. "No movement path" now has one cause per failed search. It is **never the chunk border**. It is mostly the node limit, and one shut-in bot on the main storage (not fixed).
6. The sweep builder is faster where the script can tell (`CONCLUSION a`, `d`), but **the default stays the old builder**.
7. Real servers, old builder, 6 of 6 runs valid (section 3):
   - `CONCLUSION c/old: median 9.8` (natural, 4 bots, 120 min). What stands at the end agrees with the simulator.
   - `CONCLUSION r/old: median 97.7` (region, 12 bots, 90 min). No simulated twin.
   - A fault seen on the real region and not checked in the simulator under the same conditions: a bot on a hopper cannot start a move for 26 to 37 minutes.

## 2. The requests

### 2.1 Longer limits and the faults of a late build

**Cause.** The limits of 15 to 30 game minutes ended every run before any late fault could show.

**Fix.** `docs/proposed/sim-real/unit-102-limits.md` section 1:

| where | before (game min) | now |
|---|---|---|
| simulated CI: place_c, build_t, build_ci | 15 | 45 |
| simulated CI: build_ms | 30 | 90 |
| msbench default | 30 | 120 |
| final evaluation: region (a) / natural (c) / CI-build (d) / whole (b) | 30 / 60 / 30 / 30 | 120 / 180 / 90 / 300 |

- Every run now ends in exactly one state: `finished`, `time_up`, `stalled`, `invalid`, `crashed` or `hung` (`end=`; `scripts/t26/validity.js` `endOf`; commit 7c359ea5).
- The gate's simulated-CI stage grows from about 8 to about 14 wall minutes (an estimate, unit-102-limits section 1).

**Evidence.**
- Long baseline: label `p102-long`, commit b9b1e10a, 19 runs. No run finished; all 19 ended `time_up`.
- Its own lines: `CONCLUSION overall: INCONCLUSIVE: 9 of 9 conclusions have no number` (3 or 4 seeds per condition).
- eval-102-sim (label `eval-102-sim`, commit cdcc47d3): 0 of 31 valid runs ended `finished` (F1).

**Late faults** (unit-102-limits section 3; owner: the unit that took them):

| # | fault | evidence (builder's count unless marked) | state |
|---|---|---|---|
| L1 | cells parked with "no stance" or "no way to the stance": the build cannot end | a/sweep: parked 924 / 658 / 1,333 at minute 120 | open |
| L2 | built cells dug again by a bot the mover thinks is "in air" on stairs | 560 to 1,020 "dug the built … on the way out" lines per a/sweep run | open |
| L3 | temporaries left and still growing at the end | d/sweep s1: 439 → 931 in place; judge: 881 cells that should be empty hold something | open |
| L5 | temporary churn of the old builder | c/old: 14,276 and 17,761 removed for 1,140 and 1,146 placed | open |
| L6 | strokes given up for want of an item (R2) | d/sweep s1: strokes 48 and 69, `noItem` | open: two readings, cause not settled |
| L9 | containers empty at the end | a/sweep 39 of 69 empty | open (section 2.3) |

Also found and fixed on the way:
- **F3, the last diamond pickaxe.** It wore out on natural ground (c/old world 1910…, INVALID `lost_tool` twice, same `[det]`).
  - Cause: `Mover::dig` ignored the owner's keep policy for diamond tools.
  - Fix 91d7bb4b. The same seed is then VALID (`$OUT/simci-1219-0706-91d7bb4b-msbb4-pkfix-na4ef`, unit-102-pickaxe).
- **unit-102-finish (F1).**
  - What holds the last tasks of CI-build: untemp tasks under other temporaries (64 of 132 open in sweep s1; 657 of 865 in old s1), rails out of stock, cells with no stance, and 8 cells 317 blocks up.
  - Two fixes were tried. One had no effect (same `[det]`) and was reverted. The other (`BUILD_FAR_UNTEMP=1`) is off by default and **not measured**.

**Open.** L1, L2, L3, L5, L6 (R2). F1: no run ends `finished`.

### 2.2 Retry timing on game ticks

**Cause looked for.** Do the doubling waits (2 s to 120 s) cost the crew time?

**Fix.** `rust/aipbot/src/build/retry.rs` (unit-102-retry):
- A failed action is retried on the next game tick on which its cause can have changed: a block change within 2 cells, or a pack change.
- Otherwise it is retried after a fixed 20 ticks (1 s), or 100 ticks (5 s) for "no way".
- The bots are staggered by a hash of the name, with at most 4 retries per tick.
- The same applies to the host's cool-down, resume and repair timers and to the reconnect.
- Eight attempts now take about 8 s instead of 50 s.

**Evidence.**
- Before (eval-101-sim bench folders, unit-102-retry section 1):
  - The host timers fired **0 times** in every simulated run.
  - The per-cell cool cost at most 1,700 cell-seconds per run, and it does not hold a bot.
  - The large waits are not retries: `supply_wait` up to 4,394 bot-s, `idle` up to 1,572, `sweepRest` up to 11,130.
- A/B: one seed per arm, region, 4 bots, 60 min (`eval/e102-retry-before`, `eval/e102-retry-after`):
  - placed 571 → 690 (builder's count), judge right 1,055 → 1,111, `idle_s` 0 in both.
  - n=1: **no conclusion**. The 5-seed measurement is eval-102-sim. It ran the new timers in both arms, so it has no before arm for this change.

**Open.** No gain is shown, and none is refuted. The timers matter on a live host (an unhealthy bot waited up to 2 min). No live run measured that.

### 2.3 Container mismatch: gaps or foreign items, and which code path

**Cause.**
- **Most wrong containers are gaps.**
  - 0 of 50 wrong-item containers of the whole main storage (eval-101 b-sweep) held an item the blueprint does not want there. All were `short`.
  - The "variety chests" are the blueprint's own sorter chests (1 each of 15 to 27 items) and the Helper's 43 material chests on the creative world. Each holds many item types by design.
  - Most of the rest are `empty` (placed, never filled) or `not_placed`.
- **Foreign items occurred only in CI-build's filter hoppers:** 4 in eval-101, and 5 in this unit's 10 before-runs. They came three ways:
  1. **An open hopper filled before the locked hopper below it.** Its barriers ran down. Code path: `BuildJob::contents_wait` (`build/job.rs`). Fixed in 7e4fe66d.
  2. **Scaffolding dug by `unwedge`.** It popped and fell into a hopper. Code path: `build/drive/out.rs`. Fixed in 01661fa9.
  3. **A stack of 64 glass in one hopper.** Source not identified.
- Not found in any run: deposits from `work/bot/upkeep.rs` or `build/drive/chests.rs` into blueprint containers.

**Evidence** (unit-102-containers; CI-build, 8 bots, 90 min, the 9 seeds valid in both arms):

| | not_placed | empty | short | foreign |
|---|---|---|---|---|
| before | 24 | 113 | 6 | **5** |
| after | 24 | 105 | 4 | **0** |

- Run folders: `$OUT/msbench-pc/1218-19*-b8-{cbo,cao,cbs,cas}<seed>-*`.
- eval-102-sim: `short`, `foreign` and `surplus` are near 0. `empty` dominates: a/sweep 39 of 69, d both arms (F5).
- The judge classifies each wrong container: `RESULT ... containers=not_placed:…,empty:…,short:…,foreign:…`.

**Open.**
- R3: `empty` and `short` containers are filled late or never. The cause is a wait for a lock (eval-101 finding 4) or a holder with no way to the stance (section 2.4).
- Whether 01661fa9 removes the scaffolding case was not re-run on its seed.

### 2.4 "No movement path": which cause

**Cause** (unit-102-paths). `[path]` gives every failed search one closed cause:
- a: chunk border
- b: node or time limit
- c: shut in, no temporary block
- d: walled in by unbreakable cells
- e: impossible goal
- f: stale view

`scripts/sim/path_report.py` counts them. Traced runs (simulated, one seed each):

| cause | finding |
|---|---|
| a, chunk border | **0** in all 11 traced runs, natural ground included |
| b, search limit | most of what remains: 31 to 142 per whole-site run. Of 272 probed with ten times the limit, 37 had a way the search missed: a pathfinder fault. The rest found none |
| c, shut in | one bot on the main storage, start seed 5: 48,101 of 48,201 failures, after it used its last block on a stroke 44 blocks up |
| d, unbreakable | 0 to 5 per run |
| e, impossible goal | 2 to 31 per run: the pool hand-over's goal near a giver in a pillar, stances inside blocks |
| f, stale view | 7 before, 0 to 1 after |

**Fix.**
- e695ea58: walks and climbs keep the blocks they need for the way down, and the sweep carries 128 climbing blocks instead of 64. This fixes c everywhere except during a stroke.
- A greedier second search after a node limit. It found a way in 1 of 53, 1 of 108, 3 of 161 and 0 of 81 searches, so it helps little.

**Evidence** (before = eval-101-sim `mv_noplan`; after = traced run):

| run | before | after |
|---|---|---|
| main storage seed 3 | 8,971 | 51 |
| main storage seed 5 | 27,512 | **48,156** (worse; c during a stroke) |
| natural desert | 303 | 140 |
| natural forest | 174 | 64 |
| CI-build seed 1 | 100 | 64 |

- These are one run each, so no conclusion.
- eval-102-sim gives path failures per cause for each condition (sum over 5 seeds; a/sweep: b 4,391, d 5,894, e 69, f 886).

**Open.**
- c during a stroke (R2): hold the blocks back during strokes, or give `Sweep::down` a fallback.
- The b searches with a missed way: a search box or a lane-aware estimate.
- e goals should be checked before searching.

### 2.5 Natural ground, many bots, real servers

**Simulated** (eval-102-sim, label `eval-102-sim`, commit cdcc47d3; selected lines of its report, each as it stands, `e/old` from its later section; as of `849db269`):

```
CONCLUSION a/old: median 10.9 new right cells per crew game minute, 95 % interval 8.2 to 14.1 (n=5 simulated seeds)
CONCLUSION a/sweep: median 208.2 new right cells per crew game minute, 95 % interval 195.6 to 210.9 (n=5 simulated seeds)
CONCLUSION d/old: median 19.2 new right cells per crew game minute, 95 % interval 18.8 to 19.7 (n=5 simulated seeds)
CONCLUSION d/sweep: median 20.2 new right cells per crew game minute, 95 % interval 19.5 to 20.6 (n=5 simulated seeds)
CONCLUSION c/old: INCONCLUSIVE: 4 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION c/sweep: median 6.7 new right cells per crew game minute, 95 % interval 6.7 to 6.7 (n=5 simulated seeds)
CONCLUSION e/old: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION b/old: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed
CONCLUSION f/old: INCONCLUSIVE: 0 valid simulated seeds of 5 planned; at least 5 needed
```

- **Natural ground (c, 4 bots, 180 min):** the old builder ends at 1,423 to 1,428 of 1,501 right cells, the sweep at 1,421 to 1,430 (long baseline, judge). c/old is INCONCLUSIVE because of F3, which is fixed since.
- **12 bots on natural ground (e):** INCONCLUSIVE, 1 of 10 runs in.
- **12 bots on the whole blueprint (b), one seed each** (eval-102-whole, label `eval-102-whole`):
  - The old builder reached 75.5 new right cells per crew game minute at 300 min (judge; 4,896 → 27,527 right).
  - The goal is 1,002.
  - The sweep run had no verdict yet when that page was written.
- **24 and 50 bots (f, g):** not run.
- **Real servers:** natural ground with 4 bots and the region with 12 bots on three new worlds each, all valid. See section 3.

### 2.6 The default builder

**[Replaced by the rule of 2026-12-19, see the end of this section.]** Decision at the time: not switched. The default stays the old builder; `BUILD_SWEEP=1` stays opt-in** (eval-102-sim, "Decision on the default builder").

For the sweep:
```
CONCLUSION a (sweep - old): sweep is higher: paired difference median +196.8 new right cells per crew game minute, 95 % interval +187.3 to +199.8 (n=5 pairs)
CONCLUSION d (sweep - old): sweep is higher: paired difference median +0.7 new right cells per crew game minute, 95 % interval +0.5 to +1.8 (n=5 pairs)
```

What blocks the switch:
- The whole blueprint (b) has no 5-seed result.
- c is INCONCLUSIVE.
- Neither builder finishes a build.
- The gate's baseline was measured with the sweep off.

The real runs of section 3 therefore ran the old builder.

**Rule of 2026-12-19 (replaces the "not switched" reasoning above; EVALUATION-v1.md).** The four blockers applied to the old builder too (c, b and "finished" fail for it as well; the baseline and b are work to do). `scripts/eval/report.py` on eval-102-sim now prints:
```
DECISION default: sweep (sweep is higher on a, d, lower on none; no difference shown on e; conditions without a number (c, b, f) do not block; the criterion "finished" is failed by both arms on a, d, c, e and does not block; reversed when a valid run shows sweep lower than old on any condition or old finishes where sweep does not)
```
The sweep builder is therefore the default by the rule. The switch itself (the `BUILD_SWEEP` default in `rust/aipbot/src/build/sweep/drive.rs:61`) is a one-line code change, left for the next code task together with a new CI baseline.

### 2.7 Branch routing

**Cause.**
- PRs aimed at `main` could never merge: GitHub requires the gate's status, and the gate judges only `main-stage` (PRs 140 and 146 stood still).
- jobd's wrap-up PRs aimed at `main`.

**Fix.**
- b60b49a2, `.github/workflows/retarget-main.yml`: a same-repository PR opened against `main` gets its base changed to `main-stage`, with a comment that says why. Fork PRs are skipped.
- It is in `main` since a1e78b6f (gate PASS 2026-12-18).

**Evidence.** Plan 102's PRs 155 to 162 merged into `main-stage`.

**Open.**
- The gate has not judged `main-stage` since: it refuses to start with 51 GB free on the disk (it needs 60).
- So none of plan 102's fixes is in `main`, nor on the live worlds, which follow `main`.

## 3. Real servers (eval-102-real)

`docs/results/eval-102-real.md`. Plan `scripts/eval/plans/p102-real.txt`, folder `/mnt/data/forgeaip-play/t26/out/eval/eval-102-real`.
- Commit: `f892af41` = `main-stage` `849db269` plus the plan file. It is **not gated** (section 4).
- Builder: the default, the old one.
- 2026-12-19, 12:20 to 14:28: six new Fabric 1.21.1 worlds at once.
- **6 of 6 runs valid on the first attempt.** The lowest tick window was 19.12 ticks/s.

```text
CONCLUSION c/old: median 9.8 new right cells per crew game minute, 95 % interval 9.8 to 9.9 (n=3 real worlds)
CONCLUSION r/old: median 97.7 new right cells per crew game minute, 95 % interval 84.2 to 98.1 (n=3 real worlds)
CONCLUSION overall: 2 of 2 conclusions stand
```

| | `c/old`: iron farm, natural, 4 bots, 120 min | `r/old`: main-storage region, flat, 12 bots, 90 min |
|---|---|---|
| end state | 3 x `time_up`, VALID, `correct=no` | 3 x `time_up`, VALID, `correct=no` |
| judge, right at the end | 1,405 to 1,415 of 1,501 | 8,032 to 9,284 of 26,919 |
| wrong at the end | 109 to 123 | 17,708 to 18,948 |
| containers | none in the blueprint | 65 to 69 of 69, all `not_placed` (0 `empty`, `short`, `foreign`) |
| path failures a / b / c / d / e / f per world | 0 / 105-119 / 0 / 12-91 / 18-27 / 1-15 | 0 / 89-259 / 0 / 58-94 / 2-38 / **369-3,513** |
| deaths, disconnects before the verdict | 0, 0 | 0, 0 |

**Against the simulator.**
- **Natural ground agrees in what stands at the end.**
  - Real: 1,405 to 1,415 right after 120 minutes. Simulated (old builder): 1,423 to 1,428 after 180 minutes.
  - Wrong: 121 real against 111 simulated.
  - Both crews gain little late: the real survey count changes little after minute 62 to 77, the simulated one after minute 90.
- **12 bots on the region have no simulated twin.**
  - They built about 8,800 cells in 90 minutes. 4 bots built about 1,300 in 120 simulated minutes and about 450 in 30 real minutes.
  - Whether the simulator agrees is **not known**.
- **A bot standing on a hopper, dropper or sticky piston cannot start a move.**
  - The mover logs `no start ... (in air, on hopper, ..., on the ground true)`, and the bot repeats failed searches of cause f for 26 to 37 game minutes.
  - One bot of 12 in each world.
  - The simulator shows the same message 8 times in 2 of 5 `a/sweep` runs and never in `a/old`, whose 4 bots do not get that far. No simulated 12-bot region run exists, so it is not known whether this is real-only.
  - Cause in the code not looked for: this was the one real run.

**Answers this gives to the requests.**
- Containers (2.3): no foreign item on a real world. Every wrong container is `not_placed`.
- "No movement path" (2.4):
  - The chunk border is 0 on real worlds too, natural ground included.
  - Shut in is 0.
  - On the real region the largest class is f, from the hopper floor.

## 4. Not done

- **Not gated.** `main-stage` `849db269` (every plan-102 fix) has no gate verdict: the disk has about 50 GB free and the gate needs 60. The real runs measured it ungated (eval-102-real).
- **Not measured with enough seeds.**
  - The whole blueprint at 12, 24 and 50 bots (b, f, g).
  - 12 bots on natural ground (e).
  - `BUILD_FAR_UNTEMP=1`.
  - The retry change against a before arm.
- **No live-host measurement** of the retry timers.
- **No simulated run of the region with 12 bots**, so the real `r/old` figure has nothing to be checked against.
- **Not fixed.** R2 (shut in during a stroke; `noItem` give-ups), L1 to L3 (the build's end), the missed b ways, R4 (`[det]` of `d/old` seed 1), R5 (observers on real servers), and the new fault R13 (a bot on a hopper, dropper or sticky piston cannot start a move; seen on real servers).
